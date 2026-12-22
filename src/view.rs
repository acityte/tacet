//! Draws the overlay and knows where its controls are. Plain on purpose until the design pass.

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::{D2D_RECT_F, D2D_SIZE_U, D2D1_COLOR_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_HWND_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_ROUNDED_RECT, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
    D2D1CreateFactory, ID2D1Factory, ID2D1HwndRenderTarget, ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT, DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
    DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
    DWRITE_WORD_WRAPPING_NO_WRAP, DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat,
};
use windows::core::{PCWSTR, Result, w};

use crate::player::{Repeat, SECOND, State};

// All sizes are in pixels at 100% display scaling.
pub const WIDTH: f32 = 340.0;
pub const HEIGHT: f32 = 120.0;

const TITLE: D2D_RECT_F = rect(16.0, 10.0, 324.0, 30.0);
const ARTIST: D2D_RECT_F = rect(16.0, 30.0, 324.0, 48.0);
const ELAPSED: D2D_RECT_F = rect(16.0, 52.0, 54.0, 72.0);
const LENGTH: D2D_RECT_F = rect(286.0, 52.0, 324.0, 72.0);
const SEEK_BAR: D2D_RECT_F = rect(60.0, 52.0, 280.0, 72.0);
const SHUFFLE: D2D_RECT_F = rect(8.0, 78.0, 40.0, 110.0);
const PREVIOUS: D2D_RECT_F = rect(42.0, 78.0, 74.0, 110.0);
const PLAY: D2D_RECT_F = rect(76.0, 78.0, 108.0, 110.0);
const NEXT: D2D_RECT_F = rect(110.0, 78.0, 142.0, 110.0);
const REPEAT: D2D_RECT_F = rect(144.0, 78.0, 176.0, 110.0);
const SPEAKER: D2D_RECT_F = rect(196.0, 78.0, 220.0, 110.0);
const VOLUME_BAR: D2D_RECT_F = rect(226.0, 78.0, 324.0, 110.0);

const BACKGROUND: D2D1_COLOR_F = gray(0.08);
const TEXT: D2D1_COLOR_F = gray(0.95);
const MUTED: D2D1_COLOR_F = gray(0.62);
const TRACK: D2D1_COLOR_F = gray(0.27);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    Shuffle,
    Previous,
    PlayPause,
    Next,
    Repeat,
    Seek,
    Volume,
}

const CONTROLS: [(D2D_RECT_F, Control); 7] = [
    (SHUFFLE, Control::Shuffle),
    (PREVIOUS, Control::Previous),
    (PLAY, Control::PlayPause),
    (NEXT, Control::Next),
    (REPEAT, Control::Repeat),
    (SEEK_BAR, Control::Seek),
    (VOLUME_BAR, Control::Volume),
];

pub fn control_at(x: f32, y: f32) -> Option<Control> {
    CONTROLS
        .iter()
        .find(|(area, _)| {
            (area.left..area.right).contains(&x) && (area.top..area.bottom).contains(&y)
        })
        .map(|(_, control)| *control)
}

/// How far along a slider `x` is, from 0 to 1. `None` for buttons.
pub fn slider_value(control: Control, x: f32) -> Option<f32> {
    let bar = match control {
        Control::Seek => SEEK_BAR,
        Control::Volume => VOLUME_BAR,
        _ => return None,
    };
    Some(((x - bar.left) / (bar.right - bar.left)).clamp(0.0, 1.0))
}

pub struct View {
    window: HWND,
    dpi: f32,
    factory: ID2D1Factory,
    canvas: Option<Canvas>,
    title: IDWriteTextFormat,
    text: IDWriteTextFormat,
    time_left: IDWriteTextFormat,
    time_right: IDWriteTextFormat,
    icon: IDWriteTextFormat,
}

struct Canvas {
    target: ID2D1HwndRenderTarget,
    brush: ID2D1SolidColorBrush,
}

impl View {
    pub fn new(window: HWND, dpi: f32) -> Result<Self> {
        let font = w!("Segoe UI");
        let icons = w!("Segoe MDL2 Assets");
        let left = DWRITE_TEXT_ALIGNMENT_LEADING;
        let right = DWRITE_TEXT_ALIGNMENT_TRAILING;
        let center = DWRITE_TEXT_ALIGNMENT_CENTER;
        unsafe {
            let fonts: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            Ok(Self {
                window,
                dpi,
                factory: D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?,
                canvas: None,
                title: text_format(&fonts, font, 14.0, 600, left)?,
                text: text_format(&fonts, font, 12.0, 400, left)?,
                time_left: text_format(&fonts, font, 11.0, 400, left)?,
                time_right: text_format(&fonts, font, 11.0, 400, right)?,
                icon: text_format(&fonts, icons, 15.0, 400, center)?,
            })
        }
    }

    /// `dragging` shows a slider at the mouse instead of at its real value.
    pub fn draw(&mut self, state: &State, dragging: Option<(Control, f32)>) -> Result<()> {
        let canvas = match self.canvas.take() {
            Some(canvas) => canvas,
            None => self.create_canvas()?,
        };
        unsafe {
            canvas.target.BeginDraw();
            canvas.target.Clear(Some(&BACKGROUND));
            self.draw_content(&canvas, state, dragging);
            // On an error the canvas is dropped, and the next draw makes a new one.
            canvas.target.EndDraw(None, None)?;
        }
        self.canvas = Some(canvas);
        Ok(())
    }

    fn draw_content(&self, canvas: &Canvas, state: &State, dragging: Option<(Control, f32)>) {
        let dragged = |control| {
            dragging
                .filter(|(target, _)| *target == control)
                .map(|(_, value)| value)
        };

        let title = match (state.connected, state.title.is_empty()) {
            (false, _) => "Spotify isn't open",
            (true, true) => "Nothing playing",
            (true, false) => &state.title,
        };
        canvas.text(title, &self.title, &TITLE, &TEXT);
        canvas.text(&state.artist, &self.text, &ARTIST, &MUTED);

        let played = dragged(Control::Seek).unwrap_or(if state.duration > 0 {
            state.position() as f32 / state.duration as f32
        } else {
            0.0
        });
        let elapsed = (state.duration as f64 * f64::from(played)) as i64;
        canvas.text(&clock(elapsed), &self.time_left, &ELAPSED, &MUTED);
        canvas.text(&clock(state.duration), &self.time_right, &LENGTH, &MUTED);
        canvas.slider(&SEEK_BAR, (state.duration > 0).then_some(played));

        let on = |active| if active { &TEXT } else { &MUTED };
        let play = if state.playing {
            "\u{E769}"
        } else {
            "\u{E768}"
        };
        let repeat = if state.repeat == Repeat::One {
            "\u{E8ED}"
        } else {
            "\u{E8EE}"
        };
        let repeating = state.repeat != Repeat::Off;
        canvas.text("\u{E8B1}", &self.icon, &SHUFFLE, on(state.shuffle));
        canvas.text("\u{E892}", &self.icon, &PREVIOUS, &TEXT);
        canvas.text(play, &self.icon, &PLAY, &TEXT);
        canvas.text("\u{E893}", &self.icon, &NEXT, &TEXT);
        canvas.text(repeat, &self.icon, &REPEAT, on(repeating));
        // Brightness alone is hard to see, so active buttons also get a dot.
        if state.shuffle {
            canvas.dot(&SHUFFLE);
        }
        if repeating {
            canvas.dot(&REPEAT);
        }

        canvas.text("\u{E767}", &self.icon, &SPEAKER, &MUTED);
        canvas.slider(&VOLUME_BAR, dragged(Control::Volume).or(state.volume));
    }

    /// Software drawing: a window this small doesn't need the memory of a GPU device.
    fn create_canvas(&self) -> Result<Canvas> {
        let pixels = |value: f32| (value * self.dpi / 96.0).round() as u32;
        unsafe {
            let target = self.factory.CreateHwndRenderTarget(
                &D2D1_RENDER_TARGET_PROPERTIES {
                    r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                    dpiX: self.dpi,
                    dpiY: self.dpi,
                    ..Default::default()
                },
                &D2D1_HWND_RENDER_TARGET_PROPERTIES {
                    hwnd: self.window,
                    pixelSize: D2D_SIZE_U {
                        width: pixels(WIDTH),
                        height: pixels(HEIGHT),
                    },
                    ..Default::default()
                },
            )?;
            // ClearType puts colored edges on the light icons.
            target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let brush = target.CreateSolidColorBrush(&TEXT, None)?;
            Ok(Canvas { target, brush })
        }
    }
}

impl Canvas {
    fn text(
        &self,
        text: &str,
        format: &IDWriteTextFormat,
        area: &D2D_RECT_F,
        color: &D2D1_COLOR_F,
    ) {
        let text: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            self.brush.SetColor(color);
            self.target.DrawText(
                &text,
                format,
                area,
                &self.brush,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }

    fn pill(&self, area: D2D_RECT_F, color: &D2D1_COLOR_F) {
        let radius = (area.bottom - area.top) / 2.0;
        let shape = D2D1_ROUNDED_RECT {
            rect: area,
            radiusX: radius,
            radiusY: radius,
        };
        unsafe {
            self.brush.SetColor(color);
            self.target.FillRoundedRectangle(&shape, &self.brush);
        }
    }

    /// Without a value the slider is an empty track.
    fn slider(&self, area: &D2D_RECT_F, value: Option<f32>) {
        let middle = (area.top + area.bottom) / 2.0;
        let bar = |right| rect(area.left, middle - 2.0, right, middle + 2.0);
        self.pill(bar(area.right), &TRACK);
        if let Some(value) = value {
            let end = area.left + (area.right - area.left) * value;
            if end - area.left >= 4.0 {
                self.pill(bar(end), &TEXT);
            }
            let knob = end.clamp(area.left + 5.0, area.right - 5.0);
            let knob = rect(knob - 5.0, middle - 5.0, knob + 5.0, middle + 5.0);
            self.pill(knob, &TEXT);
        }
    }

    fn dot(&self, area: &D2D_RECT_F) {
        let middle = (area.left + area.right) / 2.0;
        let bottom = area.bottom - 1.0;
        self.pill(
            rect(middle - 1.5, bottom - 3.0, middle + 1.5, bottom),
            &TEXT,
        );
    }
}

unsafe fn text_format(
    fonts: &IDWriteFactory,
    font: PCWSTR,
    size: f32,
    weight: i32,
    alignment: DWRITE_TEXT_ALIGNMENT,
) -> Result<IDWriteTextFormat> {
    unsafe {
        let format = fonts.CreateTextFormat(
            font,
            None,
            DWRITE_FONT_WEIGHT(weight),
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            w!(""),
        )?;
        format.SetTextAlignment(alignment)?;
        format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
        format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
        // Long song names end in an ellipsis.
        let ellipsis = fonts.CreateEllipsisTrimmingSign(&format)?;
        let trimming = DWRITE_TRIMMING {
            granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
            ..Default::default()
        };
        format.SetTrimming(&trimming, &ellipsis)?;
        Ok(format)
    }
}

const fn rect(left: f32, top: f32, right: f32, bottom: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left,
        top,
        right,
        bottom,
    }
}

const fn gray(level: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: level,
        g: level,
        b: level,
        a: 1.0,
    }
}

fn clock(ticks: i64) -> String {
    let seconds = ticks / SECOND;
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_controls() {
        assert_eq!(control_at(92.0, 94.0), Some(Control::PlayPause));
        assert_eq!(control_at(170.0, 62.0), Some(Control::Seek));
        assert_eq!(control_at(20.0, 20.0), None);
    }

    #[test]
    fn sliders_stop_at_their_ends() {
        assert_eq!(slider_value(Control::Seek, 170.0), Some(0.5));
        assert_eq!(slider_value(Control::Volume, -50.0), Some(0.0));
        assert_eq!(slider_value(Control::Volume, 900.0), Some(1.0));
        assert_eq!(slider_value(Control::Next, 120.0), None);
    }

    #[test]
    fn formats_time() {
        assert_eq!(clock(0), "0:00");
        assert_eq!(clock(213 * SECOND), "3:33");
        assert_eq!(clock(3661 * SECOND), "1:01:01");
    }
}
