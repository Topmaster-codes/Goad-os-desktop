//! The words on the wallpapers. They are drawn once on the CPU into a two-channel mask that the
//! shaders lay over the animation (red: ink, green: muted), with the strokes of a small angular
//! monospace face, laid out like the JetBrains Mono text of the SVG sources (same advance, size,
//! letter spacing and anchor), so no font has to be installed.

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Anchor {
    Start,
    Middle,
    End,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Slot {
    Ink,
    Muted,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TextItem {
    pub x: f32,
    pub y: f32,
    pub text: String,
    pub size: f32,
    /// letter spacing as a fraction of the size (the `spacing` of build.py's `text()`)
    pub spacing: f32,
    pub anchor: Anchor,
    pub opacity: f32,
    pub weight: u16,
    pub slot: Slot,
}

impl TextItem {
    pub fn new(x: f32, y: f32, text: &str, slot: Slot, size: f32, spacing: f32) -> Self {
        Self {
            x,
            y,
            text: text.to_string(),
            size,
            spacing,
            anchor: Anchor::Start,
            opacity: 1.0,
            weight: 400,
            slot,
        }
    }

    pub fn anchor(mut self, anchor: Anchor) -> Self {
        self.anchor = anchor;
        self
    }

    pub fn opacity(mut self, opacity: f32) -> Self {
        self.opacity = opacity;
        self
    }

    pub fn weight(mut self, weight: u16) -> Self {
        self.weight = weight;
        self
    }

    fn advance(&self) -> f32 {
        0.6 * self.size + self.spacing * self.size
    }

    /// Where the first letter's cell starts, as the SVG renderer places it.
    fn start(&self) -> f32 {
        let total = self.advance() * self.text.chars().count() as f32;
        match self.anchor {
            Anchor::Start => self.x,
            // the trailing letter spacing counts towards the width, build.py nudges it back
            Anchor::Middle => self.x + self.size * self.spacing / 2.0 - total / 2.0,
            Anchor::End => self.x - total,
        }
    }

    /// Each character's cell as left, top, right and bottom, a little taller than the letter.
    pub fn cells(&self) -> impl Iterator<Item = [f32; 4]> + '_ {
        let (start, advance) = (self.start(), self.advance());
        (0..self.text.chars().count()).map(move |index| {
            let middle = start + advance * index as f32 + 0.3 * self.size;
            [
                middle - advance / 2.0,
                self.y - 0.73 * self.size - 5.0,
                middle + advance / 2.0,
                self.y + 5.0,
            ]
        })
    }

    fn stroke(&self) -> f32 {
        self.size * (0.095 + 0.04 * ((self.weight as f32 - 400.0) / 200.0))
    }
}

// Letters on a grid 4 wide and 6 tall, y down. Strokes are separated by `|`.
fn strokes(c: char) -> &'static str {
    match c.to_ascii_uppercase() {
        'A' => "0,6 0,2 1,0 3,0 4,2 4,6|0,3.5 4,3.5",
        'B' => "0,6 0,0 3,0 4,1 4,2 3,3 0,3|3,3 4,4 4,5 3,6 0,6",
        'C' => "4,1 3,0 1,0 0,1 0,5 1,6 3,6 4,5",
        'D' => "0,0 0,6 2,6 4,4 4,2 2,0 0,0",
        'E' => "4,0 0,0 0,6 4,6|0,3 3,3",
        'F' => "4,0 0,0 0,6|0,3 3,3",
        'G' => "4,1 3,0 1,0 0,1 0,5 1,6 3,6 4,5 4,3 2,3",
        'H' => "0,0 0,6|4,0 4,6|0,3 4,3",
        'I' => "1,0 3,0|2,0 2,6|1,6 3,6",
        'J' => "4,0 4,5 3,6 1,6 0,5",
        'K' => "0,0 0,6|4,0 0,3.5 4,6",
        'L' => "0,0 0,6 4,6",
        'M' => "0,6 0,0 2,3 4,0 4,6",
        'N' => "0,6 0,0 4,6 4,0",
        'O' => "1,0 3,0 4,1 4,5 3,6 1,6 0,5 0,1 1,0",
        'P' => "0,6 0,0 3,0 4,1 4,2 3,3 0,3",
        'Q' => "1,0 3,0 4,1 4,5 3,6 1,6 0,5 0,1 1,0|2.5,4 4,6",
        'R' => "0,6 0,0 3,0 4,1 4,2 3,3 0,3|2,3 4,6",
        'S' => "4,1 3,0 1,0 0,1 0,2 1,3 3,3 4,4 4,5 3,6 1,6 0,5",
        'T' => "0,0 4,0|2,0 2,6",
        'U' => "0,0 0,5 1,6 3,6 4,5 4,0",
        'V' => "0,0 2,6 4,0",
        'W' => "0,0 1,6 2,3 3,6 4,0",
        'X' => "0,0 4,6|4,0 0,6",
        'Y' => "0,0 2,3 4,0|2,3 2,6",
        'Z' => "0,0 4,0 0,6 4,6",
        '0' => "1,0 3,0 4,1 4,5 3,6 1,6 0,5 0,1 1,0|1,4.5 3,1.5",
        '1' => "1,1 2,0 2,6|1,6 3,6",
        '2' => "0,1 1,0 3,0 4,1 4,2 0,6 4,6",
        '3' => "0,0 4,0 2,2.5 3,2.5 4,3.5 4,5 3,6 1,6 0,5",
        '4' => "3,6 3,0 0,4 4,4",
        '5' => "4,0 0,0 0,3 3,3 4,4 4,5 3,6 1,6 0,5",
        '6' => "3,0 1,0 0,1 0,5 1,6 3,6 4,5 4,4 3,3 0,3",
        '7' => "0,0 4,0 1.5,6",
        '8' => "1,0 3,0 4,1 4,2 3,3 1,3 0,2 0,1 1,0|1,3 0,4 0,5 1,6 3,6 4,5 4,4 3,3",
        '9' => "1,6 3,6 4,5 4,1 3,0 1,0 0,1 0,2 1,3 4,3",
        '-' => "0.5,3 3.5,3",
        '/' => "0,6 4,0",
        '.' => "2,6 2,6.01",
        _ => "",
    }
}

type Segment = ([f32; 2], [f32; 2]);

fn glyph_segments(c: char) -> Vec<Segment> {
    let mut out = Vec::new();
    for stroke in strokes(c).split('|').filter(|s| !s.is_empty()) {
        let points: Vec<[f32; 2]> = stroke
            .split(' ')
            .filter_map(|pair| {
                let (x, y) = pair.split_once(',')?;
                Some([x.parse().ok()?, y.parse().ok()?])
            })
            .collect();
        out.extend(points.windows(2).map(|w| (w[0], w[1])));
    }
    out
}

fn distance(p: [f32; 2], (a, b): Segment) -> f32 {
    let ab = [b[0] - a[0], b[1] - a[1]];
    let ap = [p[0] - a[0], p[1] - a[1]];
    let len2 = ab[0] * ab[0] + ab[1] * ab[1];
    let h = if len2 > 0.0 {
        ((ap[0] * ab[0] + ap[1] * ab[1]) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let d = [ap[0] - ab[0] * h, ap[1] - ab[1] * h];
    (d[0] * d[0] + d[1] * d[1]).sqrt()
}

/// Two channels, row after row, covering the 1920x1080 space of the designs.
pub struct Mask {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// `scale` is mask pixels per SVG unit.
pub fn render(items: &[TextItem], scale: f32) -> Mask {
    let width = (1920.0 * scale).ceil() as u32;
    let height = (1080.0 * scale).ceil() as u32;
    let mut pixels = vec![0u8; (width * height * 2) as usize];

    for item in items {
        let unit = 0.73 * item.size / 6.0;
        let stroke = item.stroke();
        let channel = match item.slot {
            Slot::Ink => 0,
            Slot::Muted => 1,
        };
        let start = item.start();
        for (index, letter) in item.text.chars().enumerate() {
            let segments = glyph_segments(letter);
            if segments.is_empty() {
                continue;
            }
            // the letter's ink sits in the middle of its cell
            let left = start + item.advance() * index as f32 + (0.6 * item.size - 4.0 * unit) / 2.0;
            let top = item.y - 6.0 * unit;
            let placed: Vec<Segment> = segments
                .iter()
                .map(|(a, b)| {
                    (
                        [left + a[0] * unit, top + a[1] * unit],
                        [left + b[0] * unit, top + b[1] * unit],
                    )
                })
                .collect();
            let reach = stroke / 2.0 + 1.5 / scale;
            let x0 = ((left - reach) * scale).floor().max(0.0) as u32;
            let x1 = (((left + 4.0 * unit + reach) * scale).ceil().max(0.0) as u32).min(width);
            let y0 = ((top - reach) * scale).floor().max(0.0) as u32;
            let y1 = (((top + 6.0 * unit + reach) * scale).ceil().max(0.0) as u32).min(height);
            for y in y0..y1 {
                for x in x0..x1 {
                    let p = [(x as f32 + 0.5) / scale, (y as f32 + 0.5) / scale];
                    let d = placed
                        .iter()
                        .map(|segment| distance(p, *segment))
                        .fold(f32::MAX, f32::min);
                    let coverage =
                        ((stroke / 2.0 - d) * scale + 0.5).clamp(0.0, 1.0) * item.opacity;
                    let at = ((y * width + x) * 2) as usize + channel;
                    pixels[at] = pixels[at].max((coverage * 255.0).round() as u8);
                }
            }
        }
    }
    Mask {
        width,
        height,
        pixels,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sum(mask: &Mask, channel: usize) -> u64 {
        mask.pixels.chunks(2).map(|pair| pair[channel] as u64).sum()
    }

    #[test]
    fn every_letter_the_wallpapers_use_has_strokes() {
        for letter in
            "GOAD-OS DEEP CURRENT DEPTH 4 210 M SECTOR 07 SONAR / PASSIVE C-1 C-2 C-3 000 030"
                .chars()
        {
            if letter != ' ' {
                assert!(
                    !glyph_segments(letter).is_empty(),
                    "no strokes for {letter:?}"
                );
            }
        }
    }

    #[test]
    fn text_lands_in_its_own_channel() {
        let ink = TextItem::new(100.0, 100.0, "GOAD", Slot::Ink, 28.0, 0.5);
        let muted = TextItem::new(100.0, 200.0, "GOAD", Slot::Muted, 28.0, 0.5);
        let mask = render(&[ink, muted], 1.0);
        assert!(sum(&mask, 0) > 1000);
        assert!(sum(&mask, 1) > 1000);
        // the ink row is only in the first channel and above the muted row
        let at = |x: usize, y: usize, c: usize| mask.pixels[(y * mask.width as usize + x) * 2 + c];
        let row_ink: u32 = (80..260).map(|x| at(x, 90, 0) as u32).sum();
        let row_muted: u32 = (80..260).map(|x| at(x, 90, 1) as u32).sum();
        assert!(row_ink > 0);
        assert_eq!(row_muted, 0);
    }

    #[test]
    fn anchors_place_the_text_like_the_svg_does() {
        let width = |text: &str, size: f32, spacing: f32| {
            TextItem::new(0.0, 0.0, text, Slot::Ink, size, spacing).advance() * text.len() as f32
        };
        // the emblem's title: 28px, spacing 0.62, middle at x 960 nudged back by half a spacing
        let title =
            TextItem::new(960.0, 944.0, "GOAD-OS", Slot::Ink, 28.0, 0.62).anchor(Anchor::Middle);
        let total = width("GOAD-OS", 28.0, 0.62);
        assert!((title.start() - (960.0 + 28.0 * 0.62 / 2.0 - total / 2.0)).abs() < 1e-3);
        let end = TextItem::new(1856.0, 1024.0, "DEEP CURRENT", Slot::Muted, 12.0, 0.5)
            .anchor(Anchor::End);
        assert!((end.start() + width("DEEP CURRENT", 12.0, 0.5) - 1856.0).abs() < 1e-3);
    }

    #[test]
    fn opacity_scales_the_coverage() {
        let full = render(&[TextItem::new(50.0, 80.0, "H", Slot::Ink, 28.0, 0.2)], 1.0);
        let half = render(
            &[TextItem::new(50.0, 80.0, "H", Slot::Ink, 28.0, 0.2).opacity(0.5)],
            1.0,
        );
        let (a, b) = (sum(&full, 0) as f64, sum(&half, 0) as f64);
        assert!((b / a - 0.5).abs() < 0.02, "{b} / {a}");
    }
}
