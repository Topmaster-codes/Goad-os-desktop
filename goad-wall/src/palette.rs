//! The Goad-OS palettes, the same values as `THEMES` in wallpapers/build.py and the Amane
//! shell. The wallpapers fade from one to the other when the theme is switched.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub accent: [f32; 3],
    pub bright: [f32; 3],
    pub mantle: [f32; 3],
    pub base: [f32; 3],
    pub deep: [f32; 3],
    pub ink: [f32; 3],
    pub muted: [f32; 3],
    pub logo_top: [f32; 3],
    pub logo_bottom: [f32; 3],
}

const fn rgb(v: u32) -> [f32; 3] {
    [
        ((v >> 16) & 0xff) as f32 / 255.0,
        ((v >> 8) & 0xff) as f32 / 255.0,
        (v & 0xff) as f32 / 255.0,
    ]
}

pub const BLUE: Palette = Palette {
    accent: rgb(0x1e7a98),
    bright: rgb(0x62b7c9),
    mantle: rgb(0x103c48),
    base: rgb(0x0a2832),
    deep: rgb(0x071b22),
    ink: rgb(0xd8edf1),
    muted: rgb(0x84b1bc),
    logo_top: rgb(0xeff9fb),
    logo_bottom: rgb(0x91dce3),
};

pub const RED: Palette = Palette {
    accent: rgb(0xc42345),
    bright: rgb(0xff8094),
    mantle: rgb(0x481520),
    base: rgb(0x260b0f),
    deep: rgb(0x150609),
    ink: rgb(0xf5e1e4),
    muted: rgb(0xd9909c),
    logo_top: rgb(0xfff3f4),
    logo_bottom: rgb(0xff9aaa),
};

pub const ORANGE: Palette = Palette {
    accent: rgb(0xd96b27),
    bright: rgb(0xf08a36),
    mantle: rgb(0x4c2c1d),
    base: rgb(0x25292b),
    deep: rgb(0x17191b),
    ink: rgb(0xf5e9df),
    muted: rgb(0xbda998),
    logo_top: rgb(0xfff5ec),
    logo_bottom: rgb(0xf9b274),
};

pub const PURPLE: Palette = Palette {
    accent: rgb(0x7928ca),
    bright: rgb(0xb44cff),
    mantle: rgb(0x431078),
    base: rgb(0x190b2d),
    deep: rgb(0x050509),
    ink: rgb(0xefe4ff),
    muted: rgb(0xb39bd6),
    logo_top: rgb(0xfaf5ff),
    logo_bottom: rgb(0xd3a0ff),
};

impl Palette {
    /// The palette of a saved theme id (`default-blue`, `ragebait-red`, `lambda-orange`,
    /// `purple-nebula`); anything else is blue, as everywhere else in Goad-OS.
    pub fn from_theme(id: &str) -> Self {
        match id.trim() {
            "ragebait-red" => RED,
            "lambda-orange" => ORANGE,
            "purple-nebula" => PURPLE,
            _ => BLUE,
        }
    }

    pub fn mix(self, other: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        let m = |a: [f32; 3], b: [f32; 3]| [0, 1, 2].map(|i| a[i] * (1.0 - t) + b[i] * t);
        Self {
            accent: m(self.accent, other.accent),
            bright: m(self.bright, other.bright),
            mantle: m(self.mantle, other.mantle),
            base: m(self.base, other.base),
            deep: m(self.deep, other.deep),
            ink: m(self.ink, other.ink),
            muted: m(self.muted, other.muted),
            logo_top: m(self.logo_top, other.logo_top),
            logo_bottom: m(self.logo_bottom, other.logo_bottom),
        }
    }

    /// The order the shaders read them in (`Globals` in common.wgsl).
    pub fn rows(&self) -> [[f32; 3]; 9] {
        [
            self.accent,
            self.bright,
            self.mantle,
            self.base,
            self.deep,
            self.ink,
            self.muted,
            self.logo_top,
            self.logo_bottom,
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_values_match_the_wallpaper_script() {
        assert_eq!(
            BLUE.bright,
            [
                0x62 as f32 / 255.0,
                0xb7 as f32 / 255.0,
                0xc9 as f32 / 255.0
            ]
        );
        assert_eq!(
            RED.accent,
            [
                0xc4 as f32 / 255.0,
                0x23 as f32 / 255.0,
                0x45 as f32 / 255.0
            ]
        );
    }

    #[test]
    fn unknown_themes_are_blue() {
        assert_eq!(Palette::from_theme("ragebait-red"), RED);
        assert_eq!(Palette::from_theme("lambda-orange\n"), ORANGE);
        assert_eq!(Palette::from_theme("purple-nebula"), PURPLE);
        assert_eq!(Palette::from_theme("default-blue\n"), BLUE);
        assert_eq!(Palette::from_theme("something else"), BLUE);
    }

    #[test]
    fn mixing_ends_at_the_targets() {
        assert_eq!(BLUE.mix(RED, 0.0), BLUE);
        assert_eq!(BLUE.mix(RED, 1.0), RED);
    }
}
