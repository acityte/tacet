//! Album art: decoding, scaling, and the panel colors taken from it.

use std::f32::consts::TAU;

use windows::Storage::Streams::IRandomAccessStreamWithContentType;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IStream};
use windows::Win32::System::WinRT::CreateStreamOverRandomAccessStream;
use windows::core::Result;

/// Red, green and blue from 0 to 1.
pub type Rgb = [f32; 3];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub deep: Rgb,
    pub mid: Rgb,
    /// For filled bars.
    pub accent: Rgb,
    /// For titles.
    pub bright: Rgb,
}

impl Palette {
    /// For songs without art, and for black and white art.
    pub fn neutral() -> Self {
        Self::from_hue(4.54, 0.012)
    }

    /// Fixed lightness, so white text stays readable on every cover.
    fn from_hue(hue: f32, chroma: f32) -> Self {
        let color = |lightness: f32, chroma: f32| {
            oklab_to_srgb([lightness, chroma * hue.cos(), chroma * hue.sin()])
        };
        Self {
            deep: color(0.29, chroma.min(0.065)),
            mid: color(0.43, chroma.min(0.10)),
            accent: color(0.77, (chroma * 1.2).min(0.13)),
            bright: color(0.89, chroma.min(0.06)),
        }
    }
}

#[derive(Debug)]
pub struct Cover {
    pub width: u32,
    pub height: u32,
    /// Blue, green, red and alpha bytes, with premultiplied alpha.
    pixels: Vec<u8>,
    pub palette: Palette,
}

impl Cover {
    pub fn decode(stream: &IRandomAccessStreamWithContentType) -> Result<Self> {
        unsafe {
            let stream: IStream = CreateStreamOverRandomAccessStream(stream)?;
            let imaging: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            let decoder = imaging.CreateDecoderFromStream(
                &stream,
                std::ptr::null(),
                WICDecodeMetadataCacheOnDemand,
            )?;
            let converter = imaging.CreateFormatConverter()?;
            converter.Initialize(
                &decoder.GetFrame(0)?,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )?;
            let (mut width, mut height) = (0, 0);
            converter.GetSize(&mut width, &mut height)?;
            let mut pixels = vec![0; (width * height * 4) as usize];
            converter.CopyPixels(std::ptr::null(), width * 4, &mut pixels)?;
            Ok(Self {
                width,
                height,
                palette: palette(&pixels),
                pixels,
            })
        }
    }

    /// A sun over the sea.
    #[cfg(test)]
    pub fn example() -> Self {
        const SIDE: u32 = 300;
        let pixels: Vec<u8> = (0..SIDE * SIDE)
            .flat_map(|at| {
                let (x, y) = ((at % SIDE) as f32, (at / SIDE) as f32);
                let wave = 170.0 + 10.0 * (x / 24.0).sin();
                let [r, g, b] = if y > wave + 60.0 {
                    [143, 214, 196]
                } else if y > wave {
                    [27, 127, 140]
                } else if (x - 190.0).hypot(y - 110.0) < 55.0 {
                    [244, 213, 141]
                } else {
                    [15, 76, 92]
                };
                [b, g, r, 255]
            })
            .collect();
        Self {
            width: SIDE,
            height: SIDE,
            palette: palette(&pixels),
            pixels,
        }
    }

    /// Averages the pixels, because Direct2D's own scaling looks jagged at small sizes.
    pub fn scaled(&self, width: u32, height: u32) -> Vec<u8> {
        let mut out = Vec::with_capacity((width * height * 4) as usize);
        let span = |index: u32, target: u32, source: u32| {
            let start = index * source / target;
            let end = ((index + 1) * source).div_ceil(target);
            start..end.max(start + 1).min(source)
        };
        for y in 0..height {
            for x in 0..width {
                let (rows, columns) = (span(y, height, self.height), span(x, width, self.width));
                let count = rows.len() as u32 * columns.len() as u32;
                let mut sum = [0u32; 4];
                for row in rows {
                    for column in columns.clone() {
                        let at = ((row * self.width + column) * 4) as usize;
                        for (total, byte) in sum.iter_mut().zip(&self.pixels[at..at + 4]) {
                            *total += u32::from(*byte);
                        }
                    }
                }
                out.extend(sum.map(|total| ((total + count / 2) / count) as u8));
            }
        }
        out
    }
}

/// Finds the hue that stands out most: large areas and strong colors both count.
fn palette(pixels: &[u8]) -> Palette {
    const BINS: usize = 24;
    /// Below this a pixel looks grey, and its hue is noise.
    const GREY: f32 = 0.03;

    let mut bins = [[0.0f32; 2]; BINS];
    let mut weights = [0.0f32; BINS];
    let mut counts = [0u32; BINS];
    let mut total = 0u32;
    // Every fifth pixel is enough to find a color.
    for pixel in pixels.as_chunks::<4>().0.iter().step_by(5) {
        total += 1;
        let [_, a, b] = srgb_to_oklab([pixel[2], pixel[1], pixel[0]].map(|c| f32::from(c) / 255.0));
        let chroma = a.hypot(b);
        if chroma < GREY {
            continue;
        }
        let turn = b.atan2(a).rem_euclid(TAU) / TAU;
        let bin = (turn * BINS as f32) as usize % BINS;
        bins[bin][0] += a * chroma;
        bins[bin][1] += b * chroma;
        weights[bin] += chroma;
        counts[bin] += 1;
    }

    // Neighbors count too, so a color on the edge between two bins isn't split.
    let near = |bin: usize| [(bin + BINS - 1) % BINS, bin, (bin + 1) % BINS];
    let score = |bin: usize| near(bin).iter().map(|&at| weights[at]).sum::<f32>();
    let best = (0..BINS)
        .max_by(|&one, &two| score(one).total_cmp(&score(two)))
        .unwrap_or(0);
    let colored: u32 = near(best).iter().map(|&at| counts[at]).sum();
    if colored * 50 < total.max(1) {
        return Palette::neutral();
    }
    let sum = |axis: usize| near(best).iter().map(|&at| bins[at][axis]).sum::<f32>() / score(best);
    let (a, b) = (sum(0), sum(1));
    Palette::from_hue(b.atan2(a), a.hypot(b))
}

fn srgb_to_oklab(color: Rgb) -> [f32; 3] {
    let [r, g, b] = color.map(|c| {
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    });
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

fn oklab_to_srgb([lightness, a, b]: [f32; 3]) -> Rgb {
    let l = (lightness + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let m = (lightness - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let s = (lightness - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    [
        4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s,
        -1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s,
        -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s,
    ]
    .map(|c: f32| {
        let c = c.clamp(0.0, 1.0);
        if c <= 0.003_130_8 {
            c * 12.92
        } else {
            1.055 * c.powf(1.0 / 2.4) - 0.055
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Red, green and blue bytes as one opaque pixel.
    fn pixel([r, g, b]: [u8; 3]) -> [u8; 4] {
        [b, g, r, 255]
    }

    #[test]
    fn takes_the_color_that_stands_out() {
        let mut pixels = pixel([20, 20, 22]).repeat(700);
        pixels.extend(pixel([210, 40, 60]).repeat(300));
        let [r, g, b] = palette(&pixels).mid;
        assert!(r > g * 1.5 && r > b * 1.3, "{r} {g} {b}");
    }

    #[test]
    fn grey_art_and_tiny_specks_stay_neutral() {
        let mut pixels = pixel([128, 128, 128]).repeat(5000);
        assert_eq!(palette(&pixels), Palette::neutral());
        pixels.extend(pixel([255, 0, 0]).repeat(20));
        assert_eq!(palette(&pixels), Palette::neutral());
    }

    #[test]
    fn white_text_is_readable_on_every_hue() {
        let luminance = |color: Rgb| {
            let [r, g, b] = color.map(|c| {
                if c <= 0.04045 {
                    c / 12.92
                } else {
                    ((c + 0.055) / 1.055).powf(2.4)
                }
            });
            0.2126 * r + 0.7152 * g + 0.0722 * b
        };
        for degrees in (0..360).step_by(5) {
            let palette = Palette::from_hue((degrees as f32).to_radians(), 0.3);
            for color in [palette.deep, palette.mid] {
                let contrast = 1.05 / (luminance(color) + 0.05);
                assert!(contrast >= 6.0, "{degrees}: {contrast}");
            }
        }
    }

    #[test]
    fn scaling_averages_pixels() {
        let mut pixels = Vec::new();
        for value in [0, 100, 200, 100] {
            pixels.extend(pixel([value; 3]));
        }
        let cover = Cover {
            width: 2,
            height: 2,
            pixels,
            palette: Palette::neutral(),
        };
        assert_eq!(cover.scaled(1, 1), [100, 100, 100, 255]);
        assert_eq!(cover.scaled(4, 4).len(), 64);
    }
}
