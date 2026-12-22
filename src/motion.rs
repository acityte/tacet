//! The parts that move, and the shadow of the Bare style, drawn straight into pixels.
//!
//! Direct2D needs over a millisecond for a wave, which adds up at 60 frames per second.

use std::f32::consts::TAU;

use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;

use crate::style::black;

/// Blue, green, red and alpha, with premultiplied alpha.
pub type Pixel = [u8; 4];

/// A piece of the overlay. All sizes here are in real pixels.
pub struct Piece<'a> {
    pub pixels: &'a mut [Pixel],
    pub width: usize,
}

impl Piece<'_> {
    fn height(&self) -> usize {
        self.pixels.len() / self.width
    }

    /// Puts a color over one pixel. `amount` is from 0 to 1.
    fn blend(&mut self, x: usize, y: usize, color: &D2D1_COLOR_F, amount: f32) {
        let amount = amount * color.a;
        if amount <= 0.0 {
            return;
        }
        let new = [color.b, color.g, color.r, 1.0];
        for (channel, new) in self.pixels[y * self.width + x].iter_mut().zip(new) {
            let old = f32::from(*channel);
            *channel = (old + (new * 255.0 - old) * amount).round() as u8;
        }
    }

    fn fill(&mut self, left: f32, top: f32, right: f32, bottom: f32, color: &D2D1_COLOR_F) {
        let limit = |value: f32, most: usize| (value.round().max(0.0) as usize).min(most);
        let (width, height) = (self.width, self.height());
        for y in limit(top, height)..limit(bottom, height) {
            for x in limit(left, width)..limit(right, width) {
                self.blend(x, y, color, 1.0);
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum WaveLook {
    Line,
    /// A line with a dark edge, for a wave without a panel.
    Outlined,
    /// Square dots of this size.
    Dots(f32),
    /// Text cells of this width, filled up to the wave.
    Columns(f32),
}

pub struct Wave {
    pub look: WaveLook,
    /// Radians. The wave flows to the left as it goes up.
    pub phase: f32,
    /// Height of the wave, from 0 (a flat line) to 1.
    pub swell: f32,
    /// Real pixels per pixel at normal size.
    pub scale: f32,
}

/// Pixels per radian, at normal size.
const STRETCH: f32 = 3.4;

impl Wave {
    /// A wave up to how much was `played`, from 0 to 1. After that it calms down to a line.
    pub fn draw(&self, piece: &mut Piece, played: f32, fill: &D2D1_COLOR_F, track: &D2D1_COLOR_F) {
        let (width, height) = (piece.width as f32, piece.height() as f32);
        // Early in a song some of the rest is wavy too, or there would be nothing to see.
        let calm = width
            * if played < 0.6 {
                0.2 + played * 2.0 / 3.0
            } else {
                played
            };
        match self.look {
            WaveLook::Line | WaveLook::Outlined => {
                let radius = 1.3 * self.scale;
                let outlined = self.look == WaveLook::Outlined;
                // Room for the round ends.
                let edge = if outlined {
                    radius + self.scale
                } else {
                    radius
                };
                let (start, end) = (edge, width - edge);
                let middle = start + (end - start) * played;
                if outlined {
                    self.line(piece, (start, end), calm, edge, &black(0.5));
                }
                self.line(piece, (middle, end), calm, radius, track);
                self.line(piece, (start, middle), calm, radius, fill);
            }
            WaveLook::Dots(size) => {
                let size = size.round().max(1.0);
                for index in 0..(width / size) as usize {
                    let left = index as f32 * size;
                    let y = height / 2.0 + self.offset(left + size / 2.0, calm);
                    let top = ((y - size / 2.0) / size).round() * size;
                    let color = if left < width * played { fill } else { track };
                    piece.fill(left, top, left + size, top + size, color);
                }
            }
            WaveLook::Columns(size) => {
                let count = (width / size).floor();
                for index in 0..count as usize {
                    // Text blocks only come in eighths of a line.
                    let wave = (index as f32 * 0.9 + self.phase).sin();
                    let left = index as f32 * size;
                    let level = 1.0 + (2.5 + 2.0 * wave) * self.strength(left, calm);
                    let level = level.round() / 8.0;
                    let filled = (index as f32) < count * played;
                    let top = height - level * height;
                    let color = if filled { fill } else { track };
                    piece.fill(left, top, left + size, height, color);
                }
            }
        }
    }

    /// How high the wave is at `x`, from 0 to 1. It fades around `calm`.
    fn strength(&self, x: f32, calm: f32) -> f32 {
        let fade = 1.5 * TAU * STRETCH * self.scale;
        self.swell * ((calm - x) / fade + 0.5).clamp(0.0, 1.0)
    }

    /// How far below the middle the wave is.
    fn offset(&self, x: f32, calm: f32) -> f32 {
        let wave = (x / (STRETCH * self.scale) + self.phase).sin();
        3.6 * self.scale * wave * self.strength(x, calm)
    }

    /// The wave from `from` to `to`, with round ends.
    fn line(
        &self,
        piece: &mut Piece,
        (from, to): (f32, f32),
        calm: f32,
        radius: f32,
        color: &D2D1_COLOR_F,
    ) {
        const STEP: f32 = 0.25;
        if to < from {
            return;
        }
        let middle = piece.height() as f32 / 2.0;
        let points: Vec<(f32, f32)> = (0..=((to - from) / STEP) as i32)
            .map(|step| {
                let x = from + step as f32 * STEP;
                (x, middle + self.offset(x, calm))
            })
            .collect();
        let reach = radius + 0.5;
        for column in 0..piece.width {
            let x = column as f32 + 0.5;
            let near = |x: f32| (((x - from) / STEP).max(0.0) as usize).min(points.len());
            let points = &points[near(x - reach)..near(x + reach + STEP)];
            for line in 0..piece.height() {
                let y = line as f32 + 0.5;
                let distance = points
                    .iter()
                    .map(|(px, py)| (px - x).powi(2) + (py - y).powi(2))
                    .fold(f32::MAX, f32::min)
                    .sqrt();
                piece.blend(column, line, color, (reach - distance).clamp(0.0, 1.0));
            }
        }
    }
}

/// A vinyl record.
pub struct Disc {
    /// Center, from the top left of the piece.
    pub x: f32,
    pub y: f32,
    pub radius: f32,
    /// Radians.
    pub angle: f32,
    /// Real pixels per pixel at normal size.
    pub scale: f32,
    pub label: D2D1_COLOR_F,
}

impl Disc {
    pub fn draw(&self, piece: &mut Piece) {
        let label = self.radius * 0.34;
        let hole = self.radius * 0.07;
        for row in 0..piece.height() {
            for column in 0..piece.width {
                let (x, y) = (column as f32 + 0.5 - self.x, row as f32 + 0.5 - self.y);
                let distance = x.hypot(y);
                let inside = (self.radius + 0.5 - distance).clamp(0.0, 1.0);
                if inside == 0.0 {
                    continue;
                }
                let turn = ((y.atan2(x) - self.angle) / TAU).rem_euclid(1.0);
                let color = if distance > label {
                    let groove = (distance / (2.4 * self.scale) * TAU).sin() * 0.5 + 0.5;
                    // Two reflections across from each other.
                    let away = (turn * 2.0).rem_euclid(1.0) - 0.5;
                    let shine = (1.0 - away.abs() / 0.11).max(0.0) * 0.2;
                    let grey = 0.035 + 0.15 * groove + shine;
                    D2D1_COLOR_F {
                        r: grey,
                        g: grey,
                        b: grey + 0.012,
                        a: 1.0,
                    }
                } else if distance > hole {
                    // A dark quarter, so the label visibly turns.
                    let shade = if turn < 0.25 { 0.6 } else { 1.0 };
                    D2D1_COLOR_F {
                        r: self.label.r * shade,
                        g: self.label.g * shade,
                        b: self.label.b * shade,
                        a: 1.0,
                    }
                } else {
                    black(1.0)
                };
                piece.blend(column, row, &color, inside);
            }
        }
    }
}

/// Puts a soft black shadow under everything, so white text is readable without a panel.
pub fn add_shadow(piece: &mut Piece, scale: f32) {
    let (width, height) = (piece.width, piece.height());
    let alpha: Vec<f32> = piece
        .pixels
        .iter()
        .map(|pixel| f32::from(pixel[3]) / 255.0)
        .collect();
    let near = blurred(&alpha, width, height, scale.round().max(1.0) as usize);
    let far = blurred(&alpha, width, height, (3.0 * scale).round() as usize);
    for ((pixel, near), far) in piece.pixels.iter_mut().zip(near).zip(far) {
        let shadow = 1.0 - (1.0 - (near * 1.7).min(0.85)) * (1.0 - (far * 1.2).min(0.6));
        let alpha = f32::from(pixel[3]);
        pixel[3] = (alpha + (255.0 - alpha) * shadow).round() as u8;
    }
}

/// Makes empty pixels almost empty. Clicks on fully empty pixels would go to the game.
pub fn catch_clicks(piece: &mut Piece) {
    for pixel in piece.pixels.iter_mut().filter(|pixel| pixel[3] == 0) {
        pixel[3] = 1;
    }
}

/// Two box blurs in each direction, close enough to a round one.
fn blurred(values: &[f32], width: usize, height: usize, radius: usize) -> Vec<f32> {
    let mut values = values.to_vec();
    for _ in 0..2 {
        for row in 0..height {
            blur_line(&mut values, row * width, 1, width, radius);
        }
        for column in 0..width {
            blur_line(&mut values, column, width, height, radius);
        }
    }
    values
}

fn blur_line(values: &mut [f32], start: usize, step: usize, count: usize, radius: usize) {
    let line: Vec<f32> = (0..count)
        .map(|index| values[start + index * step])
        .collect();
    let mut sum: f32 = line.iter().take(radius).sum();
    for index in 0..count {
        sum += line.get(index + radius).unwrap_or(&0.0);
        if index > radius {
            sum -= line[index - radius - 1];
        }
        values[start + index * step] = (sum / (2 * radius + 1) as f32).max(0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::{hex, white};

    #[test]
    fn wave_colors_show_the_position() {
        for look in [
            WaveLook::Line,
            WaveLook::Outlined,
            WaveLook::Dots(2.0),
            WaveLook::Columns(5.0),
        ] {
            let mut pixels = vec![[0; 4]; 100 * 16];
            let wave = Wave {
                look,
                phase: 0.0,
                swell: 1.0,
                scale: 1.0,
            };
            let mut piece = Piece {
                pixels: &mut pixels,
                width: 100,
            };
            wave.draw(&mut piece, 0.5, &white(1.0), &hex(0xff0000));
            let count = |columns: std::ops::Range<usize>, channel: usize| {
                (0..16 * 100)
                    .filter(|at| columns.contains(&(at % 100)) && pixels[*at][channel] > 200)
                    .count()
            };
            assert!(count(0..45, 0) > 40, "{look:?}");
            assert_eq!(count(55..100, 0), 0, "{look:?}");
            assert!(count(55..100, 2) > 40, "{look:?}");
        }
    }

    #[test]
    fn wave_flows_left_and_calms_down() {
        let wave = |phase, swell| Wave {
            look: WaveLook::Line,
            phase,
            swell,
            scale: 1.0,
        };
        // What is at 20 now was a bit to the right before.
        let (before, after) = (wave(0.0, 1.0), wave(0.5, 1.0));
        let moved = 0.5 * STRETCH;
        assert!((after.offset(20.0, 200.0) - before.offset(20.0 + moved, 200.0)).abs() < 0.001);

        let highest = |wave: &Wave, columns: std::ops::Range<i32>| {
            columns
                .map(|x| wave.offset(x as f32, 100.0).abs())
                .fold(0.0, f32::max)
        };
        assert!(highest(&before, 0..80) > 3.5);
        assert_eq!(highest(&before, 120..200), 0.0);
        assert_eq!(highest(&wave(0.0, 0.0), 0..200), 0.0);
    }

    #[test]
    fn shadow_surrounds_and_keeps_colors() {
        let mut pixels = vec![[0; 4]; 21 * 21];
        pixels[10 * 21 + 10] = [255; 4];
        let mut piece = Piece {
            pixels: &mut pixels,
            width: 21,
        };
        add_shadow(&mut piece, 1.0);
        catch_clicks(&mut piece);
        assert_eq!(pixels[10 * 21 + 10], [255; 4]);
        assert!(pixels[10 * 21 + 11][3] > 20);
        assert_eq!(pixels[10 * 21 + 11][0], 0);
        assert_eq!(pixels[0], [0, 0, 0, 1]);
    }

    #[test]
    fn disc_turns() {
        let picture = |angle| {
            let mut pixels = vec![[0; 4]; 40 * 40];
            let disc = Disc {
                x: 20.0,
                y: 20.0,
                radius: 18.0,
                angle,
                scale: 1.0,
                label: white(1.0),
            };
            disc.draw(&mut Piece {
                pixels: &mut pixels,
                width: 40,
            });
            pixels
        };
        let still = picture(0.0);
        assert_eq!(still[0], [0; 4]);
        assert_eq!(still[20 * 40 + 30][3], 255);
        assert_ne!(still, picture(1.0));
    }
}
