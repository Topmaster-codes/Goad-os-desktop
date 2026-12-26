//! What the live wallpapers read from the outside world: how much data is stored on this
//! computer (`towers`), the wind and where we are (`wind`, `earth` and `pines`), and what the
//! sky is doing (`pines`). A background thread keeps it fresh, so drawing never waits on a disk
//! or the network.
//!
//! The weather comes from wttr.in through curl, as in the bar, for the `location` in
//! `~/.config/amane/weather.conf` (left out, wttr.in guesses from the IP address). `latitude`
//! and `longitude` lines there pin the globe to an exact spot.

use std::collections::HashSet;
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, SystemTime};

const STORAGE_EVERY: Duration = Duration::from_secs(30);
const WEATHER_EVERY: Duration = Duration::from_secs(15 * 60);
const WEATHER_RETRY: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wind {
    pub kmh: f32,
    /// Where it blows from, clockwise from north.
    pub degrees: f32,
}

/// Latitude and longitude, in degrees.
pub type Place = (f32, f32);

/// The sky as wttr.in reports it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Weather {
    /// A World Weather Online condition code.
    pub code: u16,
    /// Percent of the sky.
    pub cloud: u8,
    pub precipitation_mm: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Readings {
    pub stored_bytes: Option<u64>,
    pub wind: Option<Wind>,
    pub place: Option<Place>,
    pub weather: Option<Weather>,
}

#[derive(Default)]
struct Shared {
    readings: Readings,
    storage_wanted: bool,
    weather_wanted: bool,
    // weather.conf changed, so what was fetched is for somewhere else
    moved: bool,
}

#[derive(Default)]
pub struct Feed {
    shared: Arc<Mutex<Shared>>,
    running: bool,
    // weather.conf as it was last seen
    location: Option<Settings>,
}

// a panic elsewhere must not take the wallpaper with it
fn lock(shared: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Feed {
    /// Readings that never change, for `--snapshot`.
    pub fn fixed(readings: Readings) -> Self {
        Self {
            shared: Arc::new(Mutex::new(Shared {
                readings,
                ..Shared::default()
            })),
            // no thread: nothing is to overwrite what was given
            running: true,
            location: None,
        }
    }

    /// Looks the weather up again at once if weather.conf now names another place.
    pub fn check_location(&mut self) {
        let settings = Settings::load();
        if self
            .location
            .as_ref()
            .is_some_and(|known| *known != settings)
        {
            lock(&self.shared).moved = true;
        }
        self.location = Some(settings);
    }

    pub fn readings(&self) -> Readings {
        lock(&self.shared).readings
    }

    /// Says which readings something on screen needs; nothing else is looked up.
    pub fn want(&mut self, storage: bool, weather: bool) {
        {
            let mut shared = lock(&self.shared);
            shared.storage_wanted = storage;
            shared.weather_wanted = weather;
            // these two are quick, so the first frame is already right
            if storage && shared.readings.stored_bytes.is_none() {
                shared.readings.stored_bytes = stored_bytes();
            }
            if weather && shared.readings.place.is_none() {
                let saved = saved_weather();
                shared.readings.place = Settings::load().pinned().or(saved.place);
                shared.readings.wind = shared.readings.wind.or(saved.wind);
                shared.readings.weather = shared.readings.weather.or(saved.weather);
            }
        }
        if self.location.is_none() {
            self.location = Some(Settings::load());
        }
        if (storage || weather) && !self.running {
            self.running = true;
            let shared = Arc::clone(&self.shared);
            thread::spawn(move || keep_fresh(&shared));
        }
    }
}

// Checked against the wall clock in short steps: a single long sleep does not advance while the
// machine is suspended.
fn keep_fresh(shared: &Mutex<Shared>) {
    let due = |at: SystemTime| SystemTime::now() >= at;
    let mut storage_at = SystemTime::UNIX_EPOCH;
    let mut weather_at = SystemTime::UNIX_EPOCH;
    loop {
        let (storage, weather) = {
            let mut shared = lock(shared);
            if std::mem::take(&mut shared.moved) {
                weather_at = SystemTime::UNIX_EPOCH;
            }
            (shared.storage_wanted, shared.weather_wanted)
        };
        if storage && due(storage_at) {
            let bytes = stored_bytes();
            if bytes.is_some() {
                lock(shared).readings.stored_bytes = bytes;
            }
            storage_at = SystemTime::now() + STORAGE_EVERY;
        }
        if weather && due(weather_at) {
            let settings = Settings::load();
            let fetched = fetch_weather(&settings.location);
            let wait = if fetched.is_some() {
                WEATHER_EVERY
            } else {
                WEATHER_RETRY
            };
            {
                let mut shared = lock(shared);
                if let Some(found) = fetched {
                    shared.readings.wind = found.wind.or(shared.readings.wind);
                    shared.readings.place = found.place.or(shared.readings.place);
                    shared.readings.weather = found.weather.or(shared.readings.weather);
                    save_weather(&shared.readings);
                }
                if let Some(pinned) = settings.pinned() {
                    shared.readings.place = Some(pinned);
                }
            }
            weather_at = SystemTime::now() + wait;
        }
        thread::sleep(Duration::from_secs(1));
    }
}

// ---- stored data -----------------------------------------------------------------------

// /proc/mounts writes spaces and the like as \040
fn unescape(field: &str) -> String {
    let bytes = field.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let code = (bytes[i] == b'\\')
            .then(|| bytes.get(i + 1..i + 4))
            .flatten()
            .and_then(|digits| std::str::from_utf8(digits).ok())
            .and_then(|digits| u8::from_str_radix(digits, 8).ok());
        match code {
            Some(byte) => {
                out.push(byte);
                i += 4;
            }
            None => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The mount points to add up: one per device, so btrfs subvolumes are not counted twice, and
/// only local disks, because asking a network share can hang.
fn disks(mounts: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for line in mounts.lines() {
        let mut fields = line.split_whitespace();
        let (Some(source), Some(target), Some(kind)) =
            (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        // read-only images are not the user's data
        let image = matches!(kind, "squashfs" | "erofs" | "iso9660" | "udf" | "overlay");
        let local = source.starts_with("/dev/") || kind == "zfs";
        if local && !image && seen.insert(source.to_string()) {
            out.push(unescape(target));
        }
    }
    out
}

fn stored_bytes() -> Option<u64> {
    let mounts = std::fs::read_to_string("/proc/self/mounts").ok()?;
    let used: Vec<u64> = disks(&mounts)
        .iter()
        .filter_map(|target| rustix::fs::statvfs(target.as_str()).ok())
        .map(|s| s.f_blocks.saturating_sub(s.f_bfree) * s.f_frsize)
        .collect();
    (!used.is_empty()).then(|| used.iter().sum())
}

// ---- weather ---------------------------------------------------------------------------

#[derive(Default, PartialEq)]
struct Settings {
    location: String,
    latitude: Option<f32>,
    longitude: Option<f32>,
}

impl Settings {
    fn load() -> Self {
        let text = home_dir("XDG_CONFIG_HOME", ".config")
            .and_then(|dir| std::fs::read_to_string(dir.join("amane/weather.conf")).ok())
            .unwrap_or_default();
        Self::parse(&text)
    }

    fn parse(text: &str) -> Self {
        let mut settings = Self::default();
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let value = value.trim();
            match key.trim() {
                "location" => settings.location = value.to_string(),
                "latitude" => settings.latitude = angle(value, 90.0),
                "longitude" => settings.longitude = angle(value, 180.0),
                _ => {}
            }
        }
        settings
    }

    fn pinned(&self) -> Option<Place> {
        Some((self.latitude?, self.longitude?))
    }
}

fn angle(text: &str, most: f32) -> Option<f32> {
    text.parse::<f32>().ok().filter(|a| a.abs() <= most)
}

fn home_dir(variable: &str, under_home: &str) -> Option<PathBuf> {
    std::env::var_os(variable)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(under_home)))
}

fn encode_location(location: &str) -> String {
    let mut encoded = String::new();
    for byte in location.bytes() {
        if byte.is_ascii_alphanumeric() || b",.-_~".contains(&byte) {
            encoded.push(char::from(byte));
        } else if byte == b' ' {
            encoded.push('+');
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

fn fetch_weather(location: &str) -> Option<Readings> {
    let url = format!("https://wttr.in/{}?format=j1", encode_location(location));
    let output = Command::new("curl")
        .args(["-fsS", "--globoff", "--max-time", "10", &url])
        .output()
        .ok()
        .filter(|output| output.status.success())?;
    parse_weather(&output.stdout)
}

fn parse_weather(json: &[u8]) -> Option<Readings> {
    let root: serde_json::Value = serde_json::from_slice(json).ok()?;
    // wttr.in writes its numbers as strings
    let number = |path: &str| {
        root.pointer(path)?
            .as_str()?
            .parse::<f32>()
            .ok()
            .filter(|n| n.is_finite())
    };
    let wind = number("/current_condition/0/windspeedKmph").and_then(|kmh| {
        Some(Wind {
            kmh,
            degrees: number("/current_condition/0/winddirDegree")?,
        })
    });
    let place = number("/nearest_area/0/latitude")
        .and_then(|latitude| Some((latitude, number("/nearest_area/0/longitude")?)));
    let weather = number("/current_condition/0/weatherCode").map(|code| Weather {
        code: code as u16,
        cloud: number("/current_condition/0/cloudcover").map_or(0, |c| c.clamp(0.0, 100.0) as u8),
        precipitation_mm: number("/current_condition/0/precipMM").unwrap_or(0.0),
    });
    (wind.is_some() || place.is_some() || weather.is_some()).then_some(Readings {
        stored_bytes: None,
        wind,
        place,
        weather,
    })
}

// The last answer is kept, so the globe faces home right after login and without a network.
fn cache_file() -> Option<PathBuf> {
    Some(home_dir("XDG_CACHE_HOME", ".cache")?.join("amane/goad-wall-weather"))
}

fn saved_weather() -> Readings {
    let text = cache_file()
        .and_then(|file| std::fs::read_to_string(file).ok())
        .unwrap_or_default();
    parse_saved(&text)
}

fn parse_saved(text: &str) -> Readings {
    let mut readings = Readings::default();
    for line in text.lines() {
        let mut words = line.split_whitespace();
        let name = words.next();
        let values: Vec<f32> = words.filter_map(|v| v.parse().ok()).collect();
        match (name, values.as_slice()) {
            (Some("place"), &[latitude, longitude]) => {
                readings.place = Some((latitude, longitude));
            }
            (Some("wind"), &[kmh, degrees]) => readings.wind = Some(Wind { kmh, degrees }),
            (Some("weather"), &[code, cloud, precipitation_mm]) => {
                readings.weather = Some(Weather {
                    code: code as u16,
                    cloud: cloud as u8,
                    precipitation_mm,
                });
            }
            _ => {}
        }
    }
    readings
}

fn saved_text(readings: &Readings) -> String {
    let mut text = String::new();
    if let Some((latitude, longitude)) = readings.place {
        text.push_str(&format!("place {latitude} {longitude}\n"));
    }
    if let Some(wind) = readings.wind {
        text.push_str(&format!("wind {} {}\n", wind.kmh, wind.degrees));
    }
    if let Some(w) = readings.weather {
        text.push_str(&format!(
            "weather {} {} {}\n",
            w.code, w.cloud, w.precipitation_mm
        ));
    }
    text
}

fn save_weather(readings: &Readings) {
    let Some(file) = cache_file() else { return };
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(file, saved_text(readings));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_disk_is_counted_once() {
        let mounts = "\
/dev/nvme0n1p2 / btrfs rw,subvol=/@ 0 0
/dev/nvme0n1p2 /home btrfs rw,subvol=/@home 0 0
/dev/sda1 /run/media/me/My\\040Disk ext4 rw 0 0
tmpfs /tmp tmpfs rw 0 0
/dev/loop0 /snap/x squashfs ro 0 0
server:/share /mnt/share nfs4 rw 0 0
tank/data /tank/data zfs rw 0 0
";
        assert_eq!(disks(mounts), ["/", "/run/media/me/My Disk", "/tank/data"]);
    }

    #[test]
    fn reads_the_wind_and_the_place() {
        let json = br#"{"current_condition":[{"windspeedKmph":"18","winddirDegree":"315"}],
            "nearest_area":[{"latitude":"41.850","longitude":"-87.650"}]}"#;
        let found = parse_weather(json).unwrap();
        assert_eq!(
            found.wind,
            Some(Wind {
                kmh: 18.0,
                degrees: 315.0
            })
        );
        assert_eq!(found.place, Some((41.85, -87.65)));
        assert_eq!(found.weather, None);
        let sky = br#"{"current_condition":[{"weatherCode":"302","cloudcover":"90",
            "precipMM":"2.5"}]}"#;
        assert_eq!(
            parse_weather(sky).unwrap().weather,
            Some(Weather {
                code: 302,
                cloud: 90,
                precipitation_mm: 2.5
            })
        );
        assert!(parse_weather(b"Unknown location").is_none());
        assert!(parse_weather(b"{}").is_none());
    }

    #[test]
    fn what_is_saved_reads_back() {
        let readings = Readings {
            stored_bytes: None,
            wind: Some(Wind {
                kmh: 7.0,
                degrees: 90.0,
            }),
            place: Some((-33.9, 151.2)),
            weather: Some(Weather {
                code: 338,
                cloud: 100,
                precipitation_mm: 0.4,
            }),
        };
        assert_eq!(parse_saved(&saved_text(&readings)), readings);
        assert_eq!(parse_saved("nonsense\nplace 1\n"), Readings::default());
    }

    #[test]
    fn a_place_can_be_pinned() {
        let settings = Settings::parse("location=Chicago\nlatitude = 41.9\nlongitude=-87.6\n");
        assert_eq!(settings.location, "Chicago");
        assert_eq!(settings.pinned(), Some((41.9, -87.6)));
        assert_eq!(Settings::parse("latitude=200\nlongitude=1").pinned(), None);
    }
}
