//! The wallpapers and what each one needs to draw: its shader, its words, and the lines, points
//! and triangles that are read out of its SVG source. The first six animate the designs of
//! wallpapers/build.py; `towers`, `wind`, `earth` and `pines` also follow readings from the
//! computer and the outside world (live.rs).

use crate::globe::Globe;
use crate::live;
use crate::scenery;
use crate::svg;
use crate::text::{Anchor, Slot, TextItem};

const COMMON: &str = include_str!("shaders/common.wgsl");

// The geometry is the same in every color, only the colours differ (see the test below), so one
// copy of each source is enough. Colours come from the palette instead.
const CURRENT_SVG: &str = include_str!("../../wallpapers/svg/goad-os-current-blue.svg");
const TRENCH_SVG: &str = include_str!("../../wallpapers/svg/goad-os-trench-blue.svg");
const SWELL_SVG: &str = include_str!("../../wallpapers/svg/goad-os-swell-blue.svg");
const SONAR_SVG: &str = include_str!("../../wallpapers/svg/goad-os-sonar-blue.svg");

const BRIGHT_HEX: &str = "#62b7c9";
const ACCENT_HEX: &str = "#1e7a98";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Design {
    Emblem,
    Current,
    Trench,
    Sonar,
    Swell,
    Rings,
    Towers,
    Wind,
    Earth,
    Pines,
    /// Hidden until found (egg.rs).
    Shattered,
}

/// What a design draws straight over its background, between the two other passes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Overlay {
    /// Shapes made by the vertex shader alone: `vertices` of them for each of `instances`.
    Shapes {
        vertices: u32,
        instances: u32,
        /// Added to what is there rather than laid over it.
        additive: bool,
    },
    /// The triangles of `Scene::mesh`.
    Mesh,
}

/// One segment of a line, as the vertex shader reads it (see `Inst` in common.wgsl).
///
/// `a` is the two ends, `b` is the distance along the line at each end, a number from 0 to 1 that
/// tells lines apart, and either the whole line's length (streamlines) or the stroke width, and
/// `c` is the middle of the whole line, its opacity and its colour (0 bright, 1 accent).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Instance {
    pub a: [f32; 4],
    pub b: [f32; 4],
    pub c: [f32; 4],
}

impl Instance {
    pub const STRIDE: u64 = 48;

    pub fn write(&self, out: &mut Vec<u8>) {
        for value in self.a.iter().chain(&self.b).chain(&self.c) {
            out.extend_from_slice(&value.to_ne_bytes());
        }
    }
}

pub type Params = [[f32; 4]; 16];

pub struct Scene {
    pub texts: Vec<TextItem>,
    pub instances: Vec<Instance>,
    /// Triangle corners for `Overlay::Mesh`.
    pub mesh: Vec<[f32; 4]>,
    pub params: Params,
}

impl Design {
    pub const ALL: [Design; 11] = [
        Design::Emblem,
        Design::Current,
        Design::Trench,
        Design::Sonar,
        Design::Swell,
        Design::Rings,
        Design::Towers,
        Design::Wind,
        Design::Earth,
        Design::Pines,
        Design::Shattered,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Design::Emblem => "emblem",
            Design::Current => "current",
            Design::Trench => "trench",
            Design::Sonar => "sonar",
            Design::Swell => "swell",
            Design::Rings => "rings",
            Design::Towers => "towers",
            Design::Wind => "wind",
            Design::Earth => "earth",
            Design::Pines => "pines",
            Design::Shattered => "shattered",
        }
    }

    pub fn from_name(name: &str) -> Option<Design> {
        let name = name.trim().to_ascii_lowercase();
        Design::ALL.into_iter().find(|design| design.name() == name)
    }

    pub fn shader(self) -> String {
        let own = match self {
            Design::Emblem => include_str!("shaders/emblem.wgsl"),
            Design::Current => include_str!("shaders/current.wgsl"),
            Design::Trench => include_str!("shaders/trench.wgsl"),
            Design::Sonar => include_str!("shaders/sonar.wgsl"),
            Design::Swell => include_str!("shaders/swell.wgsl"),
            Design::Rings => include_str!("shaders/rings.wgsl"),
            Design::Towers => include_str!("shaders/towers.wgsl"),
            Design::Wind => include_str!("shaders/wind.wgsl"),
            Design::Earth => include_str!("shaders/earth.wgsl"),
            Design::Pines => include_str!("shaders/pines.wgsl"),
            Design::Shattered => concat!(
                include_str!("shaders/hue.wgsl"),
                include_str!("shaders/shattered.wgsl")
            ),
        };
        format!("{COMMON}\n{own}")
    }

    /// The shader laid over the frames that lead up to the hidden wallpaper (intro.rs).
    pub fn intro_shader() -> String {
        format!(
            "{COMMON}\n{}{}",
            include_str!("shaders/hue.wgsl"),
            include_str!("shaders/intro.wgsl")
        )
    }

    /// Designs with lines draw them into a layer of their own that a second shader lays over the
    /// first one's picture (`fs_front`).
    pub fn has_lines(self) -> bool {
        matches!(
            self,
            Design::Current
                | Design::Trench
                | Design::Sonar
                | Design::Swell
                | Design::Towers
                | Design::Earth
        )
    }

    pub fn overlay(self) -> Option<Overlay> {
        match self {
            Design::Towers => Some(Overlay::Shapes {
                vertices: 18,
                instances: live::TOWERS as u32,
                additive: false,
            }),
            Design::Wind => Some(Overlay::Shapes {
                vertices: 6,
                instances: 1100,
                additive: true,
            }),
            Design::Earth | Design::Shattered => Some(Overlay::Mesh),
            // the near trees, what falls and drifts in front of them, and the signature
            Design::Pines => Some(Overlay::Shapes {
                vertices: 6,
                instances: (scenery::TREES + scenery::FALLING + scenery::DRIFTING + 1) as u32,
                additive: false,
            }),
            _ => None,
        }
    }

    pub fn scene(self) -> Scene {
        let mut scene = Scene {
            texts: Vec::new(),
            instances: Vec::new(),
            mesh: Vec::new(),
            params: [[0.0; 4]; 16],
        };
        match self {
            Design::Emblem => emblem(&mut scene),
            Design::Current => current(&mut scene),
            Design::Trench => trench(&mut scene),
            Design::Sonar => sonar(&mut scene),
            Design::Swell => swell(&mut scene),
            Design::Rings => {}
            Design::Towers => {
                scene.instances = trails();
                scene.texts = signature();
            }
            Design::Wind | Design::Pines => scene.texts = signature(),
            Design::Earth => {
                let globe = Globe::load();
                scene.instances = globe.instances;
                scene.mesh = globe.land;
                scene.texts = signature();
            }
            Design::Shattered => {
                scene.mesh = shattered();
                scene.texts = signature();
            }
        }
        scene
    }
}

fn slot_of(color: Option<&str>) -> f32 {
    match color {
        Some(ACCENT_HEX) => 1.0,
        _ => 0.0,
    }
}

fn unit_hash(n: usize) -> f32 {
    // splitmix64, so lines that sit next to each other still look unrelated
    let mut z = (n as u64).wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    (z >> 40) as f32 / (1u64 << 24) as f32
}

fn length(a: [f32; 2], b: [f32; 2]) -> f32 {
    ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt()
}

/// A streamline as segments that know how far along the line they are.
fn streamline(points: &[[f32; 2]], opacity: f32, slot: f32, hash: f32) -> Vec<Instance> {
    let total: f32 = points.windows(2).map(|w| length(w[0], w[1])).sum();
    let mid = points[points.len() / 2];
    let mut along = 0.0;
    let mut out = Vec::with_capacity(points.len());
    for w in points.windows(2) {
        let next = along + length(w[0], w[1]);
        out.push(Instance {
            a: [w[0][0], w[0][1], w[1][0], w[1][1]],
            b: [along, next, hash, total],
            c: [mid[0], mid[1], opacity, slot],
        });
        along = next;
    }
    out
}

fn circles<'a>(svg: &'a str) -> impl Iterator<Item = svg::Tag<'a>> {
    svg::tags(svg).into_iter().filter(|t| t.name == "circle")
}

/// The words of the signature in the corner of `towers`, `wind`, `earth` and `pines`, drawn where
/// `signature` in common.wgsl looks for them; it moves them to the corner of each screen.
pub fn signature() -> Vec<TextItem> {
    vec![
        TextItem::new(1856.0, 1006.0, "GOAD-OS", Slot::Ink, 22.0, 0.5)
            .anchor(Anchor::End)
            .weight(600),
        // spaced so both lines are the same width
        TextItem::new(1852.15, 1024.0, "DEEP CURRENT", Slot::Muted, 11.0, 0.655)
            .anchor(Anchor::End),
    ]
}

/// The rocks of `shattered`, the dust included (see `BIG` and `DUST` in shattered.wgsl).
const ROCKS: usize = 1500;

/// `shattered`'s one mesh: the land, then the rocks of the belt, then a sheet for the signature,
/// which has to come last to lie over both. The shader tells them apart by the fourth number.
fn shattered() -> Vec<[f32; 4]> {
    const QUAD: [[f32; 2]; 6] = [
        [-1.0, -1.0],
        [1.0, -1.0],
        [-1.0, 1.0],
        [-1.0, 1.0],
        [1.0, -1.0],
        [1.0, 1.0],
    ];
    let mut mesh = Globe::load().land;
    // the big ones are the first seven numbers and nearest, so they are drawn after the rest
    for rock in (7..ROCKS).chain(0..7) {
        mesh.extend(QUAD.map(|[x, y]| [rock as f32, x, y, 1.0]));
    }
    mesh.extend(QUAD.map(|[x, y]| [x.max(0.0), y.max(0.0), 0.0, 2.0]));
    mesh
}

/// How many lights cross `towers`, and how many pieces each one's trail has.
const ORBS: usize = 5;
const TRAIL: usize = 64;

/// The pieces of the trails: only which light and which piece, the shader knows the paths.
fn trails() -> Vec<Instance> {
    (0..ORBS * TRAIL)
        .map(|n| Instance {
            a: [(n / TRAIL) as f32, (n % TRAIL) as f32, TRAIL as f32, 0.0],
            ..Default::default()
        })
        .collect()
}

fn emblem(scene: &mut Scene) {
    scene.texts = vec![
        TextItem::new(960.0, 944.0, "GOAD-OS", Slot::Ink, 28.0, 0.62)
            .anchor(Anchor::Middle)
            .opacity(0.92)
            .weight(600),
        TextItem::new(960.0, 978.0, "DEEP CURRENT", Slot::Muted, 12.0, 0.5)
            .anchor(Anchor::Middle)
            .opacity(0.85),
    ];
}

/// Streamlines: one instance per segment of each of the 220-odd lines. The lit ends of the
/// SVG (`dot()` with a 2.4 core) are kept for the front shader, in `params`.
fn current(scene: &mut Scene) {
    for (index, tag) in svg::tags(CURRENT_SVG)
        .iter()
        .filter(|t| t.name == "path" && t.get("fill") == Some("none"))
        .enumerate()
    {
        let Some(points) = tag.get("d").map(svg::subpaths).and_then(|mut s| s.pop()) else {
            continue;
        };
        if points.len() < 2 {
            continue;
        }
        scene.instances.extend(streamline(
            &points,
            tag.num("stroke-opacity").unwrap_or(0.1),
            slot_of(tag.get("stroke")),
            unit_hash(index),
        ));
    }
    let heads: Vec<[f32; 2]> = circles(CURRENT_SVG)
        .filter(|c| c.num("r") == Some(2.4))
        .filter_map(|c| Some([c.num("cx")?, c.num("cy")?]))
        .collect();
    for (row, head) in heads.iter().take(15).enumerate() {
        scene.params[row] = [head[0], head[1], 0.0, 0.0];
    }
    scene.params[15][0] = heads.len().min(15) as f32;
    scene.texts = vec![
        TextItem::new(1856.0, 1024.0, "DEEP CURRENT", Slot::Muted, 12.0, 0.5)
            .anchor(Anchor::End)
            .opacity(0.8),
    ];
}

/// The 29 depth contours, each a pile of two-point pieces, and where the deepest point is marked.
fn trench(scene: &mut Scene) {
    let paths: Vec<_> = svg::tags(TRENCH_SVG)
        .into_iter()
        .filter(|t| t.name == "path" && t.get("stroke").is_some())
        .filter_map(|t| {
            let pieces = svg::subpaths(t.get("d")?);
            // the leader line to the label has one piece of its own and is drawn by the shader
            (pieces.len() > 2).then_some((t, pieces))
        })
        .collect();
    let levels = paths.len().max(1) as f32;
    for (level, (tag, pieces)) in paths.iter().enumerate() {
        let opacity = tag.num("stroke-opacity").unwrap_or(0.2);
        let width = tag.num("stroke-width").unwrap_or(1.0);
        let slot = slot_of(tag.get("stroke"));
        for piece in pieces.iter().filter(|p| p.len() >= 2) {
            let (a, b) = (piece[0], piece[1]);
            scene.instances.push(Instance {
                a: [a[0], a[1], b[0], b[1]],
                b: [0.0, length(a, b), level as f32 / levels, width],
                c: [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0, opacity, slot],
            });
        }
    }
    let marker = circles(TRENCH_SVG)
        .find(|c| c.num("r") == Some(26.0))
        .and_then(|c| Some([c.num("cx")?, c.num("cy")?]))
        .unwrap_or([1200.0, 640.0]);
    scene.params[0] = [marker[0], marker[1], 0.0, 0.0];
    scene.texts = vec![
        TextItem::new(
            marker[0] + 96.0,
            marker[1] - 100.0,
            "DEPTH 4 210 M",
            Slot::Ink,
            13.0,
            0.2,
        )
        .opacity(0.9),
        TextItem::new(
            marker[0] + 96.0,
            marker[1] - 72.0,
            "SECTOR 07",
            Slot::Muted,
            11.0,
            0.3,
        )
        .opacity(0.85),
    ];
}

const SONAR_CENTRE: [f32; 2] = [1330.0, 590.0];
const SONAR_REACH: f32 = 430.0;
// bearing, distance, label (see build.py: sonar)
const CONTACTS: [(f32, f32, &str); 6] = [
    (34.0, 250.0, "C-1"),
    (17.0, 365.0, "C-2"),
    (352.0, 150.0, ""),
    (228.0, 300.0, "C-3"),
    (121.0, 205.0, ""),
    (300.0, 388.0, ""),
];

fn sonar_at(bearing: f32, radius: f32) -> [f32; 2] {
    let turn = (bearing - 90.0).to_radians();
    [
        SONAR_CENTRE[0] + radius * turn.cos(),
        SONAR_CENTRE[1] + radius * turn.sin(),
    ]
}

/// The 90 specks in the scope are points, and the contacts' positions go to the shader.
fn sonar(scene: &mut Scene) {
    for (index, tag) in circles(SONAR_SVG)
        .filter(|c| c.num("r") == Some(1.0) && c.get("fill") == Some(BRIGHT_HEX))
        .enumerate()
    {
        let (Some(x), Some(y)) = (tag.num("cx"), tag.num("cy")) else {
            continue;
        };
        scene.instances.push(Instance {
            a: [x, y, x, y],
            b: [0.0, 0.0, unit_hash(index), 2.0],
            c: [x, y, tag.num("fill-opacity").unwrap_or(0.2), 0.0],
        });
    }
    let mut texts = Vec::new();
    for step in 0..12 {
        let bearing = step as f32 * 30.0;
        let at = sonar_at(bearing, SONAR_REACH + 38.0);
        texts.push(
            TextItem::new(
                at[0],
                at[1] + 4.0,
                &format!("{:03}", bearing as u32),
                Slot::Muted,
                11.0,
                0.12,
            )
            .anchor(Anchor::Middle)
            .opacity(0.8),
        );
    }
    for (bearing, radius, name) in CONTACTS {
        if !name.is_empty() {
            let at = sonar_at(bearing, radius);
            texts.push(
                TextItem::new(at[0] + 20.0, at[1] - 8.0, name, Slot::Ink, 11.0, 0.15).opacity(0.85),
            );
        }
    }
    let left = 150.0;
    texts.push(
        TextItem::new(left + 28.0, 862.0, "GOAD-OS", Slot::Ink, 22.0, 0.42)
            .opacity(0.92)
            .weight(600),
    );
    texts.push(TextItem::new(
        left + 28.0,
        916.0,
        "SONAR  /  PASSIVE",
        Slot::Muted,
        11.0,
        0.3,
    ));
    texts.push(TextItem::new(
        left + 28.0,
        936.0,
        "DEEP CURRENT",
        Slot::Muted,
        11.0,
        0.3,
    ));
    scene.texts = texts;
}

const HORIZON: f32 = 610.0;
const LAYERS: usize = 11;

fn swell_layer(layer: usize) -> (f32, f32, f32) {
    let near = layer as f32 / (LAYERS - 1) as f32;
    let base = HORIZON + 8.0 + (1080.0 - HORIZON - 40.0) * near.powf(1.45);
    (base, 4.0 + 40.0 * near, 90.0 + 360.0 * near)
}

pub fn swell_height(base: f32, tall: f32, long: f32, shift: f32, x: f32) -> f32 {
    base + tall * (x / long + shift).sin()
        + tall * 0.45 * (x / (long * 0.43) - shift * 2.1).sin()
        + tall * 0.16 * (x / (long * 0.17) + shift * 3.3).sin()
}

/// The phase a crest in the SVG was drawn with, found by comparing its points with the formula.
pub fn fit_shift(points: &[[f32; 2]], base: f32, tall: f32, long: f32) -> (f32, f32) {
    let error = |shift: f32| {
        points
            .iter()
            .step_by(8)
            .map(|p| (swell_height(base, tall, long, shift, p[0]) - p[1]).powi(2))
            .sum::<f32>()
    };
    let mut best = (0.0f32, f32::MAX);
    let mut shift = 0.0;
    while shift < 7.0 {
        let e = error(shift);
        if e < best.1 {
            best = (shift, e);
        }
        shift += 0.01;
    }
    let centre = best.0;
    let mut shift = centre - 0.012;
    while shift < centre + 0.012 {
        let e = error(shift);
        if e < best.1 {
            best = (shift, e);
        }
        shift += 0.0005;
    }
    let count = points.iter().step_by(8).count().max(1) as f32;
    (best.0, (best.1 / count).sqrt())
}

/// Stars and the moon's light on the water are lines and points of their own; the rolling layers
/// are the SVG's formula with the phases its crests were drawn with.
fn swell(scene: &mut Scene) {
    let tags = svg::tags(SWELL_SVG);
    let crests: Vec<Vec<[f32; 2]>> = tags
        .iter()
        .filter(|t| t.name == "path" && t.get("fill") == Some("none"))
        .filter_map(|t| svg::subpaths(t.get("d")?).into_iter().next())
        .collect();
    for (layer, slot) in scene.params.iter_mut().take(LAYERS).enumerate() {
        let (base, tall, long) = swell_layer(layer);
        let shift = crests
            .get(layer)
            .map_or(0.0, |c| fit_shift(c, base, tall, long).0);
        *slot = [base, tall, long, shift];
    }
    for (index, star) in tags
        .iter()
        .filter(|t| {
            t.name == "circle" && t.get("fill") == Some(BRIGHT_HEX) && t.get("filter").is_none()
        })
        .enumerate()
    {
        let (Some(x), Some(y), Some(r)) = (star.num("cx"), star.num("cy"), star.num("r")) else {
            continue;
        };
        scene.instances.push(Instance {
            a: [x, y, x, y],
            b: [0.0, 0.0, unit_hash(index), 2.0 * r],
            c: [x, y, star.num("fill-opacity").unwrap_or(0.3), 0.0],
        });
    }
    // the streaks of moonlight: 1.4 wide, the horizon is 1 wide
    for (index, line) in tags
        .iter()
        .filter(|t| t.name == "line" && t.num("stroke-width") == Some(1.4))
        .enumerate()
    {
        let (Some(x1), Some(y1), Some(x2), Some(y2)) = (
            line.num("x1"),
            line.num("y1"),
            line.num("x2"),
            line.num("y2"),
        ) else {
            continue;
        };
        scene.instances.push(Instance {
            a: [x1, y1, x2, y2],
            b: [0.0, x2 - x1, unit_hash(index + 1000), 1.4],
            c: [
                (x1 + x2) / 2.0,
                y1,
                line.num("stroke-opacity").unwrap_or(0.3),
                0.0,
            ],
        });
    }
    scene.texts = vec![
        TextItem::new(960.0, 1028.0, "GOAD-OS", Slot::Muted, 13.0, 0.62)
            .anchor(Anchor::Middle)
            .opacity(0.85),
    ];
}

#[cfg(test)]
mod tests {
    use super::*;

    // the compiler wgpu uses, so a broken shader fails here and not on someone's desktop
    #[test]
    fn the_intro_shader_compiles_and_validates() {
        let source = Design::intro_shader();
        let module = naga::front::wgsl::parse_str(&source)
            .unwrap_or_else(|e| panic!("intro: {}", e.emit_to_string(&source)));
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .unwrap_or_else(|e| panic!("intro: {e:?}"));
    }

    #[test]
    fn every_shader_compiles_and_validates() {
        for design in Design::ALL {
            let source = design.shader();
            let module = naga::front::wgsl::parse_str(&source)
                .unwrap_or_else(|e| panic!("{}: {}", design.name(), e.emit_to_string(&source)));
            naga::valid::Validator::new(
                naga::valid::ValidationFlags::all(),
                naga::valid::Capabilities::all(),
            )
            .validate(&module)
            .unwrap_or_else(|e| panic!("{}: {e:?}", design.name()));
            let entries: Vec<_> = module
                .entry_points
                .iter()
                .map(|e| e.name.as_str())
                .collect();
            assert!(
                entries.contains(&"fs_back"),
                "{} has no fs_back",
                design.name()
            );
            assert_eq!(
                entries.contains(&"fs_front"),
                design.has_lines(),
                "{}: line designs, and only they, have a front pass",
                design.name()
            );
        }
    }

    fn strip_colours(svg: &str) -> String {
        let mut out = String::new();
        let mut rest = svg;
        while let Some(at) = rest.find('#') {
            out.push_str(&rest[..at]);
            // a colour is # and six hex digits; the soft filter's id and the gradient ids are not
            let hex = rest[at + 1..].chars().take(6).collect::<String>();
            if hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
                out.push('#');
                rest = &rest[at + 7..];
            } else {
                out.push('#');
                rest = &rest[at + 1..];
            }
        }
        out.push_str(rest);
        out
    }

    #[test]
    fn every_color_of_a_source_shares_its_geometry() {
        // the reason one copy of each source is embedded
        for (name, blue) in [
            ("current", CURRENT_SVG),
            ("trench", TRENCH_SVG),
            ("swell", SWELL_SVG),
            ("sonar", SONAR_SVG),
        ] {
            for colour in ["red", "orange", "purple"] {
                let other = std::fs::read_to_string(format!(
                    "{}/../wallpapers/svg/goad-os-{name}-{colour}.svg",
                    env!("CARGO_MANIFEST_DIR")
                ))
                .unwrap();
                assert_eq!(
                    strip_colours(blue),
                    strip_colours(&other),
                    "{name} {colour}"
                );
            }
        }
    }

    #[test]
    fn names_round_trip() {
        for design in Design::ALL {
            assert_eq!(Design::from_name(design.name()), Some(design));
        }
        assert_eq!(Design::from_name(" Emblem\n"), Some(Design::Emblem));
        assert_eq!(Design::from_name("nope"), None);
    }

    #[test]
    fn current_has_all_its_streamlines_and_lit_ends() {
        let scene = Design::Current.scene();
        // 223 paths in the source, 14 or more points each
        assert!(scene.instances.len() > 5000, "{}", scene.instances.len());
        // the SVG has six lit heads, two of them just off the edge of the picture
        assert_eq!(scene.params[15][0], 6.0);
        // a line's distances grow along it and end at its length
        let first = scene.instances[0];
        assert_eq!(first.b[0], 0.0);
        assert!(first.b[1] > 0.0 && first.b[3] >= first.b[1]);
    }

    #[test]
    fn trench_has_its_contours_and_marker() {
        let scene = Design::Trench.scene();
        assert!(scene.instances.len() > 10_000, "{}", scene.instances.len());
        assert_eq!(scene.params[0][..2], [1200.0, 640.0]);
        // the leader line is not among the contours
        assert!(scene.instances.iter().all(|i| i.c[2] != 0.6));
    }

    #[test]
    fn sonar_has_ninety_specks_and_swell_its_stars_and_streaks() {
        assert_eq!(Design::Sonar.scene().instances.len(), 90);
        // 150 stars and 46 streaks of moonlight
        assert_eq!(Design::Swell.scene().instances.len(), 196);
    }

    #[test]
    fn swell_phases_reproduce_the_crests_of_the_svg() {
        let tags = svg::tags(SWELL_SVG);
        let crests: Vec<Vec<[f32; 2]>> = tags
            .iter()
            .filter(|t| t.name == "path" && t.get("fill") == Some("none"))
            .filter_map(|t| svg::subpaths(t.get("d")?).into_iter().next())
            .collect();
        assert_eq!(crests.len(), LAYERS);
        for (layer, crest) in crests.iter().enumerate() {
            let (base, tall, long) = swell_layer(layer);
            let (_, rms) = fit_shift(crest, base, tall, long);
            // the file keeps one decimal
            assert!(rms < 0.1, "layer {layer}: {rms}");
        }
    }

    #[test]
    fn the_hash_spreads_over_zero_to_one() {
        let values: Vec<f32> = (0..1000).map(unit_hash).collect();
        assert!(values.iter().all(|v| (0.0..1.0).contains(v)));
        let mean = values.iter().sum::<f32>() / 1000.0;
        assert!((mean - 0.5).abs() < 0.05);
    }
}
