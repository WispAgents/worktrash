//! The look: the four bins' colours over a quiet, slightly green paper. Colour always means a kind of
//! folder; everything else (buttons, text, lines) is ink.

use rune::tok::Family;
use rune::{Color, TextStyle};
use worktrash::rules::Kind;

#[derive(Clone, Copy)]
pub struct Look {
    pub dark: bool,
    pub bg: Color,
    pub panel: Color,
    pub ink: Color,
}

impl Look {
    pub fn new(dark: bool) -> Look {
        if dark {
            Look {
                dark,
                bg: Color::srgb(0x0012_1514),
                panel: Color::srgb(0x001b_1e1d),
                ink: Color::srgb(0x00ec_efe8),
            }
        } else {
            Look {
                dark,
                bg: Color::srgb(0x00e6_e9e3),
                panel: Color::srgb(0x00f8_f9f6),
                ink: Color::srgb(0x001a_201c),
            }
        }
    }
    pub fn dim(&self) -> Color {
        self.ink.alpha(0.66)
    }
    pub fn line(&self) -> Color {
        self.ink.alpha(0.12)
    }
    pub fn well(&self) -> Color {
        self.ink.alpha(0.07)
    }

    /// Checked for colour blindness and contrast on each background; tiles also carry their name.
    pub fn kind(&self, k: Kind) -> Color {
        Color::srgb(match (k, self.dark) {
            (Kind::Worktree, false) => 0x002b_6cc4,
            (Kind::Deps, false) => 0x001f_9d6b,
            (Kind::Build, false) => 0x00d9_821b,
            (Kind::Trim, false) => 0x00ad_9a12,
            (Kind::Cache, false) => 0x00b2_478f,
            (Kind::Shared, false) => 0x006a_55c8,
            (Kind::Worktree, true) => 0x004a_86e0,
            (Kind::Deps, true) => 0x0022_a06b,
            (Kind::Build, true) => 0x00c9_862a,
            (Kind::Trim, true) => 0x00bf_ab2c,
            (Kind::Cache, true) => 0x00cf_5fa6,
            (Kind::Shared, true) => 0x0093_80ea,
        })
    }
    /// Text on a picked tile.
    pub fn on_kind(&self, k: Kind) -> Color {
        match (k, self.dark) {
            (Kind::Worktree | Kind::Cache | Kind::Shared, false) => Color::WHITE,
            _ => Color::srgb(0x000c_120e),
        }
    }
    /// A tile nobody picked: a breath of its colour.
    pub fn rest(&self, k: Kind) -> Color {
        self.bg
            .mix(self.kind(k), if self.dark { 0.20 } else { 0.22 })
    }
}

/// DIN, the lettering of road signs and recycling bins. It ships with macOS; elsewhere it falls back.
pub fn sign(size: f32) -> TextStyle {
    TextStyle::new(size, 700.0)
        .family(Family::intern("DIN Alternate"))
        .lh(size * 1.05)
}

pub fn body(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight).features("\"tnum\"")
}
