//! Small things that move on top of painted content. The compositor runs all of them; once
//! started they cost the program nothing. Sizes are physical pixels.
use crate::gfx::{Gfx, Layer};
use crate::glass::{fade, go, put, span, ui_color};
use crate::painter::{Align, Bitmap, Painter, TextStyle};
use smooth_motion::Spring;
use smooth_shapes::color::Color;
use smooth_shapes::{rect, Rect};
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;
use windows::core::*;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

fn v2(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}
fn v3(x: f32, y: f32) -> Vector3 {
    Vector3 { X: x, Y: y, Z: 0.0 }
}

/// Move a visual to a place, on a spring or at once.
pub fn glide(v: &impl Interface, x: f32, y: f32, on: Option<Spring>) -> Result<()> {
    let v: Visual = v.cast()?;
    match on {
        Some(s) => {
            go(&v, h!("Offset.X"), None, x, Some(s), Duration::ZERO)?;
            go(&v, h!("Offset.Y"), None, y, Some(s), Duration::ZERO)
        }
        None => {
            v.SetOffset(v3(x, y))?;
            put(&v, h!("Offset.X"), x)?;
            put(&v, h!("Offset.Y"), y)
        }
    }
}

/// A rounded outline or highlight that glides from place to place.
pub struct Frame {
    pub visual: ShapeVisual,
    geo: CompositionRoundedRectangleGeometry,
    shape: CompositionSpriteShape,
    line: f32,
    at: Cell<Option<Rect>>,
}

impl Frame {
    /// `line`: thickness of the outline; 0 for a filled highlight.
    pub fn new(gfx: &Gfx, area: (f32, f32), line: f32, col: Color) -> Result<Frame> {
        let c = &gfx.compositor;
        let visual = c.CreateShapeVisual()?;
        visual.SetSize(v2(area.0, area.1))?;
        visual.SetOpacity(0.0)?;
        let geo = c.CreateRoundedRectangleGeometry()?;
        let shape = c.CreateSpriteShapeWithGeometry(&geo)?;
        if line > 0.0 {
            shape.SetStrokeThickness(line)?;
        }
        visual.Shapes()?.Append(&shape)?;
        let f = Frame { visual, geo, shape, line, at: Cell::new(None) };
        f.color(gfx, col)?;
        Ok(f)
    }
    pub fn color(&self, gfx: &Gfx, col: Color) -> Result<()> {
        let b = gfx.compositor.CreateColorBrushWithColor(ui_color(col))?;
        if self.line > 0.0 {
            self.shape.SetStrokeBrush(&b)
        } else {
            self.shape.SetFillBrush(&b)
        }
    }
    pub fn at(&self) -> Option<Rect> {
        self.at.get()
    }
    /// Glides when it is already showing, otherwise appears in place.
    pub fn go(&self, r: Rect, radius: f32, on: Option<Spring>, time: Duration) -> Result<()> {
        let was = self.at.replace(Some(r));
        if was == Some(r) {
            return Ok(());
        }
        let i = self.line / 2.0;
        let a = r.inset(i, i);
        let q = (radius - i).max(0.0).min(a.w / 2.0).min(a.h / 2.0);
        self.geo.SetCornerRadius(v2(q, q))?;
        match on.filter(|_| was.is_some()) {
            Some(k) => self.shape_to(a, k)?,
            None => {
                self.geo.SetOffset(v2(a.x, a.y))?;
                self.geo.SetSize(v2(a.w, a.h))?;
                Self::parts(a).into_iter().try_for_each(|(n, v)| put(&self.geo, n, v))?;
            }
        }
        if was.is_none() {
            fade(&self.visual, None, 1.0, time, Duration::ZERO)?;
        }
        Ok(())
    }
    fn shape_to(&self, a: Rect, on: Spring) -> Result<()> {
        Self::parts(a).into_iter().try_for_each(|(n, v)| go(&self.geo, n, None, v, Some(on), Duration::ZERO))
    }
    fn parts(a: Rect) -> [(&'static HSTRING, f32); 4] {
        [(h!("Offset.X"), a.x), (h!("Offset.Y"), a.y), (h!("Size.X"), a.w), (h!("Size.Y"), a.h)]
    }
    /// Glow and fade again and again, until told to fade or to hide.
    pub fn pulse(&self) -> Result<()> {
        let c = self.visual.Compositor()?;
        let soft = c.CreateCubicBezierEasingFunction(v2(0.45, 0.0), v2(0.55, 1.0))?;
        let a = c.CreateScalarKeyFrameAnimation()?;
        [(0.0, 0.12), (0.5, 1.0), (1.0, 0.12)].iter().try_for_each(|(t, o)| a.InsertKeyFrameWithEasingFunction(*t, *o, &soft))?;
        a.SetDuration(span(Duration::from_millis(1500)))?;
        a.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
        self.visual.StartAnimation(h!("Opacity"), &a)
    }
    /// Draw in by `by` under a finger, and out again with 0.
    pub fn squeeze(&self, by: f32, on: Option<Spring>) -> Result<()> {
        let i = self.line / 2.0 + by;
        match (self.at.get(), on) {
            (Some(r), Some(s)) => self.shape_to(r.inset(i, i), s),
            _ => Ok(()),
        }
    }
    pub fn hide(&self, time: Duration) -> Result<()> {
        if self.at.take().is_some() {
            fade(&self.visual, None, 0.0, time, Duration::ZERO)?;
        }
        Ok(())
    }
}

/// Bars that dance to the music.
pub struct Wave {
    pub visual: ShapeVisual,
    props: CompositionPropertySet,
    shapes: Vec<CompositionSpriteShape>,
}
/// How many there are.
pub const BARS: usize = 14;
const BAR: [&HSTRING; BARS] = [h!("a"), h!("b"), h!("c"), h!("d"), h!("e"), h!("f"), h!("g"), h!("h"), h!("i"), h!("j"), h!("k"), h!("l"), h!("m"), h!("n")];

impl Wave {
    pub fn new(gfx: &Gfx, r: Rect, col: Color) -> Result<Wave> {
        let c = &gfx.compositor;
        let visual = c.CreateShapeVisual()?;
        visual.SetSize(v2(r.w, r.h))?;
        visual.SetOffset(v3(r.x, r.y))?;
        let props = c.CreatePropertySet()?;
        let step = r.w / BAR.len() as f32;
        let w = (step * 0.58).round().max(2.0);
        let mut shapes = vec![];
        for (i, n) in BAR.iter().enumerate() {
            props.InsertScalar(n, 0.0)?;
            let geo = c.CreateRoundedRectangleGeometry()?;
            geo.SetCornerRadius(v2(w / 2.0, w / 2.0))?;
            let x = (i as f32 * step + (step - w) / 2.0).round();
            let tall = format!("({w} + ({} - {w}) * p.{n})", r.h);
            for (name, e) in [(h!("Size"), format!("Vector2({w}, {tall})")), (h!("Offset"), format!("Vector2({x}, ({} - {tall}) / 2)", r.h))] {
                let e = c.CreateExpressionAnimationWithExpression(&HSTRING::from(e))?;
                e.SetReferenceParameter(h!("p"), &props)?;
                geo.StartAnimation(name, &e)?;
            }
            let s = c.CreateSpriteShapeWithGeometry(&geo)?;
            visual.Shapes()?.Append(&s)?;
            shapes.push(s);
        }
        let w = Wave { visual, props, shapes };
        w.color(gfx, col)?;
        Ok(w)
    }
    pub fn color(&self, gfx: &Gfx, col: Color) -> Result<()> {
        let b = gfx.compositor.CreateColorBrushWithColor(ui_color(col))?;
        self.shapes.iter().try_for_each(|s| s.SetFillBrush(&b))
    }
    /// Loudness of each bar, 0–1; it is reached in `time`.
    pub fn set(&self, levels: &[f32; BARS], time: Duration) -> Result<()> {
        let c = self.props.Compositor()?;
        for (n, v) in BAR.iter().zip(levels) {
            let a = c.CreateScalarKeyFrameAnimation()?;
            a.InsertKeyFrameWithEasingFunction(1.0, v.clamp(0.0, 1.0), &c.CreateLinearEasingFunction()?)?;
            a.SetDuration(span(time))?;
            self.props.StartAnimation(n, &a)?;
        }
        Ok(())
    }
}

/// What comes down from the sky.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Falls {
    Rain,
    /// Rain that is in a hurry.
    Storm,
    Snow,
    /// Nothing falls: clouds go by. How many there are.
    Clouds(u8),
}
/// A cloud going by, drawn on the ground of its own height.
pub struct Cloud {
    pub y: f32,
    pub w: f32,
    pub secs: f32,
    pub phase: f32,
}
impl Cloud {
    pub fn h(&self) -> f32 {
        self.w * 0.58
    }
    /// What it is made of: places in it, and how round they are.
    pub fn puffs(&self) -> [(Rect, f32); 3] {
        let (w, h) = (self.w, self.h());
        let ball = |x: f32, y: f32, q: f32| (rect(x - q, y - q, 2.0 * q, 2.0 * q), q);
        let low = 0.34 * w;
        [(rect(0.0, h - low, w, low), low / 2.0), ball(0.4 * w, 0.27 * w, 0.27 * w), ball(0.68 * w, 0.34 * w, 0.18 * w)]
    }
    pub fn x(&self, t: f32, wide: f32) -> f32 {
        (wide - self.w) * t
    }
    /// It comes out of nothing at one end and goes into it at the other.
    pub fn seen(&self, x: f32, wide: f32) -> f32 {
        (x.min(wide - self.w - x) / (0.4 * self.w)).clamp(0.0, 1.0)
    }
}
/// One of what falls: where it starts and how far aside it ends, its size, how long it takes and where
/// on its way it is at first. The same every time, so that a picture of it can be drawn too.
pub struct Drop {
    pub x: f32,
    pub aside: f32,
    pub w: f32,
    pub h: f32,
    pub secs: f32,
    pub phase: f32,
}
impl Falls {
    pub fn clouds(self, r: Rect, k: f32) -> Vec<Cloud> {
        let Falls::Clouds(n) = self else { return vec![] };
        (0..n)
            .map(|i| {
                let (a, b) = ((i as f32 * 0.618_034 + 0.15).fract(), (i as f32 * 0.414_214).fract());
                let w = (20.0 + 11.0 * a) * k;
                Cloud { y: (r.h - w * 0.58).max(0.0) * b, w, secs: 13.0 + 6.0 * b, phase: (i as f32 + 0.35) / n as f32 }
            })
            .collect()
    }
    /// `k`: the scale of the screen.
    pub fn drops(self, r: Rect, k: f32) -> Vec<Drop> {
        let (every, secs) = match self {
            Falls::Rain => (7.0, 0.95),
            Falls::Storm => (4.5, 0.6),
            Falls::Snow => (6.5, 5.2),
            Falls::Clouds(_) => return vec![],
        };
        let n = (r.w / (every * k)).ceil() as usize;
        (0..n)
            .map(|i| {
                // Two numbers that never line up look like chance.
                let (a, b) = ((i as f32 * 0.618_034).fract(), (i as f32 * 0.414_214 + 0.2).fract());
                let (w, h) = match self {
                    Falls::Snow => (1.3 + 1.2 * b, 1.3 + 1.2 * b),
                    _ => (1.0, 4.0 + 3.0 * b),
                };
                let aside = if self == Falls::Snow { (a - 0.5) * 9.0 } else { -3.0 };
                Drop { x: (i as f32 + 0.2 + 0.6 * b) * r.w / n as f32, aside: aside * k, w: w * k, h: h * k, secs: secs * (0.8 + 0.5 * a), phase: a }
            })
            .collect()
    }
}
impl Drop {
    /// Where it is after a part of its way.
    pub fn at(&self, t: f32, tall: f32) -> (f32, f32) {
        (self.x + self.aside * t, -self.h + (tall + 2.0 * self.h) * t)
    }
}
/// Rain or snow behind the words, for as long as it is there.
pub struct Fall {
    pub visual: Visual,
}
impl Fall {
    fn clouds(gfx: &Gfx, r: Rect, clouds: &[Cloud], col: Color) -> Result<Fall> {
        let c = &gfx.compositor;
        let all = c.CreateContainerVisual()?;
        all.SetSize(v2(r.w, r.h))?;
        all.SetOffset(v3(r.x, r.y))?;
        all.SetClip(&c.CreateInsetClip()?)?;
        // Its parts lie over one another, so they are solid and the whole of it lets light through.
        let (brush, even) = (c.CreateColorBrushWithColor(ui_color(col.alpha(1.0)))?, c.CreateLinearEasingFunction()?);
        for d in clouds {
            let v = c.CreateShapeVisual()?;
            v.SetSize(v2(d.w, d.h()))?;
            v.SetOffset(v3(d.x(d.phase, r.w), d.y))?;
            for (p, q) in d.puffs() {
                let geo = c.CreateRoundedRectangleGeometry()?;
                geo.SetOffset(v2(p.x, p.y))?;
                geo.SetSize(v2(p.w, p.h))?;
                geo.SetCornerRadius(v2(q, q))?;
                let s = c.CreateSpriteShapeWithGeometry(&geo)?;
                s.SetFillBrush(&brush)?;
                v.Shapes()?.Append(&s)?;
            }
            let a = c.CreateScalarKeyFrameAnimation()?;
            let left = 1.0 - d.phase;
            for (t, at) in [(0.0, d.phase), (left, 1.0), ((left + 0.0001).min(1.0), 0.0), (1.0, d.phase)] {
                a.InsertKeyFrameWithEasingFunction(t, d.x(at, r.w), &even)?;
            }
            a.SetDuration(span(Duration::from_secs_f32(d.secs)))?;
            a.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
            v.StartAnimation(h!("Offset.X"), &a)?;
            let e = format!("{} * Clamp(Min(this.Target.Offset.X, {} - this.Target.Offset.X) / {}, 0.0, 1.0)", col.a, r.w - d.w, 0.4 * d.w);
            v.StartAnimation(h!("Opacity"), &c.CreateExpressionAnimationWithExpression(&HSTRING::from(e))?)?;
            all.Children()?.InsertAtTop(&v)?;
        }
        Ok(Fall { visual: all.cast()? })
    }
    pub fn new(gfx: &Gfx, r: Rect, k: f32, what: Falls, col: Color) -> Result<Fall> {
        if let Falls::Clouds(_) = what {
            return Self::clouds(gfx, r, &what.clouds(r, k), col);
        }
        let c = &gfx.compositor;
        // Nothing is drawn outside its size, so the drops come and go at the edges.
        let visual = c.CreateShapeVisual()?;
        visual.SetSize(v2(r.w, r.h))?;
        visual.SetOffset(v3(r.x, r.y))?;
        let (brush, even) = (c.CreateColorBrushWithColor(ui_color(col))?, c.CreateLinearEasingFunction()?);
        for d in what.drops(r, k) {
            let geo = c.CreateRoundedRectangleGeometry()?;
            geo.SetSize(v2(d.w, d.h))?;
            geo.SetCornerRadius(v2(d.w / 2.0, d.w / 2.0))?;
            let s = c.CreateSpriteShapeWithGeometry(&geo)?;
            s.SetFillBrush(&brush)?;
            let a = c.CreateVector2KeyFrameAnimation()?;
            let left = 1.0 - d.phase;
            for (t, at) in [(0.0, d.phase), (left, 1.0), ((left + 0.0001).min(1.0), 0.0), (1.0, d.phase)] {
                let (x, y) = d.at(at, r.h);
                a.InsertKeyFrameWithEasingFunction(t, v2(x, y), &even)?;
            }
            a.SetDuration(span(Duration::from_secs_f32(d.secs)))?;
            a.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
            s.StartAnimation(h!("Offset"), &a)?;
            visual.Shapes()?.Append(&s)?;
        }
        Ok(Fall { visual: visual.cast()? })
    }
}

/// A cover as the label of a record.
pub fn record(p: &mut Painter, r: Rect, cover: &Bitmap) {
    let q = r.w.min(r.h) / 2.0 - 1.0;
    let (x, y) = (r.cx(), r.cy());
    p.circle(x, y, q, Color::BLACK.alpha(0.88));
    let label = q * 0.76;
    for k in 1..5 {
        let g = label + (q - label) * k as f32 / 5.0;
        p.stroke(rect(x - g, y - g, 2.0 * g, 2.0 * g), g, 0.6, Color::WHITE.alpha(0.13));
    }
    p.image(cover, rect(x - label, y - label, 2.0 * label, 2.0 * label), label, 1.0);
    p.circle(x, y, q * 0.13, Color::BLACK.alpha(0.88));
    p.circle(x, y, q * 0.05, Color::WHITE.alpha(0.55));
}
/// It turns while the music plays, and runs out when that stops.
pub struct Record {
    layer: Layer,
    on: Cell<bool>,
}
impl Record {
    pub fn new(gfx: &Rc<Gfx>, r: Rect, scale: f32, cover: &Bitmap) -> Result<Record> {
        let layer = gfx.layer()?;
        layer.paint(r.w / scale, r.h / scale, scale, |p| record(p, p.area(), cover))?;
        layer.visual.SetOffset(v3(r.x, r.y))?;
        layer.visual.SetCenterPoint(v3(r.w / 2.0, r.h / 2.0))?;
        Ok(Record { layer, on: Cell::new(false) })
    }
    pub fn visual(&self) -> &SpriteVisual {
        &self.layer.visual
    }
    pub fn stale(&self) -> bool {
        self.layer.stale()
    }
    pub fn turn(&self, on: bool) -> Result<()> {
        if self.on.replace(on) == on {
            return Ok(());
        }
        let c = self.layer.visual.Compositor()?;
        let a = c.CreateScalarKeyFrameAnimation()?;
        if on {
            a.InsertExpressionKeyFrameWithEasingFunction(1.0, h!("this.StartingValue + 360"), &c.CreateLinearEasingFunction()?)?;
            a.SetDuration(span(Duration::from_secs(7)))?;
            a.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
        } else {
            // It sets out as fast as it was turning.
            let slow = c.CreateCubicBezierEasingFunction(Vector2 { X: 0.33, Y: 1.0 }, Vector2 { X: 0.68, Y: 1.0 })?;
            a.InsertExpressionKeyFrameWithEasingFunction(1.0, h!("this.StartingValue + 24"), &slow)?;
            a.SetDuration(span(Duration::from_millis(1400)))?;
        }
        self.layer.visual.StartAnimation(h!("RotationAngleInDegrees"), &a)
    }
}

/// A line of text too long for its place, passing by with soft edges.
pub struct Marquee {
    pub visual: SpriteVisual,
    _text: Layer,
    _mask: Layer,
}
impl Marquee {
    pub fn new(gfx: &Rc<Gfx>, r: Rect, scale: f32, text: &str, style: TextStyle) -> Result<Marquee> {
        let c = &gfx.compositor;
        // The edge on the left lies before the text, so its first letter is whole at rest.
        const SOFT: f32 = 8.0;
        let r = rect(r.x - SOFT * scale, r.y, r.w + SOFT * scale, r.h);
        let one = gfx.shared.measure(text, style.size, style.weight, None).0.ceil() + 36.0;
        let (w, h) = (r.w / scale, r.h / scale);
        let line = gfx.layer()?;
        line.paint(one + w, h, scale, |p| {
            p.text(text, rect(SOFT, 0.0, one, h), style);
            p.text(text, rect(SOFT + one, 0.0, one, h), style);
        })?;
        let mask = gfx.layer()?;
        mask.paint(w, h, scale, |p| {
            let white = Color::WHITE;
            p.fill_gradient(p.area(), 0.0, &[(0.0, white.alpha(0.0)), (SOFT / w, white), (0.9, white), (1.0, white.alpha(0.0))], true)
        })?;
        let b = c.CreateMaskBrush()?;
        b.SetSource(line.brush())?;
        b.SetMask(mask.brush())?;
        let visual = c.CreateSpriteVisual()?;
        visual.SetSize(v2(r.w, r.h))?;
        visual.SetOffset(v3(r.x, r.y))?;
        visual.SetBrush(&b)?;
        // Rest, pass by, rest again.
        let a = c.CreateScalarKeyFrameAnimation()?;
        let linear = c.CreateLinearEasingFunction()?;
        let (rest, go) = (3.0, one / 32.0);
        a.InsertKeyFrame(0.0, 0.0)?;
        a.InsertKeyFrame(rest / (rest + go), 0.0)?;
        a.InsertKeyFrameWithEasingFunction(1.0, -(one * scale).round(), &linear)?;
        a.SetDuration(span(Duration::from_secs_f32(rest + go)))?;
        a.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
        line.brush().StartAnimation(h!("Offset.X"), &a)?;
        Ok(Marquee { visual, _text: line, _mask: mask })
    }
}

/// Let a strip of scrolled content fade out at the edges of its view instead of being cut off.
/// `scroller` moves the strips, `y` is the strip's place on it, `view` and `total` are heights.
pub fn soft_edges(gfx: &Gfx, strip: &Layer, scroller: &Visual, y: f32, view: f32, total: f32, soft: f32) -> Result<()> {
    let c = &gfx.compositor;
    let g = c.CreateLinearGradientBrush()?;
    g.SetMappingMode(CompositionMappingMode::Absolute)?;
    g.SetStartPoint(v2(0.0, 0.0))?;
    g.SetEndPoint(v2(0.0, view))?;
    let expr = |e: String| -> Result<ExpressionAnimation> {
        let e = c.CreateExpressionAnimationWithExpression(&HSTRING::from(e))?;
        e.SetReferenceParameter(h!("s"), scroller)?;
        Ok(e)
    };
    // Nothing fades at an end that has been reached.
    let top = format!("Clamp(-s.Offset.Y, 0, {soft}) / {view}");
    let bottom = format!("1 - Clamp({total} - {view} + s.Offset.Y, 0, {soft}) / {view}");
    for (a, at) in [(0.0, None), (1.0, Some(top)), (1.0, Some(bottom)), (0.0, None)] {
        let last = g.ColorStops()?.Size()? == 3;
        let s = c.CreateColorGradientStopWithOffsetAndColor(last as u8 as f32, ui_color(Color::WHITE.alpha(a)))?;
        if let Some(e) = at {
            s.StartAnimation(h!("Offset"), &expr(e)?)?;
        }
        g.ColorStops()?.Append(&s)?;
    }
    g.StartAnimation(h!("Offset"), &expr(format!("Vector2(0, -s.Offset.Y - {y})"))?)?;
    let b = c.CreateMaskBrush()?;
    b.SetSource(strip.brush())?;
    b.SetMask(&g)?;
    strip.visual.SetBrush(&b)
}

/// Numbers that turn over: only the figures that change move, up when it gets more and down when less.
pub struct Digits {
    pub visual: ContainerVisual,
    text: String,
    style: TextStyle,
    at: Rect,
    /// From the last one to the first.
    now: Vec<(char, Layer)>,
}
/// Room around a figure for what sticks out of it, in units of the interface.
const ROOM: f32 = 3.0;
impl Digits {
    /// `at` is in units of the interface, as is the text.
    pub fn new(gfx: &Rc<Gfx>, at: Rect, k: f32, text: &str, style: TextStyle) -> Result<Digits> {
        let mut d = Digits { visual: gfx.compositor.CreateContainerVisual()?, text: String::new(), style, at, now: vec![] };
        d.set(gfx, at, k, text, style, None, Duration::ZERO)?;
        Ok(d)
    }
    pub fn stale(&self) -> bool {
        self.now.iter().any(|d| d.1.stale())
    }
    /// Show another number. What is on its way out comes back, to be removed after `time`.
    #[allow(clippy::too_many_arguments)]
    pub fn set(&mut self, gfx: &Rc<Gfx>, at: Rect, k: f32, text: &str, style: TextStyle, on: Option<Spring>, time: Duration) -> Result<Vec<Visual>> {
        self.visual.SetOffset(v3((at.x * k).round(), (at.y * k).round()))?;
        let fresh = self.now.is_empty() || self.style != style || self.at.h != at.h || self.stale();
        if !fresh && self.text == text && self.at.w == at.w {
            self.at = at;
            return Ok(vec![]);
        }
        let more = more(&self.text, text);
        let kids = self.visual.Children()?;
        let mut old = std::mem::take(&mut self.now);
        if fresh {
            for (_, l) in old.drain(..) {
                kids.Remove(&l.visual)?;
            }
        }
        (self.text, self.style, self.at) = (text.into(), style, at);
        let sh = &gfx.shared;
        let width = |s: &str| sh.measure(s, style.size, style.weight, None).0;
        let left = match style.align {
            Align::Left => 0.0,
            Align::Center => (at.w - width(text)) / 2.0,
            Align::Right => at.w - width(text),
        };
        let far = (style.size * 0.75 * k).round() * if more { 1.0 } else { -1.0 };
        let mut out: Vec<Visual> = vec![];
        let mut old = old.into_iter();
        for (i, ch) in text.char_indices().rev() {
            let x = ((left + width(&text[..i]) - ROOM) * k).round();
            let was = old.next();
            if let Some((c, l)) = was {
                if c == ch {
                    glide(&l.visual, x, 0.0, on)?;
                    self.now.push((c, l));
                    continue;
                }
                go(&l.visual, h!("Offset.Y"), None, -far, on, Duration::ZERO)?;
                fade(&l.visual, None, 0.0, time, Duration::ZERO)?;
                out.push(l.visual.cast()?);
            }
            let l = gfx.layer()?;
            let s = ch.to_string();
            let w = width(&s).max(1.0) + 2.0 * ROOM;
            l.paint(w, at.h, k, |p| p.text(&s, rect(ROOM, 0.0, w + 40.0, at.h), TextStyle { align: Align::Left, ..style }))?;
            l.visual.SetOffset(v3(x, 0.0))?;
            if !fresh {
                go(&l.visual, h!("Offset.Y"), Some(far), 0.0, on, Duration::ZERO)?;
                fade(&l.visual, Some(0.0), 1.0, time, Duration::ZERO)?;
            }
            kids.InsertAtTop(&l.visual)?;
            self.now.push((ch, l));
        }
        for (_, l) in old {
            fade(&l.visual, None, 0.0, time, Duration::ZERO)?;
            out.push(l.visual.cast()?);
        }
        Ok(out)
    }
}
/// Whether the second number is the larger one.
fn more(a: &str, b: &str) -> bool {
    let n = |s: &str| s.chars().filter(|c| c.is_ascii_digit()).collect::<String>().parse::<u64>().unwrap_or(0);
    n(b) >= n(a)
}

/// The blinking line in a text field.
pub struct Caret {
    pub visual: SpriteVisual,
}
impl Caret {
    pub fn new(gfx: &Gfx, col: Color) -> Result<Caret> {
        let visual = gfx.compositor.CreateSpriteVisual()?;
        visual.SetBrush(&gfx.compositor.CreateColorBrushWithColor(ui_color(col))?)?;
        Ok(Caret { visual })
    }
    /// Every move starts the blink over, so it is always visible while typing.
    pub fn place(&self, r: Rect) -> Result<()> {
        self.visual.SetOffset(v3(r.x.round(), r.y.round()))?;
        self.visual.SetSize(v2(r.w.max(1.0).round(), r.h.round()))?;
        let c = self.visual.Compositor()?;
        let a = c.CreateScalarKeyFrameAnimation()?;
        let step = c.CreateStepEasingFunctionWithStepCount(1)?;
        a.InsertKeyFrame(0.0, 1.0)?;
        a.InsertKeyFrameWithEasingFunction(0.5, 0.0, &step)?;
        a.InsertKeyFrameWithEasingFunction(1.0, 1.0, &step)?;
        a.SetDuration(span(Duration::from_millis(1060)))?;
        a.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
        self.visual.StartAnimation(h!("Opacity"), &a)
    }
}

/// How far the pointer reaches: icons near it grow. One per bar.
pub struct Lens {
    pub props: CompositionPropertySet,
}
impl Lens {
    pub fn new(gfx: &Gfx) -> Result<Lens> {
        let props = gfx.compositor.CreatePropertySet()?;
        props.InsertScalar(h!("x"), 0.0)?;
        props.InsertScalar(h!("k"), 0.0)?;
        Ok(Lens { props })
    }
    /// Let a visual centred at `x` (in the lens' coordinates) grow up to `max` times.
    pub fn attach(&self, v: &Visual, reach: f32, max: f32) -> Result<()> {
        let c = v.Compositor()?;
        let near = "Max(0, 1 - Abs(this.Target.Offset.X + this.Target.Size.X / 2 - l.x) / r)";
        let e = c.CreateExpressionAnimationWithExpression(&HSTRING::from(format!("Vector3(1 + l.k * m * {near} * {near} * (3 - 2 * {near}), 1 + l.k * m * {near} * {near} * (3 - 2 * {near}), 1)")))?;
        e.SetReferenceParameter(h!("l"), &self.props)?;
        e.SetScalarParameter(h!("r"), reach)?;
        e.SetScalarParameter(h!("m"), max - 1.0)?;
        v.StartAnimation(h!("Scale"), &e)
    }
    pub fn follow(&self, x: f32) -> Result<()> {
        self.props.InsertScalar(h!("x"), x)
    }
    /// 1 while the pointer is over the bar, 0 otherwise.
    pub fn strength(&self, k: f32, time: Duration) -> Result<()> {
        let c = self.props.Compositor()?;
        let a = c.CreateScalarKeyFrameAnimation()?;
        a.InsertKeyFrame(1.0, k)?;
        a.SetDuration(span(time.max(Duration::from_millis(1))))?;
        self.props.StartAnimation(h!("k"), &a)
    }
}

#[cfg(test)]
mod digit_tests {
    #[test]
    fn numbers_know_their_way() {
        assert!(super::more("19:59", "20:00") && !super::more("0:10", "0:09") && !super::more("23:59", "0:00"));
        assert!(super::more("9 %", "10 %") && !super::more("40 %", "35 %"));
    }
}
