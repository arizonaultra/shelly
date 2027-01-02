//! What makes the bar feel alive: coming out from under the pointer, icons that give way and hop,
//! light spreading from a click. All of it runs in the compositor. Sizes are physical pixels.
use crate::glass::Shape;
use crate::glass::{fade, go, scale, single, span, ui_color, Glass};
use crate::parts::glide;
use crate::{Bitmap, Gfx, Layer, Painter};
use smooth_motion::Spring;
use smooth_shapes::color::Color;
use smooth_shapes::Rect;
use std::cell::Cell;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

/// How far something is from its place, and how large.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Away {
    pub x: f32,
    pub y: f32,
    pub scale: f32,
}

/// Takes a piece of glass over the edge of the screen and back. What the glass does by itself
/// happens inside, so neither has to know about the other.
pub struct Carrier {
    pub visual: ContainerVisual,
    /// From when on nothing of it can be seen.
    gone: Cell<Option<Instant>>,
}

impl Carrier {
    pub fn new(gfx: &Gfx, glass: &Glass) -> Result<Carrier> {
        let visual = gfx.compositor.CreateContainerVisual()?;
        visual.Children()?.InsertAtTop(&glass.root)?;
        glass.rest(&visual.cast()?)?;
        Ok(Carrier { visual, gone: Cell::new(None) })
    }
    /// Out of sight, at once.
    pub fn stow(&self) -> Result<()> {
        self.gone.set(Some(Instant::now()));
        fade(&self.visual, None, 0.0, Duration::ZERO, Duration::ZERO)
    }
    /// Come from there to where it belongs. If it has not quite left yet, it just turns around.
    pub fn enter(&self, from: Away, on: Option<Spring>, after: Duration, time: Duration) -> Result<()> {
        let hidden = self.gone.take().is_some_and(|t| Instant::now() >= t);
        let start = |v| hidden.then_some(v);
        let after = if hidden { after } else { Duration::ZERO };
        go(&self.visual, h!("Offset.X"), start(from.x), 0.0, on, after)?;
        go(&self.visual, h!("Offset.Y"), start(from.y), 0.0, on, after)?;
        scale(&self.visual, start(from.scale), 1.0, on, after)?;
        fade(&self.visual, start(0.0), 1.0, time, after)
    }
    /// Be here at once, for what moves by itself inside. Says whether nothing of it could be seen.
    pub fn stand(&self) -> Result<bool> {
        let hidden = self.gone.take().is_some_and(|t| Instant::now() >= t);
        self.appear(Duration::ZERO, Duration::ZERO)?;
        Ok(hidden)
    }
    /// Show up in its place after a while.
    pub fn appear(&self, after: Duration, time: Duration) -> Result<()> {
        self.gone.set(None);
        go(&self.visual, h!("Offset.X"), None, 0.0, None, Duration::ZERO)?;
        go(&self.visual, h!("Offset.Y"), None, 0.0, None, Duration::ZERO)?;
        scale(&self.visual, None, 1.0, None, Duration::ZERO)?;
        fade(&self.visual, (!time.is_zero()).then_some(0.0), 1.0, time, after)
    }
    /// Go there and disappear.
    pub fn leave(&self, to: Away, on: Option<Spring>, after: Duration, time: Duration) -> Result<()> {
        self.gone.set(Some(Instant::now() + after + time));
        go(&self.visual, h!("Offset.X"), None, to.x, on, after)?;
        go(&self.visual, h!("Offset.Y"), None, to.y, on, after)?;
        scale(&self.visual, None, to.scale, on, after)?;
        fade(&self.visual, None, 0.0, time, after)
    }
}

/// Leave the ground and land again, `up` pixels high, squashed a little on both occasions.
/// The centre point of the visual is where it stands.
pub fn hop(v: &Visual, up: f32, time: Duration) -> Result<()> {
    if time.is_zero() {
        return Ok(());
    }
    let c = v.Compositor()?;
    let rise = c.CreateCubicBezierEasingFunction(Vector2 { X: 0.2, Y: 0.75 }, Vector2 { X: 0.45, Y: 1.0 })?;
    let fall = c.CreateCubicBezierEasingFunction(Vector2 { X: 0.55, Y: 0.0 }, Vector2 { X: 0.8, Y: 0.25 })?;
    let move_through = |name: &HSTRING, keys: &[(f32, f32, &CubicBezierEasingFunction)]| -> Result<()> {
        let a = c.CreateScalarKeyFrameAnimation()?;
        for (t, x, e) in keys {
            a.InsertKeyFrameWithEasingFunction(*t, *x, *e)?;
        }
        a.SetDuration(span(time))?;
        v.StartAnimation(name, &a)
    };
    move_through(h!("Offset.Y"), &[(0.08, 0.0, &fall), (0.36, -up, &rise), (0.64, 0.0, &fall), (0.80, -up * 0.16, &rise), (1.0, 0.0, &fall)])?;
    move_through(h!("Scale.X"), &[(0.08, 1.08, &fall), (0.24, 0.95, &rise), (0.60, 0.98, &fall), (0.70, 1.10, &rise), (1.0, 1.0, &rise)])?;
    move_through(h!("Scale.Y"), &[(0.08, 0.88, &fall), (0.24, 1.07, &rise), (0.60, 1.02, &fall), (0.70, 0.88, &rise), (1.0, 1.0, &rise)])
}
/// Turn once more, to `to` degrees: quick at first, then it runs out.
pub fn spin(v: &Visual, to: f32, time: Duration) -> Result<()> {
    let c = v.Compositor()?;
    let ease = c.CreateCubicBezierEasingFunction(Vector2 { X: 0.22, Y: 0.75 }, Vector2 { X: 0.2, Y: 1.0 })?;
    let a = c.CreateScalarKeyFrameAnimation()?;
    a.InsertKeyFrameWithEasingFunction(1.0, to, &ease)?;
    a.SetDuration(span(time))?;
    v.StartAnimation(h!("RotationAngleInDegrees"), &a)
}
/// Light around a picture, in the shape of what is painted on it. `k` is the scale of the screen.
pub struct Halo {
    shadow: DropShadow,
}
impl Halo {
    /// At rest, and while what it belongs to is open.
    const REST: f32 = 0.5;
    const LIT: f32 = 1.0;
    pub fn new(l: &Layer, col: Color, k: f32) -> Result<Halo> {
        let shadow = l.visual.Compositor()?.CreateDropShadow()?;
        shadow.SetMask(l.brush())?;
        shadow.SetColor(ui_color(col))?;
        shadow.SetBlurRadius(9.0 * k)?;
        shadow.SetOpacity(Self::REST)?;
        l.visual.SetShadow(&shadow)?;
        Ok(Halo { shadow })
    }
    pub fn color(&self, col: Color) -> Result<()> {
        self.shadow.SetColor(ui_color(col))
    }
    pub fn light(&self, on: bool, time: Duration) -> Result<()> {
        let to = if on { Self::LIT } else { Self::REST };
        if time.is_zero() {
            return self.shadow.SetOpacity(to);
        }
        let a = self.shadow.Compositor()?.CreateScalarKeyFrameAnimation()?;
        a.InsertKeyFrame(1.0, to)?;
        a.SetDuration(span(time))?;
        self.shadow.StartAnimation(h!("Opacity"), &a)
    }
}
/// Sink by about `down` pixels and come back up: what it stands for went away.
pub fn dip(v: &Visual, down: f32, on: Option<Spring>) -> Result<()> {
    let Some(s) = on else { return Ok(()) };
    let a = v.Compositor()?.CreateSpringScalarAnimation()?;
    a.SetDampingRatio(s.zeta)?;
    a.SetPeriod(span(s.period()))?;
    a.SetFinalValue(&single(0.0)?)?;
    a.SetInitialVelocity(down * s.omega * 1.7)?;
    v.StartAnimation(h!("Offset.Y"), &a)?;
    scale(v, None, 1.0, on, Duration::ZERO)
}

/// Round light, fading towards its rim.
fn light(c: &Compositor, col: Color) -> Result<CompositionRadialGradientBrush> {
    let b = c.CreateRadialGradientBrush()?;
    for (at, k) in [(0.0, 1.0), (0.35, 0.62), (0.7, 0.18), (1.0, 0.0)] {
        b.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(at, ui_color(col.alpha(col.a * k)))?)?;
    }
    Ok(b)
}

/// Whether the screen mixes colours in linear light, see `linear_light` of the platform.
pub static LINEAR: AtomicBool = AtomicBool::new(false);

/// Light that lies on a piece of glass, around something. It fills its rectangle with an ellipse.
/// Painted and not a gradient of the compositor: that one has corners where its stops are, and so
/// few shades in the dark that its steps can be counted.
pub struct Glow {
    linear: bool,
    pub visual: SpriteVisual,
    pub color: Color,
    pub at: Shape,
    layer: Layer,
}
impl Glow {
    pub fn new(gfx: &Rc<Gfx>, color: Color, at: Shape, time: Duration) -> Result<Glow> {
        let (w, h) = (at.rect.w.max(1.0) as u32, at.rect.h.max(1.0) as u32);
        let linear = LINEAR.load(Relaxed);
        let b = Bitmap::new(w, h, soft_light(color, w, h, linear));
        let layer = gfx.layer()?;
        layer.paint(w as f32, h as f32, 1.0, |p| p.image(&b, p.area(), 0.0, 1.0))?;
        let visual = layer.visual.clone();
        visual.SetOffset(Vector3 { X: at.rect.x.round(), Y: at.rect.y.round(), Z: 0.0 })?;
        fade(&visual, Some(0.0), 1.0, time, Duration::ZERO)?;
        Ok(Glow { linear, visual, color, at, layer })
    }
    /// Whether it can stay as it is and only move there.
    pub fn fits(&self, color: Color, at: Shape) -> bool {
        self.linear == LINEAR.load(Relaxed) && self.color == color && (self.at.rect.w - at.rect.w).abs() < 1.0 && (self.at.rect.h - at.rect.h).abs() < 1.0 && !self.layer.stale()
    }
    pub fn go(&mut self, at: Shape, on: Option<Spring>) -> Result<()> {
        self.at = at;
        glide(&self.visual, at.rect.x.round(), at.rect.y.round(), on)
    }
}
/// An ellipse of light without any edge, in premultiplied BGRA. Noise finer than one shade hides the steps.
fn soft_light(c: Color, w: u32, h: u32, linear: bool) -> Vec<u8> {
    // How much of it has to be there to look the same over dark glass when light is added up as light.
    let top = c.r.max(c.g).max(c.b).max(0.01);
    let same = |k: f32| {
        const GROUND: f32 = 0.09;
        let light = |v: f32| v.powf(2.2);
        let over = light(top) - light(GROUND);
        if over <= 0.0 {
            k
        } else {
            ((light(top * k + GROUND * (1.0 - k)) - light(GROUND)) / over).clamp(0.0, k)
        }
    };
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    let mut seed = 0x9e3779b9u32;
    let mut dice = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as f32 / u32::MAX as f32
    };
    let dip = |v: u32, n: u32| ((v as f32 + 0.5) / n as f32 * 2.0 - 1.0).powi(2);
    for y in 0..h {
        for x in 0..w {
            let d = (dip(x, w) + dip(y, h)).sqrt().min(1.0);
            // Bright in the middle, and then a long way out, so that nobody can say where it ends.
            let k = (-5.0 * d * d).exp() * (1.0 - d * d).powi(2) * c.a;
            let k = if linear { same(k) } else { k };
            let n = if k > 0.0 { dice() } else { 0.0 };
            out.extend([c.b, c.g, c.r, 1.0].map(|v| (v * k * 255.0 + n) as u8));
        }
    }
    out
}

/// Something in the air above everything else, with its shadow. `w` and `h` as they are on the screen.
fn afloat(gfx: &Rc<Gfx>, w: f32, h: f32, k: f32, draw: impl Fn(&mut Painter)) -> Result<ContainerVisual> {
    let c = &gfx.compositor;
    let l = gfx.layer()?;
    l.paint(w / k, h / k, k, draw)?;
    let shadow = c.CreateDropShadow()?;
    shadow.SetMask(l.brush())?;
    shadow.SetBlurRadius(26.0 * k)?;
    shadow.SetOffset(Vector3 { X: 0.0, Y: 8.0 * k, Z: 0.0 })?;
    shadow.SetOpacity(0.45)?;
    l.visual.SetShadow(&shadow)?;
    let v = c.CreateContainerVisual()?;
    v.Children()?.InsertAtTop(&l.visual)?;
    Ok(v)
}

/// What hangs on the pointer while it is dragged. It leans back from the way it goes.
pub struct Held {
    /// Its origin is the pointer.
    pub root: ContainerVisual,
    body: ContainerVisual,
}
impl Held {
    /// `grip` is the place in the picture the pointer has it by.
    pub fn new(gfx: &Rc<Gfx>, b: &Bitmap, (w, h): (f32, f32), grip: (f32, f32), k: f32, spring: Option<Spring>) -> Result<Held> {
        let body = afloat(gfx, w, h, k, |p| p.image(b, p.area(), 0.0, 1.0))?;
        body.SetCenterPoint(Vector3 { X: grip.0, Y: grip.1, Z: 0.0 })?;
        body.SetOffset(Vector3 { X: -grip.0, Y: -grip.1, Z: 0.0 })?;
        // The place below it can still be made out.
        body.SetOpacity(0.92)?;
        if spring.is_some() {
            scale(&body, Some(1.18), 1.0, spring, Duration::ZERO)?;
        }
        let root = gfx.compositor.CreateContainerVisual()?;
        root.Children()?.InsertAtTop(&body)?;
        Ok(Held { root, body })
    }
    pub fn at(&self, x: f32, y: f32) -> Result<()> {
        self.root.SetOffset(Vector3 { X: x, Y: y, Z: 0.0 })
    }
    pub fn lean(&self, degrees: f32, spring: Option<Spring>) -> Result<()> {
        go(&self.body, h!("RotationAngleInDegrees"), None, degrees, spring, Duration::ZERO)
    }
    /// It goes into what it was dropped on.
    pub fn leave(&self, spring: Option<Spring>, time: Duration) -> Result<()> {
        scale(&self.body, None, 0.35, spring, Duration::ZERO)?;
        fade(&self.body, None, 0.0, time, Duration::ZERO)
    }
}

/// A picture that flies from one place to another and shrinks on the way. `from` and `to` have the
/// same shape. A `fresh` one pops up where it starts. It is gone when `time` is over.
#[allow(clippy::too_many_arguments)]
pub fn fly(gfx: &Rc<Gfx>, b: &Bitmap, k: f32, from: Rect, to: Rect, radius: f32, fresh: bool, time: Duration) -> Result<ContainerVisual> {
    let c = &gfx.compositor;
    // It lands with the corners of the place it lands on.
    let q = radius * from.w / to.w.max(1.0);
    let v = afloat(gfx, from.w, from.h, k, |p| {
        let a = p.area();
        p.image(b, a, q / k, 1.0);
        p.stroke(a, q / k, 1.0, Color::WHITE.alpha(0.28));
    })?;
    // The way starts slowly and ends fast on one axis, the other way round on the other: a curve.
    let ease = |a: (f32, f32), b: (f32, f32)| c.CreateCubicBezierEasingFunction(Vector2 { X: a.0, Y: a.1 }, Vector2 { X: b.0, Y: b.1 });
    let (pop, side, down) = (ease((0.2, 0.9), (0.3, 1.0))?, ease((0.5, 0.0), (0.3, 1.0))?, ease((0.6, -0.12), (0.45, 1.0))?);
    let small = to.w / from.w.max(1.0);
    let keys = |name: &HSTRING, start: f32, there: f32, end: f32, on: &CubicBezierEasingFunction| -> Result<()> {
        let a = c.CreateScalarKeyFrameAnimation()?;
        if fresh {
            a.InsertKeyFrame(0.0, start)?;
            a.InsertKeyFrameWithEasingFunction(0.24, there, &pop)?;
        } else {
            a.InsertKeyFrame(0.0, there)?;
        }
        a.InsertKeyFrameWithEasingFunction(1.0, end, on)?;
        a.SetDuration(span(time))?;
        v.StartAnimation(name, &a)
    };
    let (x, y) = (from.cx() - from.w * 0.35, from.cy() - from.h * 0.35);
    keys(h!("Offset.X"), x, from.x, to.x, &side)?;
    keys(h!("Offset.Y"), y, from.y, to.y, &down)?;
    keys(h!("Scale.X"), 0.7, 1.0, small, &side)?;
    keys(h!("Scale.Y"), 0.7, 1.0, small, &side)?;
    if fresh {
        let a = c.CreateScalarKeyFrameAnimation()?;
        [(0.0, 0.0), (0.12, 1.0), (1.0, 1.0)].iter().try_for_each(|(t, o)| a.InsertKeyFrame(*t, *o))?;
        a.SetDuration(span(time))?;
        v.StartAnimation(h!("Opacity"), &a)?;
    }
    Ok(v)
}

/// Light that spreads from the point of a click inside a rounded place. Stays for `time`.
pub fn bloom(gfx: &Gfx, r: Rect, radius: f32, at: (f32, f32), col: Color, time: Duration) -> Result<ContainerVisual> {
    let c = &gfx.compositor;
    let spot = c.CreateContainerVisual()?;
    spot.SetOffset(Vector3 { X: r.x, Y: r.y, Z: 0.0 })?;
    spot.SetSize(Vector2 { X: r.w, Y: r.h })?;
    let geo = c.CreateRoundedRectangleGeometry()?;
    geo.SetSize(Vector2 { X: r.w, Y: r.h })?;
    let q = radius.min(r.w / 2.0).min(r.h / 2.0);
    geo.SetCornerRadius(Vector2 { X: q, Y: q })?;
    spot.SetClip(&c.CreateGeometricClipWithGeometry(&geo)?)?;
    let (x, y) = (at.0 - r.x, at.1 - r.y);
    // As far as the furthest corner.
    let reach = x.max(r.w - x).hypot(y.max(r.h - y)) * 1.35;
    let v = c.CreateSpriteVisual()?;
    v.SetSize(Vector2 { X: reach * 2.0, Y: reach * 2.0 })?;
    v.SetOffset(Vector3 { X: x - reach, Y: y - reach, Z: 0.0 })?;
    v.SetCenterPoint(Vector3 { X: reach, Y: reach, Z: 0.0 })?;
    v.SetBrush(&light(c, col)?)?;
    spot.Children()?.InsertAtTop(&v)?;
    crate::glass::zoom(&v, Some(0.12), 1.0, time)?;
    shine(&v, &[(0.0, 0.7), (0.15, 1.0), (0.4, 0.75), (1.0, 0.0)], time)?;
    Ok(spot)
}
/// New colours that spread in a circle over what was there before. All that lies on a screen is a part of
/// one circle, which grows at the same pace everywhere.
#[derive(Clone, Copy, Debug)]
pub struct Tide {
    /// Its middle, in pixels of the visual it is used on.
    pub at: (f32, f32),
    /// How large it is when it gets there and when it has passed.
    pub near: f32,
    pub far: f32,
    pub after: Duration,
    pub time: Duration,
}
/// How wide the edge between the old and the new is.
const SHORE: f32 = 26.0;
impl Tide {
    /// Its part that passes `r`, when it needs `time` to become `whole` large.
    pub fn over(r: Rect, at: (f32, f32), whole: f32, time: Duration) -> Tide {
        let (x, y) = at;
        let near = (r.x - x).max(x - r.right()).max(0.0).hypot((r.y - y).max(y - r.bottom()).max(0.0));
        let far = (x - r.x).max(r.right() - x).hypot((y - r.y).max(r.bottom() - y));
        let part = |d: f32| time.mul_f32(d / whole.max(1.0));
        Tide { at, near, far, after: part(near), time: part(far - near) }
    }
    /// The same, seen from a visual that lies there.
    pub fn from(self, x: f32, y: f32) -> Tide {
        Tide { at: (self.at.0 - x, self.at.1 - y), ..self }
    }
    /// The same circle, until it is `more` larger.
    fn on(self, more: f32) -> Tide {
        let way = (self.far - self.near).max(1.0);
        Tide { far: self.far + more, time: self.time.mul_f32((way + more) / way), ..self }
    }
    pub fn end(&self, crest: f32) -> Duration {
        let t = self.on(crest.max(SHORE));
        t.after + t.time
    }
    /// When it gets to a point.
    pub fn when(&self, x: f32, y: f32) -> Duration {
        let d = (x - self.at.0).hypot(y - self.at.1);
        self.after + self.time.mul_f32(((d - self.near) / (self.far - self.near).max(1.0)).clamp(0.0, 1.0))
    }
    /// `name` goes from `a` to `b` while it grows from `near` to `far`.
    fn turn(&self, o: &impl Interface, name: &HSTRING, a: f32, b: f32) -> Result<()> {
        let o: CompositionObject = o.cast()?;
        let c = o.Compositor()?;
        let k = c.CreateScalarKeyFrameAnimation()?;
        k.InsertKeyFrame(0.0, a)?;
        k.InsertKeyFrameWithEasingFunction(1.0, b, &c.CreateLinearEasingFunction()?)?;
        k.SetDuration(span(self.time))?;
        k.SetDelayTime(span(self.after))?;
        k.SetDelayBehavior(AnimationDelayBehavior::SetInitialValueBeforeDelay)?;
        o.StartAnimation(name, &k)
    }
    /// A gradient that grows with it. The stops are so many pixels behind its edge.
    fn rings(&self, c: &Compositor, stops: &[(f32, Color)]) -> Result<CompositionRadialGradientBrush> {
        let g = c.CreateRadialGradientBrush()?;
        g.SetMappingMode(CompositionMappingMode::Absolute)?;
        g.SetEllipseCenter(Vector2 { X: self.at.0, Y: self.at.1 })?;
        // Not from nothing: a gradient without a size hides everything until the tide comes.
        let (a, b) = (self.near.max(1.0), self.far);
        for n in [h!("EllipseRadius.X"), h!("EllipseRadius.Y")] {
            self.turn(&g, n, a, b)?;
        }
        for (behind, col) in stops {
            let s = c.CreateColorGradientStopWithOffsetAndColor((1.0 - behind / a).max(0.0), ui_color(*col))?;
            let e = c.CreateExpressionAnimationWithExpression(h!("Max(0, 1 - behind / ring.EllipseRadius.X)"))?;
            e.SetScalarParameter(h!("behind"), *behind)?;
            e.SetReferenceParameter(h!("ring"), &g)?;
            s.StartAnimation(h!("Offset"), &e)?;
            g.ColorStops()?.Append(&s)?;
        }
        Ok(g)
    }
    /// It is seen only where the tide has been.
    pub fn uncover(&self, v: &Visual) -> Result<()> {
        let c = v.Compositor()?;
        // A box with round corners, the cheapest shape to clip with.
        let geo = c.CreateRoundedRectangleGeometry()?;
        let t = self.on(SHORE);
        t.turn(&geo, h!("Offset.X"), t.at.0 - t.near, t.at.0 - t.far)?;
        t.turn(&geo, h!("Offset.Y"), t.at.1 - t.near, t.at.1 - t.far)?;
        for n in [h!("Size.X"), h!("Size.Y")] {
            t.turn(&geo, n, t.near * 2.0, t.far * 2.0)?;
        }
        for n in [h!("CornerRadius.X"), h!("CornerRadius.Y")] {
            t.turn(&geo, n, t.near, t.far)?;
        }
        v.SetClip(&c.CreateGeometricClipWithGeometry(&geo)?)
    }
    /// It is seen only where the tide has not been yet.
    pub fn cover(&self, l: &Layer) -> Result<()> {
        let c = l.visual.Compositor()?;
        let g = self.on(SHORE).rings(&c, &[(SHORE, Color::WHITE.alpha(0.0)), (0.0, Color::WHITE)])?;
        let m = c.CreateMaskBrush()?;
        m.SetSource(l.brush())?;
        m.SetMask(&g)?;
        l.visual.SetBrush(&m)
    }
    /// The light on its front, `long` from its edge to where it is gone, on what lies at `r`.
    pub fn crest(&self, gfx: &Gfx, col: Color, long: f32, r: Rect) -> Result<Visual> {
        let at = |k: f32| col.alpha(col.a * k);
        let g = self.from(r.x, r.y).on(long).rings(&gfx.compositor, &[(long, at(0.0)), (long * 0.4, at(0.5)), (long * 0.16, at(1.0)), (0.0, at(0.0))])?;
        let v = gfx.compositor.CreateSpriteVisual()?;
        v.SetSize(Vector2 { X: r.w, Y: r.h })?;
        v.SetOffset(Vector3 { X: r.x, Y: r.y, Z: 0.0 })?;
        v.SetBrush(&g)?;
        v.cast()
    }
}
/// Brightness over time.
fn shine(v: &SpriteVisual, keys: &[(f32, f32)], time: Duration) -> Result<()> {
    let a = v.Compositor()?.CreateScalarKeyFrameAnimation()?;
    keys.iter().try_for_each(|(t, k)| a.InsertKeyFrame(*t, *k))?;
    a.SetDuration(span(time))?;
    v.StartAnimation(h!("Opacity"), &a)
}

/// A glow on the edge of the screen where the pointer touches it.
pub struct Touch {
    pub visual: SpriteVisual,
    size: (f32, f32),
}
impl Touch {
    pub fn new(gfx: &Gfx, size: (f32, f32), col: Color) -> Result<Touch> {
        let c = &gfx.compositor;
        let visual = c.CreateSpriteVisual()?;
        visual.SetSize(Vector2 { X: size.0, Y: size.1 })?;
        visual.SetCenterPoint(Vector3 { X: size.0 / 2.0, Y: size.1 / 2.0, Z: 0.0 })?;
        visual.SetBrush(&light(c, col)?)?;
        visual.SetOpacity(0.0)?;
        Ok(Touch { visual, size })
    }
    /// Light up around a point and go out again.
    pub fn at(&self, x: f32, y: f32, time: Duration) -> Result<()> {
        if time.is_zero() {
            return Ok(());
        }
        self.visual.SetOffset(Vector3 { X: x - self.size.0 / 2.0, Y: y - self.size.1 / 2.0, Z: 0.0 })?;
        shine(&self.visual, &[(0.0, 0.0), (0.16, 1.0), (1.0, 0.0)], time)?;
        crate::glass::zoom(&self.visual, Some(0.35), 1.0, time)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_circle_for_all_of_the_screen() {
        let r = |x, y, w, h| Rect { x, y, w, h };
        let of = |p| Tide::over(p, (2000.0, 1000.0), 2000.0, Duration::from_millis(1000));
        let near = |a: Duration, b: u64| (a.as_secs_f32() * 1000.0 - b as f32).abs() < 1.0;
        // The corner it comes from, and a place above it.
        let (a, b) = (of(r(1500.0, 1000.0, 500.0, 0.0)), of(r(1000.0, 400.0, 1000.0, 200.0)));
        assert!(a.after.is_zero() && near(a.time, 250));
        assert!(near(b.after, 200) && near(b.after + b.time, 583));
        // Both know when the same point is reached, and so does what lies within one of them.
        assert!(near(b.when(1700.0, 600.0), 250) && near(a.when(1500.0, 1000.0), 250));
        assert_eq!(b.from(1000.0, 400.0).when(700.0, 200.0), b.when(1700.0, 600.0));
    }
}
