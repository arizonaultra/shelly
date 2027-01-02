//! Devices shared by the whole process, and surfaces to paint on.
use crate::effect::Effect;
use crate::glass::span;
use crate::painter::{Painter, Shared};
use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Arc;
use std::time::Duration;
use windows::core::*;
use windows::Foundation::{Size, TypedEventHandler};
use windows::Graphics::DirectX::{DirectXAlphaMode, DirectXPixelFormat};
use windows::Win32::Foundation::{HMODULE, POINT};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::System::WinRT::Composition::*;
use windows::UI::Composition::*;
use windows_numerics::{Matrix3x2, Vector2};

pub struct Gfx {
    card: bool,
    pub compositor: Compositor,
    pub factory: ID2D1Factory1,
    device: RefCell<ID2D1Device>,
    d3d: RefCell<ID3D11Device>,
    surfaces: CompositionGraphicsDevice,
    pub shared: Rc<Shared>,
    /// Bumped when the graphics device is replaced; every surface must be painted again.
    generation: Cell<u64>,
    /// One picture turning into another, as it is and behind a mask.
    blends: [OnceCell<CompositionEffectFactory>; 2],
}

/// Painting happens on the processor: a page is a few milliseconds of work, once, and every
/// movement after that belongs to the system compositor. A device on the graphics card paints no
/// faster and costs some 80 MB of driver memory, a dozen threads, and on laptops an awake card.
/// `card`: where whole lists are painted anew in every frame, it takes a seventh of the processor's time.
fn d3d_device(card: bool) -> Result<ID3D11Device> {
    unsafe {
        let mut dev = None;
        let mut last = Error::empty();
        for kind in if card { [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP] } else { [D3D_DRIVER_TYPE_WARP, D3D_DRIVER_TYPE_HARDWARE] } {
            match D3D11CreateDevice(None, kind, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut dev), None, None) {
                Ok(()) => break,
                Err(e) => last = e,
            }
        }
        dev.ok_or(last)
    }
}

impl Gfx {
    /// The calling thread needs a dispatcher queue.
    pub fn new(card: bool) -> Result<Rc<Gfx>> {
        unsafe {
            let compositor = Compositor::new()?;
            let factory: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let d3d = d3d_device(card)?;
            let device = factory.CreateDevice(&d3d.cast::<IDXGIDevice>()?)?;
            let surfaces = compositor.cast::<ICompositorInterop>()?.CreateGraphicsDevice(&device)?;
            Ok(Rc::new(Gfx {
                card,
                compositor,
                shared: Rc::new(Shared::new(&factory)?),
                factory,
                device: RefCell::new(device),
                d3d: RefCell::new(d3d),
                surfaces,
                generation: Cell::new(1),
                blends: Default::default(),
            }))
        }
    }
    /// Only what is needed to measure text.
    pub fn fonts() -> Result<Shared> {
        unsafe { Shared::new(&D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?) }
    }
    pub fn generation(&self) -> u64 {
        self.generation.get()
    }
    /// Call when the display changes or painting fails. Returns true when everything must be repainted.
    pub fn recover(&self) -> bool {
        unsafe {
            if self.d3d.borrow().GetDeviceRemovedReason().is_ok() {
                return false;
            }
            let made = (|| -> Result<()> {
                let d3d = d3d_device(self.card)?;
                let device = self.factory.CreateDevice(&d3d.cast::<IDXGIDevice>()?)?;
                self.surfaces.cast::<ICompositionGraphicsDeviceInterop>()?.SetRenderingDevice(&device)?;
                *self.d3d.borrow_mut() = d3d;
                *self.device.borrow_mut() = device;
                Ok(())
            })();
            if made.is_ok() {
                self.generation.set(self.generation.get() + 1);
            }
            made.is_ok()
        }
    }
    /// Give back memory kept for speed; called when nothing is open.
    pub fn trim(&self) {
        unsafe {
            self.device.borrow().ClearResources(0);
            if let Ok(d) = self.d3d.borrow().cast::<IDXGIDevice3>() {
                d.Trim();
            }
        }
    }
    fn blend(&self, masked: bool) -> Result<CompositionEffectBrush> {
        let slot = &self.blends[masked as usize];
        if slot.get().is_none() {
            let from = |n: &HSTRING| CompositionEffectSourceParameter::Create(n)?.cast();
            let mut e = Effect::blend(from(h!("old"))?, from(h!("new"))?);
            if masked {
                e = Effect::masked(e.cast()?, from(h!("mask"))?);
            }
            let props = windows_collections::IIterable::<HSTRING>::from(vec![HSTRING::from("Mix.Weight")]);
            let _ = slot.set(self.compositor.CreateEffectFactoryWithProperties(&e, &props)?);
        }
        slot.get().unwrap().CreateBrush()
    }
    pub fn layer(self: &Rc<Self>) -> Result<Layer> {
        Ok(Layer {
            visual: self.compositor.CreateSpriteVisual()?,
            brush: self.compositor.CreateSurfaceBrush()?,
            gfx: self.clone(),
            surface: RefCell::new(None),
            size: Cell::new((0, 0)),
            painted: Cell::new(0),
            blending: Default::default(),
            home: Default::default(),
        })
    }
    /// Paint into memory instead of on screen. Pixels are premultiplied BGRA.
    pub fn offscreen(&self, w: u32, h: u32, scale: f32, draw: impl FnOnce(&mut Painter)) -> Result<Vec<u8>> {
        unsafe {
            let dc = self.device.borrow().CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            let format = D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED };
            let mut props = D2D1_BITMAP_PROPERTIES1 { pixelFormat: format, dpiX: 96.0, dpiY: 96.0, bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET, ..Default::default() };
            let size = D2D_SIZE_U { width: w, height: h };
            let target = dc.CreateBitmap(size, None, 0, &props)?;
            props.bitmapOptions = D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW;
            let read = dc.CreateBitmap(size, None, 0, &props)?;
            dc.SetTarget(&target);
            dc.BeginDraw();
            dc.Clear(None);
            let base = Matrix3x2 { M11: scale, M12: 0.0, M21: 0.0, M22: scale, M31: 0.0, M32: 0.0 };
            draw(&mut Painter::new(&dc, self, base, scale, (w as f32 / scale, h as f32 / scale)));
            dc.EndDraw(None, None)?;
            read.CopyFromBitmap(None, &target, None)?;
            let m = read.Map(D2D1_MAP_OPTIONS_READ)?;
            let mut out = Vec::with_capacity((w * h * 4) as usize);
            for y in 0..h as usize {
                out.extend_from_slice(std::slice::from_raw_parts(m.bits.add(y * m.pitch as usize), w as usize * 4));
            }
            read.Unmap()?;
            Ok(out)
        }
    }
}

/// A piece of painted content: one visual, one surface.
pub struct Layer {
    pub visual: SpriteVisual,
    brush: CompositionSurfaceBrush,
    gfx: Rc<Gfx>,
    surface: RefCell<Option<CompositionDrawingSurface>>,
    size: Cell<(i32, i32)>,
    painted: Cell<u64>,
    blending: Arc<AtomicBool>,
    home: RefCell<Option<CompositionMaskBrush>>,
}

impl Layer {
    /// Paint something else in the same place: what was there turns into it. While that is still going on
    /// it is simply painted, so whoever is fast never waits.
    pub fn repaint(&self, w: f32, h: f32, scale: f32, time: Duration, draw: impl FnOnce(&mut Painter)) -> Result<()> {
        if time.is_zero() || self.blending.load(Relaxed) || self.stale() {
            return self.paint(w, h, scale, draw);
        }
        let old = self.surface.borrow_mut().take();
        let done = self.paint(w, h, scale, draw);
        if let Some(old) = old.filter(|_| done.is_ok()) {
            // Without it the new one is just there.
            let _ = self.turn(&old, time);
        }
        done
    }
    fn turn(&self, old: &CompositionDrawingSurface, time: Duration) -> Result<()> {
        let c = &self.gfx.compositor;
        let was = c.CreateSurfaceBrushWithSurface(old)?;
        was.SetStretch(self.brush.Stretch()?)?;
        was.SetHorizontalAlignmentRatio(0.0)?;
        was.SetVerticalAlignmentRatio(0.0)?;
        let home = self.home.borrow().clone();
        let b = self.gfx.blend(home.is_some())?;
        b.SetSourceParameter(h!("old"), &was)?;
        b.SetSourceParameter(h!("new"), &self.brush)?;
        let home: CompositionBrush = match home {
            Some(m) => {
                b.SetSourceParameter(h!("mask"), &m.Mask()?)?;
                m.cast()?
            }
            None => self.brush.cast()?,
        };
        self.visual.SetBrush(&b)?;
        let a = c.CreateScalarKeyFrameAnimation()?;
        a.InsertKeyFrame(0.0, 1.0)?;
        a.InsertKeyFrameWithEasingFunction(1.0, 0.0, &c.CreateCubicBezierEasingFunction(Vector2 { X: 0.3, Y: 0.2 }, Vector2 { X: 0.4, Y: 1.0 })?)?;
        a.SetDuration(span(time))?;
        let batch = c.CreateScopedBatch(CompositionBatchTypes::Animation)?;
        b.Properties()?.StartAnimation(h!("Mix.Weight"), &a)?;
        batch.End()?;
        self.blending.store(true, Relaxed);
        let (busy, visual, b) = (self.blending.clone(), self.visual.clone(), b.cast::<CompositionBrush>()?);
        batch.Completed(&TypedEventHandler::new(move |_, _| {
            busy.store(false, Relaxed);
            // It may wear another one by now.
            if visual.Brush().is_ok_and(|x| x == b) {
                visual.SetBrush(&home)?;
            }
            Ok(())
        }))?;
        Ok(())
    }
    /// What is painted here now, for others to show as well.
    pub fn picture(&self) -> Option<CompositionSurfaceBrush> {
        let s = self.surface.borrow();
        let b = self.gfx.compositor.CreateSurfaceBrushWithSurface(s.as_ref()?).ok()?;
        b.SetStretch(CompositionStretch::None).ok()?;
        b.SetHorizontalAlignmentRatio(0.0).ok()?;
        b.SetVerticalAlignmentRatio(0.0).ok()?;
        Some(b)
    }
    /// The same, and what is painted here next leaves it as it is.
    pub fn lend(&self) -> Option<CompositionSurfaceBrush> {
        let b = self.picture();
        self.surface.borrow_mut().take();
        b
    }
    /// Have what another one shows, which is not needed any more.
    pub fn inherit(&self, from: &Layer) -> Result<()> {
        if let Some(s) = from.surface.borrow_mut().take() {
            self.brush.SetSurface(&s)?;
            self.brush.SetStretch(CompositionStretch::None)?;
            self.brush.SetHorizontalAlignmentRatio(0.0)?;
            self.brush.SetVerticalAlignmentRatio(0.0)?;
            self.visual.SetBrush(&self.brush)?;
            *self.surface.borrow_mut() = Some(s);
            self.size.set(from.size.get());
            self.painted.set(from.painted.get());
        }
        Ok(())
    }
    /// Wear a mask, with this as what is behind it.
    pub fn mask(&self, m: &CompositionMaskBrush) -> Result<()> {
        m.SetSource(&self.brush)?;
        *self.home.borrow_mut() = Some(m.clone());
        self.visual.SetBrush(m)
    }
    /// Paint `w`×`h` DIPs at `scale`. The surface is reused while the size stays the same.
    pub fn paint(&self, w: f32, h: f32, scale: f32, draw: impl FnOnce(&mut Painter)) -> Result<()> {
        let px = ((w * scale).ceil().max(1.0) as i32, (h * scale).ceil().max(1.0) as i32);
        unsafe {
            let mut slot = self.surface.borrow_mut();
            if slot.is_none() {
                let s = self.gfx.surfaces.CreateDrawingSurface(Size { Width: px.0 as f32, Height: px.1 as f32 }, DirectXPixelFormat::B8G8R8A8UIntNormalized, DirectXAlphaMode::Premultiplied)?;
                self.brush.SetSurface(&s)?;
                self.brush.SetStretch(CompositionStretch::None)?;
                self.brush.SetHorizontalAlignmentRatio(0.0)?;
                self.brush.SetVerticalAlignmentRatio(0.0)?;
                if self.home.borrow().is_none() {
                    self.visual.SetBrush(&self.brush)?;
                }
                *slot = Some(s);
                self.size.set(px);
            }
            let interop: ICompositionDrawingSurfaceInterop = slot.as_ref().unwrap().cast()?;
            if self.size.get() != px {
                interop.Resize(windows::Win32::Foundation::SIZE { cx: px.0, cy: px.1 })?;
                self.size.set(px);
            }
            self.visual.SetSize(Vector2 { X: px.0 as f32, Y: px.1 as f32 })?;
            let mut at = POINT::default();
            let dc: ID2D1DeviceContext = interop.BeginDraw(None, &mut at)?;
            dc.SetDpi(96.0, 96.0);
            let base = Matrix3x2 { M11: scale, M12: 0.0, M21: 0.0, M22: scale, M31: at.x as f32, M32: at.y as f32 };
            dc.SetTransform(&base);
            dc.Clear(None);
            draw(&mut Painter::new(&dc, &self.gfx, base, scale, (w, h)));
            interop.EndDraw()?;
            self.painted.set(self.gfx.generation());
            Ok(())
        }
    }
    /// Pixels that scale with the visual, for things that get magnified.
    pub fn stretch(&self) -> Result<()> {
        self.brush.SetStretch(CompositionStretch::Fill)
    }
    /// The device was replaced since this was painted.
    pub fn stale(&self) -> bool {
        self.painted.get() != self.gfx.generation()
    }
    pub fn brush(&self) -> &CompositionSurfaceBrush {
        &self.brush
    }
}
