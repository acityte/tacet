//! Basic drawing: shapes, text and bitmaps in memory.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use windows::Win32::Foundation::{RECT, SIZE};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_GRADIENT_STOP, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_ALIASED, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_BITMAP_BRUSH_PROPERTIES,
    D2D1_BITMAP_PROPERTIES, D2D1_DRAW_TEXT_OPTIONS_NO_SNAP, D2D1_DRAW_TEXT_OPTIONS_NONE,
    D2D1_EXTEND_MODE_CLAMP, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_GAMMA_2_2,
    D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_ROUNDED_RECT, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
    D2D1CreateFactory, ID2D1Brush, ID2D1DCRenderTarget, ID2D1Factory, ID2D1LinearGradientBrush,
    ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT, DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING,
    DWRITE_TEXT_METRICS, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
    DWRITE_WORD_WRAPPING_NO_WRAP, DWriteCreateFactory, IDWriteFactory5, IDWriteFontCollection,
    IDWriteInMemoryFontFileLoader, IDWriteTextFormat,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
    DeleteDC, DeleteObject, GdiFlush, HBITMAP, HDC, SelectObject,
};
use windows::core::{HSTRING, Interface, Result, w};
use windows_numerics::{Matrix3x2, Vector2};

use crate::layout::{Rect, grow, rect};
use crate::motion::Pixel;
use crate::style::white;

const FONTS: [&[u8]; 10] = [
    include_bytes!("../fonts/Archivo.ttf"),
    include_bytes!("../fonts/BarlowCondensed-Regular.ttf"),
    include_bytes!("../fonts/BarlowCondensed-SemiBold.ttf"),
    include_bytes!("../fonts/DotGothic16-Regular.ttf"),
    include_bytes!("../fonts/InstrumentSans.ttf"),
    include_bytes!("../fonts/JetBrainsMono.ttf"),
    include_bytes!("../fonts/Montserrat-Regular.ttf"),
    include_bytes!("../fonts/Montserrat-Bold.ttf"),
    include_bytes!("../fonts/Quicksand.ttf"),
    include_bytes!("../fonts/VT323-Regular.ttf"),
];

/// Comes with Windows.
const ICONS: &str = "Segoe MDL2 Assets";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, Debug)]
pub struct Font {
    pub family: &'static str,
    pub size: f32,
    pub weight: i32,
    pub align: Align,
}

impl Font {
    pub fn icon(size: f32) -> Self {
        Self {
            family: ICONS,
            size,
            weight: 400,
            align: Align::Center,
        }
    }
}

type FormatKey = (&'static str, u32, i32, Align);

pub struct Painter {
    factory: ID2D1Factory,
    writer: IDWriteFactory5,
    fonts: IDWriteFontCollection,
    formats: RefCell<HashMap<FormatKey, IDWriteTextFormat>>,
    /// DirectWrite reads the fonts through this for as long as they are in use.
    _font_loader: IDWriteInMemoryFontFileLoader,
}

impl Painter {
    pub fn new() -> Result<Self> {
        unsafe {
            let writer: IDWriteFactory5 = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let (fonts, font_loader) = load_fonts(&writer)?;
            Ok(Self {
                factory: D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?,
                writer,
                fonts,
                formats: RefCell::default(),
                _font_loader: font_loader,
            })
        }
    }

    fn format(&self, font: Font) -> Result<IDWriteTextFormat> {
        let key = (
            font.family,
            (font.size * 20.0).round() as u32,
            font.weight,
            font.align,
        );
        let mut formats = self.formats.borrow_mut();
        if let Some(format) = formats.get(&key) {
            return Ok(format.clone());
        }
        // Resizing asks for many sizes that are never needed again.
        if formats.len() > 100 {
            formats.clear();
        }
        let format = unsafe { self.create_format(font)? };
        formats.insert(key, format.clone());
        Ok(format)
    }

    unsafe fn create_format(&self, font: Font) -> Result<IDWriteTextFormat> {
        unsafe {
            let format = self.writer.CreateTextFormat(
                &HSTRING::from(font.family),
                (font.family != ICONS).then_some(&self.fonts),
                DWRITE_FONT_WEIGHT(font.weight),
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                font.size,
                w!(""),
            )?;
            format.SetTextAlignment(match font.align {
                Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            })?;
            format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            // Long song names end in an ellipsis.
            let ellipsis = self.writer.CreateEllipsisTrimmingSign(&format)?;
            let trimming = DWRITE_TRIMMING {
                granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                ..Default::default()
            };
            format.SetTrimming(&trimming, &ellipsis)?;
            Ok(format)
        }
    }

    pub fn text_width(&self, text: &str, font: Font) -> f32 {
        let text: Vec<u16> = text.encode_utf16().collect();
        let measure = || unsafe {
            let format = self.format(font)?;
            let layout = self
                .writer
                .CreateTextLayout(&text, &format, 10_000.0, 100.0)?;
            let mut metrics = DWRITE_TEXT_METRICS::default();
            layout.GetMetrics(&mut metrics)?;
            Result::Ok(metrics.widthIncludingTrailingWhitespace)
        };
        measure().unwrap_or(0.0)
    }
}

/// Loads the fonts from inside the program, so nothing has to be installed.
unsafe fn load_fonts(
    writer: &IDWriteFactory5,
) -> Result<(IDWriteFontCollection, IDWriteInMemoryFontFileLoader)> {
    unsafe {
        let loader = writer.CreateInMemoryFontFileLoader()?;
        writer.RegisterFontFileLoader(&loader)?;
        let builder = writer.CreateFontSetBuilder()?;
        for font in FONTS {
            let file = loader.CreateInMemoryFontFileReference(
                writer,
                font.as_ptr().cast(),
                font.len() as u32,
                None,
            )?;
            builder.AddFontFile(&file)?;
        }
        let fonts = writer.CreateFontCollectionFromFontSet(&builder.CreateFontSet()?)?;
        Ok((fonts.cast()?, loader))
    }
}

/// A bitmap to draw on. Shapes are in pixels at 100% display scaling, times `scale`.
pub struct Canvas {
    pub size: SIZE,
    pub scale: f32,
    pub surface: Surface,
    /// Text is sharper on whole pixels, but shakes when it moves slowly.
    pub text_snaps: Cell<bool>,
    target: ID2D1DCRenderTarget,
    brush: ID2D1SolidColorBrush,
}

impl Canvas {
    /// Software drawing: windows this small don't need the memory of a GPU device.
    pub fn new(painter: &Painter, size: SIZE, scale: f32) -> Result<Self> {
        let surface = Surface::new(size)?;
        unsafe {
            let target = painter
                .factory
                .CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
                    r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                    pixelFormat: PIXELS,
                    dpiX: scale * 96.0,
                    dpiY: scale * 96.0,
                    ..Default::default()
                })?;
            // ClearType needs a solid background, and the overlay is see-through.
            target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let brush = target.CreateSolidColorBrush(&white(1.0), None)?;
            Ok(Self {
                size,
                scale,
                surface,
                text_snaps: Cell::new(true),
                target,
                brush,
            })
        }
    }

    /// Clears the bitmap and runs `draw`. Only draw inside of it.
    pub fn draw(&self, background: &D2D1_COLOR_F, draw: impl FnOnce() -> Result<()>) -> Result<()> {
        let area = RECT {
            left: 0,
            top: 0,
            right: self.size.cx,
            bottom: self.size.cy,
        };
        unsafe {
            self.target.BindDC(self.surface.dc, &area)?;
            self.target.BeginDraw();
            self.target.Clear(Some(background));
            let drawn = draw();
            self.target.EndDraw(None, None)?;
            drawn
        }
    }

    /// Turns hard, stair-stepped edges on or off.
    pub fn set_hard_edges(&self, hard: bool) {
        let mode = if hard {
            D2D1_ANTIALIAS_MODE_ALIASED
        } else {
            D2D1_ANTIALIAS_MODE_PER_PRIMITIVE
        };
        unsafe { self.target.SetAntialiasMode(mode) };
    }

    pub fn fill(&self, area: &Rect, radius: f32, color: &D2D1_COLOR_F) {
        unsafe {
            self.brush.SetColor(color);
            self.fill_with(area, radius, &self.brush);
        }
    }

    fn fill_with(&self, area: &Rect, radius: f32, brush: &ID2D1Brush) {
        unsafe {
            // Hard edges are only exact without the rounded shape.
            if radius > 0.0 {
                self.target
                    .FillRoundedRectangle(&rounded(area, radius), brush);
            } else {
                self.target.FillRectangle(area, brush);
            }
        }
    }

    /// A line of this thickness along the inside of the edge.
    pub fn outline(&self, area: &Rect, radius: f32, thickness: f32, color: &D2D1_COLOR_F) {
        unsafe {
            self.brush.SetColor(color);
            self.outline_with(area, radius, thickness, &self.brush);
        }
    }

    fn outline_with(&self, area: &Rect, radius: f32, thickness: f32, brush: &ID2D1Brush) {
        let half = thickness / 2.0;
        let shape = rounded(&grow(area, -half), (radius - half).max(0.0));
        unsafe {
            self.target
                .DrawRoundedRectangle(&shape, brush, thickness, None);
        }
    }

    pub fn fill_gradient(&self, area: &Rect, radius: f32, gradient: &Gradient) -> Result<()> {
        self.fill_with(area, radius, &self.gradient(gradient)?.cast()?);
        Ok(())
    }

    pub fn outline_gradient(
        &self,
        area: &Rect,
        radius: f32,
        thickness: f32,
        gradient: &Gradient,
    ) -> Result<()> {
        self.outline_with(area, radius, thickness, &self.gradient(gradient)?.cast()?);
        Ok(())
    }

    fn gradient(&self, gradient: &Gradient) -> Result<ID2D1LinearGradientBrush> {
        let stops: Vec<D2D1_GRADIENT_STOP> = gradient
            .stops
            .iter()
            .map(|&(position, color)| D2D1_GRADIENT_STOP { position, color })
            .collect();
        let point = |(x, y): (f32, f32)| Vector2::new(x, y);
        unsafe {
            let stops = self.target.CreateGradientStopCollection(
                &stops,
                D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            )?;
            self.target.CreateLinearGradientBrush(
                &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                    startPoint: point(gradient.from),
                    endPoint: point(gradient.to),
                },
                None,
                &stops,
            )
        }
    }

    pub fn text(
        &self,
        painter: &Painter,
        text: &str,
        font: Font,
        area: &Rect,
        color: &D2D1_COLOR_F,
    ) {
        let Ok(format) = painter.format(font) else {
            return;
        };
        let text: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            self.brush.SetColor(color);
            self.target.DrawText(
                &text,
                &format,
                area,
                &self.brush,
                if self.text_snaps.get() {
                    D2D1_DRAW_TEXT_OPTIONS_NONE
                } else {
                    D2D1_DRAW_TEXT_OPTIONS_NO_SNAP
                },
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }

    /// A brush that paints this picture, with its top left corner at `x` and `y`.
    pub fn picture(
        &self,
        pixels: &[u8],
        size: D2D_SIZE_U,
        (x, y): (f32, f32),
    ) -> Result<ID2D1Brush> {
        unsafe {
            let bitmap = self.target.CreateBitmap(
                size,
                Some(pixels.as_ptr().cast()),
                size.width * 4,
                &D2D1_BITMAP_PROPERTIES {
                    pixelFormat: PIXELS,
                    dpiX: self.scale * 96.0,
                    dpiY: self.scale * 96.0,
                },
            )?;
            let brush = self.target.CreateBitmapBrush(
                &bitmap,
                Some(&D2D1_BITMAP_BRUSH_PROPERTIES {
                    extendModeX: D2D1_EXTEND_MODE_CLAMP,
                    extendModeY: D2D1_EXTEND_MODE_CLAMP,
                    ..Default::default()
                }),
                None,
            )?;
            brush.SetTransform(&Matrix3x2::translation(x, y));
            brush.cast()
        }
    }

    pub fn fill_picture(&self, area: &Rect, radius: f32, picture: &ID2D1Brush) {
        self.fill_with(area, radius, picture);
    }

    /// The real pixels that `area` touches. At least one, even if it is outside.
    pub fn pixels(&self, area: &Rect) -> RECT {
        let left = ((area.left * self.scale).floor() as i32).clamp(0, self.size.cx - 1);
        let top = ((area.top * self.scale).floor() as i32).clamp(0, self.size.cy - 1);
        RECT {
            left,
            top,
            right: ((area.right * self.scale).ceil() as i32).clamp(left + 1, self.size.cx),
            bottom: ((area.bottom * self.scale).ceil() as i32).clamp(top + 1, self.size.cy),
        }
    }

    /// Moves an area to whole pixels, for hard edges.
    pub fn snapped(&self, area: &Rect) -> Rect {
        let snap = |value: f32| (value * self.scale).round() / self.scale;
        rect(
            snap(area.left),
            snap(area.top),
            snap(area.right),
            snap(area.bottom),
        )
    }
}

pub struct Gradient<'a> {
    pub from: (f32, f32),
    pub to: (f32, f32),
    pub stops: &'a [(f32, D2D1_COLOR_F)],
}

/// A see-through bitmap that Windows can put on the screen.
pub struct Surface {
    pub dc: HDC,
    bitmap: HBITMAP,
    /// Belongs to `bitmap`.
    pixels: *mut Pixel,
    count: usize,
}

impl Surface {
    fn new(size: SIZE) -> Result<Self> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size.cx,
                // Negative means the first row is at the top.
                biHeight: -size.cy,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut pixels = std::ptr::null_mut();
        unsafe {
            let bitmap = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut pixels, None, 0)?;
            let dc = CreateCompatibleDC(None);
            SelectObject(dc, bitmap.into());
            Ok(Self {
                dc,
                bitmap,
                pixels: pixels.cast(),
                count: (size.cx * size.cy) as usize,
            })
        }
    }

    pub fn pixels(&mut self) -> &mut [Pixel] {
        unsafe {
            // Direct2D may still be copying its drawing into the bitmap.
            let _ = GdiFlush();
            std::slice::from_raw_parts_mut(self.pixels, self.count)
        }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteDC(self.dc);
            let _ = DeleteObject(self.bitmap.into());
        }
    }
}

const PIXELS: D2D1_PIXEL_FORMAT = D2D1_PIXEL_FORMAT {
    format: DXGI_FORMAT_B8G8R8A8_UNORM,
    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
};

fn rounded(area: &Rect, radius: f32) -> D2D1_ROUNDED_RECT {
    D2D1_ROUNDED_RECT {
        rect: *area,
        radiusX: radius,
        radiusY: radius,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::STYLES;

    /// Windows silently uses another font when a name is wrong.
    #[test]
    fn has_every_font() {
        let painter = Painter::new().unwrap();
        for (name, style) in STYLES {
            let (mut index, mut exists) = (0, windows::core::BOOL(0));
            let family = HSTRING::from(style.look().family);
            unsafe {
                painter
                    .fonts
                    .FindFamilyName(&family, &mut index, &mut exists)
                    .unwrap();
            }
            assert!(exists.as_bool(), "{name} has no font {family:?}");
        }
    }
}
