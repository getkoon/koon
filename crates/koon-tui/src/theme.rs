//! KOON Dark (Slate & Dusk): cool slate grounds and one lavender accent.
//! Every colour goes through `Theme`, so NO_COLOR paints nothing at all.

use ratatui::style::{Color, Modifier, Style};

const fn hex(rgb: u32) -> Color {
    Color::Rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

const CANVAS: Color = hex(0x14_15_18);
const SURFACE: Color = hex(0x1C_1E_24);
const SELECTION: Color = hex(0x2A_2C_42);
const BORDER: Color = hex(0x3A_3D_46);
const PRIMARY: Color = hex(0xE6_E7_EB);
const SECONDARY: Color = hex(0xB9_BD_C7);
const MUTED: Color = hex(0x92_97_A3);
const ACCENT: Color = hex(0xAA_A9_E8);
const SUCCESS: Color = hex(0x9F_DD_B6);
const WARNING: Color = hex(0xE3_C2_7E);
const ERROR: Color = hex(0xF0_7B_74);
const INFO: Color = hex(0x7F_C3_D6);

/// Colours, or none when NO_COLOR is set.
#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub color: bool,
}

impl Theme {
    pub fn from_env() -> Self {
        Self {
            color: std::env::var_os("NO_COLOR").is_none_or(|v| v.is_empty()),
        }
    }

    fn fg(self, c: Color) -> Style {
        if self.color {
            Style::new().fg(c)
        } else {
            Style::new()
        }
    }

    fn bg(self, c: Color) -> Style {
        if self.color {
            Style::new().bg(c)
        } else {
            Style::new()
        }
    }

    pub fn canvas(self) -> Style {
        self.bg(CANVAS).patch(self.primary())
    }
    pub fn surface(self) -> Style {
        self.bg(SURFACE)
    }
    /// The row under the cursor. Without colour it is reversed, so it still shows.
    pub fn selection(self) -> Style {
        if self.color {
            self.bg(SELECTION)
        } else {
            Style::new().add_modifier(Modifier::REVERSED)
        }
    }
    pub fn border(self) -> Style {
        self.fg(BORDER)
    }
    pub fn primary(self) -> Style {
        self.fg(PRIMARY)
    }
    pub fn secondary(self) -> Style {
        self.fg(SECONDARY)
    }
    pub fn muted(self) -> Style {
        self.fg(MUTED)
    }
    pub fn accent(self) -> Style {
        self.fg(ACCENT)
    }
    pub fn success(self) -> Style {
        self.fg(SUCCESS)
    }
    pub fn warning(self) -> Style {
        self.fg(WARNING)
    }
    pub fn error(self) -> Style {
        self.fg(ERROR)
    }
    pub fn info(self) -> Style {
        self.fg(INFO)
    }
    pub fn bold(self) -> Style {
        Style::new().add_modifier(Modifier::BOLD)
    }
}
