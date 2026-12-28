//! Something to draw on in memory, for the plain windows that lie over the whole screen or hold a
//! pinned picture. They live on threads of their own and need none of the compositor.
use smooth_core::color::Color;
use smooth_core::Rect;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;

/// How words look.
#[derive(Clone, Copy)]
pub struct Ink {
    pub size: f32,
    pub weight: u16,
    pub color: Color,
    pub center: bool,
}

pub struct Canvas {
    pub dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
    pub w: i32,
    pub h: i32,
    pub on: ID2D1DCRenderTarget,
    fonts: IDWriteFactory,
}
impl Canvas {
    pub fn new(w: i32, h: i32) -> Result<Canvas> {
        unsafe {
            let head = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() };
            let mut bits = std::ptr::null_mut();
            let bmp = CreateDIBSection(None, &BITMAPINFO { bmiHeader: head, ..Default::default() }, DIB_RGB_COLORS, &mut bits, None, 0)?;
            let dc = CreateCompatibleDC(None);
            let old = SelectObject(dc, bmp.into());
            let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let on = factory.CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                dpiX: 96.0,
                dpiY: 96.0,
                ..Default::default()
            })?;
            on.BindDC(dc, &RECT { left: 0, top: 0, right: w, bottom: h })?;
            on.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            Ok(Canvas { dc, bmp, old, bits: bits as *mut u8, w, h, on, fonts: DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)? })
        }
    }
    /// Premultiplied BGRA, the top row first.
    pub fn bytes(&mut self) -> &mut [u8] {
        unsafe {
            let _ = GdiFlush();
            std::slice::from_raw_parts_mut(self.bits, (self.w * self.h * 4) as usize)
        }
    }
    pub fn draw(&self, f: impl FnOnce(&Canvas) -> Result<()>) -> Result<()> {
        unsafe {
            self.on.BeginDraw();
            let r = f(self);
            self.on.EndDraw(None, None)?;
            r
        }
    }
    fn brush(&self, c: Color) -> Result<ID2D1SolidColorBrush> {
        unsafe { self.on.CreateSolidColorBrush(&D2D1_COLOR_F { r: c.r, g: c.g, b: c.b, a: c.a }, None) }
    }
    pub fn fill(&self, r: Rect, radius: f32, c: Color) -> Result<()> {
        unsafe { self.on.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: edges(r), radiusX: radius, radiusY: radius }, &self.brush(c)?) };
        Ok(())
    }
    pub fn stroke(&self, r: Rect, radius: f32, width: f32, c: Color) -> Result<()> {
        unsafe { self.on.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: edges(r), radiusX: radius, radiusY: radius }, &self.brush(c)?, width, None) };
        Ok(())
    }
    /// The mark of the app.
    pub fn mark(&self, r: Rect, accent: Color) -> Result<()> {
        use smooth_core::color::{arcs, trio, RING};
        unsafe {
            let f = self.on.GetFactory()?;
            let round = D2D1_STROKE_STYLE_PROPERTIES { startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, ..Default::default() };
            let style = f.CreateStrokeStyle(&round, None)?;
            let q = r.h * RING.0;
            let at = |t: f32| {
                let (s, c) = (t * std::f32::consts::TAU).sin_cos();
                windows_numerics::Vector2 { X: r.cx() + q * s, Y: r.cy() - q * c }
            };
            for ((from, to), col) in arcs().into_iter().zip(trio(accent)) {
                let g = f.CreatePathGeometry()?;
                let s = g.Open()?;
                s.BeginFigure(at(from), D2D1_FIGURE_BEGIN_HOLLOW);
                s.AddArc(&D2D1_ARC_SEGMENT {
                    point: at(to),
                    size: D2D_SIZE_F { width: q, height: q },
                    rotationAngle: 0.0,
                    sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                    arcSize: D2D1_ARC_SIZE_SMALL,
                });
                s.EndFigure(D2D1_FIGURE_END_OPEN);
                s.Close()?;
                self.on.DrawGeometry(&g, &self.brush(col)?, r.h * RING.1, &style);
            }
        }
        Ok(())
    }
    /// Words on a dark pill around the point `x`, `y`, kept on `within`. Returns its place.
    pub fn label(&self, s: &str, (x, y): (f32, f32), size: f32, within: Rect) -> Result<Rect> {
        unsafe {
            let f = self.fonts.CreateTextFormat(w!("Segoe UI"), None, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!(""))?;
            let t: Vec<u16> = s.encode_utf16().collect();
            let l = self.fonts.CreateTextLayout(&t, &f, 4000.0, 200.0)?;
            let mut m = DWRITE_TEXT_METRICS::default();
            l.GetMetrics(&mut m)?;
            let (w, h) = (m.width + size * 1.6, m.height + size * 0.8);
            let r = smooth_core::rect(
                (x - w / 2.0).clamp(within.x + 4.0, (within.right() - w - 4.0).max(within.x + 4.0)),
                (y - h / 2.0).clamp(within.y + 4.0, (within.bottom() - h - 4.0).max(within.y + 4.0)),
                w,
                h,
            );
            self.fill(r, h / 2.0, smooth_core::color::rgb(0x16161a).alpha(0.94))?;
            self.stroke(r, h / 2.0, 1.0, Color::WHITE.alpha(0.16))?;
            self.on.DrawTextLayout(windows_numerics::Vector2 { X: r.x + size * 0.8, Y: r.y + size * 0.4 }, &l, &self.brush(Color::WHITE)?, D2D1_DRAW_TEXT_OPTIONS_NONE);
            Ok(r)
        }
    }
    fn layout(&self, s: &str, i: Ink) -> Result<IDWriteTextLayout> {
        unsafe {
            let face = if i.size > 60.0 { w!("Segoe UI Variable Display") } else { w!("Segoe UI") };
            let f = self.fonts.CreateTextFormat(face, None, DWRITE_FONT_WEIGHT(i.weight as i32), DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, i.size, w!(""))?;
            f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            f.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() }, &self.fonts.CreateEllipsisTrimmingSign(&f)?)?;
            f.SetTextAlignment(if i.center { DWRITE_TEXT_ALIGNMENT_CENTER } else { DWRITE_TEXT_ALIGNMENT_LEADING })?;
            f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            self.fonts.CreateTextLayout(&s.encode_utf16().collect::<Vec<_>>(), &f, 9000.0, 900.0)
        }
    }
    pub fn width(&self, s: &str, i: Ink) -> Result<f32> {
        unsafe {
            let mut m = DWRITE_TEXT_METRICS::default();
            self.layout(s, i)?.GetMetrics(&mut m)?;
            Ok(m.width.ceil())
        }
    }
    /// One line in the middle of the height of `r`; what does not fit is cut off.
    pub fn words(&self, s: &str, r: Rect, i: Ink) -> Result<()> {
        unsafe {
            let l = self.layout(s, i)?;
            l.SetMaxWidth(r.w)?;
            l.SetMaxHeight(r.h)?;
            self.on.DrawTextLayout(windows_numerics::Vector2 { X: r.x, Y: r.y }, &l, &self.brush(i.color)?, D2D1_DRAW_TEXT_OPTIONS_CLIP);
            Ok(())
        }
    }
    pub fn bitmap(&self, p: &smooth_platform::image::Pixels) -> Result<ID2D1Bitmap> {
        unsafe {
            let props = D2D1_BITMAP_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0 };
            self.on.CreateBitmap(D2D_SIZE_U { width: p.w, height: p.h }, Some(p.bgra.as_ptr() as _), p.w * 4, &props)
        }
    }
}
pub fn edges(r: Rect) -> D2D_RECT_F {
    D2D_RECT_F { left: r.x, top: r.y, right: r.right(), bottom: r.bottom() }
}
impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bmp.into());
            let _ = DeleteDC(self.dc);
        }
    }
}
