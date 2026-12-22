//! Works out where everything goes, for any style at any size.

use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

use crate::settings::Bar;
use crate::style::Style;

pub type Rect = D2D_RECT_F;

pub const fn rect(left: f32, top: f32, right: f32, bottom: f32) -> Rect {
    Rect {
        left,
        top,
        right,
        bottom,
    }
}

pub fn contains(area: &Rect, x: f32, y: f32) -> bool {
    (area.left..area.right).contains(&x) && (area.top..area.bottom).contains(&y)
}

/// Makes an area larger on every side. A negative amount makes it smaller.
pub fn grow(area: &Rect, by: f32) -> Rect {
    rect(
        area.left - by,
        area.top - by,
        area.right + by,
        area.bottom + by,
    )
}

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

const BUTTONS: [Control; 5] = [
    Control::Shuffle,
    Control::Previous,
    Control::PlayPause,
    Control::Next,
    Control::Repeat,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Strip,
    Compact,
    Standard,
    Card,
}

pub const SHAPES: [(&str, Shape); 4] = [
    ("Strip", Shape::Strip),
    ("Compact", Shape::Compact),
    ("Standard", Shape::Standard),
    ("Card", Shape::Card),
];

/// The overlay has two forms, each with its own size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Shows up on its own.
    Popup,
    /// Opened by the user. Always big enough for the buttons.
    Controls,
}

/// In pixels at 100% display scaling.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Size {
    pub width: f32,
    pub height: f32,
}

const LARGEST: f32 = 1000.0;
/// Below this share of its normal size, a shape with buttons is too small to use.
const SMALLEST_SCALE: f32 = 0.75;
/// From this height to width ratio on, the cover goes on top instead of on the left.
const TALL: f32 = 0.66;

impl Shape {
    pub fn size(self, style: Style) -> Size {
        let (width, height) = match (self, style) {
            (Shape::Strip, _) => (320.0, 38.0),
            (Shape::Compact, _) => (270.0, 66.0),
            (Shape::Standard, _) => (340.0, 116.0),
            (Shape::Card, Style::Split) => (236.0, 401.0),
            (Shape::Card, Style::Record) => (236.0, 319.0),
            (Shape::Card, _) => (236.0, 379.0),
        };
        Size { width, height }
    }

    /// How large text and buttons can be in a window of this size. 1 is normal.
    fn scale(self, style: Style, size: Size) -> f32 {
        let normal = self.size(style);
        let width = match self {
            // Their text can get narrower than normal.
            Shape::Strip | Shape::Compact => 230.0,
            _ => normal.width,
        };
        (size.height / normal.height).min(size.width / width)
    }

    fn fitting(kind: Kind, style: Style, size: Size) -> Self {
        let tall = size.height / size.width >= TALL;
        if kind == Kind::Controls {
            return if tall { Shape::Card } else { Shape::Standard };
        }
        let fits = |shape: Shape| shape.scale(style, size) >= SMALLEST_SCALE;
        if tall && fits(Shape::Card) {
            Shape::Card
        } else if size.height >= 100.0 && fits(Shape::Standard) {
            Shape::Standard
        } else if size.height >= 48.0 {
            Shape::Compact
        } else {
            Shape::Strip
        }
    }
}

impl Size {
    /// The nearest size that still works.
    pub fn clamped(self, kind: Kind, style: Style) -> Self {
        let smallest = match kind {
            Kind::Popup => Size {
                width: 160.0,
                height: 28.0,
            },
            Kind::Controls => {
                let size = Shape::fitting(kind, style, self).size(style);
                Size {
                    width: size.width * SMALLEST_SCALE,
                    height: size.height * SMALLEST_SCALE,
                }
            }
        };
        let size = Size {
            width: self.width.clamp(smallest.width, LARGEST).round(),
            height: self.height.clamp(smallest.height, LARGEST).round(),
        };
        // Any higher would only add empty space.
        let shape = Shape::fitting(kind, style, size);
        let highest = match shape {
            Shape::Strip | Shape::Compact => 0.4,
            Shape::Standard => 0.5,
            Shape::Card => shape.size(style).height / shape.size(style).width * 1.05,
        };
        Size {
            height: size.height.min((size.width * highest).round()),
            ..size
        }
    }
}

#[derive(Clone)]
pub struct Layout {
    pub style: Style,
    pub shape: Shape,
    pub size: Size,
    /// Size of text and buttons. 1 is normal.
    pub scale: f32,
    pub panel: Rect,
    pub cover: Rect,
    /// The vinyl behind the cover.
    pub disc: Option<Rect>,
    /// The sunken display behind the text.
    pub display: Option<Rect>,
    pub title: Rect,
    pub artist: Rect,
    pub bar: Rect,
    pub title_size: f32,
    pub text_size: f32,
    /// Whether the artist is beside the title instead of below it.
    pub beside: bool,
    /// Opacity of the title, the artist and the bar.
    pub song_shown: f32,
    pub controls: Option<Controls>,
    /// Opacity of the controls.
    pub controls_shown: f32,
}

#[derive(Clone)]
pub struct Controls {
    pub elapsed: Rect,
    pub length: Rect,
    pub buttons: [(Rect, Control); 5],
    pub speaker: Rect,
    pub volume: Rect,
}

impl Controls {
    fn between(from: &Self, to: &Self, area: impl Fn(&Rect, &Rect) -> Rect) -> Self {
        Self {
            elapsed: area(&from.elapsed, &to.elapsed),
            length: area(&from.length, &to.length),
            buttons: std::array::from_fn(|index| {
                let (place, control) = &to.buttons[index];
                (area(&from.buttons[index].0, place), *control)
            }),
            speaker: area(&from.speaker, &to.speaker),
            volume: area(&from.volume, &to.volume),
        }
    }

    /// The controls of `layout`, where they go if its cover and size were these.
    fn beside_cover(&self, layout: &Layout, cover: &Rect, size: Size) -> Self {
        let stretch = |area: &Rect| layout.beside_cover(area, cover, size);
        // Icons keep their shape.
        let center = |area: &Rect| {
            let moved = stretch(area);
            let half = (area.right - area.left) / 2.0;
            let middle = (moved.left + moved.right) / 2.0;
            rect(middle - half, moved.top, middle + half, moved.bottom)
        };
        Self {
            elapsed: stretch(&self.elapsed),
            length: stretch(&self.length),
            buttons: self
                .buttons
                .each_ref()
                .map(|(area, control)| (center(area), *control)),
            speaker: center(&self.speaker),
            volume: stretch(&self.volume),
        }
    }
}

/// What a layout depends on besides its size.
#[derive(Clone, Copy)]
pub struct Options {
    pub kind: Kind,
    pub style: Style,
    pub bar: Bar,
    /// Songs over an hour need more room for the time.
    pub long: bool,
}

impl Layout {
    pub fn new(options: Options, size: Size) -> Self {
        let Options {
            kind,
            style,
            bar,
            long,
        } = options;
        let shape = Shape::fitting(kind, style, size);
        let frame = style.look().frame * shape.scale(style, size);
        let inner = Size {
            width: size.width - 2.0 * frame,
            height: size.height - 2.0 * frame,
        };
        let empty = rect(0.0, 0.0, 0.0, 0.0);
        let mut layout = Self {
            style,
            shape,
            size: inner,
            scale: shape.scale(style, inner),
            panel: rect(0.0, 0.0, inner.width, inner.height),
            cover: empty,
            disc: None,
            display: None,
            title: empty,
            artist: empty,
            bar: empty,
            title_size: 0.0,
            text_size: 0.0,
            beside: shape == Shape::Strip,
            song_shown: 1.0,
            controls: None,
            controls_shown: 1.0,
        };
        let (look, step) = (style.look(), (shape as usize).min(2));
        layout.title_size = look.titles[step] * layout.scale;
        layout.text_size = look.texts[step] * layout.scale;
        let hidden = bar == Bar::Hidden;
        let time = if long { 50.0 } else { 34.0 } * layout.scale;
        if shape == Shape::Card {
            layout.stack(hidden, time);
        } else {
            layout.side_by_side(hidden, time);
        }
        layout.size = size;
        layout.move_by(frame);
        layout
    }

    /// On the way from one layout to another. `share` goes from 0 to 1.
    pub fn between(from: &Self, to: &Self, share: f32) -> Self {
        let mix = |from: f32, to: f32| from + (to - from) * share;
        let area = |from: &Rect, to: &Rect| {
            rect(
                mix(from.left, to.left),
                mix(from.top, to.top),
                mix(from.right, to.right),
                mix(from.bottom, to.bottom),
            )
        };
        let either = |from: &Option<Rect>, to: &Option<Rect>| match (from, to) {
            (Some(from), Some(to)) => Some(area(from, to)),
            _ => *to,
        };
        // Where the text changes places, it would cross the cover. So it fades out, and in again
        // at its new place.
        let is_card = |layout: &Self| layout.shape == Shape::Card;
        let moves = from.beside != to.beside || is_card(from) != is_card(to);
        let leaving = moves && share < 0.3;
        let song_shown = if !moves {
            mix(from.song_shown, 1.0)
        } else if leaving {
            from.song_shown * (1.0 - share / 0.2).max(0.0)
        } else {
            ((share - 0.6) / 0.4).max(0.0)
        };
        let size = Size {
            width: mix(from.size.width, to.size.width),
            height: mix(from.size.height, to.size.height),
        };
        let cover = area(&from.cover, &to.cover);
        let lines = if leaving { from } else { to };
        let text = |pick: fn(&Self) -> &Rect| {
            if moves {
                lines.beside_cover(pick(lines), &cover, size)
            } else {
                area(pick(from), pick(to))
            }
        };
        let before = from.controls_shown;
        let (controls, controls_shown) = match (&from.controls, &to.controls) {
            (Some(from), Some(to)) => (Some(Controls::between(from, to, area)), mix(before, 1.0)),
            (None, None) => (None, 1.0),
            // They only show up when there is room.
            (Some(controls), None) => (
                Some(controls.beside_cover(from, &cover, size)),
                before * (1.0 - share * 1.8).max(0.0),
            ),
            (None, Some(controls)) => (
                Some(controls.beside_cover(to, &cover, size)),
                (share * 1.8 - 0.8).max(0.0),
            ),
        };
        Self {
            style: to.style,
            shape: to.shape,
            size,
            scale: mix(from.scale, to.scale),
            panel: area(&from.panel, &to.panel),
            cover,
            disc: either(&from.disc, &to.disc),
            display: either(&from.display, &to.display),
            title: text(|layout| &layout.title),
            artist: text(|layout| &layout.artist),
            bar: text(|layout| &layout.bar),
            title_size: mix(from.title_size, to.title_size),
            text_size: mix(from.text_size, to.text_size),
            beside: lines.beside,
            song_shown,
            controls,
            controls_shown,
        }
    }

    /// Where a part of this layout goes if the cover and the size were these. It keeps its
    /// distance to the cover, so it never goes over it.
    fn beside_cover(&self, part: &Rect, cover: &Rect, size: Size) -> Rect {
        let (old_start, start, down) = if self.shape == Shape::Card {
            (0.0, 0.0, cover.bottom - self.cover.bottom)
        } else {
            let middles = cover.top + cover.bottom - self.cover.top - self.cover.bottom;
            (self.cover.right, cover.right, middles / 2.0)
        };
        let stretch = (size.width - start) / (self.size.width - old_start);
        let across = |x: f32| start + (x - old_start) * stretch;
        rect(
            across(part.left),
            part.top + down,
            across(part.right),
            part.bottom + down,
        )
    }

    /// The cover on the left, the rest to its right.
    fn side_by_side(&mut self, hidden: bool, time: f32) {
        let (style, shape, k) = (self.style, self.shape, self.scale);
        let Size { width, height } = self.size;
        // Space around the cover, between cover and text, right of the text, and for the text.
        let (pad, gap, right, text) = match (shape, style) {
            (Shape::Strip, Style::Split) => (0.0, 18.0, 12.0, 100.0),
            (Shape::Strip, Style::Glass) => (7.0, 10.0, 14.0, 100.0),
            (Shape::Strip, _) => (6.0, 10.0, 12.0, 100.0),
            (Shape::Compact, Style::Split) => (0.0, 20.0, 12.0, 100.0),
            (Shape::Compact, _) => (9.0, 12.0, 10.0, 100.0),
            (_, Style::Split) => (0.0, 22.0, 14.0, 190.0),
            (_, Style::Glass) => (14.0, 14.0, 14.0, 210.0),
            (_, Style::Record) => (12.0, 16.0, 12.0, 180.0),
            _ => (12.0, 14.0, 12.0, 210.0),
        };
        let (pad, gap, right, text) = (pad * k, gap * k, right * k, text * k);
        let disc = self.disc_share();
        let side = (height - 2.0 * pad).min((width - pad - gap - right - text) / (1.0 + disc));
        self.place_cover(pad, (height - side) / 2.0, side);
        if style == Style::Split {
            let space = if shape == Shape::Strip { 6.0 } else { 8.0 };
            self.panel.left = side + space * k;
        }

        // Rows are placed as if the height was normal, then centered.
        let top = (height - shape.size(style).height * k) / 2.0;
        let row = |left: f32, right: f32, from: f32, to: f32| {
            rect(left, top + from * k, right, top + to * k)
        };
        let receiver = style == Style::Receiver;
        let (left, right) = (pad + side * (1.0 + disc) + gap, width - right);
        let inset = if receiver { 9.0 * k } else { 0.0 };
        match shape {
            Shape::Strip => {
                if receiver {
                    self.display = Some(row(left, width - 6.0 * k, 5.0, 33.0));
                }
                let right = right - inset / 2.0;
                let bar_left = right - (84.0 * k).max((right - left) * 0.3);
                let text_right = if hidden { right } else { bar_left - 12.0 * k };
                self.title = row(left + inset, text_right, 8.0, 30.0);
                self.artist = self.title;
                self.bar = row(bar_left, right, 12.0, 26.0);
            }
            Shape::Compact => {
                if receiver {
                    self.display = Some(row(left, width - 7.0 * k, 5.0, 61.0));
                }
                let (left, right) = (left + inset, right - inset / 2.0);
                let down = if hidden { 8.5 } else { 0.0 };
                self.title = row(left, right, 7.0 + down, 25.0 + down);
                self.artist = row(left, right, 24.0 + down, 40.0 + down);
                self.bar = row(left, right, 43.0, 57.0);
            }
            _ => {
                if receiver {
                    self.display = Some(row(left, right, 10.0, 72.0));
                }
                let down = if hidden { 9.0 } else { 0.0 };
                let (text_left, text_right) = (left + inset, right - inset);
                self.title = row(text_left, text_right, 12.0 + down, 32.0 + down);
                self.artist = row(text_left, text_right, 31.0 + down, 48.0 + down);
                self.bar = row(text_left + time, text_right - time, 52.0, 70.0);

                let button = (28.0 * k).min((right - left - 60.0 * k) / 5.0);
                // Icons line up with the text. Key caps line up with the display.
                let start = if receiver {
                    left
                } else {
                    left - (button - 16.0 * k) / 2.0
                };
                let after = start + 5.0 * button + 4.0 * k;
                let volume = after + 24.0 * k;
                self.controls = Some(Controls {
                    elapsed: row(text_left, text_left + time, 52.0, 70.0),
                    length: row(text_right - time, text_right, 52.0, 70.0),
                    buttons: std::array::from_fn(|index| {
                        let left = start + index as f32 * button;
                        (row(left, left + button, 77.0, 105.0), BUTTONS[index])
                    }),
                    speaker: row(after, after + 20.0 * k, 77.0, 105.0),
                    volume: row(volume, right.min(volume + 110.0 * k), 77.0, 105.0),
                });
            }
        }
    }

    /// The cover on top, the rest below it.
    fn stack(&mut self, hidden: bool, time: f32) {
        let k = self.scale;
        let Size { width, height } = self.size;
        let split = self.style == Style::Split;
        let receiver = self.style == Style::Receiver;
        let edge = 14.0 * k;
        let pad = if split { 0.0 } else { edge };
        // Everything below the cover.
        let rest = if split { 165.0 } else { 157.0 } * k;
        let disc = self.disc_share();
        let side = ((width - 2.0 * pad) / (1.0 + disc)).min(height - pad - rest);
        let top = (height - side - pad - rest) / 2.0 + pad;
        self.place_cover((width - side * (1.0 + disc)) / 2.0, top, side);
        if split {
            self.panel.top = top + side + 8.0 * k;
        }

        let y = height - (height - side - pad - rest) / 2.0 - 145.0 * k;
        let row =
            |left: f32, right: f32, from: f32, to: f32| rect(left, y + from * k, right, y + to * k);
        let (left, right) = (edge, width - edge);
        let inset = if receiver { 9.0 * k } else { 0.0 };
        if receiver {
            self.display = Some(row(left, right, -2.0, 63.0));
        }
        let (text_left, text_right) = (left + inset, right - inset);
        let down = if hidden { 9.0 } else { 0.0 };
        self.title = row(text_left, text_right, down, 20.0 + down);
        self.artist = row(text_left, text_right, 20.0 + down, 37.0 + down);
        self.bar = row(text_left + time, text_right - time, 43.0, 61.0);

        // The outer icons line up with the text.
        let out = if receiver { 0.0 } else { 6.0 * k };
        let button = 28.0 * k;
        let step = (right - left + 2.0 * out - button) / 4.0;
        self.controls = Some(Controls {
            elapsed: row(text_left, text_left + time, 43.0, 61.0),
            length: row(text_right - time, text_right, 43.0, 61.0),
            buttons: std::array::from_fn(|index| {
                let left = left - out + index as f32 * step;
                let area = row(left, left + button, 72.0, 100.0);
                match BUTTONS[index] {
                    Control::PlayPause => (grow(&area, 3.0 * k), Control::PlayPause),
                    control => (area, control),
                }
            }),
            speaker: row(left - 2.0 * k, left + 18.0 * k, 109.0, 131.0),
            volume: row(left + 24.0 * k, right, 109.0, 131.0),
        });
    }

    /// How far the vinyl sticks out, as a share of the cover.
    fn disc_share(&self) -> f32 {
        if self.style == Style::Record {
            0.4
        } else {
            0.0
        }
    }

    fn place_cover(&mut self, left: f32, top: f32, side: f32) {
        self.cover = rect(left, top, left + side, top + side);
        if self.style == Style::Record {
            let (left, top, size) = (left + side * 0.46, top + side * 0.03, side * 0.94);
            self.disc = Some(rect(left, top, left + size, top + size));
        }
    }

    fn move_by(&mut self, distance: f32) {
        let mut areas = vec![
            &mut self.panel,
            &mut self.cover,
            &mut self.title,
            &mut self.artist,
            &mut self.bar,
        ];
        areas.extend(&mut self.disc);
        areas.extend(&mut self.display);
        if let Some(controls) = &mut self.controls {
            areas.extend([
                &mut controls.elapsed,
                &mut controls.length,
                &mut controls.speaker,
                &mut controls.volume,
            ]);
            areas.extend(controls.buttons.iter_mut().map(|(area, _)| area));
        }
        for area in areas {
            area.left += distance;
            area.top += distance;
            area.right += distance;
            area.bottom += distance;
        }
    }

    /// Whether a click here was likely meant for a control.
    pub fn near_control(&self, x: f32, y: f32) -> bool {
        let Some(controls) = &self.controls else {
            return false;
        };
        let near = |area: &Rect| contains(&grow(area, 8.0 * self.scale), x, y);
        near(&self.bar)
            || near(&controls.speaker)
            || near(&controls.volume)
            || controls.buttons.iter().any(|(area, _)| near(area))
    }

    pub fn control_at(&self, x: f32, y: f32) -> Option<Control> {
        let controls = self.controls.as_ref()?;
        if contains(&self.bar, x, y) {
            return Some(Control::Seek);
        }
        if contains(&controls.volume, x, y) {
            return Some(Control::Volume);
        }
        controls
            .buttons
            .iter()
            .find(|(area, _)| contains(area, x, y))
            .map(|(_, control)| *control)
    }

    /// How far along a slider `x` is, from 0 to 1. `None` for buttons.
    pub fn slider_value(&self, control: Control, x: f32) -> Option<f32> {
        let area = match control {
            Control::Seek => &self.bar,
            Control::Volume => &self.controls.as_ref()?.volume,
            _ => return None,
        };
        Some(((x - area.left) / (area.right - area.left)).clamp(0.0, 1.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::STYLES;

    fn layout(kind: Kind, style: Style, width: f32, height: f32) -> Layout {
        let options = Options {
            kind,
            style,
            bar: Bar::Wave,
            long: false,
        };
        Layout::new(options, Size { width, height }.clamped(kind, style))
    }

    #[test]
    fn finds_controls() {
        let standard = layout(Kind::Controls, Style::Tint, 340.0, 116.0);
        assert_eq!(standard.control_at(182.0, 91.0), Some(Control::PlayPause));
        assert_eq!(standard.control_at(223.0, 61.0), Some(Control::Seek));
        assert_eq!(standard.control_at(20.0, 20.0), None);
        let compact = layout(Kind::Popup, Style::Tint, 270.0, 66.0);
        assert_eq!(compact.control_at(150.0, 50.0), None);
    }

    #[test]
    fn sliders_stop_at_their_ends() {
        let standard = layout(Kind::Controls, Style::Tint, 340.0, 116.0);
        let value = |control, x| standard.slider_value(control, x);
        assert_eq!(value(Control::Seek, 223.0), Some(0.5));
        assert_eq!(value(Control::Volume, -50.0), Some(0.0));
        assert_eq!(value(Control::Volume, 900.0), Some(1.0));
        assert_eq!(value(Control::Next, 120.0), None);
    }

    #[test]
    fn normal_sizes_give_their_own_shape() {
        for (_, style) in STYLES {
            for (_, shape) in SHAPES {
                let Size { width, height } = shape.size(style);
                assert_eq!(layout(Kind::Popup, style, width, height).shape, shape);
            }
        }
    }

    #[test]
    fn no_empty_space_above_and_below() {
        let height = |width, height| {
            layout(Kind::Controls, Style::Tint, width, height)
                .size
                .height
        };
        assert_eq!(height(200.0, 900.0), 337.0);
        assert_eq!(height(400.0, 250.0), 200.0);
        assert_eq!(height(400.0, 160.0), 160.0);
    }

    /// Everything stays inside the window, is big enough, and doesn't overlap.
    #[test]
    fn every_size_works() {
        for kind in [Kind::Popup, Kind::Controls] {
            for (name, style) in STYLES {
                for width in (100..1050).step_by(37) {
                    for height in (20..1050).step_by(23) {
                        let layout = layout(kind, style, width as f32, height as f32);
                        check(&layout, &format!("{kind:?} {name} {:?}", layout.size));
                    }
                }
            }
        }
    }

    #[test]
    fn grows_from_one_layout_to_another() {
        let sizes = [(320.0, 38.0), (160.0, 28.0), (270.0, 66.0), (600.0, 90.0)];
        let big_sizes = [
            (236.0, 379.0),
            (340.0, 116.0),
            (900.0, 950.0),
            (177.0, 284.0),
        ];
        let pairs = sizes
            .into_iter()
            .flat_map(|small| big_sizes.map(|big| (small, big)));
        for ((_, style), (small, big)) in STYLES
            .into_iter()
            .flat_map(|style| pairs.clone().map(move |pair| (style, pair)))
        {
            let small = layout(Kind::Popup, style, small.0, small.1);
            let big = layout(Kind::Controls, style, big.0, big.1);
            for (from, to) in [(&small, &big), (&big, &small)] {
                let start = Layout::between(from, to, 0.0);
                assert!(start.cover == from.cover && start.title == from.title);
                assert_eq!(start.title_size, from.title_size);
                assert_eq!((start.song_shown, start.beside), (1.0, from.beside));
                for step in 0..=50 {
                    let way = Layout::between(from, to, step as f32 / 50.0);
                    if way.song_shown > 0.0 {
                        for text in [&way.title, &way.artist, &way.bar] {
                            let apart = text.left >= way.cover.right - 0.1
                                || text.top >= way.cover.bottom - 0.1;
                            assert!(apart, "{style:?} {step}: {text:?} {:?}", way.cover);
                            assert!(text.right > text.left, "{style:?} {step}: {text:?}");
                        }
                    }
                }
                let end = Layout::between(from, to, 1.0);
                assert!((end.cover.right - to.cover.right).abs() < 0.01);
                assert!((end.size.height - to.size.height).abs() < 0.01);
                assert!((end.artist.bottom - to.artist.bottom).abs() < 0.01);
                assert!((end.song_shown - 1.0).abs() < 0.01 && end.beside == to.beside);
                let shown = |layout: &Layout| match layout.controls {
                    Some(_) => layout.controls_shown,
                    None => 0.0,
                };
                assert!((shown(&start) - shown(from)).abs() < 0.01);
                assert!((shown(&end) - shown(to)).abs() < 0.01);
            }
        }
    }

    #[test]
    fn clicks_beside_a_button_are_not_for_the_overlay() {
        let standard = layout(Kind::Controls, Style::Tint, 340.0, 116.0);
        assert!(standard.near_control(182.0, 74.0));
        assert!(!standard.near_control(50.0, 50.0));
        assert!(!standard.near_control(200.0, 22.0));
        let strip = layout(Kind::Popup, Style::Tint, 320.0, 38.0);
        assert!(!strip.near_control(300.0, 19.0));
    }

    fn check(layout: &Layout, name: &str) {
        let mut areas = vec![layout.cover, layout.title, layout.bar];
        if layout.shape != Shape::Strip {
            areas.push(layout.artist);
        }
        if let Some(controls) = &layout.controls {
            assert!(layout.scale >= 0.69, "{name}: scale {}", layout.scale);
            areas.extend([
                controls.elapsed,
                controls.length,
                controls.speaker,
                controls.volume,
            ]);
            areas.extend(controls.buttons.map(|(area, _)| area));
        }
        for (index, area) in areas.iter().enumerate() {
            assert!(
                area.right - area.left > 5.0 && area.bottom - area.top > 5.0,
                "{name}: area {index} is {area:?}"
            );
            assert!(
                area.left > -0.1
                    && area.top > -0.1
                    && area.right < layout.size.width + 0.1
                    && area.bottom < layout.size.height + 0.1,
                "{name}: area {index} is outside: {area:?}"
            );
            for other in &areas[index + 1..] {
                // Rows of text may touch a little.
                let slack = 3.5 * layout.scale;
                let apart = area.right <= other.left + slack
                    || other.right <= area.left + slack
                    || area.bottom <= other.top + slack
                    || other.bottom <= area.top + slack;
                assert!(apart, "{name}: {area:?} over {other:?}");
            }
        }
    }
}
