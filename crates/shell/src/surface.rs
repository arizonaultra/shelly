//! A piece of glass together with what is in it. Painting happens only here; everything that
//! moves is handed to the compositor.
use crate::state::{Field, State, What};
use crate::ui::{draw_sprite, Ctx, Drawn, Out, Role, Spot, Sprite, Ui, PULSE};
use crate::views;
use smooth_compose::glass::{fade, go, scale, zoom};
use smooth_compose::parts::{glide, soft_edges, Caret, Digits, Fall, Falls, Frame, Lens, Marquee, Record, Wave};
use smooth_compose::play;
use smooth_compose::{Bitmap, Gfx, Glass, GlassStyle, Layer, Shape};
use smooth_core::color::Color;
use smooth_core::{rect, Rect};
use smooth_motion::{Motion, Spring};
use std::cell::Cell;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

/// What painting needs to know.
pub struct Cx<'a> {
    pub gfx: &'a Rc<Gfx>,
    pub st: &'a State,
    pub motion: Motion,
    pub ctx: Ctx,
    pub scale: f32,
    pub lens: &'a Lens,
}

const TILE: f32 = 480.0;
/// How much an icon grows right under the pointer.
const GROWTH: f32 = 1.4;

pub fn px(r: Rect, k: f32) -> Rect {
    let (x, y) = ((r.x * k).round(), (r.y * k).round());
    rect(x, y, (r.right() * k).round() - x, (r.bottom() * k).round() - y)
}

/// Something as small as a tip draws its edge itself: the compositor makes tight corners lumpy.
fn edged(p: &smooth_core::color::Palette, what: &What) -> smooth_core::color::Palette {
    let mut p = *p;
    if matches!(what, What::Tip(_)) {
        p.rim = p.rim.alpha(0.0);
    }
    p
}

/// The same place, but its edges lie on pixels.
fn on_pixels(r: Rect, k: f32) -> Rect {
    let a = px(r, k);
    rect(a.x / k, a.y / k, a.w / k, a.h / k)
}
/// How long the light on the front of new colours is.
pub const CREST: f32 = 150.0;
/// Where new colours come from, and how far they have to go.
pub type Source = ((f32, f32), f32);
pub fn tide(motion: Motion, r: Rect, (at, whole): Source) -> play::Tide {
    play::Tide::over(r, at, whole, motion.tide())
}
/// A small piece of glass takes its time all the same.
pub fn melting(t: &play::Tide) -> Duration {
    t.time.max(Duration::from_millis(140))
}

/// One of the clickable places of a page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Chrome(usize),
    Body(usize),
}

/// The scrolled part. It is painted in strips, and only the ones near the view exist.
struct Body {
    clip: ContainerVisual,
    scroller: ContainerVisual,
    strips: BTreeMap<i32, Layer>,
    /// Those of the list that this one takes the place of.
    before: BTreeMap<i32, Layer>,
    hover: Frame,
    ring: Option<Frame>,
    focus: Option<Frame>,
    caret: Option<Caret>,
    thumb: SpriteVisual,
    area: Rect,
    /// Where it is on the page, in pixels.
    top: f32,
    total: f32,
    scroll: f32,
    out: Out,
}

impl Body {
    fn new(cx: &Cx, host: &ContainerVisual, area: Rect, total: f32) -> Result<Body> {
        let c = &cx.gfx.compositor;
        let k = cx.scale;
        let a = px(area, k);
        let clip = c.CreateContainerVisual()?;
        clip.SetOffset(Vector3 { X: a.x, Y: a.y, Z: 0.0 })?;
        clip.SetSize(Vector2 { X: a.w, Y: a.h })?;
        clip.SetClip(&c.CreateInsetClip()?)?;
        let scroller = c.CreateContainerVisual()?;
        clip.Children()?.InsertAtTop(&scroller)?;
        let hover = Frame::new(cx.gfx, (a.w, total * k), 0.0, cx.st.pal.glow)?;
        scroller.Children()?.InsertAtTop(&hover.visual)?;
        let thumb = c.CreateSpriteVisual()?;
        thumb.SetBrush(&c.CreateColorBrushWithColor(smooth_compose::glass::ui_color(cx.st.pal.faint))?)?;
        thumb.SetOpacity(0.0)?;
        clip.Children()?.InsertAtTop(&thumb)?;
        host.Children()?.InsertAtTop(&clip)?;
        Ok(Body { clip, scroller, strips: BTreeMap::new(), before: BTreeMap::new(), hover, ring: None, focus: None, caret: None, thumb, area, top: a.y, total, scroll: 0.0, out: Out::default() })
    }
    /// `hole`: a place that lies above by itself.
    /// `soft`: it may turn into its new look, instead of being there at once.
    fn paint(&mut self, cx: &Cx, w: &What, again: bool, soft: bool, hole: Option<(Rect, f32)>) -> Result<()> {
        let k = cx.scale;
        let last = ((self.total / TILE).ceil() as i32 - 1).max(0);
        let from = (((self.scroll - TILE * 0.5) / TILE).floor() as i32).clamp(0, last);
        let to = (((self.scroll + self.area.h + TILE * 0.5) / TILE).floor() as i32).clamp(0, last);
        let kids = self.scroller.Children()?;
        self.strips.retain(|i, l| {
            let keep = (from - !again as i32..=to + !again as i32).contains(i);
            if !keep {
                let _ = kids.Remove(&l.visual);
            }
            keep
        });
        for i in from..=to {
            if self.strips.contains_key(&i) && !again {
                continue;
            }
            let y = i as f32 * TILE;
            let h = TILE.min(self.total - y).max(1.0);
            let fresh = !self.strips.contains_key(&i);
            let mut time = if soft && self.caret.is_none() { cx.motion.blend() } else { Duration::ZERO };
            if fresh {
                let l = cx.gfx.layer()?;
                match self.before.remove(&i) {
                    Some(old) => l.inherit(&old)?,
                    None => time = Duration::ZERO,
                }
                self.strips.insert(i, l);
            }
            let l = &self.strips[&i];
            let out = &mut self.out;
            l.repaint(self.area.w, h, k, time, |p| {
                p.inner(rect(0.0, -y, self.area.w, self.total), |p| {
                    let mut ui = Ui::new(p, cx.st, cx.ctx);
                    views::body(&mut ui, w);
                    if let Some((r, q)) = hole {
                        ui.p.erase(r, q);
                    }
                    *out = ui.out;
                })
            })?;
            if fresh {
                let top = (y * k).round();
                l.visual.SetOffset(Vector3 { X: 0.0, Y: top, Z: 0.0 })?;
                if self.limit() > 0.0 {
                    soft_edges(cx.gfx, l, &self.scroller.cast()?, top, self.area.h * k, self.total * k, 26.0 * k)?;
                }
                kids.InsertAtBottom(&l.visual)?;
            }
        }
        match self.out.ring {
            Some((r, q)) => {
                if self.ring.is_none() {
                    let f = Frame::new(cx.gfx, (self.area.w * k, self.total * k), (2.0 * k).round(), cx.st.pal.accent)?;
                    kids.InsertAtTop(&f.visual)?;
                    self.ring = Some(f);
                }
                self.ring.as_ref().unwrap().go(px(r, k), q * k, cx.motion.follow(), Duration::ZERO)?;
            }
            None => {
                if let Some(f) = self.ring.take() {
                    kids.Remove(&f.visual)?;
                }
            }
        }
        match (self.out.caret, &self.caret) {
            (Some(r), Some(c)) => c.place(px(r, k))?,
            (Some(r), None) => {
                let c = Caret::new(cx.gfx, cx.st.pal.accent)?;
                kids.InsertAtTop(&c.visual)?;
                c.place(px(r, k))?;
                self.caret = Some(c);
            }
            (None, _) => {
                if let Some(c) = self.caret.take() {
                    kids.Remove(&c.visual)?;
                }
            }
        }
        Ok(())
    }
    /// Scroll no further than it takes to see all of `r`.
    fn show(&mut self, cx: &Cx, w: &What, r: Rect) -> Result<()> {
        let spring = cx.motion.follow().map(|s| Spring::new(s.omega, 1.0));
        // Clear of the edges, where everything fades. At the top the heading above it comes along.
        const EDGE: f32 = 24.0;
        if r.y < 60.0 {
            self.go(cx, w, 0.0, spring)
        } else if r.y - EDGE < self.scroll {
            self.go(cx, w, r.y - EDGE, spring)
        } else if r.bottom() + EDGE > self.scroll + self.area.h {
            self.go(cx, w, r.bottom() + EDGE - self.area.h, spring)
        } else {
            Ok(())
        }
    }
    fn limit(&self) -> f32 {
        (self.total - self.area.h).max(0.0)
    }
    /// Put the mark on the right edge where the scrolling has got to.
    fn mark(&self, k: f32, spring: Option<Spring>) -> Result<()> {
        let h = (self.area.h * self.area.h / self.total.max(1.0)).max(24.0);
        let y = (self.area.h - h) * self.scroll / self.limit().max(1.0);
        self.thumb.SetSize(Vector2 { X: (3.0 * k).round(), Y: h * k })?;
        glide(&self.thumb, ((self.area.w - 4.0) * k).round(), y * k, spring)
    }
    /// Be there from the start, without going there.
    fn stand(&mut self, cx: &Cx, w: &What, at: f32) -> Result<()> {
        self.scroll = at.clamp(0.0, self.limit());
        self.paint(cx, w, false, false, None)?;
        glide(&self.scroller, 0.0, -(self.scroll * cx.scale).round(), None)?;
        self.mark(cx.scale, None)
    }
    fn go(&mut self, cx: &Cx, w: &What, to: f32, spring: Option<Spring>) -> Result<()> {
        let to = to.clamp(0.0, self.limit());
        if to == self.scroll {
            return Ok(());
        }
        self.scroll = to;
        self.paint(cx, w, false, false, None)?;
        glide(&self.scroller, 0.0, -(to * cx.scale).round(), spring)?;
        // Show for a moment where we are.
        self.mark(cx.scale, spring)?;
        let a = cx.gfx.compositor.CreateScalarKeyFrameAnimation()?;
        for (t, v) in [(0.1, 1.0), (0.6, 1.0), (1.0, 0.0)] {
            a.InsertKeyFrame(t, v)?;
        }
        a.SetDuration(smooth_compose::glass::span(Duration::from_millis(900)))?;
        self.thumb.StartAnimation(h!("Opacity"), &a)
    }
}

/// A sprite on screen. A picture has two parts: the outer one glides to its place and grows under
/// the pointer, the picture inside gives way and hops.
struct Live {
    sprite: Sprite,
    pic: Option<(ContainerVisual, Layer)>,
    dot: Option<Frame>,
}

/// A place that was lifted out of what is painted, so that it can give way.
struct Pressed {
    place: Place,
    host: ContainerVisual,
    visual: ContainerVisual,
    layer: Layer,
    /// In units of the interface, on pixels, and the corners.
    r: Rect,
    q: f32,
    /// When it lies still again after it was let go.
    until: Option<Instant>,
}
impl Pressed {
    fn paint(&self, cx: &Cx, w: &What, whole: (f32, f32), time: Duration) -> Result<()> {
        self.layer.repaint(self.r.w, self.r.h, cx.scale, time, |p| {
            p.inner(rect(-self.r.x, -self.r.y, whole.0, whole.1), |p| {
                let mut ui = Ui::new(p, cx.st, cx.ctx);
                match self.place {
                    Place::Chrome(_) => views::draw(&mut ui, w),
                    Place::Body(_) => views::body(&mut ui, w),
                }
            })
        })
    }
}

/// What can happen to a picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Poke {
    Down,
    Up,
    /// So many units high.
    Hop(f32),
    /// The same, for what is being started.
    Launch(f32),
    Dip,
}
/// How far a hop goes when something opens, and when it only comes to the front.
pub const LEAP: f32 = 15.0;
pub const STEP: f32 = 6.0;

/// One content of the glass. Another panel is a new page fading in; another list under the
/// same chrome keeps this page and cross-fades only the list.
pub struct Page {
    pub root: ContainerVisual,
    above: ContainerVisual,
    chrome: Layer,
    size: Rect,
    body: Option<Body>,
    hover: Option<Frame>,
    ring: Option<Frame>,
    focus: Option<Frame>,
    caret: Option<Caret>,
    wave: Option<(Rect, Color, Wave)>,
    fall: Option<((Rect, Falls, Color), Fall)>,
    record: Option<(Rect, Rc<Bitmap>, Record)>,
    marquee: Option<(Rect, String, Marquee)>,
    digits: Vec<(&'static str, Digits)>,
    pressed: Option<Pressed>,
    sprites: HashMap<String, Live>,
    /// On their way out: from where to take them, and when.
    gone: Vec<(ContainerVisual, Visual, Instant)>,
    turned: bool,
    /// How far the mark has turned, in degrees, and the light around it.
    spun: Cell<f32>,
    halo: Option<play::Halo>,
    /// Follows the pointer, so it is not told where to be.
    pub held: Option<String>,
    fold: Option<Fold>,
    pub out: Out,
}

/// A section of the page is growing or shrinking: what is above it stays on the top edge of the glass,
/// what is below it on the bottom edge.
struct Fold {
    parts: Vec<Visual>,
    until: Instant,
}
/// Of sections that end at these places, on pages of these heights: where those that changed begin,
/// and where they end now.
fn stretch(was: &[f32], h0: f32, now: &[f32], h1: f32) -> Option<(f32, f32)> {
    if was.is_empty() || was.len() != now.len() {
        return None;
    }
    let all = |v: &[f32], h: f32| v.iter().copied().chain([h]).collect::<Vec<_>>();
    let (a, b) = (all(was, h0), all(now, h1));
    let long = |v: &[f32], i: usize| v[i] - if i > 0 { v[i - 1] } else { 0.0 };
    let differs: Vec<usize> = (0..a.len()).filter(|i| (long(&a, *i) - long(&b, *i)).abs() > 0.5).collect();
    let (first, last) = (*differs.first()?, *differs.last()?);
    Some((if first > 0 { b[first - 1] } else { 0.0 }, b[last]))
}

impl Page {
    fn new(cx: &Cx, glass: &Glass) -> Result<Page> {
        let c = &cx.gfx.compositor;
        let (root, above) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?);
        let chrome = cx.gfx.layer()?;
        root.Children()?.InsertAtTop(&chrome.visual)?;
        glass.content.Children()?.InsertAtTop(&root)?;
        glass.above.Children()?.InsertAtTop(&above)?;
        Ok(Page {
            root,
            above,
            chrome,
            size: Rect::default(),
            body: None,
            hover: None,
            ring: None,
            focus: None,
            caret: None,
            wave: None,
            fall: None,
            record: None,
            marquee: None,
            digits: vec![],
            pressed: None,
            sprites: HashMap::new(),
            gone: vec![],
            turned: false,
            spun: Cell::new(0.0),
            halo: None,
            held: None,
            fold: None,
            out: Out::default(),
        })
    }
    /// Everything is where it stays.
    fn unfold(&mut self, glass: &Glass) -> Result<()> {
        let Some(f) = self.fold.take() else { return Ok(()) };
        for v in &f.parts {
            self.drop_part(v);
        }
        self.chrome.visual.SetClip(None)?;
        if let Some(b) = &self.body {
            b.clip.StopAnimation(h!("Offset.Y"))?;
            b.clip.SetOffset(Vector3 { X: b.clip.Offset()?.X, Y: b.top, Z: 0.0 })?;
        }
        for v in [&self.root, &self.above] {
            glass.pin(v, self.size.w, self.size.h)?;
        }
        Ok(())
    }
    /// From a page that was `h0` high and looked like `was`. Sizes are in units of the interface.
    fn refold(&mut self, cx: &Cx, glass: &Glass, old: &Out, h0: f32, was: &CompositionSurfaceBrush, h1: f32) -> Result<()> {
        let (c, k) = (&cx.gfx.compositor, cx.scale);
        let (Some((top, end)), Some(now)) = (stretch(&old.cuts, h0, &self.out.cuts, h1), self.chrome.picture()) else { return Ok(()) };
        let (w, h, top, end, h0) = (self.size.w, self.size.h, (top * k).round(), (end * k).round(), (h0 * k).round());
        let tail = h - end;
        // What was unfolded is rolled up as it was; everything else shows what it is now.
        let rolls = old.open.filter(|_| self.out.open.is_none());
        let (brush, from, long) = match rolls {
            Some(d) => (was, d, h0 - tail - top),
            None => (&now, self.out.open.filter(|_| old.open.is_none()).unwrap_or(0.0), end - top),
        };
        let from = (from * k).round();
        let kids = self.root.Children()?;
        // A piece of a page: all of it, moved up inside of a window.
        let piece = |b: &CompositionSurfaceBrush, y: f32, high: f32| -> Result<(ContainerVisual, SpriteVisual)> {
            let (v, s) = (c.CreateContainerVisual()?, c.CreateSpriteVisual()?);
            v.SetClip(&c.CreateInsetClip()?)?;
            s.SetBrush(b)?;
            s.SetSize(Vector2 { X: w, Y: high })?;
            s.SetOffset(Vector3 { X: 0.0, Y: -y, Z: 0.0 })?;
            v.Children()?.InsertAtTop(&s)?;
            kids.InsertAbove(&v, &self.chrome.visual)?;
            Ok((v, s))
        };
        let (mid, sheet) = piece(brush, top, h.max(h0))?;
        mid.SetOffset(Vector3 { X: 0.0, Y: top, Z: 0.0 })?;
        glass.tie(&mid, h!("Size"), &format!("Vector2({w}, Clamp(g.h - {}, 0, {}))", tail + top, long.max(0.0)))?;
        if from > 0.0 && h != h0 {
            let (low, high) = (h.min(h0), h.max(h0));
            glass.tie(&sheet, h!("Offset.Y"), &format!("-{top} - {from} * (1 - Clamp((g.h - {low}) / {}, 0, 1))", high - low))?;
        }
        let (low, _) = piece(&now, end, h)?;
        low.SetSize(Vector2 { X: w, Y: tail })?;
        glass.tie(&low, h!("Offset.Y"), &format!("g.h - {tail}"))?;
        let clip = c.CreateInsetClip()?;
        clip.SetBottomInset(h - top)?;
        self.chrome.visual.SetClip(&clip)?;
        if let Some(b) = self.body.as_ref().filter(|b| b.top >= end) {
            glass.tie(&b.clip, h!("Offset.Y"), &format!("{} + g.h - {h}", b.top))?;
        }
        for v in [&self.root, &self.above] {
            glass.hang(v, w, h)?;
        }
        self.fold = Some(Fold { parts: vec![mid.cast()?, low.cast()?], until: Instant::now() + Duration::from_millis(400) });
        Ok(())
    }

    fn drop_part(&self, v: &impl Interface) {
        if let Ok(v) = v.cast::<Visual>() {
            let _ = self.root.Children().and_then(|c| c.Remove(&v));
        }
    }

    /// Something that moves by itself goes out instead of being gone.
    fn let_go(&mut self, cx: &Cx, v: &impl Interface) -> Result<()> {
        let out = cx.motion.popover();
        let v: Visual = v.cast()?;
        fade(&v, None, 0.0, out, Duration::ZERO)?;
        self.gone.push((self.root.clone(), v, Instant::now() + out));
        Ok(())
    }
    /// The list that was there fades out under the new one, then goes.
    fn retire(&mut self, cx: &Cx, old: Body) -> Result<()> {
        let out = cx.motion.content_out();
        fade(&old.clip, None, 0.0, out, Duration::ZERO)?;
        self.gone.push((self.root.clone(), old.clip.cast()?, Instant::now() + out));
        Ok(())
    }

    /// `at`: the glass' target in units of the interface. `swap`: another list under the same
    /// chrome, so the list cross-fades and starts at its top, however alike the two lists are.
    fn paint(&mut self, cx: &Cx, glass: &Glass, w: &What, at: Rect, swap: bool) -> Result<()> {
        let k = cx.scale;
        let p = px(at, k);
        let grows = p.h != self.size.h && p.w == self.size.w && !self.out.cuts.is_empty() && !cx.motion.blend().is_zero() && glass.visible();
        let was = (self.out.cuts.clone(), self.out.open, self.size.h / k);
        if (p.w, p.h) != (self.size.w, self.size.h) {
            self.unfold(glass)?;
            self.size = p;
            glass.pin(&self.root, p.w, p.h)?;
            glass.pin(&self.above, p.w, p.h)?;
            // These are as large as the page.
            for f in [self.hover.take(), self.ring.take(), self.focus.take()].into_iter().flatten() {
                self.drop_part(&f.visual);
            }
        }
        // What lies still again goes back to where it came from.
        // A place that is put back is not to be seen twice.
        let soft = !self.pressed.as_ref().is_some_and(|p| swap || p.until.is_some_and(|t| Instant::now() >= t));
        if !soft {
            self.lay_down();
        }
        let old = if grows { self.chrome.lend() } else { None };
        self.chrome(cx, w, (at.w, at.h), soft)?;
        self.parts(cx)?;
        self.sprites(cx)?;
        match self.out.body {
            Some((area, total)) => {
                if swap || self.body.as_ref().is_none_or(|b| b.area != area || b.total != total) {
                    let was = self.body.take();
                    let mut b = Body::new(cx, &self.root, area, total)?;
                    if swap {
                        b.scroll = 0.0;
                        fade(&b.clip, Some(0.0), 1.0, cx.motion.content_in(), Duration::ZERO)?;
                        if let Some(old) = was {
                            self.retire(cx, old)?;
                        }
                    } else if let Some(old) = was {
                        self.drop_part(&old.clip);
                        b.scroll = old.scroll.clamp(0.0, b.limit());
                        if old.area == area {
                            b.before = old.strips;
                        }
                        glide(&b.scroller, 0.0, -(b.scroll * k).round(), None)?;
                    }
                    // It must be in its place before it is seen for the first time.
                    b.mark(k, None)?;
                    self.body = Some(b);
                }
                let hole = self.hole(false);
                let b = self.body.as_mut().unwrap();
                b.paint(cx, w, true, soft, hole)?;
                b.before.clear();
            }
            None => {
                if let Some(b) = self.body.take() {
                    if swap {
                        self.retire(cx, b)?;
                    } else {
                        self.drop_part(&b.clip);
                    }
                }
            }
        }
        // Is it still there, and where it was?
        if let Some(p) = &self.pressed {
            let whole = match p.place {
                Place::Chrome(_) => (at.w, at.h),
                Place::Body(_) => self.body.as_ref().map_or((0.0, 0.0), |b| (b.area.w, b.total)),
            };
            if self.spot(p.place).is_some_and(|s| on_pixels(s.r, k) == p.r) {
                p.paint(cx, w, whole, cx.motion.blend())?;
            } else {
                let body = matches!(p.place, Place::Body(_));
                self.lay_down();
                match &mut self.body {
                    Some(b) if body => b.paint(cx, w, true, false, None)?,
                    _ => self.chrome(cx, w, (at.w, at.h), false)?,
                }
            }
        }
        if swap {
            // Places have new numbers: no frame may stay on the place it had.
            self.hover(cx, None)?;
            self.focus(cx, w, None)?;
        }
        if let Some(b) = old {
            self.refold(cx, glass, &Out { cuts: was.0, open: was.1, ..Out::default() }, was.2, &b, at.h)?;
        }
        Ok(())
    }

    fn chrome(&mut self, cx: &Cx, w: &What, size: (f32, f32), soft: bool) -> Result<()> {
        let mut out = Out::default();
        let hole = self.hole(true);
        let time = if soft && self.caret.is_none() { cx.motion.blend() } else { Duration::ZERO };
        self.chrome.repaint(size.0, size.1, cx.scale, time, |p| {
            let mut ui = Ui::new(p, cx.st, cx.ctx);
            views::draw(&mut ui, w);
            if let Some((r, q)) = hole {
                ui.p.erase(r, q);
            }
            out = ui.out;
        })?;
        self.out = out;
        Ok(())
    }
    fn hole(&self, chrome: bool) -> Option<(Rect, f32)> {
        self.pressed.as_ref().filter(|p| matches!(p.place, Place::Chrome(_)) == chrome).map(|p| (p.r, p.q))
    }
    /// It is painted with the rest again; the caller sees to that.
    fn lay_down(&mut self) {
        if let Some(p) = self.pressed.take() {
            let _ = p.host.Children().and_then(|c| c.Remove(&p.visual));
        }
    }
    /// Take a button out of the picture and let it give way.
    fn lift_out(&mut self, cx: &Cx, w: &What, place: Place) -> Result<()> {
        let k = cx.scale;
        let spring = cx.motion.feedback();
        if !cx.st.cfg.look.fx.press || spring.is_none() || matches!(w, What::Island(_)) || matches!(place, Place::Body(_)) && self.body.is_none() {
            return Ok(());
        }
        let Some((r, q)) = self.spot(place).and_then(|s| Some((s, s.glow?))).filter(|(s, _)| s.pic.is_none() && !matches!(s.role, Role::Slider | Role::Field) && s.r.h < 200.0).map(|(s, q)| (s.r, q))
        else {
            return Ok(());
        };
        let whole = match (place, &self.body) {
            (Place::Body(_), Some(b)) => rect(0.0, 0.0, b.area.w, b.total),
            _ => rect(0.0, 0.0, self.size.w / k, self.size.h / k),
        };
        let r = on_pixels(r, k);
        if r.w < 8.0 || r.h < 8.0 || r.x < 0.0 || r.y < 0.0 || r.right() > whole.w + 0.5 || r.bottom() > whole.h + 0.5 {
            return Ok(());
        }
        let was = self.pressed.as_ref().map(|p| matches!(p.place, Place::Body(_)));
        self.lay_down();
        let c = &cx.gfx.compositor;
        let (visual, layer) = (c.CreateContainerVisual()?, cx.gfx.layer()?);
        visual.Children()?.InsertAtTop(&layer.visual)?;
        let a = px(r, k);
        visual.SetSize(Vector2 { X: a.w, Y: a.h })?;
        visual.SetOffset(Vector3 { X: a.x, Y: a.y, Z: 0.0 })?;
        visual.SetCenterPoint(Vector3 { X: a.w / 2.0, Y: a.h / 2.0, Z: 0.0 })?;
        let geo = c.CreateRoundedRectangleGeometry()?;
        geo.SetSize(Vector2 { X: a.w, Y: a.h })?;
        let round = (q * k).min(a.w / 2.0).min(a.h / 2.0);
        geo.SetCornerRadius(Vector2 { X: round, Y: round })?;
        visual.SetClip(&c.CreateGeometricClipWithGeometry(&geo)?)?;
        let host = match (place, &self.body) {
            (Place::Body(_), Some(b)) => {
                b.scroller.Children()?.InsertBelow(&visual, &b.hover.visual)?;
                b.scroller.clone()
            }
            _ => {
                self.root.Children()?.InsertAbove(&visual, &self.chrome.visual)?;
                self.root.clone()
            }
        };
        let p = Pressed { place, host, visual, layer, r, q, until: None };
        p.paint(cx, w, (whole.w, whole.h), Duration::ZERO)?;
        // As much on all sides as a finger would push it in, whatever its size.
        let far = 1.0 - (7.0 / r.w.max(r.h)).clamp(0.02, 0.1);
        scale(&p.visual, None, far, spring, Duration::ZERO)?;
        self.pressed = Some(p);
        let body = matches!(place, Place::Body(_));
        if !body || was == Some(false) {
            self.chrome(cx, w, (self.size.w / k, self.size.h / k), false)?;
        }
        let hole = self.hole(false);
        if body || was == Some(true) {
            if let Some(b) = &mut self.body {
                b.paint(cx, w, true, false, hole)?;
            }
        }
        Ok(())
    }

    /// This page is seen only where the tide has not been yet.
    fn ebb(&self, t: &play::Tide, k: f32) -> Result<()> {
        t.cover(&self.chrome)?;
        // What is not painted on a layer goes the moment the tide passes it.
        let goes = |v: &Visual, x: f32, y: f32| -> Result<()> {
            let (o, s) = (v.Offset()?, v.Size()?);
            let short = Duration::from_millis(60);
            fade(v, None, 0.0, short, t.when(x + o.X + s.X / 2.0, y + o.Y + s.Y / 2.0).saturating_sub(short / 2))
        };
        for v in self.root.Children()?.into_iter().filter(|v| *v != self.chrome.visual.cast().unwrap()) {
            if self.body.as_ref().is_none_or(|b| b.clip.cast::<Visual>().ok().as_ref() != Some(&v)) {
                goes(&v, 0.0, 0.0)?;
            }
        }
        if let Some(b) = &self.body {
            let (x, y) = ((b.area.x * k).round(), (b.area.y * k).round() - (b.scroll * k).round());
            for (i, l) in &b.strips {
                t.from(x, y + (*i as f32 * TILE * k).round()).cover(l)?;
            }
            for v in b.scroller.Children()?.into_iter() {
                if !b.strips.values().any(|l| l.visual.cast::<Visual>().ok().as_ref() == Some(&v)) {
                    goes(&v, x, y)?;
                }
            }
        }
        for v in self.above.Children()? {
            goes(&v, 0.0, 0.0)?;
        }
        Ok(())
    }

    fn parts(&mut self, cx: &Cx) -> Result<()> {
        let (k, pal, kids) = (cx.scale, &cx.st.pal, self.root.Children()?);
        let area = (self.size.w, self.size.h);
        match self.out.ring {
            Some((r, q)) => {
                if self.ring.is_none() {
                    let f = Frame::new(cx.gfx, area, (2.0 * k).round(), pal.accent)?;
                    kids.InsertAtTop(&f.visual)?;
                    self.ring = Some(f);
                }
                self.ring.as_ref().unwrap().go(px(r, k), q * k, cx.motion.follow(), Duration::ZERO)?;
            }
            None => {
                if let Some(f) = self.ring.take() {
                    self.drop_part(&f.visual);
                }
            }
        }
        match self.out.wave {
            Some((r, c)) => {
                let r = px(r, k);
                match &mut self.wave {
                    Some((at, col, w)) if *at == r => {
                        if *col != c {
                            *col = c;
                            w.color(cx.gfx, c)?;
                        }
                    }
                    _ => {
                        if let Some(w) = self.wave.take() {
                            self.drop_part(&w.2.visual);
                        }
                        let w = Wave::new(cx.gfx, r, c)?;
                        // Under the words, where there are any.
                        kids.InsertAtBottom(&w.visual)?;
                        fade(&w.visual, Some(0.0), 1.0, cx.motion.popover(), Duration::ZERO)?;
                        self.wave = Some((r, c, w));
                    }
                }
            }
            None => {
                if let Some(w) = self.wave.take() {
                    self.let_go(cx, &w.2.visual)?;
                }
            }
        }
        let falls = self.out.fall.filter(|_| !cx.motion.reduced);
        if self.fall.as_ref().map(|f| f.0) != falls {
            if let Some(f) = self.fall.take() {
                self.let_go(cx, &f.1.visual)?;
            }
            if let Some((r, what, col)) = falls {
                let f = Fall::new(cx.gfx, px(r, k), k, what, col)?;
                kids.InsertAtBottom(&f.visual)?;
                self.fall = Some(((r, what, col), f));
            }
        }
        match self.out.record.clone() {
            Some((r, cover, on)) => {
                let r = px(r, k);
                if self.record.as_ref().is_none_or(|x| x.0 != r || !Rc::ptr_eq(&x.1, &cover) || x.2.stale()) {
                    if let Some(x) = self.record.take() {
                        self.let_go(cx, x.2.visual())?;
                    }
                    let x = Record::new(cx.gfx, r, k, &cover)?;
                    kids.InsertAtTop(x.visual())?;
                    fade(x.visual(), Some(0.0), 1.0, cx.motion.popover(), Duration::ZERO)?;
                    self.record = Some((r, cover, x));
                }
                self.record.as_ref().unwrap().2.turn(on)?;
            }
            None => {
                if let Some(x) = self.record.take() {
                    self.let_go(cx, x.2.visual())?;
                }
            }
        }
        match self.out.marquee.clone() {
            Some((r, t, s)) => {
                let r = px(r, k);
                if self.marquee.as_ref().is_none_or(|m| m.0 != r || m.1 != t) {
                    if let Some(m) = self.marquee.take() {
                        self.let_go(cx, &m.2.visual)?;
                    }
                    let m = Marquee::new(cx.gfx, r, k, &t, s)?;
                    kids.InsertAtTop(&m.visual)?;
                    fade(&m.visual, Some(0.0), 1.0, cx.motion.popover(), Duration::ZERO)?;
                    self.marquee = Some((r, t, m));
                }
            }
            None => {
                if let Some(m) = self.marquee.take() {
                    self.let_go(cx, &m.2.visual)?;
                }
            }
        }
        for (name, r, text, style) in self.out.digits.clone() {
            let (on, time) = (cx.motion.panel(), cx.motion.content_in());
            match self.digits.iter_mut().find(|d| d.0 == name) {
                Some((_, d)) => {
                    for v in d.set(cx.gfx, r, k, &text, style, on, time)? {
                        self.gone.push((d.visual.clone(), v, Instant::now() + time));
                    }
                }
                None => {
                    let d = Digits::new(cx.gfx, r, k, &text, style)?;
                    kids.InsertAtTop(&d.visual)?;
                    self.digits.push((name, d));
                }
            }
        }
        let names: Vec<_> = self.out.digits.iter().map(|d| d.0).collect();
        self.digits.retain(|(n, d)| names.contains(n) || kids.Remove(&d.visual).is_err());
        match self.out.caret {
            Some(r) => {
                if self.caret.is_none() {
                    let c = Caret::new(cx.gfx, pal.accent)?;
                    kids.InsertAtTop(&c.visual)?;
                    self.caret = Some(c);
                }
                self.caret.as_ref().unwrap().place(px(r, k))?;
            }
            None => {
                if let Some(c) = self.caret.take() {
                    self.drop_part(&c.visual);
                }
            }
        }
        Ok(())
    }

    /// Match the sprites on screen with the ones the view declared: move, change, add, remove.
    fn sprites(&mut self, cx: &Cx) -> Result<()> {
        let k = cx.scale;
        let kids = self.above.Children()?;
        let list = std::mem::take(&mut self.out.sprites);
        let first = self.sprites.is_empty();
        let mut old = std::mem::take(&mut self.sprites);
        let ringed: Vec<String> = list.iter().filter_map(|s| s.key.strip_prefix("ring:")).map(String::from).collect();
        for s in &list {
            let r = px(s.r, k);
            let was = old.remove(&s.key);
            let fresh = was.is_none();
            let mut live = was.unwrap_or(Live { sprite: s.clone(), pic: None, dot: None });
            let q = r.h / 2.0;
            match &s.draw {
                Drawn::Dot(col) | Drawn::Pulse(col) | Drawn::Breath(col) => {
                    let pulse = matches!(s.draw, Drawn::Pulse(_));
                    if live.dot.is_none() {
                        let f = Frame::new(cx.gfx, (self.size.w * 4.0, self.size.h * 2.0), 0.0, *col)?;
                        kids.InsertAtBottom(&f.visual)?;
                        live.dot = Some(f);
                    }
                    let d = live.dot.as_ref().unwrap();
                    if live.sprite.draw != s.draw {
                        d.color(cx.gfx, *col)?;
                    }
                    d.go(r, if pulse { r.h * PULSE } else { q }, cx.motion.follow(), cx.motion.content_in())?;
                    if let Some(every) = s.draw.beat().filter(|_| fresh && !cx.motion.reduced) {
                        d.pulse(every)?;
                    }
                }
                _ => {
                    let resized = live.sprite.r.w != s.r.w;
                    let changed = live.sprite.draw != s.draw || resized;
                    if live.pic.is_none() {
                        let (holder, l) = (cx.gfx.compositor.CreateContainerVisual()?, cx.gfx.layer()?);
                        holder.Children()?.InsertAtTop(&l.visual)?;
                        kids.InsertAtTop(&holder)?;
                        live.pic = Some((holder, l));
                    }
                    let (holder, l) = live.pic.as_ref().unwrap();
                    if fresh || changed || l.stale() {
                        // Twice the pixels where the picture may grow.
                        let more = if s.magnify { 2.0 } else { 1.0 };
                        let time = if fresh || resized || s.draw == Drawn::Mark { Duration::ZERO } else { cx.motion.blend() };
                        l.repaint(s.r.w, s.r.h, k * more, time, |p| {
                            let a = p.area();
                            draw_sprite(p, &cx.st.pal, &s.draw, a)
                        })?;
                        l.stretch()?;
                        l.visual.SetSize(Vector2 { X: r.w, Y: r.h })?;
                        holder.SetSize(Vector2 { X: r.w, Y: r.h })?;
                    }
                    // A ring and what is in it stand where the picture alone would, so that they grow as one.
                    let alone = match s.draw {
                        Drawn::Ring(..) => r.h / views::bar::RINGED.0,
                        _ if ringed.contains(&s.key) => r.h / views::bar::RINGED.1,
                        _ => r.h,
                    };
                    let stands = (r.h - alone) / 2.0 + self.ground(cx, alone);
                    if fresh || changed {
                        // It stands on the edge of the screen; the mark turns and a ring opens around its middle.
                        let ground = if matches!(s.draw, Drawn::Mark | Drawn::Ring(..)) { r.h / 2.0 } else { stands };
                        l.visual.SetCenterPoint(Vector3 { X: r.w / 2.0, Y: ground, Z: 0.0 })?;
                    }
                    if s.draw == Drawn::Mark {
                        match &self.halo {
                            Some(h) if !fresh => h.color(cx.st.pal.accent)?,
                            _ => {
                                l.visual.SetRotationAngleInDegrees(self.spun.get())?;
                                let h = play::Halo::new(l, cx.st.pal.accent, k)?;
                                h.light(self.turned, Duration::ZERO)?;
                                self.halo = Some(h);
                            }
                        }
                    }
                    if (fresh || changed) && s.magnify {
                        holder.SetCenterPoint(Vector3 { X: r.w / 2.0, Y: stands, Z: 0.0 })?;
                        if fresh && cx.st.cfg.bar.magnify && !cx.motion.reduced {
                            cx.lens.attach(&holder.cast()?, 92.0 * views::bar::zoom(cx.st) * k, GROWTH)?;
                        }
                    }
                    if self.held.as_deref() != Some(&s.key) {
                        // Another size is there at once, and so is its place.
                        glide(holder, r.x, r.y, cx.motion.follow().filter(|_| !fresh && !resized))?;
                    }
                    if fresh && !first {
                        fade(holder, Some(0.0), 1.0, cx.motion.content_in(), Duration::ZERO)?;
                        scale(&l.visual, Some(0.35), 1.0, cx.motion.bounce(), Duration::ZERO)?;
                    }
                }
            }
            live.sprite = s.clone();
            self.sprites.insert(s.key.clone(), live);
        }
        let out = cx.motion.popover();
        for (_, l) in old {
            let v: Visual = match (&l.pic, &l.dot) {
                (Some((holder, l)), _) => {
                    zoom(&l.visual, None, 0.4, out)?;
                    holder.cast()?
                }
                (_, Some(d)) => d.visual.cast()?,
                _ => continue,
            };
            fade(&v, None, 0.0, out, Duration::ZERO)?;
            self.gone.push((self.above.clone(), v, Instant::now() + out));
        }
        self.out.sprites = list;
        Ok(())
    }
    /// Put a held sprite under the pointer.
    pub fn carry(&self, key: &str, x: f32, k: f32) -> Result<()> {
        if let Some((l, s)) = self.sprites.get(key).and_then(|l| Some((l.pic.as_ref()?, &l.sprite))) {
            glide(&l.0, ((x - s.r.w / 2.0) * k).round(), (s.r.y * k).round(), None)?;
        }
        Ok(())
    }

    /// The side of a picture that is towards the edge of the screen.
    fn ground(&self, cx: &Cx, h: f32) -> f32 {
        if crate::layout::apps_low(cx.st) {
            h
        } else {
            0.0
        }
    }
    /// Let a picture feel what happened to it.
    pub fn poke(&self, cx: &Cx, key: &str, p: Poke) -> Result<()> {
        let Some((_, l)) = self.sprites.get(key).and_then(|l| l.pic.as_ref()) else { return Ok(()) };
        let up = if crate::layout::apps_low(cx.st) { cx.scale } else { -cx.scale };
        let v: Visual = l.visual.cast()?;
        match p {
            _ if cx.motion.reduced => Ok(()),
            // It turns whenever it is pressed; when Start opens, that does it.
            Poke::Down if self.turned && self.sprites[key].sprite.draw == Drawn::Mark => {
                self.spin(cx)?;
                scale(&v, None, 0.8, cx.motion.feedback(), Duration::ZERO)
            }
            Poke::Down => scale(&v, None, 0.8, cx.motion.feedback(), Duration::ZERO),
            Poke::Up => scale(&v, None, 1.0, cx.motion.bounce(), Duration::ZERO),
            Poke::Hop(_) if cx.motion.hop().is_zero() => scale(&v, None, 1.0, cx.motion.bounce(), Duration::ZERO),
            Poke::Launch(high) => play::hop(&v, high * up, cx.motion.launch()),
            // A smaller hop takes less time.
            Poke::Hop(high) => play::hop(&v, high * up, cx.motion.hop().mul_f32((high / LEAP).sqrt().min(1.0))),
            Poke::Dip => play::dip(&v, 7.0 * up, cx.motion.bounce()),
        }
    }
    /// The pictures come out one after another, starting at the pointer. `x` is where that is on the page.
    pub fn emerge(&self, cx: &Cx, x: f32, after: Duration) -> Result<()> {
        let down = if crate::layout::apps_low(cx.st) { 30.0 } else { -30.0 } * cx.scale;
        for l in self.sprites.values().filter(|l| l.sprite.magnify) {
            let Some((_, p)) = &l.pic else { continue };
            let far = (l.sprite.r.cx() - x).abs();
            let after = after + cx.motion.wave(far * 2.2);
            let on = cx.motion.emerge((1.0 - far / 400.0).max(0.0));
            go(&p.visual, h!("Offset.Y"), on.map(|_| down), 0.0, on, after)?;
            scale(&p.visual, on.map(|_| 0.3), 1.0, on, after)?;
        }
        Ok(())
    }
    /// The pictures shrink into those `small` ones, places on this page and how much is to be seen there, or
    /// grow out of them, one after another. What has none there comes and goes where it is. `fresh`: nothing was
    /// to be seen before. Returns when the last one is there.
    pub fn fold(&self, cx: &Cx, small: &HashMap<String, (Rect, f32)>, away: bool, fresh: bool) -> Result<Duration> {
        let motion = &cx.motion;
        let time = motion.popover();
        // The one that is ahead goes first, so that none flies through another.
        let mut order: Vec<(&str, f32)> = self.sprites.values().filter(|l| l.pic.is_some()).map(|l| (l.sprite.key.as_str(), l.sprite.r.cx())).filter(|l| !away || small.contains_key(l.0)).collect();
        order.sort_by(|a, b| if away { a.1.total_cmp(&b.1) } else { b.1.total_cmp(&a.1) });
        let turn = |key: &str| {
            let n = order.iter().position(|o| o.0 == key).filter(|_| away || fresh);
            n.map_or(Duration::ZERO, |n| motion.turn(n, order.len()))
        };
        for (key, l) in &self.sprites {
            // From there to its place, or from wherever it is to there.
            let way = |there: f32, here: f32| if away { (None, there) } else { (fresh.then_some(there), here) };
            if let Some(d) = &l.dot {
                let (from, to) = way(0.0, 1.0);
                if let Some(every) = l.sprite.draw.beat().filter(|_| !away && !motion.reduced) {
                    d.pulse(every)?;
                } else {
                    // Below its picture once that has come.
                    let after = if away { Duration::ZERO } else { turn(key.split_once(':').map_or(key, |k| k.1)) + motion.popover() };
                    fade(&d.visual, from, to, time, if fresh { after } else { Duration::ZERO })?;
                }
            }
            let Some((_, p)) = &l.pic else { continue };
            let (big, after) = (l.sprite.r, turn(key));
            let (x, y, size, seen) = small.get(key).map_or((0.0, 0.0, 0.3, 0.0), |(s, seen)| ((s.cx() - big.cx()) * cx.scale, (s.bottom() - big.bottom()) * cx.scale, s.w / big.w, *seen));
            for (name, there) in [(h!("Offset.X"), x), (h!("Offset.Y"), y)] {
                let (from, to) = way(there, 0.0);
                go(&p.visual, name, from, to, motion.dart(), after)?;
            }
            let (from, to) = way(size, 1.0);
            scale(&p.visual, from, to, if away { motion.dart() } else { motion.emerge(0.2) }, after)?;
            let (from, to) = way(seen, 1.0);
            fade(&p.visual, from, to, time, after)?;
        }
        Ok(motion.turn(order.len().saturating_sub(1), order.len()) + motion.landed())
    }
    fn spin(&self, cx: &Cx) -> Result<()> {
        let time = cx.motion.whirl();
        match self.sprites.values().find(|l| l.sprite.draw == Drawn::Mark).and_then(|l| l.pic.as_ref()) {
            Some((_, l)) if !cx.motion.reduced && !time.is_zero() => {
                self.spun.set(self.spun.get() + 360.0);
                play::spin(&l.visual.cast()?, self.spun.get(), time)
            }
            _ => Ok(()),
        }
    }
    /// The mark turns once when Start opens, and shines for as long as it is there.
    pub fn turn(&mut self, cx: &Cx, on: bool) -> Result<()> {
        if std::mem::replace(&mut self.turned, on) == on {
            return Ok(());
        }
        if let Some(h) = &self.halo {
            h.light(on, cx.motion.content_in())?;
        }
        if on {
            self.spin(cx)?;
        }
        Ok(())
    }

    /// A place gives way under the finger and lights up from there; `None` when it is let go.
    pub fn press(&mut self, cx: &Cx, w: &What, p: Place, at: Option<(f32, f32)>) -> Result<()> {
        let k = cx.scale;
        if at.is_some() {
            self.lift_out(cx, w, p)?;
        } else if let Some(p) = self.pressed.as_mut().filter(|p| p.until.is_none()) {
            scale(&p.visual, None, 1.0, cx.motion.bounce(), Duration::ZERO)?;
            p.until = Some(Instant::now() + cx.motion.bounce().map_or(Duration::ZERO, |s| Duration::from_secs_f32(s.settle(0.01))));
        }
        let frame = match p {
            Place::Chrome(_) => self.hover.as_ref(),
            Place::Body(_) => self.body.as_ref().map(|b| &b.hover),
        };
        if let Some(f) = frame {
            let (by, on) = if at.is_some() { (2.0 * k, cx.motion.feedback()) } else { (0.0, cx.motion.bounce()) };
            f.squeeze(by, on)?;
        }
        let time = cx.motion.bloom();
        let Some(((x, y), (r, q))) = at.zip(self.spot(p).and_then(|s| Some((s.r, s.glow?)))).filter(|_| !time.is_zero()) else { return Ok(()) };
        let c = cx.st.pal.glow;
        let light = c.alpha((c.a * 3.2).min(0.5));
        // Above what is painted, below what moves.
        let (host, above, x, y): (_, Visual, _, _) = match (p, &self.body) {
            (Place::Body(_), Some(b)) => (b.scroller.clone(), b.hover.visual.cast()?, x - b.area.x, y - b.area.y + b.scroll),
            _ => (self.root.clone(), self.pressed.as_ref().filter(|q| q.place == p).map_or(self.chrome.visual.cast()?, |q| q.visual.cast().unwrap()), x, y),
        };
        let v = play::bloom(cx.gfx, px(r, k), q * k, (x * k, y * k), light, time)?;
        host.Children()?.InsertAbove(&v, &above)?;
        self.gone.push((host, v.cast()?, Instant::now() + time));
        Ok(())
    }

    pub fn levels(&self, v: &[f32; smooth_compose::parts::BARS], time: Duration) {
        if let Some(w) = &self.wave {
            let _ = w.2.set(v, time);
        }
    }
    pub fn has_wave(&self) -> bool {
        self.wave.is_some()
    }

    /// What is at a point of the page. Later spots lie on top of earlier ones.
    pub fn hit(&self, x: f32, y: f32) -> Option<Place> {
        if let Some(b) = self.body.as_ref().filter(|b| b.area.contains(x, y)) {
            let (bx, by) = (x - b.area.x, y - b.area.y + b.scroll);
            return b.out.spots.iter().rposition(|s| s.r.contains(bx, by)).map(Place::Body);
        }
        self.out.spots.iter().rposition(|s| s.r.contains(x, y)).map(Place::Chrome)
    }
    pub fn spots(&self) -> &[Spot] {
        &self.out.spots
    }
    pub fn spot(&self, p: Place) -> Option<&Spot> {
        match p {
            Place::Chrome(i) => self.out.spots.get(i),
            Place::Body(i) => self.body.as_ref()?.out.spots.get(i),
        }
    }
    /// Where a spot is on the page, scrolling included.
    pub fn place(&self, p: Place) -> Option<Rect> {
        let r = self.spot(p)?.r;
        Some(match (p, &self.body) {
            (Place::Body(_), Some(b)) => r.offset(b.area.x, b.area.y - b.scroll),
            _ => r,
        })
    }
    /// Whether something in the scrolled part can be seen.
    pub fn in_view(&self, r: Rect) -> bool {
        self.body.as_ref().is_none_or(|b| r.bottom() > b.area.y + 2.0 && r.y < b.area.bottom() - 2.0)
    }
    /// All places in reading order: what is above the scrolled part, the part itself, the rest.
    pub fn order(&self) -> Vec<Place> {
        let chrome = (0..self.out.spots.len()).map(Place::Chrome);
        let Some(b) = &self.body else { return chrome.collect() };
        let (top, bottom): (Vec<_>, Vec<_>) = chrome.partition(|p| matches!(p, Place::Chrome(i) if self.out.spots[*i].r.y < b.area.y));
        top.into_iter().chain((0..b.out.spots.len()).map(Place::Body)).chain(bottom).collect()
    }
    /// The place of a field's text on the page and the size of its letters.
    pub fn edit(&self, f: Field) -> Option<(Rect, f32)> {
        let find = |o: &Out| o.edits.iter().find(|e| e.0 == f).map(|e| (e.1, e.2));
        find(&self.out).or_else(|| {
            let b = self.body.as_ref()?;
            find(&b.out).map(|(r, s)| (r.offset(b.area.x, b.area.y - b.scroll), s))
        })
    }
    /// The caret on the page, for input methods.
    pub fn caret(&self) -> Option<Rect> {
        self.out.caret.or_else(|| {
            let b = self.body.as_ref()?;
            b.out.caret.map(|r| r.offset(b.area.x, b.area.y - b.scroll))
        })
    }

    pub fn hover(&mut self, cx: &Cx, p: Option<Place>) -> Result<()> {
        // While it unfolds, things are not yet where they will be.
        let p = p.filter(|_| self.fold.is_none());
        let k = cx.scale;
        let glow = p.and_then(|p| self.spot(p).and_then(|s| Some((p, s.r, s.glow?))));
        let (time, spring) = (cx.motion.content_in().mul_f32(0.6), cx.motion.feedback());
        // Within a list the highlight slides, across the page it does not.
        let near = |f: &Frame, r: Rect| {
            spring.filter(|_| {
                f.at().is_some_and(|a| (a.w - r.w).abs() < 1.0 && (a.cx() - r.cx()).abs().min((a.cy() - r.cy()).abs()) < 1.0 && (a.cx() - r.cx()).hypot(a.cy() - r.cy()) < r.w.max(r.h) * 1.6)
            })
        };
        let mut done = [false; 2];
        match glow {
            Some((Place::Chrome(_), r, q)) => {
                if self.hover.is_none() {
                    let f = Frame::new(cx.gfx, (self.size.w, self.size.h), 0.0, cx.st.pal.glow)?;
                    self.root.Children()?.InsertAbove(&f.visual, &self.chrome.visual)?;
                    self.hover = Some(f);
                }
                let f = self.hover.as_ref().unwrap();
                let r = px(r, k);
                f.go(r, q * k, near(f, r), time)?;
                done[0] = true;
            }
            Some((Place::Body(_), r, q)) => {
                if let Some(b) = &self.body {
                    let r = px(r, k);
                    b.hover.go(r, q * k, near(&b.hover, r), time)?;
                    done[1] = true;
                }
            }
            None => {}
        }
        if let Some(f) = self.hover.as_ref().filter(|_| !done[0]) {
            f.hide(time)?;
        }
        if let Some(b) = self.body.as_ref().filter(|_| !done[1]) {
            b.hover.hide(time)?;
        }
        Ok(())
    }

    /// The frame that shows where the keyboard is.
    pub fn focus(&mut self, cx: &Cx, w: &What, p: Option<Place>) -> Result<()> {
        if let Some(f) = &self.focus {
            f.hide(Duration::ZERO)?;
        }
        if let Some(f) = self.body.as_ref().and_then(|b| b.focus.as_ref()) {
            f.hide(Duration::ZERO)?;
        }
        let Some((p, r, q)) = p.and_then(|p| self.spot(p).map(|s| (p, s.r, s.glow.unwrap_or(10.0)))) else { return Ok(()) };
        let k = cx.scale;
        let make = |w: f32, h: f32| Frame::new(cx.gfx, (w, h), (2.0 * k).round(), cx.st.pal.text);
        match p {
            Place::Chrome(_) => {
                if self.focus.is_none() {
                    let f = make(self.size.w, self.size.h)?;
                    self.root.Children()?.InsertAtTop(&f.visual)?;
                    self.focus = Some(f);
                }
                self.focus.as_ref().unwrap().go(px(r, k), q * k, None, Duration::ZERO)
            }
            Place::Body(_) => {
                let Some(b) = &mut self.body else { return Ok(()) };
                if b.focus.is_none() {
                    let f = make(b.area.w * k, b.total * k)?;
                    b.scroller.Children()?.InsertAtTop(&f.visual)?;
                    b.focus = Some(f);
                }
                b.focus.as_ref().unwrap().go(px(r, k), q * k, None, Duration::ZERO)?;
                b.show(cx, w, r)
            }
        }
    }

    /// Bring what is selected in the scrolled part into view.
    pub fn reveal(&mut self, cx: &Cx, w: &What) -> Result<()> {
        match self.body.as_mut().and_then(|b| Some((b.out.ring?.0, b))) {
            Some((r, b)) => b.show(cx, w, r),
            None => Ok(()),
        }
    }
    /// How far the list has been scrolled.
    pub fn scrolled(&self) -> f32 {
        self.body.as_ref().map_or(0.0, |b| b.scroll)
    }
    /// Start where another page of the same kind was.
    pub fn stand(&mut self, cx: &Cx, w: &What, at: f32) -> Result<()> {
        match &mut self.body {
            Some(b) if at > 0.0 => b.stand(cx, w, at),
            _ => Ok(()),
        }
    }
    /// Returns whether there was anything to scroll. The pointer may be anywhere on the page.
    pub fn scroll(&mut self, cx: &Cx, w: &What, by: f32, fine: bool) -> Result<bool> {
        // One notch is a jump to be smoothed. Fingers are smooth already and want it right under them; a spring
        // that sets out anew with each of their small steps would never get up to speed.
        let spring = cx.motion.follow().filter(|_| !fine).map(|s| Spring::new(s.omega, 1.0));
        if matches!(self.pressed.as_ref().map(|p| p.place), Some(Place::Body(_))) {
            // New strips know nothing of it.
            self.lay_down();
            if let Some(b) = &mut self.body {
                b.paint(cx, w, true, false, None)?;
            }
        }
        match self.body.as_mut().filter(|b| b.limit() > 0.0) {
            Some(b) => b.go(cx, w, b.scroll + by, spring).map(|_| true),
            None => Ok(false),
        }
    }

    fn leave(&self, time: Duration) -> Result<()> {
        fade(&self.root, None, 0.0, time, Duration::ZERO)?;
        fade(&self.above, None, 0.0, time, Duration::ZERO)
    }
    fn remove(&self, glass: &Glass) {
        let _ = glass.content.Children().and_then(|c| c.Remove(&self.root));
        let _ = glass.above.Children().and_then(|c| c.Remove(&self.above));
    }
    fn tick(&mut self, now: Instant) -> Option<Instant> {
        // Touching the compositor without need would wake this thread again, forever.
        self.gone.retain(|(host, v, t)| {
            if now >= *t {
                let _ = host.Children().and_then(|c| c.Remove(v));
            }
            now < *t
        });
        self.gone.iter().map(|g| g.2).min()
    }
}

pub struct Surface {
    pub what: What,
    key: views::Key,
    /// The list under the chrome changed since anyone asked: places have new numbers.
    pub swapped: bool,
    pub glass: Glass,
    pub page: Page,
    old: Vec<(Page, Instant)>,
    /// Until when new colours spread over it, and the light in front of them.
    tide: Option<(Instant, Visual)>,
    /// Where it is or is heading, in units of the interface.
    pub rect: Rect,
}

impl Surface {
    /// `anchor`: the point that stays while the glass grows.
    pub fn new(cx: &Cx, style: &GlassStyle, overlay: (f32, f32), what: &What, r: Rect, anchor: (f32, f32)) -> Result<Surface> {
        let glass = Glass::new(cx.gfx, overlay)?;
        if matches!(what, What::Menu(_)) {
            glass.over()?;
        }
        glass.style(style, &edged(&cx.st.pal, what))?;
        glass.set_anchor(anchor.0, anchor.1)?;
        let mut s = Surface { what: what.clone(), key: views::key(cx.st, what), swapped: false, page: Page::new(cx, &glass)?, glass, old: vec![], tide: None, rect: r };
        s.glass.move_to(s.shape(cx, r), None)?;
        s.page.paint(cx, &s.glass, what, r, false)?;
        Ok(s)
    }
    fn shape(&self, cx: &Cx, r: Rect) -> Shape {
        Shape { rect: px(r, cx.scale), radius: views::radius(&self.what, r.h) * cx.scale }
    }
    /// Show `what` at `r`. Paints only when `dirty` touches what is shown.
    pub fn update(&mut self, cx: &Cx, what: &What, r: Rect, dirty: u32, spring: Option<Spring>) -> Result<()> {
        if self.what != *what {
            self.calm();
        }
        let key = views::key(cx.st, what);
        let mut change = views::change(&self.key, &key);
        let other = self.what != *what;
        if change == views::Change::InPlace && other && !views::flows(&self.what, what) {
            change = views::Change::Page;
        }
        // From one panel to another: what is on top is seen at once, however long the glass takes to get there.
        let panel = |w: &What| !matches!(w, What::Island(_) | What::Tip(_) | What::Carried(_));
        let hangs = panel(&self.what) && panel(what) && r.h != self.rect.h;
        self.what = what.clone();
        let sized = (px(r, cx.scale).w, px(r, cx.scale).h) != (self.page.size.w, self.page.size.h);
        if change == views::Change::Content {
            // The chrome is painted again where it stands; only the list cross-fades.
            self.key = key;
            self.swapped = true;
            self.page.paint(cx, &self.glass, what, r, true)?;
        } else if change == views::Change::Page {
            self.key = key;
            let ring = self.page.ring.as_ref().and_then(|f| f.at());
            let mut next = Page::new(cx, &self.glass)?;
            // The selection frame crosses over from the old page.
            if let Some(at) = ring {
                let f = Frame::new(cx.gfx, (px(r, cx.scale).w, px(r, cx.scale).h), (2.0 * cx.scale).round(), cx.st.pal.accent)?;
                f.go(at, 12.0 * cx.scale, None, Duration::ZERO)?;
                next.root.Children()?.InsertAtTop(&f.visual)?;
                next.size = px(r, cx.scale);
                self.glass.pin(&next.root, next.size.w, next.size.h)?;
                self.glass.pin(&next.above, next.size.w, next.size.h)?;
                next.ring = Some(f);
            }
            next.paint(cx, &self.glass, what, r, false)?;
            if hangs {
                for v in [&next.root, &next.above] {
                    self.glass.hang(v, next.size.w, next.size.h)?;
                }
            }
            let (out, into) = (cx.motion.content_out(), cx.motion.content_in());
            if !into.is_zero() {
                let (ax, ay) = self.glass.anchor();
                for v in [&next.root, &next.above] {
                    fade(v, Some(0.0), 1.0, into, out.mul_f32(0.5))?;
                    // It opens up together with the glass.
                    v.SetCenterPoint(Vector3 { X: next.size.w * ax, Y: next.size.h * ay, Z: 0.0 })?;
                    zoom(v, Some(0.95), 1.0, into * 3)?;
                }
            }
            let was = std::mem::replace(&mut self.page, next);
            was.leave(out)?;
            self.old.push((was, Instant::now() + out));
        } else if sized || other || dirty & views::topics(what) != 0 {
            self.page.paint(cx, &self.glass, what, r, false)?;
        }
        self.rect = r;
        self.glass.move_to(self.shape(cx, r), spring)
    }
    /// Colours or sizes changed: start over. New colours spread from `over`,
    /// with a light in front of them unless what lies below has it.
    pub fn redo(&mut self, cx: &Cx, style: &GlassStyle, over: Option<Source>, lit: bool) -> Result<()> {
        self.calm();
        self.glass.style(style, &edged(&cx.st.pal, &self.what))?;
        for (p, _) in self.old.drain(..) {
            p.remove(&self.glass);
        }
        let mut next = Page::new(cx, &self.glass)?;
        next.paint(cx, &self.glass, &self.what, self.rect, false)?;
        next.stand(cx, &self.what, self.page.scrolled())?;
        let was = std::mem::replace(&mut self.page, next);
        let at = px(self.rect, cx.scale);
        match over.filter(|_| self.glass.visible()).map(|w| tide(cx.motion, at, w)) {
            Some(t) => {
                self.glass.melt(t.after, melting(&t))?;
                let local = t.from(at.x, at.y);
                for v in [&self.page.root, &self.page.above] {
                    local.uncover(&v.cast::<Visual>()?)?;
                }
                was.ebb(&local, cx.scale)?;
                let long = CREST * cx.scale;
                let light = t.crest(cx.gfx, cx.st.pal.accent.alpha(if lit { 0.4 } else { 0.0 }), long, at)?;
                self.glass.content.Children()?.InsertAtTop(&light)?;
                let end = Instant::now() + t.end(long);
                self.old.push((was, end));
                self.tide = Some((end, light));
            }
            None => was.remove(&self.glass),
        }
        Ok(())
    }
    /// Take over from another panel: its glass becomes this one.
    pub fn follow(&self, cx: &Cx, from: Shape) -> Result<()> {
        self.glass.grow_from(from, cx.motion.panel())?;
        for v in [&self.page.root, &self.page.above] {
            fade(&v.cast::<Visual>()?, Some(0.0), 1.0, cx.motion.content_in(), cx.motion.content_out())?;
        }
        Ok(())
    }
    /// The new colours are everywhere.
    fn calm(&mut self) {
        if let Some((_, light)) = self.tide.take() {
            let _ = self.glass.content.Children().and_then(|c| c.Remove(&light));
            let _ = self.page.root.SetClip(None);
            let _ = self.page.above.SetClip(None);
        }
    }
    /// A point of the overlay as a point of the page, if it is on this glass.
    pub fn local(&self, x: f32, y: f32) -> Option<(f32, f32)> {
        self.rect.contains(x, y).then_some((x - self.rect.x, y - self.rect.y))
    }
    pub fn tick(&mut self, now: Instant) -> Option<Instant> {
        if self.tide.as_ref().is_some_and(|t| now >= t.0) {
            self.calm();
        }
        let glass = &self.glass;
        self.old.retain(|(p, t)| {
            if now >= *t {
                p.remove(glass);
            }
            now < *t
        });
        let a = self.glass.tick(now).ok().flatten();
        let b = self.page.tick(now);
        if self.page.fold.as_ref().is_some_and(|f| now >= f.until) {
            if self.glass.settled(now) {
                let _ = self.page.unfold(&self.glass);
            } else if let Some(f) = &mut self.page.fold {
                f.until = now + Duration::from_millis(60);
            }
        }
        let b = b.into_iter().chain(self.page.fold.as_ref().map(|f| f.until)).min();
        self.old.iter().map(|o| o.1).chain(self.tide.as_ref().map(|t| t.0)).chain(a).chain(b).min()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_grew_is_found() {
        // The second of three sections.
        assert_eq!(stretch(&[10.0, 50.0], 90.0, &[10.0, 210.0], 250.0), Some((10.0, 210.0)));
        // One that was not there, and the last one.
        assert_eq!(stretch(&[10.0, 10.0], 90.0, &[10.0, 40.0], 130.0), Some((10.0, 130.0)));
        assert_eq!(stretch(&[10.0], 90.0, &[10.0], 90.0), None);
        assert_eq!(stretch(&[], 90.0, &[10.0], 120.0), None);
    }
}
