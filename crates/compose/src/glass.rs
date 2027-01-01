//! A piece of glass: backdrop, tint, rim, shadow and content that all follow one shape.
//!
//! The shape is five numbers in one property set. Springs run on those numbers inside the
//! compositor, and everything else is an expression of them, so no part can lag behind another.
use crate::effect::Effect;
use crate::gfx::Gfx;
use smooth_motion::{Animated, Spring};
use smooth_shapes::color::{Color, Palette};
use smooth_shapes::{rect, Rect};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Foundation::{IReference, PropertyValue, TimeSpan};
use windows::Graphics::Effects::IGraphicsEffectSource;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

pub fn ui_color(c: Color) -> windows::UI::Color {
    let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    windows::UI::Color { A: q(c.a), R: q(c.r), G: q(c.g), B: q(c.b) }
}
pub fn single(v: f32) -> Result<IReference<f32>> {
    PropertyValue::CreateSingle(v)?.cast()
}
pub fn span(d: Duration) -> TimeSpan {
    TimeSpan { Duration: (d.as_nanos() / 100) as i64 }
}

/// How the glass is made; shared by all pieces on one screen.
#[derive(Clone)]
pub enum Backdrop {
    /// What is behind the window, blurred live by the compositor.
    Live,
    /// The wallpaper, blurred once. Placed at the origin of the overlay.
    Wallpaper(CompositionBrush),
    Solid,
}

pub struct GlassStyle {
    pub backdrop: Backdrop,
    pub shadow: CompositionNineGridBrush,
    pub shadow_reach: f32,
}

impl GlassStyle {
    pub fn new(gfx: &Rc<Gfx>, backdrop: Backdrop, scale: f32, strength: f32) -> Result<GlassStyle> {
        let (reach, corner) = ((34.0 * scale).round(), (22.0 * scale).round());
        let inset = reach + corner;
        let n = (inset * 2.0) as u32 + 2;
        let px = shadow_pixels(n, reach, corner, strength);
        let layer = gfx.layer()?;
        layer.paint(n as f32, n as f32, 1.0, |p| p.raw(n, n, &px))?;
        layer.stretch()?;
        let nine = gfx.compositor.CreateNineGridBrush()?;
        nine.SetInsets(inset)?;
        nine.SetSource(layer.brush())?;
        Ok(GlassStyle { backdrop, shadow: nine, shadow_reach: reach })
    }
}

fn shadow_pixels(n: u32, reach: f32, corner: f32, strength: f32) -> Vec<u8> {
    let half = n as f32 / 2.0;
    let edge = half - reach;
    let mut out = Vec::with_capacity((n * n * 4) as usize);
    for y in 0..n {
        for x in 0..n {
            let (px, py) = ((x as f32 + 0.5 - half).abs(), (y as f32 + 0.5 - half).abs());
            let (qx, qy) = (px - edge + corner, py - edge + corner);
            let d = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - corner;
            // A wide soft fall-off plus a tight contact shadow.
            let soft = (1.0 - (d / reach + 0.12).clamp(0.0, 1.0)).powi(3) * 0.62;
            let tight = (1.0 - (d / (reach * 0.22)).clamp(0.0, 1.0)).powi(2) * 0.30;
            let a = ((soft + tight) * strength).clamp(0.0, 1.0);
            out.extend_from_slice(&[0, 0, 0, (a * 255.0).round() as u8]);
        }
    }
    out
}

/// Where a piece of glass is, in physical pixels of its overlay. `ax`/`ay` say which point of it
/// stays put while it grows: `(0.5, 1.0)` is the middle of the bottom edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub rect: Rect,
    pub radius: f32,
}

pub struct Glass {
    gfx: Rc<Gfx>,
    pub root: ContainerVisual,
    props: CompositionPropertySet,
    backdrop: SpriteVisual,
    tint: SpriteVisual,
    shadow: SpriteVisual,
    rim: ShapeVisual,
    /// Clipped to the shape; its origin is the overlay's origin.
    pub content: ContainerVisual,
    /// Not clipped; its origin is the overlay's origin too.
    pub above: ContainerVisual,
    anchor: Cell<(f32, f32)>,
    values: RefCell<[Animated; 5]>,
    visible: Cell<bool>,
    pressed: Cell<bool>,
    lifted: Cell<f32>,
    bare: Cell<bool>,
    veiled: Cell<bool>,
    fade_until: Cell<Option<Instant>>,
    /// Blurs what other glass of the same window shows underneath.
    frost: RefCell<Option<SpriteVisual>>,
    /// What the pointer lights up.
    gleam: RefCell<Option<Gleam>>,
    thread: RefCell<Option<Line>>,
    /// The colours of the glass now and before, and where they are.
    tinted: Cell<[Option<(Color, Color)>; 2]>,
    stops: RefCell<Vec<CompositionColorGradientStop>>,
}

/// How far something is, told by a line around the glass.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Thread {
    /// So much of the way around, 0..=1.
    Far(f32),
    /// A short piece that runs around for as long as it lasts.
    Runs,
}
struct Line {
    visual: ShapeVisual,
    geo: CompositionRoundedRectangleGeometry,
    brush: CompositionColorBrush,
    color: Cell<Color>,
    now: Cell<Option<Thread>>,
}

/// Light on the edge of the glass near the pointer, and a little of it inside.
struct Gleam {
    edge: ShapeVisual,
    ray: CompositionRadialGradientBrush,
    pool: SpriteVisual,
    color: Color,
    reach: f32,
    on: Cell<bool>,
}

const NAMES: [&HSTRING; 5] = [h!("px"), h!("py"), h!("w"), h!("h"), h!("r")];

impl Glass {
    pub fn new(gfx: &Rc<Gfx>, overlay: (f32, f32)) -> Result<Glass> {
        let c = &gfx.compositor;
        let props = c.CreatePropertySet()?;
        for n in NAMES.iter().chain(&[h!("ax"), h!("ay")]) {
            props.InsertScalar(n, 0.0)?;
        }
        let expr = |e: &HSTRING| -> Result<ExpressionAnimation> {
            let x = c.CreateExpressionAnimationWithExpression(e)?;
            x.SetReferenceParameter(h!("g"), &props)?;
            Ok(x)
        };
        const POS: &str = "Vector2(g.px - g.w * g.ax, g.py - g.h * g.ay)";
        let pos2 = expr(&HSTRING::from(POS))?;
        let pos3 = expr(&HSTRING::from("Vector3(g.px - g.w * g.ax, g.py - g.h * g.ay, 0)"))?;
        let size = expr(h!("Vector2(g.w, g.h)"))?;
        let radius = expr(h!("Vector2(Min(g.r, g.h / 2), Min(g.r, g.h / 2))"))?;

        let geo = c.CreateRoundedRectangleGeometry()?;
        geo.StartAnimation(h!("Offset"), &pos2)?;
        geo.StartAnimation(h!("Size"), &size)?;
        geo.StartAnimation(h!("CornerRadius"), &radius)?;

        let root = c.CreateContainerVisual()?;
        let shadow = c.CreateSpriteVisual()?;
        let body = c.CreateContainerVisual()?;
        body.SetSize(Vector2 { X: overlay.0, Y: overlay.1 })?;
        body.SetClip(&c.CreateGeometricClipWithGeometry(&geo)?)?;
        let (backdrop, tint) = (c.CreateSpriteVisual()?, c.CreateSpriteVisual()?);
        for v in [&backdrop, &tint] {
            v.StartAnimation(h!("Offset"), &pos3)?;
            v.StartAnimation(h!("Size"), &size)?;
            body.Children()?.InsertAtTop(v)?;
        }
        let content = c.CreateContainerVisual()?;
        body.Children()?.InsertAtTop(&content)?;
        let above = c.CreateContainerVisual()?;

        let rim = c.CreateShapeVisual()?;
        rim.SetSize(Vector2 { X: overlay.0, Y: overlay.1 })?;
        let line = c.CreateRoundedRectangleGeometry()?;
        line.StartAnimation(h!("Offset"), &expr(h!("Vector2(g.px - g.w * g.ax + 0.5, g.py - g.h * g.ay + 0.5)"))?)?;
        line.StartAnimation(h!("Size"), &expr(h!("Vector2(Max(g.w - 1, 0), Max(g.h - 1, 0))"))?)?;
        line.StartAnimation(h!("CornerRadius"), &expr(h!("Vector2(Min(g.r, g.h / 2) - 0.5, Min(g.r, g.h / 2) - 0.5)"))?)?;
        let shape = c.CreateSpriteShapeWithGeometry(&line)?;
        shape.SetStrokeThickness(1.0)?;
        rim.Shapes()?.Append(&shape)?;

        let kids = root.Children()?;
        kids.InsertAtTop(&shadow)?;
        kids.InsertAtTop(&body)?;
        kids.InsertAtTop(&rim)?;
        kids.InsertAtTop(&above)?;
        root.SetIsVisible(false)?;
        Ok(Glass {
            gfx: gfx.clone(),
            root,
            props,
            backdrop,
            tint,
            shadow,
            rim,
            content,
            above,
            anchor: Cell::new((0.0, 0.0)),
            values: RefCell::new([Animated::new(0.0); 5]),
            visible: Cell::new(false),
            pressed: Cell::new(false),
            lifted: Cell::new(0.0),
            bare: Cell::new(false),
            veiled: Cell::new(false),
            fade_until: Cell::new(None),
            frost: RefCell::new(None),
            gleam: RefCell::new(None),
            thread: RefCell::new(None),
            tinted: Cell::new([None; 2]),
            stops: RefCell::new(vec![]),
        })
    }

    /// For glass that lies on other glass. The live backdrop only knows what is behind the window, so
    /// without this the text underneath would shine through. Call it before `style`.
    pub fn over(&self) -> Result<()> {
        let v = self.gfx.compositor.CreateSpriteVisual()?;
        v.StartAnimation(h!("Offset"), &self.expr(h!("Vector3(g.px - g.w * g.ax, g.py - g.h * g.ay, 0)"))?)?;
        v.StartAnimation(h!("Size"), &self.expr(h!("Vector2(g.w, g.h)"))?)?;
        self.backdrop.Parent()?.Children()?.InsertAbove(&v, &self.backdrop)?;
        self.frost.replace(Some(v));
        Ok(())
    }
    /// A formula in which `g` is the shape.
    fn expr(&self, e: &HSTRING) -> Result<ExpressionAnimation> {
        let x = self.gfx.compositor.CreateExpressionAnimationWithExpression(e)?;
        x.SetReferenceParameter(h!("g"), &self.props)?;
        Ok(x)
    }

    pub fn style(&self, s: &GlassStyle, p: &Palette) -> Result<()> {
        let c = &self.gfx.compositor;
        match &s.backdrop {
            Backdrop::Live => {
                if let Ok(behind) = c.CreateHostBackdropBrush() {
                    // Raw blur washes colours out; put some life back.
                    let src = CompositionEffectSourceParameter::Create(h!("behind"))?;
                    let fx = Effect::saturation(src.cast::<IGraphicsEffectSource>()?, if p.dark { 1.55 } else { 1.35 });
                    let brush = c.CreateEffectFactory(&fx)?.CreateBrush()?;
                    brush.SetSourceParameter(h!("behind"), &behind)?;
                    self.backdrop.SetBrush(&brush)?;
                } else {
                    self.backdrop.SetBrush(&c.CreateColorBrushWithColor(ui_color(p.solid))?)?;
                }
            }
            Backdrop::Wallpaper(b) => self.backdrop.SetBrush(b)?,
            Backdrop::Solid => self.backdrop.SetBrush(&c.CreateColorBrushWithColor(ui_color(p.solid))?)?,
        }
        if let Some(f) = &*self.frost.borrow() {
            let live = matches!(s.backdrop, Backdrop::Live);
            if live {
                let src = CompositionEffectSourceParameter::Create(h!("below"))?;
                let brush = c.CreateEffectFactory(&Effect::blur(src.cast::<IGraphicsEffectSource>()?, s.shadow_reach * 0.6))?.CreateBrush()?;
                brush.SetSourceParameter(h!("below"), &c.CreateBackdropBrush()?)?;
                f.SetBrush(&brush)?;
            }
            f.SetIsVisible(live)?;
        }
        // The wallpaper is drawn as if the sprite were the whole screen.
        let expr = |e: &HSTRING| self.expr(e);
        if let Backdrop::Wallpaper(_) = s.backdrop {
            self.backdrop.StopAnimation(h!("Offset"))?;
            self.backdrop.StopAnimation(h!("Size"))?;
            self.backdrop.SetOffset(Vector3::default())?;
            self.backdrop.SetSize(self.rim.Size()?)?;
        } else {
            self.backdrop.StartAnimation(h!("Offset"), &expr(h!("Vector3(g.px - g.w * g.ax, g.py - g.h * g.ay, 0)"))?)?;
            self.backdrop.StartAnimation(h!("Size"), &expr(h!("Vector2(g.w, g.h)"))?)?;
        }
        let tint = c.CreateLinearGradientBrush()?;
        tint.SetStartPoint(Vector2 { X: 0.0, Y: 0.0 })?;
        tint.SetEndPoint(Vector2 { X: 0.0, Y: 1.0 })?;
        let stops = [(0.0, p.tint.0), (1.0, p.tint.1)].iter().map(|(at, col)| c.CreateColorGradientStopWithOffsetAndColor(*at, ui_color(*col))).collect::<Result<Vec<_>>>()?;
        stops.iter().try_for_each(|s| tint.ColorStops()?.Append(s))?;
        self.stops.replace(stops);
        self.tinted.set([Some(p.tint), self.tinted.get()[0]]);
        self.tint.SetBrush(&tint)?;

        let rim = c.CreateLinearGradientBrush()?;
        rim.SetStartPoint(Vector2 { X: 0.0, Y: 0.0 })?;
        rim.SetEndPoint(Vector2 { X: 0.0, Y: 1.0 })?;
        rim.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(0.0, ui_color(p.rim))?)?;
        rim.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(1.0, ui_color(p.rim.alpha(p.rim.a * 0.3)))?)?;
        self.rim.Shapes()?.GetAt(0)?.cast::<CompositionSpriteShape>()?.SetStrokeBrush(&rim)?;

        self.shadow.SetBrush(&s.shadow)?;
        let r = s.shadow_reach;
        self.shadow.StartAnimation(h!("Offset"), &expr(&HSTRING::from(format!("Vector3(g.px - g.w * g.ax - {r}, g.py - g.h * g.ay - {r} + {}, 0)", (r * 0.18).round())))?)?;
        self.shadow.StartAnimation(h!("Size"), &expr(&HSTRING::from(format!("Vector2(g.w + {}, g.h + {})", r * 2.0, r * 2.0)))?)
    }

    /// After `style`: the colour it had turns into the new one instead of being replaced.
    pub fn melt(&self, after: Duration, time: Duration) -> Result<()> {
        let [Some(new), Some(old)] = self.tinted.get() else { return Ok(()) };
        for (s, (from, to)) in self.stops.borrow().iter().zip([(old.0, new.0), (old.1, new.1)]) {
            let a = self.gfx.compositor.CreateColorKeyFrameAnimation()?;
            a.InsertKeyFrame(0.0, ui_color(from))?;
            a.InsertKeyFrame(1.0, ui_color(to))?;
            a.SetDuration(span(time))?;
            a.SetDelayTime(span(after))?;
            a.SetDelayBehavior(AnimationDelayBehavior::SetInitialValueBeforeDelay)?;
            s.StartAnimation(h!("Color"), &a)?;
        }
        Ok(())
    }
    /// The pointer lights up the glass from there, a point of the overlay; `None` when it is away.
    pub fn gleam(&self, at: Option<(f32, f32)>, color: Color, reach: f32, line: f32, time: Duration) -> Result<()> {
        let at = at.filter(|_| !self.bare.get() && !self.veiled.get());
        let mut slot = self.gleam.borrow_mut();
        let Some((x, y)) = at else {
            if let Some(g) = slot.as_ref().filter(|g| g.on.replace(false)) {
                fade(&g.edge, None, 0.0, time * 2, Duration::ZERO)?;
                fade(&g.pool, None, 0.0, time * 2, Duration::ZERO)?;
            }
            return Ok(());
        };
        if slot.as_ref().is_some_and(|g| g.color != color || g.reach != reach) {
            let g = slot.take().unwrap();
            self.root.Children()?.Remove(&g.edge)?;
            g.pool.Parent()?.Children()?.Remove(&g.pool)?;
        }
        if slot.is_none() {
            let c = &self.gfx.compositor;
            let light = |k: f32| -> Result<CompositionRadialGradientBrush> {
                let b = c.CreateRadialGradientBrush()?;
                for (at, a) in [(0.0, 1.0), (0.3, 0.66), (0.65, 0.2), (1.0, 0.0)] {
                    b.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(at, ui_color(color.alpha(color.a * a * k)))?)?;
                }
                Ok(b)
            };
            let edge = c.CreateShapeVisual()?;
            edge.SetSize(self.rim.Size()?)?;
            edge.SetOpacity(0.0)?;
            let geo = c.CreateRoundedRectangleGeometry()?;
            let i = line / 2.0;
            geo.StartAnimation(h!("Offset"), &self.expr(&HSTRING::from(format!("Vector2(g.px - g.w * g.ax + {i}, g.py - g.h * g.ay + {i})")))?)?;
            geo.StartAnimation(h!("Size"), &self.expr(&HSTRING::from(format!("Vector2(Max(g.w - {line}, 0), Max(g.h - {line}, 0))")))?)?;
            geo.StartAnimation(h!("CornerRadius"), &self.expr(&HSTRING::from(format!("Vector2(Max(Min(g.r, g.h / 2) - {i}, 0), Max(Min(g.r, g.h / 2) - {i}, 0))")))?)?;
            let shape = c.CreateSpriteShapeWithGeometry(&geo)?;
            shape.SetStrokeThickness(line)?;
            let ray = light(1.0)?;
            ray.SetMappingMode(CompositionMappingMode::Absolute)?;
            ray.SetEllipseRadius(Vector2 { X: reach, Y: reach })?;
            shape.SetStrokeBrush(&ray)?;
            edge.Shapes()?.Append(&shape)?;
            self.root.Children()?.InsertAbove(&edge, &self.rim)?;
            let pool = c.CreateSpriteVisual()?;
            pool.SetSize(Vector2 { X: reach * 2.0, Y: reach * 2.0 })?;
            pool.SetBrush(&light(0.13)?)?;
            pool.SetOpacity(0.0)?;
            self.tint.Parent()?.Children()?.InsertAbove(&pool, &self.tint)?;
            *slot = Some(Gleam { edge, ray, pool, color, reach, on: Cell::new(false) });
        }
        let g = slot.as_ref().unwrap();
        g.ray.SetEllipseCenter(Vector2 { X: x, Y: y })?;
        g.pool.SetOffset(Vector3 { X: x - reach, Y: y - reach, Z: 0.0 })?;
        if !g.on.replace(true) {
            fade(&g.edge, None, 1.0, time, Duration::ZERO)?;
            fade(&g.pool, None, 1.0, time, Duration::ZERO)?;
        }
        Ok(())
    }
    /// A line around the glass, `wide` pixels and `inside` its edge; `None` lets it go out.
    pub fn thread(&self, want: Option<Thread>, color: Color, wide: f32, inside: f32, time: Duration) -> Result<()> {
        let mut slot = self.thread.borrow_mut();
        let Some(want) = want else {
            if let Some(l) = &*slot {
                match l.now.replace(None) {
                    // It was as good as there.
                    Some(Thread::Far(v)) if v > 0.9 => {
                        self.trim(&l.geo, 1.0, time)?;
                        fade(&l.visual, None, 0.0, time * 2, time)?;
                    }
                    Some(_) => fade(&l.visual, None, 0.0, time, Duration::ZERO)?,
                    None => {}
                }
            }
            return Ok(());
        };
        let c = &self.gfx.compositor;
        if slot.is_none() {
            let visual = c.CreateShapeVisual()?;
            visual.SetSize(self.rim.Size()?)?;
            visual.SetOpacity(0.0)?;
            let geo = c.CreateRoundedRectangleGeometry()?;
            let i = inside + wide / 2.0;
            geo.StartAnimation(h!("Offset"), &self.expr(&HSTRING::from(format!("Vector2(g.px - g.w * g.ax + {i}, g.py - g.h * g.ay + {i})")))?)?;
            geo.StartAnimation(h!("Size"), &self.expr(&HSTRING::from(format!("Vector2(Max(g.w - {0}, 0), Max(g.h - {0}, 0))", i * 2.0)))?)?;
            geo.StartAnimation(h!("CornerRadius"), &self.expr(&HSTRING::from(format!("Vector2(Max(Min(g.r, g.h / 2) - {i}, 0), Max(Min(g.r, g.h / 2) - {i}, 0))")))?)?;
            let brush = c.CreateColorBrushWithColor(ui_color(color))?;
            let shape = c.CreateSpriteShapeWithGeometry(&geo)?;
            shape.SetStrokeThickness(wide)?;
            shape.SetStrokeStartCap(CompositionStrokeCap::Round)?;
            shape.SetStrokeEndCap(CompositionStrokeCap::Round)?;
            shape.SetStrokeBrush(&brush)?;
            visual.Shapes()?.Append(&shape)?;
            self.root.Children()?.InsertAbove(&visual, &self.rim)?;
            *slot = Some(Line { visual, geo, brush, color: Cell::new(color), now: Cell::new(None) });
        }
        let l = slot.as_ref().unwrap();
        if l.color.replace(color) != color {
            l.brush.SetColor(ui_color(color))?;
        }
        let was = l.now.replace(Some(want));
        if was == Some(want) {
            return Ok(());
        }
        if was.is_none() {
            fade(&l.visual, None, 1.0, time, Duration::ZERO)?;
        }
        match want {
            Thread::Far(v) => {
                if !matches!(was, Some(Thread::Far(_))) {
                    put(&l.geo, h!("TrimOffset"), 0.0)?;
                    put(&l.geo, h!("TrimEnd"), v)?;
                }
                self.trim(&l.geo, v, time)
            }
            Thread::Runs => {
                put(&l.geo, h!("TrimEnd"), if time.is_zero() { 1.0 } else { 0.24 })?;
                if time.is_zero() {
                    return Ok(());
                }
                let a = c.CreateScalarKeyFrameAnimation()?;
                let even = c.CreateLinearEasingFunction()?;
                a.InsertKeyFrame(0.0, 0.0)?;
                a.InsertKeyFrameWithEasingFunction(1.0, 1.0, &even)?;
                a.SetDuration(span(Duration::from_secs(6)))?;
                a.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
                l.geo.StartAnimation(h!("TrimOffset"), &a)
            }
        }
    }
    fn trim(&self, geo: &CompositionRoundedRectangleGeometry, to: f32, time: Duration) -> Result<()> {
        if time.is_zero() {
            return put(geo, h!("TrimEnd"), to);
        }
        let c = &self.gfx.compositor;
        let a = c.CreateScalarKeyFrameAnimation()?;
        a.InsertKeyFrameWithEasingFunction(1.0, to, &ease(c)?)?;
        a.SetDuration(span(time * 2))?;
        geo.StartAnimation(h!("TrimEnd"), &a)
    }
    /// Be there at once in another shape, and turn into its own.
    pub fn grow_from(&self, from: Shape, on: Option<Spring>) -> Result<()> {
        let to = self.target();
        self.show()?;
        self.move_to(from, None)?;
        self.move_to(to, on)
    }

    pub fn resize_overlay(&self, w: f32, h: f32) -> Result<()> {
        let s = Vector2 { X: w, Y: h };
        self.rim.SetSize(s)?;
        self.content.Parent()?.cast::<Visual>()?.SetSize(s)
    }

    /// Tie content of size `w`×`h` to the resting point: while the glass grows from its bottom
    /// edge the content stays on that edge and is only uncovered.
    pub fn pin(&self, v: &ContainerVisual, w: f32, h: f32) -> Result<()> {
        v.SetSize(Vector2 { X: w, Y: h })?;
        let x = self.gfx.compositor.CreateExpressionAnimationWithExpression(&HSTRING::from(format!("Vector3(g.px - {w} * g.ax, g.py - {h} * g.ay, 0)")))?;
        x.SetReferenceParameter(h!("g"), &self.props)?;
        v.StartAnimation(h!("Offset"), &x)
    }

    /// The same, but it stays on the top edge while the glass grows or shrinks.
    pub fn hang(&self, v: &ContainerVisual, w: f32, h: f32) -> Result<()> {
        v.SetSize(Vector2 { X: w, Y: h })?;
        self.tie(v, h!("Offset"), &format!("Vector3(g.px - {w} * g.ax, g.py - g.h * g.ay, 0)"))
    }
    /// Have something follow the shape by a formula in which `g` is that shape.
    pub fn tie(&self, o: &impl Interface, name: &HSTRING, formula: &str) -> Result<()> {
        o.cast::<CompositionObject>()?.StartAnimation(name, &self.expr(&HSTRING::from(formula))?)
    }

    fn numbers(&self, s: Shape) -> [f32; 5] {
        let (ax, ay) = self.anchor.get();
        [s.rect.x + s.rect.w * ax, s.rect.y + s.rect.h * ay, s.rect.w, s.rect.h, s.radius]
    }

    /// Change the resting point without moving anything.
    pub fn set_anchor(&self, ax: f32, ay: f32) -> Result<()> {
        if self.anchor.get() == (ax, ay) {
            return Ok(());
        }
        let now = Instant::now();
        let shape = self.shape(now);
        self.anchor.set((ax, ay));
        self.props.InsertScalar(h!("ax"), ax)?;
        self.props.InsertScalar(h!("ay"), ay)?;
        self.move_to(shape, None)
    }

    /// Head for a shape. `None` jumps there.
    pub fn move_to(&self, s: Shape, spring: Option<Spring>) -> Result<()> {
        let now = Instant::now();
        let target = self.numbers(s);
        let mut vals = self.values.borrow_mut();
        for (i, a) in vals.iter_mut().enumerate() {
            if a.target() == target[i] && (spring.is_some() || a.settled(now)) {
                continue;
            }
            drive(&self.gfx.compositor, &self.props, NAMES[i], a, target[i], spring, now)?;
        }
        Ok(())
    }
    /// Where it is on screen right now.
    pub fn shape(&self, now: Instant) -> Shape {
        let v = self.values.borrow();
        let [px, py, w, h, r] = [0, 1, 2, 3, 4].map(|i| v[i].value(now));
        let (ax, ay) = self.anchor.get();
        Shape { rect: rect(px - w * ax, py - h * ay, w, h), radius: r }
    }
    pub fn target(&self) -> Shape {
        let v = self.values.borrow();
        let [px, py, w, h, r] = [0, 1, 2, 3, 4].map(|i| v[i].target());
        let (ax, ay) = self.anchor.get();
        Shape { rect: rect(px - w * ax, py - h * ay, w, h), radius: r }
    }
    /// How the point moves that everything on the glass is fixed to.
    pub fn path(&self) -> [Animated; 2] {
        let v = self.values.borrow();
        [v[0], v[1]]
    }
    pub fn settled(&self, now: Instant) -> bool {
        self.values.borrow().iter().all(|v| v.settled(now))
    }
    pub fn visible(&self) -> bool {
        self.visible.get()
    }
    pub fn show(&self) -> Result<()> {
        self.visible.set(true);
        self.fade_until.set(None);
        self.root.SetIsVisible(true)?;
        fade(&self.root, None, 1.0, Duration::ZERO, Duration::ZERO)?;
        scale(&self.root, None, 1.0, None, Duration::ZERO)
    }
    pub fn hide(&self) -> Result<()> {
        self.visible.set(false);
        self.fade_until.set(None);
        self.root.SetIsVisible(false)
    }
    /// Give way a little under the finger.
    pub fn press(&self, down: bool, on: Option<Spring>) -> Result<()> {
        if self.pressed.replace(down) == down {
            return Ok(());
        }
        let r = self.target().rect;
        self.root.SetCenterPoint(Vector3 { X: r.cx(), Y: r.cy(), Z: 0.0 })?;
        scale(&self.root, None, if down { 0.955 } else { 1.0 }, on, Duration::ZERO)
    }
    /// Without glass only the content is left, for what lies on another piece of glass.
    pub fn bare(&self, on: bool, time: Duration) -> Result<()> {
        if self.bare.replace(on) == on {
            return Ok(());
        }
        let to = if on || self.veiled.get() { 0.0 } else { 1.0 };
        for v in [&self.backdrop, &self.tint, &self.shadow] {
            fade(v, None, to, time, Duration::ZERO)?;
        }
        fade(&self.rim, None, to, time, Duration::ZERO)
    }
    /// Everything but what lies above: neither glass nor content.
    /// `fresh`: it starts from nothing, wherever it was. The content sets out `after` a while.
    pub fn veil(&self, on: bool, fresh: bool, after: Duration, time: Duration) -> Result<()> {
        if self.veiled.replace(on) == on && !fresh {
            return Ok(());
        }
        let from = fresh.then_some(0.0);
        let to = if on || self.bare.get() { 0.0 } else { 1.0 };
        for v in [&self.backdrop, &self.tint, &self.shadow] {
            fade(v, from, to, time, Duration::ZERO)?;
        }
        fade(&self.rim, from, to, time, Duration::ZERO)?;
        fade(&self.content, from, if on { 0.0 } else { 1.0 }, time, after)
    }
    /// Rise towards the pointer by `dy` pixels; 0 to lie down again.
    pub fn lift(&self, dy: f32, on: Option<Spring>) -> Result<()> {
        if self.lifted.replace(dy) == dy {
            return Ok(());
        }
        go(&self.root, h!("Offset.Y"), None, dy, on, Duration::ZERO)
    }
    /// The point that stays while the glass grows, for expressions about it.
    pub(crate) fn rest(&self, v: &Visual) -> Result<()> {
        let x = self.gfx.compositor.CreateExpressionAnimationWithExpression(h!("Vector3(g.px, g.py, 0)"))?;
        x.SetReferenceParameter(h!("g"), &self.props)?;
        v.StartAnimation(h!("CenterPoint"), &x)
    }
    pub fn anchor(&self) -> (f32, f32) {
        self.anchor.get()
    }
    /// Fade and scale in from the point nearest its owner.
    pub fn pop_in(&self, from: (f32, f32), time: Duration) -> Result<()> {
        self.show()?;
        if time.is_zero() {
            return Ok(());
        }
        self.root.SetCenterPoint(Vector3 { X: from.0, Y: from.1, Z: 0.0 })?;
        fade(&self.root, Some(0.0), 1.0, time, Duration::ZERO)?;
        zoom(&self.root, Some(0.93), 1.0, time)
    }
    pub fn pop_out(&self, time: Duration) -> Result<()> {
        if time.is_zero() || !self.visible() {
            return self.hide();
        }
        self.visible.set(false);
        self.fade_until.set(Some(Instant::now() + time));
        sink(&self.root, time)?;
        zoom(&self.root, None, 0.96, time)
    }
    /// Come from `dy` pixels below its place (above, if negative), whole, as from behind the edge of the screen.
    pub fn slide_in(&self, dy: f32, on: Spring) -> Result<()> {
        self.show()?;
        go(&self.root, h!("Offset.Y"), Some(dy), 0.0, Some(on), Duration::ZERO)
    }
    /// Go back there. It is dropped after `time`, when it should be out of sight.
    pub fn slide_out(&self, dy: f32, on: Spring, time: Duration) -> Result<()> {
        if !self.visible() {
            return self.hide();
        }
        self.visible.set(false);
        self.fade_until.set(Some(Instant::now() + time));
        go(&self.root, h!("Offset.Y"), None, dy, Some(on), Duration::ZERO)
    }
    /// On its way out, but still to be seen.
    pub fn leaving(&self) -> bool {
        self.fade_until.get().is_some()
    }
    /// Finish a `pop_out`. Returns when to call again.
    pub fn tick(&self, now: Instant) -> Result<Option<Instant>> {
        match self.fade_until.get() {
            Some(t) if now >= t => self.hide().map(|_| None),
            other => Ok(other),
        }
    }
}

/// Run one number on a spring in the compositor, starting from where it is and how fast it moves.
pub fn drive(c: &Compositor, props: &CompositionPropertySet, name: &HSTRING, a: &mut Animated, target: f32, spring: Option<Spring>, now: Instant) -> Result<()> {
    let from = a.value(now);
    let v = a.go(now, target, spring);
    match spring {
        Some(s) if !a.settled(now) => {
            let x = c.CreateSpringScalarAnimation()?;
            x.SetDampingRatio(s.zeta)?;
            x.SetPeriod(span(s.period()))?;
            x.SetInitialValue(&single(from)?)?;
            x.SetInitialVelocity(v)?;
            x.SetFinalValue(&single(target)?)?;
            props.StartAnimation(name, &x)
        }
        _ => {
            props.InsertScalar(name, target)?;
            put(props, name, target)
        }
    }
}

/// Goes out evenly: with the curve of `fade` nearly all of it would be gone after the first frame.
fn sink(v: &impl Interface, time: Duration) -> Result<()> {
    let v: Visual = v.cast()?;
    let c = v.Compositor()?;
    let a = c.CreateScalarKeyFrameAnimation()?;
    a.InsertKeyFrameWithEasingFunction(1.0, 0.0, &c.CreateCubicBezierEasingFunction(Vector2 { X: 0.3, Y: 0.2 }, Vector2 { X: 0.6, Y: 1.0 })?)?;
    a.SetDuration(span(time))?;
    v.StartAnimation(h!("Opacity"), &a)
}
pub fn fade(v: &impl Interface, from: Option<f32>, to: f32, time: Duration, delay: Duration) -> Result<()> {
    let v: Visual = v.cast()?;
    if time.is_zero() {
        v.SetOpacity(to)?;
        return put(&v, h!("Opacity"), to);
    }
    let c = v.Compositor()?;
    let a = c.CreateScalarKeyFrameAnimation()?;
    if let Some(f) = from {
        a.InsertKeyFrame(0.0, f)?;
    }
    a.InsertKeyFrameWithEasingFunction(1.0, to, &ease(&c)?)?;
    a.SetDuration(span(time))?;
    if !delay.is_zero() {
        a.SetDelayTime(span(delay))?;
        a.SetDelayBehavior(AnimationDelayBehavior::SetInitialValueBeforeDelay)?;
    }
    v.StartAnimation(h!("Opacity"), &a)
}

/// Both sides of a visual's size, each animated on its own: other movements touch only one of them.
const SIDES: [&HSTRING; 2] = [h!("Scale.X"), h!("Scale.Y")];

pub fn zoom(v: &impl Interface, from: Option<f32>, to: f32, time: Duration) -> Result<()> {
    let v: Visual = v.cast()?;
    let c = v.Compositor()?;
    let a = c.CreateScalarKeyFrameAnimation()?;
    if let Some(f) = from {
        a.InsertKeyFrame(0.0, f)?;
    }
    a.InsertKeyFrameWithEasingFunction(1.0, to, &ease(&c)?)?;
    a.SetDuration(span(time.max(Duration::from_millis(1))))?;
    SIDES.iter().try_for_each(|n| v.StartAnimation(n, &a))
}

/// Set one number of something that may be moving, at once. An animation surely takes the place of
/// the one before. A value set after stopping that one can get lost, because the compositor skips
/// what it believes to be there already and does not know where the animation has got to.
pub fn put(o: &impl Interface, name: &HSTRING, v: f32) -> Result<()> {
    let o: CompositionObject = o.cast()?;
    let a = o.Compositor()?.CreateScalarKeyFrameAnimation()?;
    a.InsertKeyFrame(0.0, v)?;
    a.InsertKeyFrame(1.0, v)?;
    a.SetDuration(span(Duration::from_millis(1)))?;
    o.StartAnimation(name, &a)
}

/// Send one number of something to a value: on a spring that starts from where it is, as fast as it
/// moves, or from `from`; without a spring at once. It sets out `after` a while.
pub fn go(o: &impl Interface, name: &HSTRING, from: Option<f32>, to: f32, on: Option<Spring>, after: Duration) -> Result<()> {
    let o: CompositionObject = o.cast()?;
    let c = o.Compositor()?;
    // A spring without a way to go would not even start, and leave everything as it is.
    let Some(s) = on.filter(|_| from != Some(to)) else {
        return put(&o, name, to);
    };
    let a = c.CreateSpringScalarAnimation()?;
    a.SetDampingRatio(s.zeta)?;
    a.SetPeriod(span(s.period()))?;
    a.SetFinalValue(&single(to)?)?;
    if let Some(f) = from {
        a.SetInitialValue(&single(f)?)?;
    }
    if !after.is_zero() {
        a.SetDelayTime(span(after))?;
        a.SetDelayBehavior(AnimationDelayBehavior::SetInitialValueBeforeDelay)?;
    }
    o.StartAnimation(name, &a)
}
pub fn scale(v: &impl Interface, from: Option<f32>, to: f32, on: Option<Spring>, after: Duration) -> Result<()> {
    SIDES.iter().try_for_each(|n| go(v, n, from, to, on, after))
}

/// Quick start, long soft landing.
pub fn ease(c: &Compositor) -> Result<CubicBezierEasingFunction> {
    c.CreateCubicBezierEasingFunction(Vector2 { X: 0.16, Y: 1.0 }, Vector2 { X: 0.3, Y: 1.0 })
}
