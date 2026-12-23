//! Draws the overlay in each style.
//!
//! Each frame goes to a bitmap in memory, and Windows blends that bitmap over the game.

use std::sync::Arc;

use windows::Win32::Foundation::{HWND, POINT, RECT, SIZE};
use windows::Win32::Graphics::Direct2D::Common::{D2D_SIZE_U, D2D1_COLOR_F};
use windows::Win32::Graphics::Direct2D::ID2D1Brush;
use windows::Win32::Graphics::Gdi::{AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION};
use windows::Win32::UI::WindowsAndMessaging::{
    ULW_ALPHA, UPDATELAYEREDWINDOWINFO, UpdateLayeredWindowIndirect,
};
use windows::core::Result;

use crate::cover::{Cover, Palette};
use crate::layout::{Control, Controls, Layout, Rect, grow, rect};
use crate::motion::{Disc, Piece, Pixel, Wave, WaveLook, add_shadow, catch_clicks};
use crate::paint::{Align, Canvas, Font, Gradient, Painter};
use crate::player::{Repeat, SECOND, State};
use crate::settings::Bar;
use crate::style::{Colors, Look, Style, black, color, faded, hex, white};

const ICON_NOTE: &str = "\u{E8D6}";

/// Everything one frame depends on.
pub struct Frame<'a> {
    pub layout: &'a Layout,
    pub state: &'a State,
    pub bar: Bar,
    /// Shows a slider at the mouse instead of at its real value.
    pub dragging: Option<(Control, f32)>,
    /// Shows the volume in place of the artist and the song position.
    pub show_volume: bool,
    /// Moves the wave, in radians.
    pub phase: f32,
    /// Height of the wave, from 0 to 1.
    pub swell: f32,
    /// Turns the vinyl, in radians.
    pub spin: f32,
    /// Whether Windows blurs the game behind a Glass overlay.
    pub blurred: bool,
    /// Redraws only the moving parts. Everything else must be unchanged.
    pub only_moving: bool,
    /// It is changing size.
    pub growing: bool,
}

impl Frame<'_> {
    pub fn shows_position(&self) -> bool {
        !self.show_volume || self.layout.controls.is_some()
    }

    fn shows_wave(&self) -> bool {
        self.bar == Bar::Wave && self.shows_position() && self.layout.song_shown > 0.0
    }

    /// Whether anything moves while the song plays.
    pub fn moves(&self) -> bool {
        self.shows_wave() || self.layout.disc.is_some()
    }

    fn dragged(&self, control: Control) -> Option<f32> {
        self.dragging
            .filter(|(target, _)| *target == control)
            .map(|(_, value)| value)
    }

    /// How far the song is, from 0 to 1.
    fn played(&self) -> f32 {
        self.dragged(Control::Seek)
            .unwrap_or(if self.state.duration > 0 {
                self.state.position() as f32 / self.state.duration as f32
            } else {
                0.0
            })
            .clamp(0.0, 1.0)
    }

    fn volume(&self) -> f32 {
        self.dragged(Control::Volume)
            .or(self.state.volume)
            .unwrap_or(0.0)
    }

    fn palette(&self) -> Palette {
        self.state
            .cover
            .as_ref()
            .map_or(Palette::neutral(), |cover| cover.palette)
    }
}

/// Where a frame goes on the screen, in real pixels.
#[derive(Clone, Copy)]
pub struct Spot {
    pub x: i32,
    pub y: i32,
    /// From 0 to 1.
    pub opacity: f32,
}

/// Real size of an overlay on a screen with this display scaling.
pub fn real_size(layout: &Layout, scale: f32) -> SIZE {
    SIZE {
        cx: (layout.size.width * scale).round() as i32,
        cy: (layout.size.height * scale).round() as i32,
    }
}

/// The picture of an overlay, kept between frames.
pub struct Picture {
    pub canvas: Canvas,
    cover: Option<CachedCover>,
    /// The moving parts, and what is behind them. Empty until the first frame.
    moving: Vec<(RECT, Vec<Pixel>)>,
    drawn: bool,
}

struct CachedCover {
    cover: Arc<Cover>,
    area: Rect,
    brush: ID2D1Brush,
}

impl Picture {
    pub fn new(painter: &Painter, layout: &Layout, scale: f32) -> Result<Self> {
        Ok(Self {
            canvas: Canvas::new(painter, real_size(layout, scale), scale)?,
            cover: None,
            moving: Vec::new(),
            drawn: false,
        })
    }

    /// Returns the part that has changed.
    pub fn draw(&mut self, painter: &Painter, frame: &Frame) -> Result<RECT> {
        // A new picture is empty, so it needs everything.
        let only_moving = frame.only_moving && self.drawn;
        if !only_moving {
            self.draw_still(painter, frame)?;
        }
        self.draw_moving(frame);
        self.drawn = true;
        if only_moving && !self.moving.is_empty() {
            let (mut dirty, _) = self.moving[0];
            for (area, _) in &self.moving {
                dirty.left = dirty.left.min(area.left);
                dirty.top = dirty.top.min(area.top);
                dirty.right = dirty.right.max(area.right);
                dirty.bottom = dirty.bottom.max(area.bottom);
            }
            return Ok(dirty);
        }
        Ok(RECT {
            left: 0,
            top: 0,
            right: self.canvas.size.cx,
            bottom: self.canvas.size.cy,
        })
    }

    fn draw_still(&mut self, painter: &Painter, frame: &Frame) -> Result<()> {
        let layout = frame.layout;
        self.load_cover(frame)?;
        let artist = Artist {
            canvas: &self.canvas,
            painter,
            frame,
            look: layout.style.look(),
            colors: layout.style.colors(frame.palette()),
            scale: layout.scale,
        };
        self.canvas.text_snaps.set(!frame.growing);
        self.canvas
            .draw(&D2D1_COLOR_F::default(), || artist.draw(&self.cover))?;

        let width = self.canvas.size.cx as usize;
        let mut whole = Piece {
            pixels: self.canvas.surface.pixels(),
            width,
        };
        if layout.style == Style::Bare {
            add_shadow(&mut whole, layout.scale * self.canvas.scale);
        }
        if matches!(layout.style, Style::Bare | Style::Split) {
            catch_clicks(&mut whole);
        }

        // Keep what is behind the moving parts, so they can be drawn again.
        let mut areas = Vec::new();
        if frame.shows_wave() {
            areas.push(self.canvas.pixels(&layout.bar));
        }
        if let Some(disc) = &layout.disc {
            let mut area = self.canvas.pixels(&grow(disc, 1.0));
            // The cover hides the rest.
            let edge = (layout.cover.right * self.canvas.scale).round() as i32;
            area.left = edge.clamp(area.left, area.right - 1);
            areas.push(area);
        }
        let pixels = self.canvas.surface.pixels();
        self.moving = areas
            .into_iter()
            .map(|area| {
                let behind = rows(&area, width)
                    .flat_map(|row| pixels[row].iter().copied())
                    .collect();
                (area, behind)
            })
            .collect();
        Ok(())
    }

    fn draw_moving(&mut self, frame: &Frame) {
        let layout = frame.layout;
        let colors = layout.style.colors(frame.palette());
        let colors = colors.faded(layout.song_shown);
        let scale = layout.scale * self.canvas.scale;
        let screen_width = self.canvas.size.cx as usize;
        // Same order as in `draw_still`.
        let mut areas = self.moving.iter();
        let mut parts = Vec::new();
        if frame.shows_wave()
            && let Some((area, behind)) = areas.next()
        {
            let mut pixels = behind.clone();
            let wave = Wave {
                look: match layout.style {
                    Style::Bare => WaveLook::Outlined,
                    Style::Pixel => WaveLook::Dots(2.6 * scale),
                    Style::Terminal => WaveLook::Columns(MONO_WIDTH * 12.0 * scale),
                    _ => WaveLook::Line,
                },
                phase: frame.phase,
                swell: frame.swell,
                scale,
            };
            let mut piece = Piece {
                pixels: &mut pixels,
                width: (area.right - area.left) as usize,
            };
            wave.draw(&mut piece, frame.played(), &colors.fill, &colors.track);
            parts.push((*area, pixels));
        }
        if let (Some(disc), Some((area, behind))) = (&layout.disc, areas.next()) {
            let mut pixels = behind.clone();
            let real = self.canvas.scale;
            Disc {
                x: (disc.left + disc.right) / 2.0 * real - area.left as f32,
                y: (disc.top + disc.bottom) / 2.0 * real - area.top as f32,
                radius: (disc.right - disc.left) / 2.0 * real,
                angle: frame.spin,
                scale,
                label: color(frame.palette().accent),
            }
            .draw(&mut Piece {
                pixels: &mut pixels,
                width: (area.right - area.left) as usize,
            });
            parts.push((*area, pixels));
        }
        let screen = self.canvas.surface.pixels();
        for (area, pixels) in parts {
            let width = (area.right - area.left) as usize;
            for (row, new) in rows(&area, screen_width).zip(pixels.chunks_exact(width)) {
                screen[row].copy_from_slice(new);
            }
        }
    }

    /// Fits the whole cover in its place. Spotify doesn't allow cropping.
    fn load_cover(&mut self, frame: &Frame) -> Result<()> {
        let Some(cover) = &frame.state.cover else {
            self.cover = None;
            return Ok(());
        };
        let place = &frame.layout.cover;
        let (width, height) = (cover.width as f32, cover.height as f32);
        let fit = ((place.right - place.left) / width).min((place.bottom - place.top) / height);
        let (width, height) = (width * fit, height * fit);
        let left = (place.left + place.right - width) / 2.0;
        let top = (place.top + place.bottom - height) / 2.0;
        let area = rect(left, top, left + width, top + height);
        let cached = self
            .cover
            .as_ref()
            .is_some_and(|old| Arc::ptr_eq(&old.cover, cover) && old.area == area);
        if cached {
            return Ok(());
        }
        let pixels = |value: f32| ((value * self.canvas.scale).round() as u32).max(1);
        let size = D2D_SIZE_U {
            width: pixels(width),
            height: pixels(height),
        };
        let scaled = cover.scaled(size.width, size.height);
        self.cover = Some(CachedCover {
            cover: Arc::clone(cover),
            area,
            brush: self.canvas.picture(&scaled, size, (left, top))?,
        });
        Ok(())
    }
}

/// The pixels of each row of `area`, in a bitmap of this width.
fn rows(area: &RECT, width: usize) -> impl Iterator<Item = std::ops::Range<usize>> + use<> {
    let (left, right) = (area.left as usize, area.right as usize);
    (area.top as usize..area.bottom as usize)
        .map(move |line| line * width + left..line * width + right)
}

/// Width of a character in the terminal font, as a share of its size.
const MONO_WIDTH: f32 = 0.6;

/// Draws everything that doesn't move.
struct Artist<'a> {
    canvas: &'a Canvas,
    painter: &'a Painter,
    frame: &'a Frame<'a>,
    look: Look,
    colors: Colors,
    scale: f32,
}

impl Artist<'_> {
    fn draw(&self, cover: &Option<CachedCover>) -> Result<()> {
        self.panel()?;
        self.cover(cover);
        self.song();
        let layout = self.frame.layout;
        if self.frame.shows_position() {
            self.bar(&layout.bar, self.frame.played());
        } else {
            let colors = self.colors.faded(layout.song_shown);
            self.flat_bar(&layout.bar, self.frame.volume(), 5.0, &colors);
        }
        if let Some(controls) = &layout.controls {
            self.controls(controls)?;
        }
        Ok(())
    }

    fn style(&self) -> Style {
        self.frame.layout.style
    }

    fn font(&self, size: f32, weight: i32, align: Align) -> Font {
        Font {
            family: self.look.family,
            size: size * self.scale,
            weight,
            align,
        }
    }

    fn text(&self, text: &str, font: Font, area: &Rect, color: &D2D1_COLOR_F) {
        self.canvas.text(self.painter, text, font, area, color);
    }

    fn panel(&self) -> Result<()> {
        let (canvas, k) = (self.canvas, self.scale);
        let panel = &self.frame.layout.panel;
        let palette = self.frame.palette();
        let (deep, mid) = (color(palette.deep), color(palette.mid));
        let height = panel.bottom - panel.top;
        let radius = (self.look.panel_radius * k).min(height / 2.0);
        let down = |stops| Gradient {
            from: (panel.left, panel.top),
            to: (panel.left, panel.bottom),
            stops,
        };
        match self.style() {
            Style::Tint | Style::Split => {
                let across = Gradient {
                    from: (panel.left, panel.top),
                    to: (panel.right, panel.top + height * 0.6),
                    stops: &[(0.0, deep), (1.0, mid)],
                };
                canvas.fill_gradient(panel, radius, &across)?;
            }
            Style::Glass => {
                // Without blur, the game behind is sharp and needs more shade.
                let (top, bottom) = if self.frame.blurred {
                    (0.42, 0.58)
                } else {
                    (0.62, 0.76)
                };
                let shade = |opacity| D2D1_COLOR_F {
                    a: opacity,
                    ..hex(0x10141a)
                };
                let shades = [(0.0, shade(top)), (1.0, shade(bottom))];
                canvas.fill_gradient(panel, radius, &down(&shades))?;
                // Light collects at the edge, strongest at the top.
                for step in 0..5 {
                    let inset = 1.0 + step as f32;
                    let glow = 0.07 * (1.0 - step as f32 / 5.0);
                    canvas.outline(&grow(panel, -inset), radius - inset, 1.0, &white(glow));
                }
                let edge = [
                    (0.0, white(0.6)),
                    (0.35, white(0.16)),
                    (0.75, white(0.1)),
                    (1.0, white(0.3)),
                ];
                canvas.outline_gradient(panel, radius, 1.0, &down(&edge))?;
            }
            Style::Bare => {}
            Style::Receiver => {
                let silver = [(0.0, hex(0xcdd1d5)), (1.0, hex(0xa3a8ae))];
                canvas.fill(panel, radius, &hex(0x4a4e54));
                let front = rect(panel.left, panel.top, panel.right, panel.bottom - 1.5 * k);
                canvas.fill_gradient(&front, radius, &down(&silver))?;
                // Brushed metal.
                let mut y = front.top + 2.0;
                while y < front.bottom - 1.0 {
                    let line = rect(front.left, y, front.right, y + 1.0);
                    canvas.fill(&line, 0.0, &black(0.04));
                    y += 2.0;
                }
                let shine = [(0.0, white(0.9)), (0.12, white(0.0)), (1.0, white(0.0))];
                canvas.outline_gradient(&front, radius, 1.0, &down(&shine))?;
                if let Some(display) = &self.frame.layout.display {
                    self.display(display)?;
                }
            }
            Style::Terminal => {
                canvas.fill(panel, 0.0, &hex(0x0c0e11));
                canvas.outline(panel, 0.0, 1.0, &hex(0x4a505a));
            }
            Style::Record => canvas.fill(panel, radius, &hex(0x17181b)),
            Style::Pixel => {
                canvas.set_hard_edges(true);
                let frame = panel.left;
                let edge = hex(0x0b0b10);
                let whole = grow(panel, frame);
                let fill = |area: Rect, color| canvas.fill(&canvas.snapped(&area), 0.0, color);
                // Two crossing boxes leave the corners out.
                let tall = rect(panel.left, whole.top, panel.right, whole.bottom);
                fill(tall, &edge);
                fill(
                    rect(whole.left, panel.top, whole.right, panel.bottom),
                    &edge,
                );
                fill(*panel, &deep);
                let top = panel.top + frame;
                fill(rect(panel.left, panel.top, panel.right, top), &mid);
                let bottom = panel.bottom - frame;
                fill(
                    rect(panel.left, bottom, panel.right, panel.bottom),
                    &black(0.27),
                );
                canvas.set_hard_edges(false);
            }
        }
        Ok(())
    }

    /// The sunken display of the receiver.
    fn display(&self, area: &Rect) -> Result<()> {
        let (canvas, k) = (self.canvas, self.scale);
        let radius = 3.0 * k;
        let light = rect(area.left, area.top, area.right, area.bottom + 1.0);
        canvas.fill(&light, radius, &white(0.6));
        canvas.fill(area, radius, &hex(0x0a1716));
        let shade = Gradient {
            from: (area.left, area.top),
            to: (area.left, area.top + 6.0 * k),
            stops: &[(0.0, black(0.8)), (1.0, black(0.0))],
        };
        canvas.fill_gradient(area, radius, &shade)
    }

    fn cover(&self, cover: &Option<CachedCover>) {
        let (canvas, k) = (self.canvas, self.scale);
        let radius = self.look.cover_radius * k.min(1.5);
        let area = cover
            .as_ref()
            .map_or(self.frame.layout.cover, |cover| cover.area);
        match self.style() {
            Style::Receiver => canvas.fill(&grow(&area, 2.0 * k), 3.0 * k, &hex(0x1c1f22)),
            Style::Pixel => {
                canvas.set_hard_edges(true);
                let edge = canvas.snapped(&grow(&area, 3.0 * k));
                canvas.fill(&edge, 0.0, &hex(0x0b0b10));
                canvas.set_hard_edges(false);
            }
            _ => {}
        }
        match cover {
            Some(cover) => canvas.fill_picture(&area, radius, &cover.brush),
            None => {
                let (back, note) = match self.style() {
                    Style::Bare => (black(0.5), white(0.8)),
                    // Something to hide the vinyl and the dark edges.
                    _ => (hex(0x2c3036), white(0.6)),
                };
                canvas.fill(&area, radius, &back);
                let size = (area.bottom - area.top) * 0.36;
                self.text(ICON_NOTE, Font::icon(size), &area, &note);
            }
        }
    }

    fn song(&self) {
        let (layout, state) = (self.frame.layout, self.frame.state);
        let title = match (state.connected, state.title.is_empty()) {
            (true, false) => &state.title,
            _ => "Nothing is playing",
        };
        let subtitle = if self.frame.show_volume && layout.controls.is_none() {
            &format!("Volume {}%", (self.frame.volume() * 100.0).round())
        } else {
            &state.artist
        };
        let font = |size, weight| Font {
            size,
            ..self.font(0.0, weight, Align::Left)
        };
        let title_font = font(layout.title_size, self.look.bold);
        let text_font = font(layout.text_size, 400);
        let (mut title_area, mut artist_area) = (layout.title, layout.artist);
        if layout.beside {
            // The artist follows the title, and keeps some room if the title is long.
            let space = 8.0 * self.scale;
            let whole = title_area.right - title_area.left;
            let artist = self.painter.text_width(subtitle, text_font);
            let kept = artist.min(whole * 0.35) + space;
            let title = self.painter.text_width(title, title_font) + 1.0;
            let title = title.min(whole - kept);
            title_area.right = title_area.left + title;
            artist_area.left = title_area.right + space;
        }
        if self.style() == Style::Terminal && layout.controls.is_some() {
            let prompt = title_area;
            let indent = 2.0 * MONO_WIDTH * title_font.size * layout.controls_shown;
            title_area.left += indent;
            artist_area.left += indent;
            let shown = layout.controls_shown * layout.song_shown;
            let soft = faded(self.colors.soft, shown);
            self.text("> ", title_font, &prompt, &soft);
        }
        let colors = self.colors.faded(layout.song_shown);
        self.text(title, title_font, &title_area, &colors.title);
        self.text(subtitle, text_font, &artist_area, &colors.soft);
    }

    /// The song position. A wave is drawn later, with the moving parts.
    fn bar(&self, area: &Rect, value: f32) {
        let canvas = self.canvas;
        let k = self.scale;
        let colors = &self.colors.faded(self.frame.layout.song_shown);
        if self.style() == Style::Terminal {
            return self.text_bar(area, value, colors);
        }
        match self.frame.bar {
            Bar::Wave | Bar::Hidden => {}
            Bar::Flat => self.flat_bar(area, value, 5.0, colors),
            Bar::Knob => {
                self.flat_bar(area, value, 3.0, colors);
                self.knob(area, value, colors);
            }
            Bar::Blocks => {
                let width = area.right - area.left;
                let middle = (area.top + area.bottom) / 2.0;
                let (half, space) = (4.5 * k, 2.0 * k);
                let count = (width / (7.0 * k)).floor();
                for index in 0..count as i32 {
                    let left = area.left + index as f32 * width / count;
                    let right = left + width / count - space;
                    let block = rect(left, middle - half, right, middle + half);
                    let filled = (index as f32) < value * count;
                    let color = if filled { &colors.fill } else { &colors.track };
                    canvas.fill(&canvas.snapped(&block), 0.0, color);
                }
            }
        }
    }

    /// The terminal style builds its bars from characters.
    fn text_bar(&self, area: &Rect, value: f32, colors: &Colors) {
        let font = self.font(12.0, 400, Align::Left);
        let cell = MONO_WIDTH * font.size;
        let count = ((area.right - area.left) / cell).floor();
        let filled = (count * value).round();
        let write = |from: f32, text: &str, color| {
            let left = area.left + from * cell;
            let area = rect(left, area.top, area.right + cell, area.bottom);
            self.text(text, font, &area, color);
        };
        let repeat = |text: &str, times: f32| text.repeat(times.max(0.0) as usize);
        let Colors { fill, track, .. } = colors;
        match self.frame.bar {
            Bar::Wave | Bar::Hidden => {}
            Bar::Flat => {
                write(0.0, &repeat("█", filled), fill);
                write(filled, &repeat("░", count - filled), track);
            }
            Bar::Knob => {
                let before = (filled - 1.0).max(0.0);
                write(0.0, &repeat("━", before), fill);
                write(before, "●", fill);
                write(before + 1.0, &repeat("─", count - before - 1.0), track);
            }
            Bar::Blocks => {
                let inside = count - 2.0;
                let filled = (inside * value).round();
                write(0.0, "[", track);
                write(1.0, &repeat("#", filled), fill);
                write(1.0 + filled, &repeat("-", inside - filled), track);
                write(1.0 + inside, "]", track);
            }
        }
    }

    fn square(&self) -> bool {
        matches!(self.style(), Style::Bare | Style::Terminal | Style::Pixel)
    }

    fn flat_bar(&self, area: &Rect, value: f32, thickness: f32, colors: &Colors) {
        let thickness = thickness * self.scale;
        let middle = (area.top + area.bottom) / 2.0;
        let line = |right: f32, color| {
            let line = rect(
                area.left,
                middle - thickness / 2.0,
                right,
                middle + thickness / 2.0,
            );
            if self.square() {
                self.canvas.fill(&self.canvas.snapped(&line), 0.0, color);
            } else {
                self.canvas.fill(&line, thickness / 2.0, color);
            }
        };
        line(area.right, &colors.track);
        if value > 0.0 {
            // Tiny values still show a dot.
            let end = area.left + (area.right - area.left) * value;
            line(end.max(area.left + thickness), &colors.fill);
        }
    }

    fn knob(&self, area: &Rect, value: f32, colors: &Colors) {
        let radius = 5.0 * self.scale;
        let middle = (area.top + area.bottom) / 2.0;
        let end = area.left + (area.right - area.left) * value;
        let x = end.clamp(area.left + radius, area.right - radius);
        let knob = rect(x - radius, middle - radius, x + radius, middle + radius);
        if self.square() {
            let narrow = rect(x - radius * 0.6, knob.top, x + radius * 0.6, knob.bottom);
            let narrow = self.canvas.snapped(&narrow);
            self.canvas.fill(&narrow, 0.0, &colors.fill);
        } else {
            self.canvas.fill(&knob, radius, &colors.fill);
        }
    }

    fn controls(&self, controls: &Controls) -> Result<()> {
        let (frame, state, k) = (self.frame, self.frame.state, self.scale);
        let shown = frame.layout.controls_shown;
        if shown == 0.0 {
            return Ok(());
        }
        if frame.bar != Bar::Hidden {
            let elapsed = (state.duration as f64 * f64::from(frame.played())) as i64;
            let font = |align| self.font(self.look.time, self.look.time_weight, align);
            let soft = &faded(self.colors.soft, shown);
            self.text(&clock(elapsed), font(Align::Left), &controls.elapsed, soft);
            let length = clock(state.duration);
            self.text(&length, font(Align::Right), &controls.length, soft);
        }

        let receiver = self.style() == Style::Receiver;
        let colors = if receiver {
            Colors::keys()
        } else {
            self.colors
        }
        .faded(shown);
        for (area, control) in &controls.buttons {
            let (icon, active) = match control {
                Control::Shuffle => (Icon::Shuffle, Some(state.shuffle)),
                Control::Previous => (Icon::Previous, None),
                Control::PlayPause if state.playing => (Icon::Pause, None),
                Control::PlayPause => (Icon::Play, None),
                Control::Next => (Icon::Next, None),
                Control::Repeat if state.repeat == Repeat::One => (Icon::RepeatOne, Some(true)),
                Control::Repeat => (Icon::Repeat, Some(state.repeat == Repeat::All)),
                Control::Seek | Control::Volume => continue,
            };
            // In a card, the play button is larger.
            let size = (area.bottom - area.top) / 28.0;
            if receiver {
                self.key_cap(&grow(area, -1.5 * k), shown)?;
            }
            let color = if active == Some(false) {
                &colors.soft
            } else {
                &colors.ink
            };
            self.icon(icon, area, if receiver { 12.0 } else { 14.0 } * size, color);
            // Brightness alone is hard to see, so active buttons also get a dot.
            if active == Some(true) {
                let middle = (area.left + area.right) / 2.0;
                let bottom = area.bottom - if receiver { 5.0 } else { 1.0 } * k;
                let half = 1.5 * k;
                let dot = rect(middle - half, bottom - 2.0 * half, middle + half, bottom);
                let radius = if self.square() { 0.0 } else { half };
                self.canvas.fill(&dot, radius, &colors.ink);
            }
        }
        // The same as "Volume 0%".
        let silent = state.volume.is_some() && frame.volume() < 0.005;
        let speaker = if silent { Icon::Muted } else { Icon::Speaker };
        self.icon(speaker, &controls.speaker, 14.0, &colors.soft);
        self.flat_bar(&controls.volume, frame.volume(), 3.0, &colors);
        self.knob(&controls.volume, frame.volume(), &colors);
        Ok(())
    }

    fn key_cap(&self, area: &Rect, shown: f32) -> Result<()> {
        let k = self.scale;
        let cap = rect(area.left, area.top + k, area.right, area.bottom - 1.5 * k);
        let edge = grow(&cap, k);
        let edge = rect(edge.left, edge.top, edge.right, edge.bottom + k);
        self.canvas
            .fill(&edge, 3.0 * k, &faded(hex(0x5d6269), shown));
        let face = Gradient {
            from: (cap.left, cap.top),
            to: (cap.left, cap.bottom),
            stops: &[
                (0.0, white(shown)),
                (0.08, faded(hex(0xeceef0), shown)),
                (1.0, faded(hex(0xb9bec4), shown)),
            ],
        };
        self.canvas.fill_gradient(&cap, 2.0 * k, &face)
    }

    fn icon(&self, icon: Icon, area: &Rect, size: f32, color: &D2D1_COLOR_F) {
        if self.style() != Style::Pixel {
            let font = Font::icon(size * self.scale);
            return self.text(icon.glyph(), font, area, color);
        }
        // Whole pixels, so the icons stay sharp.
        let real = self.canvas.scale;
        let dot = (size / 7.0 * self.scale * real).round().max(1.0) / real;
        let left = (area.left + area.right) / 2.0 - 4.0 * dot;
        let top = (area.top + area.bottom) / 2.0 - 4.0 * dot;
        let corner = self.canvas.snapped(&rect(left, top, left, top));
        for (row, line) in icon.dots().iter().enumerate() {
            for column in (0..8).filter(|column| line >> (7 - column) & 1 == 1) {
                let left = corner.left + column as f32 * dot;
                let top = corner.top + row as f32 * dot;
                let area = rect(left, top, left + dot, top + dot);
                self.canvas.fill(&area, 0.0, color);
            }
        }
    }
}

#[derive(Clone, Copy)]
enum Icon {
    Shuffle,
    Previous,
    Play,
    Pause,
    Next,
    Repeat,
    RepeatOne,
    Speaker,
    Muted,
}

impl Icon {
    fn glyph(self) -> &'static str {
        match self {
            Icon::Shuffle => "\u{E8B1}",
            Icon::Previous => "\u{E892}",
            Icon::Play => "\u{E768}",
            Icon::Pause => "\u{E769}",
            Icon::Next => "\u{E893}",
            Icon::Repeat => "\u{E8EE}",
            Icon::RepeatOne => "\u{E8ED}",
            Icon::Speaker => "\u{E767}",
            Icon::Muted => "\u{E74F}",
        }
    }

    /// Eight rows of eight dots.
    #[rustfmt::skip]
    fn dots(self) -> [u8; 8] {
        match self {
            Icon::Shuffle => [
                0b00000010, 0b11000111, 0b00101010, 0b00010000,
                0b00010000, 0b00101010, 0b11000111, 0b00000010,
            ],
            Icon::Previous => [
                0b11000001, 0b11000111, 0b11011111, 0b11111111,
                0b11111111, 0b11011111, 0b11000111, 0b11000001,
            ],
            Icon::Play => [
                0b01100000, 0b01111000, 0b01111110, 0b01111111,
                0b01111111, 0b01111110, 0b01111000, 0b01100000,
            ],
            Icon::Pause => [0b01100110; 8],
            Icon::Next => [
                0b10000011, 0b11100011, 0b11111011, 0b11111111,
                0b11111111, 0b11111011, 0b11100011, 0b10000011,
            ],
            Icon::Repeat => [
                0b00000100, 0b01111110, 0b10000101, 0b10000001,
                0b10000001, 0b10100001, 0b01111110, 0b00100000,
            ],
            Icon::RepeatOne => [
                0b00000100, 0b01111110, 0b10000101, 0b10011001,
                0b10011001, 0b10100001, 0b01111110, 0b00100000,
            ],
            Icon::Speaker => [
                0b00010001, 0b00110101, 0b11110011, 0b11110011,
                0b11110011, 0b11110011, 0b00110101, 0b00010001,
            ],
            Icon::Muted => [
                0b00010000, 0b00110000, 0b11110101, 0b11110010,
                0b11110010, 0b11110101, 0b00110000, 0b00010000,
            ],
        }
    }
}

/// The overlay window's picture on the screen.
pub struct View {
    window: HWND,
    pub painter: Painter,
    picture: Option<Picture>,
}

impl View {
    pub fn new(window: HWND) -> Result<Self> {
        Ok(Self {
            window,
            painter: Painter::new()?,
            picture: None,
        })
    }

    /// `scale` is the display scaling.
    pub fn show(&mut self, frame: &Frame, scale: f32, spot: Spot) -> Result<()> {
        let size = real_size(frame.layout, scale);
        // On an error the picture is dropped, and the next frame makes a new one.
        let mut picture = match self.picture.take() {
            Some(old) if old.canvas.size == size && old.canvas.scale == scale => old,
            _ => Picture::new(&self.painter, frame.layout, scale)?,
        };
        let changed = picture.draw(&self.painter, frame)?;
        unsafe {
            UpdateLayeredWindowIndirect(
                self.window,
                &UPDATELAYEREDWINDOWINFO {
                    cbSize: size_of::<UPDATELAYEREDWINDOWINFO>() as u32,
                    pptDst: &POINT {
                        x: spot.x,
                        y: spot.y,
                    },
                    psize: &size,
                    hdcSrc: picture.canvas.surface.dc,
                    pptSrc: &POINT::default(),
                    pblend: &BLENDFUNCTION {
                        BlendOp: AC_SRC_OVER as u8,
                        SourceConstantAlpha: (spot.opacity.clamp(0.0, 1.0) * 255.0).round() as u8,
                        AlphaFormat: AC_SRC_ALPHA as u8,
                        ..Default::default()
                    },
                    dwFlags: ULW_ALPHA,
                    prcDirty: &changed,
                    ..Default::default()
                },
            )
            .ok()?;
        }
        self.picture = Some(picture);
        Ok(())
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
    use crate::layout::{Kind, Options, SHAPES, Size};
    use crate::style::STYLES;

    /// Growing passes through sizes that no layout is made for.
    #[test]
    fn draws_every_step_of_growing() {
        let painter = Painter::new().unwrap();
        let mut state = State::default();
        state.connected = true;
        state.title = "Last Night Bus Out of Harbour Street".to_owned();
        state.artist = "The Long Weekend".to_owned();
        state.duration = 214 * SECOND;
        state.cover = Some(Arc::new(Cover::example()));
        let layout = |kind, style, (width, height)| {
            let options = Options {
                kind,
                style,
                bar: Bar::Wave,
                long: false,
            };
            Layout::new(options, Size { width, height }.clamped(kind, style))
        };
        for (_, style) in STYLES {
            for small in [(160.0, 28.0), (270.0, 66.0)] {
                for big in [(177.0, 284.0), (340.0, 116.0)] {
                    let small = layout(Kind::Popup, style, small);
                    let big = layout(Kind::Controls, style, big);
                    for step in 0..=6 {
                        let share = step as f32 / 6.0;
                        let there = Layout::between(&small, &big, share);
                        // Clicked again halfway.
                        let back = Layout::between(&there, &small, share);
                        for layout in [&there, &back, &Layout::between(&big, &small, share)] {
                            let frame = Frame {
                                layout,
                                state: &state,
                                bar: Bar::Wave,
                                dragging: None,
                                show_volume: false,
                                phase: 1.0,
                                swell: 1.0,
                                spin: 1.0,
                                blurred: false,
                                only_moving: false,
                                growing: true,
                            };
                            let mut picture = Picture::new(&painter, layout, 1.0).unwrap();
                            picture.draw(&painter, &frame).unwrap();
                        }
                    }
                }
            }
        }
    }

    /// Draws every style in every shape, to look at them all at once:
    /// `TACET_SHEET=sheet.bmp cargo test -- --ignored`
    /// `TACET_BAR` and `TACET_SIZE` (like 500x200) change what is drawn.
    #[test]
    #[ignore = "writes a picture to look at"]
    fn sheet() {
        const SCALE: f32 = 2.0;
        const WIDTH: usize = 2560;
        let path = std::env::var("TACET_SHEET").expect("TACET_SHEET is the file to write");
        let bar = std::env::var("TACET_BAR").unwrap_or_default();
        let bar = crate::settings::BARS.iter().find(|(name, _)| *name == bar);
        let bar = bar.map_or(Bar::Wave, |(_, bar)| *bar);
        let size = std::env::var("TACET_SIZE").ok().map(|size| {
            let (width, height) = size.split_once('x').unwrap();
            Size {
                width: width.parse().unwrap(),
                height: height.parse().unwrap(),
            }
        });
        let mut state = State::default();
        state.connected = true;
        state.title = "Last Night Bus Out of Harbour Street".to_owned();
        state.artist = "The Long Weekend".to_owned();
        state.shuffle = true;
        state.volume = Some(0.6);
        state.duration = 214 * SECOND;
        state.cover = Some(Arc::new(Cover::example()));
        let painter = Painter::new().unwrap();
        let mut sheet: Vec<Pixel> = Vec::new();
        for (_, style) in STYLES {
            let sizes: Vec<Size> = match size {
                Some(size) => vec![
                    size,
                    Size {
                        width: size.height,
                        height: size.width,
                    },
                ],
                None => SHAPES.iter().map(|(_, shape)| shape.size(style)).collect(),
            };
            let height = sizes.iter().map(|size| size.height).fold(0.0, f32::max);
            let height = ((height + 16.0) * SCALE) as usize;
            let start = sheet.len() / WIDTH;
            // Light and dark, like a game.
            sheet.extend((0..height * WIDTH).map(|at| {
                match (at % WIDTH / 90 + at / WIDTH / 90) % 3 {
                    0 => [224, 207, 169, 255],
                    1 => [100, 140, 190, 255],
                    _ => [60, 44, 30, 255],
                }
            }));
            let mut left = 16;
            for size in sizes {
                let options = Options {
                    kind: Kind::Popup,
                    style,
                    bar,
                    long: false,
                };
                let layout = Layout::new(options, size);
                let mut picture = Picture::new(&painter, &layout, SCALE).unwrap();
                let frame = Frame {
                    layout: &layout,
                    state: &state,
                    bar,
                    dragging: Some((Control::Seek, 0.4)),
                    show_volume: false,
                    phase: 0.0,
                    swell: 1.0,
                    spin: 0.5,
                    blurred: false,
                    only_moving: false,
                    growing: false,
                };
                picture.draw(&painter, &frame).unwrap();
                let width = picture.canvas.size.cx as usize;
                let rows = picture.canvas.surface.pixels().chunks_exact(width);
                for (row, pixels) in rows.enumerate() {
                    for (column, new) in pixels.iter().enumerate() {
                        let at = (start + 16 + row) * WIDTH + left + column;
                        let old = &mut sheet[at];
                        for (old, new) in old.iter_mut().zip(new) {
                            *old = new
                                + (u32::from(*old) * (255 - pixels[column][3] as u32) / 255) as u8;
                        }
                    }
                }
                left += width + 16;
            }
        }
        let height = sheet.len() / WIDTH;
        let mut file = b"BM".to_vec();
        for number in [
            (54 + sheet.len() * 4) as i32,
            0,
            54,
            40,
            WIDTH as i32,
            -(height as i32),
            1 | 32 << 16,
            0,
            0,
            0,
            0,
            0,
            0,
        ] {
            file.extend(number.to_le_bytes());
        }
        file.extend(sheet.iter().flatten());
        std::fs::write(path, file).unwrap();
    }

    #[test]
    fn formats_time() {
        assert_eq!(clock(0), "0:00");
        assert_eq!(clock(213 * SECOND), "3:33");
        assert_eq!(clock(3661 * SECOND), "1:01:01");
    }
}
