//! The eight styles: fonts, spacing and colors.

use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;

use crate::cover::{Palette, Rgb};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Style {
    #[default]
    Tint,
    Glass,
    Split,
    Bare,
    Receiver,
    Terminal,
    Record,
    Pixel,
}

pub const STYLES: [(&str, Style); 8] = [
    ("Tint", Style::Tint),
    ("Glass", Style::Glass),
    ("Split", Style::Split),
    ("Bare", Style::Bare),
    ("Receiver", Style::Receiver),
    ("Terminal", Style::Terminal),
    ("Record", Style::Record),
    ("Pixel", Style::Pixel),
];

/// Sizes are in pixels at 100% display scaling, for an overlay at its normal size.
pub struct Look {
    pub family: &'static str,
    pub bold: i32,
    /// Title and artist sizes, for the strip, the compact and the larger shapes.
    pub titles: [f32; 3],
    pub texts: [f32; 3],
    pub time: f32,
    pub time_weight: i32,
    pub cover_radius: f32,
    pub panel_radius: f32,
    /// A border outside of everything else.
    pub frame: f32,
}

impl Style {
    pub fn look(self) -> Look {
        let base = Look {
            family: "Montserrat",
            bold: 700,
            titles: [12.5, 13.0, 14.5],
            texts: [11.5, 12.0, 12.0],
            time: 10.5,
            time_weight: 400,
            // Spotify's design rules allow 4 px on small screens and 8 px on large ones.
            cover_radius: 4.0,
            panel_radius: 14.0,
            frame: 0.0,
        };
        // Most of the other fonts are a bit smaller than Montserrat.
        let other = Look {
            titles: [13.0, 13.5, 15.0],
            texts: [12.0, 12.0, 12.5],
            time: 11.0,
            ..base
        };
        match self {
            Style::Tint => base,
            Style::Glass => Look {
                family: "Instrument Sans",
                bold: 600,
                cover_radius: 8.0,
                panel_radius: 24.0,
                ..other
            },
            Style::Split => Look {
                family: "Quicksand",
                time_weight: 700,
                cover_radius: 8.0,
                panel_radius: 12.0,
                ..other
            },
            Style::Bare => Look {
                // Windows sees Barlow Condensed as a width of Barlow.
                family: "Barlow",
                bold: 600,
                titles: [16.0, 17.0, 20.0],
                texts: [14.0, 14.0, 15.0],
                time: 13.0,
                cover_radius: 0.0,
                panel_radius: 0.0,
                ..base
            },
            Style::Receiver => Look {
                family: "DotGothic16",
                bold: 400,
                texts: [12.0; 3],
                cover_radius: 2.0,
                panel_radius: 5.0,
                ..other
            },
            Style::Terminal => Look {
                family: "JetBrains Mono",
                titles: [12.0, 12.5, 13.0],
                texts: [11.0, 11.5, 12.0],
                cover_radius: 0.0,
                panel_radius: 0.0,
                ..other
            },
            Style::Record => Look {
                family: "Archivo",
                bold: 600,
                cover_radius: 2.0,
                panel_radius: 6.0,
                ..other
            },
            Style::Pixel => Look {
                family: "VT323",
                bold: 400,
                titles: [18.0, 19.0, 21.0],
                texts: [16.0, 16.0, 17.0],
                time: 16.0,
                cover_radius: 0.0,
                panel_radius: 0.0,
                frame: 4.0,
                ..base
            },
        }
    }

    pub fn colors(self, palette: Palette) -> Colors {
        let base = Colors {
            title: white(1.0),
            ink: white(1.0),
            soft: white(0.74),
            track: white(0.24),
            fill: white(1.0),
        };
        let (accent, bright) = (color(palette.accent), color(palette.bright));
        match self {
            Style::Tint | Style::Glass => base,
            Style::Split => Colors {
                title: bright,
                ink: bright,
                soft: white(0.77),
                track: black(0.42),
                fill: accent,
            },
            Style::Bare => Colors {
                soft: white(0.94),
                track: black(0.55),
                ..base
            },
            // Only for its display. The buttons use `Colors::keys`.
            Style::Receiver => Colors {
                title: hex(0x8ff5e2),
                ink: hex(0x8ff5e2),
                soft: hex(0x58bfae),
                track: hex(0x245150),
                fill: hex(0x7ff0dc),
            },
            Style::Terminal => Colors {
                title: bright,
                ink: hex(0xd6dae0),
                soft: hex(0x8b929c),
                track: hex(0x4a505a),
                fill: bright,
            },
            Style::Record => Colors {
                soft: hex(0xa6a9b0),
                track: hex(0x3a3c42),
                fill: accent,
                ..base
            },
            Style::Pixel => Colors {
                soft: white(0.77),
                track: black(0.44),
                fill: accent,
                ..base
            },
        }
    }
}

#[derive(Clone, Copy)]
pub struct Colors {
    pub title: D2D1_COLOR_F,
    pub ink: D2D1_COLOR_F,
    pub soft: D2D1_COLOR_F,
    /// The part of a bar that isn't filled.
    pub track: D2D1_COLOR_F,
    pub fill: D2D1_COLOR_F,
}

impl Colors {
    pub fn faded(self, opacity: f32) -> Self {
        let fade = |color| faded(color, opacity);
        Self {
            title: fade(self.title),
            ink: fade(self.ink),
            soft: fade(self.soft),
            track: fade(self.track),
            fill: fade(self.fill),
        }
    }

    /// For the silver front of the receiver.
    pub fn keys() -> Self {
        Self {
            title: hex(0x22262a),
            ink: hex(0x22262a),
            soft: hex(0x4a5057),
            track: hex(0x6d7278),
            fill: hex(0x22262a),
        }
    }
}

pub const fn faded(color: D2D1_COLOR_F, opacity: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        a: color.a * opacity,
        ..color
    }
}

pub const fn hex(value: u32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: ((value >> 16) & 255) as f32 / 255.0,
        g: ((value >> 8) & 255) as f32 / 255.0,
        b: (value & 255) as f32 / 255.0,
        a: 1.0,
    }
}

pub const fn color([r, g, b]: Rgb) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r, g, b, a: 1.0 }
}

const fn grey(level: f32, opacity: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: level,
        g: level,
        b: level,
        a: opacity,
    }
}

pub const fn white(opacity: f32) -> D2D1_COLOR_F {
    grey(1.0, opacity)
}

pub const fn black(opacity: f32) -> D2D1_COLOR_F {
    grey(0.0, opacity)
}
