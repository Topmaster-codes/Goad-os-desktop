//! Hyprland's two sockets: requests (which windows and monitors there are) and events (something
//! changed). From them the wallpaper learns which outputs are covered by a fullscreen window and
//! can stop drawing there.

use std::collections::HashSet;
use std::io::{self, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::Duration;

use serde_json::Value;

pub struct Hypr {
    dir: PathBuf,
}

impl Hypr {
    /// Only inside a Hyprland session.
    pub fn from_env() -> Option<Self> {
        let runtime = std::env::var_os("XDG_RUNTIME_DIR")?;
        let signature = std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE")?;
        let dir = PathBuf::from(runtime).join("hypr").join(signature);
        dir.join(".socket.sock").exists().then_some(Self { dir })
    }

    #[cfg(test)]
    pub fn at(dir: PathBuf) -> Self {
        Self { dir }
    }

    pub fn request(&self, command: &str) -> io::Result<String> {
        let mut stream = UnixStream::connect(self.dir.join(".socket.sock"))?;
        stream.set_read_timeout(Some(Duration::from_millis(500)))?;
        stream.set_write_timeout(Some(Duration::from_millis(500)))?;
        stream.write_all(command.as_bytes())?;
        let mut answer = String::new();
        stream.read_to_string(&mut answer)?;
        Ok(answer)
    }

    /// The outputs that have something covering them right now.
    pub fn covered(&self) -> io::Result<HashSet<String>> {
        let monitors = self.request("j/monitors")?;
        let workspaces = self.request("j/workspaces")?;
        let clients = self.request("j/clients")?;
        covered_outputs(&monitors, &workspaces, &clients)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
    }

    pub fn events(&self) -> io::Result<Events> {
        let stream = UnixStream::connect(self.dir.join(".socket2.sock"))?;
        Events::new(stream)
    }
}

/// An output is covered when the workspace it shows has a fullscreen window, or a window that
/// spans all of it (a game in a borderless window).
pub fn covered_outputs(
    monitors: &str,
    workspaces: &str,
    clients: &str,
) -> Result<HashSet<String>, serde_json::Error> {
    let monitors: Vec<Value> = serde_json::from_str(monitors)?;
    let workspaces: Vec<Value> = serde_json::from_str(workspaces)?;
    let clients: Vec<Value> = serde_json::from_str(clients)?;

    let mut out = HashSet::new();
    for monitor in &monitors {
        let (Some(name), Some(shown)) = (
            monitor["name"].as_str(),
            monitor["activeWorkspace"]["id"].as_i64(),
        ) else {
            continue;
        };
        if monitor["disabled"].as_bool() == Some(true) {
            continue;
        }
        let fullscreen_workspace = workspaces
            .iter()
            .any(|w| w["id"].as_i64() == Some(shown) && w["hasfullscreen"].as_bool() == Some(true));
        let rect = monitor_rect(monitor);
        let spanning = clients.iter().any(|client| {
            client["mapped"].as_bool() == Some(true)
                && client["hidden"].as_bool() != Some(true)
                && client["workspace"]["id"].as_i64() == Some(shown)
                && (client["fullscreen"].as_i64().unwrap_or(0) > 0
                    || rect.is_some_and(|rect| client_covers(client, rect)))
        });
        if fullscreen_workspace || spanning {
            out.insert(name.to_string());
        }
    }
    Ok(out)
}

type Rect = (f64, f64, f64, f64);

// x, y, width, height in the layout's units: the mode divided by the scale, turned if rotated
fn monitor_rect(monitor: &Value) -> Option<Rect> {
    let scale = monitor["scale"]
        .as_f64()
        .filter(|s| *s > 0.0)
        .unwrap_or(1.0);
    let (mut w, mut h) = (monitor["width"].as_f64()?, monitor["height"].as_f64()?);
    if monitor["transform"].as_i64().unwrap_or(0) % 2 == 1 {
        std::mem::swap(&mut w, &mut h);
    }
    Some((
        monitor["x"].as_f64()?,
        monitor["y"].as_f64()?,
        (w / scale).round(),
        (h / scale).round(),
    ))
}

fn client_covers(client: &Value, (mx, my, mw, mh): Rect) -> bool {
    let (Some(x), Some(y), Some(w), Some(h)) = (
        client["at"][0].as_f64(),
        client["at"][1].as_f64(),
        client["size"][0].as_f64(),
        client["size"][1].as_f64(),
    ) else {
        return false;
    };
    x <= mx + 1.0 && y <= my + 1.0 && x + w >= mx + mw - 1.0 && y + h >= my + mh - 1.0
}

/// Events that can change what covers an output. Most of Hyprland's events (the title of a
/// window, the active one) cannot, and do not cost a look.
pub fn is_relevant(event: &str) -> bool {
    let name = event.split(">>").next().unwrap_or("");
    matches!(
        name,
        "fullscreen"
            | "workspace"
            | "workspacev2"
            | "focusedmon"
            | "focusedmonv2"
            | "monitoradded"
            | "monitoraddedv2"
            | "monitorremoved"
            | "monitorremovedv2"
            | "openwindow"
            | "closewindow"
            | "movewindow"
            | "movewindowv2"
            | "changefloatingmode"
            | "activespecial"
            | "activespecialv2"
            | "configreloaded"
    )
}

/// The event socket, read without blocking.
pub struct Events {
    stream: UnixStream,
    buffer: Vec<u8>,
}

pub struct Pumped {
    pub events: Vec<String>,
    pub closed: bool,
}

impl Events {
    fn new(stream: UnixStream) -> io::Result<Self> {
        stream.set_nonblocking(true)?;
        Ok(Self {
            stream,
            buffer: Vec::new(),
        })
    }

    #[cfg(test)]
    pub fn from_stream(stream: UnixStream) -> io::Result<Self> {
        Self::new(stream)
    }

    pub fn stream(&self) -> &UnixStream {
        &self.stream
    }

    /// Everything that has arrived, one line each.
    pub fn pump(&mut self) -> Pumped {
        let mut closed = false;
        let mut chunk = [0u8; 4096];
        loop {
            match self.stream.read(&mut chunk) {
                Ok(0) => {
                    closed = true;
                    break;
                }
                Ok(n) => self.buffer.extend_from_slice(&chunk[..n]),
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => {
                    closed = true;
                    break;
                }
            }
        }
        let mut events = Vec::new();
        while let Some(end) = self.buffer.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = self.buffer.drain(..=end).collect();
            events.push(String::from_utf8_lossy(&line[..line.len() - 1]).into_owned());
        }
        Pumped { events, closed }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixListener;

    const MONITORS: &str = r#"[
        {"id":0,"name":"DP-1","width":2560,"height":1440,"x":0,"y":0,"scale":1.0,"transform":0,"activeWorkspace":{"id":1,"name":"1"}},
        {"id":1,"name":"HDMI-A-1","width":3840,"height":2160,"x":2560,"y":0,"scale":2.0,"transform":0,"activeWorkspace":{"id":3,"name":"3"}}
    ]"#;

    fn client(workspace: i64, at: [i64; 2], size: [i64; 2], fullscreen: i64) -> String {
        format!(
            r#"{{"mapped":true,"hidden":false,"at":[{},{}],"size":[{},{}],"workspace":{{"id":{workspace}}},"fullscreen":{fullscreen}}}"#,
            at[0], at[1], size[0], size[1]
        )
    }

    fn workspaces(fullscreen_on: &[i64]) -> String {
        let all: Vec<String> = [1, 2, 3]
            .iter()
            .map(|id| {
                format!(
                    r#"{{"id":{id},"hasfullscreen":{}}}"#,
                    fullscreen_on.contains(id)
                )
            })
            .collect();
        format!("[{}]", all.join(","))
    }

    fn names(set: HashSet<String>) -> Vec<String> {
        let mut v: Vec<String> = set.into_iter().collect();
        v.sort();
        v
    }

    #[test]
    fn a_fullscreen_workspace_covers_only_the_output_showing_it() {
        // workspace 2 has a fullscreen window but no output shows it
        let covered = covered_outputs(MONITORS, &workspaces(&[2]), "[]").unwrap();
        assert!(covered.is_empty());
        let covered = covered_outputs(MONITORS, &workspaces(&[1]), "[]").unwrap();
        assert_eq!(names(covered), ["DP-1"]);
        let covered = covered_outputs(MONITORS, &workspaces(&[1, 3]), "[]").unwrap();
        assert_eq!(names(covered), ["DP-1", "HDMI-A-1"]);
    }

    #[test]
    fn a_borderless_window_the_size_of_the_output_covers_it() {
        let clients = format!("[{}]", client(1, [0, 0], [2560, 1440], 0));
        assert_eq!(
            names(covered_outputs(MONITORS, &workspaces(&[]), &clients).unwrap()),
            ["DP-1"]
        );
        // the second output is scaled by two, so its layout is 1920x1080 at x 2560
        let clients = format!("[{}]", client(3, [2560, 0], [1920, 1080], 0));
        assert_eq!(
            names(covered_outputs(MONITORS, &workspaces(&[]), &clients).unwrap()),
            ["HDMI-A-1"]
        );
    }

    #[test]
    fn a_window_with_gaps_around_it_does_not() {
        let clients = format!("[{}]", client(1, [10, 40], [2540, 1390], 0));
        assert!(
            covered_outputs(MONITORS, &workspaces(&[]), &clients)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn windows_that_are_hidden_unmapped_or_elsewhere_do_not() {
        let hidden =
            client(1, [0, 0], [2560, 1440], 0).replace(r#""hidden":false"#, r#""hidden":true"#);
        let unmapped =
            client(1, [0, 0], [2560, 1440], 0).replace(r#""mapped":true"#, r#""mapped":false"#);
        let elsewhere = client(2, [0, 0], [2560, 1440], 0);
        let clients = format!("[{hidden},{unmapped},{elsewhere}]");
        assert!(
            covered_outputs(MONITORS, &workspaces(&[]), &clients)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn a_window_in_fullscreen_state_counts_even_when_the_workspace_says_nothing() {
        let clients = format!("[{}]", client(1, [100, 100], [800, 600], 2));
        assert_eq!(
            names(covered_outputs(MONITORS, &workspaces(&[]), &clients).unwrap()),
            ["DP-1"]
        );
    }

    #[test]
    fn turned_outputs_swap_their_sides() {
        let monitors = r#"[{"name":"DP-2","width":2560,"height":1440,"x":0,"y":0,"scale":1.0,"transform":1,"activeWorkspace":{"id":1}}]"#;
        let upright = format!("[{}]", client(1, [0, 0], [1440, 2560], 0));
        assert_eq!(
            names(covered_outputs(monitors, &workspaces(&[]), &upright).unwrap()),
            ["DP-2"]
        );
        let flat = format!("[{}]", client(1, [0, 0], [2560, 1440], 0));
        assert!(
            covered_outputs(monitors, &workspaces(&[]), &flat)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn nonsense_is_an_error_not_a_pause() {
        assert!(covered_outputs("nope", "[]", "[]").is_err());
    }

    #[test]
    fn only_events_that_can_matter_are_looked_at() {
        assert!(is_relevant("fullscreen>>1"));
        assert!(is_relevant("workspacev2>>2,2"));
        assert!(is_relevant("closewindow>>80a6f50"));
        assert!(!is_relevant("activewindow>>kitty,~"));
        assert!(!is_relevant("windowtitlev2>>80a,x"));
        assert!(!is_relevant(""));
    }

    #[test]
    fn events_are_split_into_lines_even_when_they_arrive_in_pieces() {
        let (mut writer, reader) = UnixStream::pair().unwrap();
        let mut events = Events::from_stream(reader).unwrap();
        writer.write_all(b"fullscreen>>1\nworkspace>>").unwrap();
        let pumped = events.pump();
        assert_eq!(pumped.events, ["fullscreen>>1"]);
        assert!(!pumped.closed);
        writer.write_all(b"2\n").unwrap();
        assert_eq!(events.pump().events, ["workspace>>2"]);
        drop(writer);
        assert!(events.pump().closed);
    }

    #[test]
    fn requests_and_answers_go_over_the_request_socket() {
        let dir = std::env::temp_dir().join(format!("goad-wall-hypr-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let listener = UnixListener::bind(dir.join(".socket.sock")).unwrap();
        let server = std::thread::spawn(move || {
            for _ in 0..3 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut command = [0u8; 64];
                let n = stream.read(&mut command).unwrap();
                let answer = match &command[..n] {
                    b"j/monitors" => MONITORS.to_string(),
                    b"j/workspaces" => workspaces(&[1]),
                    _ => "[]".to_string(),
                };
                stream.write_all(answer.as_bytes()).unwrap();
            }
        });
        let hypr = Hypr::at(dir.clone());
        assert_eq!(names(hypr.covered().unwrap()), ["DP-1"]);
        server.join().unwrap();
        std::fs::remove_dir_all(dir).ok();
    }
}
