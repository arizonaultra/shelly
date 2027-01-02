//! One screen: its two windows, the islands and whatever is open above them.
use crate::clips::Flight;
use crate::layout;
use crate::state::*;
use crate::surface::{melting, px, tide, Cx, Place, Surface};
use crate::ui::{Ctx, Spot};
use crate::views;
use crate::win;
use smooth_compose::glass::fade;
use smooth_compose::parts::{Frame, Lens};
use smooth_compose::play::Glow;
use smooth_compose::play::{Away, Carrier, Held, Touch};
use smooth_compose::{Backdrop, Bitmap, Gfx, Glass, GlassStyle, Layer, Shape, Thumbs};
use smooth_core::color::Color;
use smooth_core::config::{Arrive, Edge, Island};
use smooth_core::{rect, Rect};
use smooth_motion::Motion;
use smooth_platform::taskbar::Strip;
use smooth_platform::util::Monitor;
use smooth_platform::wins::Landing;
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::*;

/// Something open on a screen.
#[derive(Clone, Debug, PartialEq)]
pub struct Panel {
    pub what: What,
    pub monitor: isize,
    /// What it belongs to: an island, a button, the point of a click.
    pub from: Rect,
}

/// A window taken from the bar by its picture, on its way to another place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cargo {
    pub win: isize,
    /// The pointer, on the desktop, and where on the picture it holds it, in units of the interface.
    pub at: (i32, i32),
    pub grip: (f32, f32),
    /// The part of the desktop where letting go puts it back.
    pub home: Rect,
    /// Where it goes when it is let go now, if anywhere.
    pub to: Option<Landing>,
}

/// Which island a panel grows out of, if it does. A strip stays whole, and its panels float above it.
pub fn grows_from(st: &State, w: &What) -> Option<Island> {
    match w {
        _ if layout::joined(st) => None,
        What::Home | What::Start | What::Code | What::Clips | What::Shot | What::Update => Some(Island::Pill),
        What::Quick(_) => Some(Island::Status),
        _ => None,
    }
}
pub fn in_the_middle(w: &What) -> bool {
    matches!(w, What::Settings(_) | What::Welcome(_) | What::Switcher | What::Keys) || matches!(w, What::Tour(n) if views::tour::STOPS[*n as usize].is_none()) || glides(w)
}
/// The small ones close to the bar, that come from behind the edge of the screen.
pub fn glides(w: &What) -> bool {
    matches!(w, What::Player | What::Reply)
}

/// How much of the bar a screen shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Here,
    /// Only the pill, because it has something to say.
    Pill,
    /// Nothing of it, but there is a panel in the middle of the screen.
    Panel,
    /// Nothing at all, and the window is gone too.
    Gone,
}

/// What decides about that.
#[derive(Clone, Copy, Debug, Default)]
pub struct Scene {
    /// The bar is not wanted right now.
    pub away: bool,
    /// The pointer called it back.
    pub revealed: bool,
    /// Something belonging to the bar is open.
    pub used: bool,
    pub middle: bool,
    pub news: bool,
}
impl Side {
    pub fn of(s: Scene) -> Side {
        match s {
            _ if !s.away || s.revealed || s.used => Side::Here,
            _ if s.news => Side::Pill,
            _ if s.middle => Side::Panel,
            _ => Side::Gone,
        }
    }
    pub fn shows(self, i: Island) -> bool {
        match self {
            Side::Here => true,
            Side::Pill => i == Island::Pill,
            Side::Panel | Side::Gone => false,
        }
    }
}

#[derive(Default, Clone)]
pub struct Shown {
    pub panel: Option<Panel>,
    pub menu: Option<Panel>,
    pub tip: Option<Panel>,
    /// The colour preview outlives hover and the bar itself.
    pub picker: Option<Panel>,
    /// An island under the pointer while it is being dragged, and the pointer's place.
    pub held: Option<(Island, f32)>,
    pub cargo: Option<Cargo>,
}

/// The layers of a screen, from the top.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    Menu,
    Sheet,
    Pop,
    Bar(Island),
}

/// The one piece of glass under all islands.
struct Slab {
    glass: Glass,
    carrier: Carrier,
    rect: Rect,
    glow: Option<Glow>,
    /// Light that is going out.
    gone: Vec<(Glow, Instant)>,
    /// What runs along it in front of new colours.
    light: Option<(Instant, Visual)>,
}
impl Slab {
    fn dim(&mut self) {
        if let Some((_, v)) = self.light.take() {
            let _ = self.glass.content.Children().and_then(|c| c.Remove(&v));
        }
    }
}

pub struct Overlay {
    pub m: Monitor,
    pub scale: f32,
    pub ctx: Ctx,
    pub show: isize,
    pub input: isize,
    gfx: Rc<Gfx>,
    _target: DesktopWindowTarget,
    /// The islands, and what opens above them.
    /// What lies under the islands, which may move without it.
    ground: ContainerVisual,
    bars: ContainerVisual,
    /// How far the bar is from its place at the moment, for the sake of the screen.
    aside: (i32, i32),
    panels: ContainerVisual,
    touch: Touch,
    style: GlassStyle,
    wall: Option<Layer>,
    lens: Lens,
    thumbs: Thumbs,
    thumbs_at: Option<Instant>,
    /// How long they take to appear then.
    thumbs_in: Duration,
    strip: Option<Strip>,
    /// The same for a dock.
    below: Option<Strip>,
    pub bar: Vec<(Island, Surface)>,
    slab: Option<Slab>,
    /// What takes each of them over the edge and back.
    carriers: Vec<(Island, Carrier)>,
    pop: Option<Surface>,
    sheet: Option<Surface>,
    menu: Option<Surface>,
    tip: Option<Surface>,
    /// The picture under the pointer, and the outline and the shade of the place the window goes to.
    cargo: Option<Surface>,
    /// Where the panel that opens next was before everything was built anew.
    pub resume: Option<(What, f32)>,
    target: Option<[Frame; 2]>,
    /// Around what the guide is talking about.
    shown: Option<[Frame; 2]>,
    leaving: Vec<(Surface, Option<Carrier>)>,
    /// Drag previews fading out after a drop, and when to remove them.
    fading_drags: Vec<(ContainerVisual, Instant)>,
    /// Only one screenshot can own the pill. Fading clipboard drags are independent.
    shot_flight: Option<ContainerVisual>,
    /// What is being dragged out of the stash.
    held: Option<Held>,
    region: Vec<(i32, i32, i32, i32, i32)>,
    pub side: Side,
    /// The dock is out of sight, while the bar at the top stays.
    pub docked: bool,
    /// The pill is out without the others, so it takes the middle of the screen.
    alone: bool,
    /// What was out of sight goes to its new place unseen.
    unseen: bool,
    /// Something is full screen here, and the edge belongs to it.
    kept_off: bool,
    hide_at: Option<Instant>,
    /// The program has just started, and the bar puts itself together.
    pub hello: bool,
}

impl Overlay {
    pub fn new(gfx: &Rc<Gfx>, st: &State, m: &Monitor) -> Result<Overlay> {
        let (show, input) = win::pair(m.x, m.y, m.w, m.h)?;
        Self::inside(gfx, st, m, show, input).inspect_err(|_| {
            win::destroy(input);
            win::destroy(show);
        })
    }
    fn inside(gfx: &Rc<Gfx>, st: &State, m: &Monitor, show: isize, input: isize) -> Result<Overlay> {
        let scale = m.scale * st.cfg.general.size.factor();
        let c = &gfx.compositor;
        // Not the topmost layer: live pictures of windows go above it.
        let target = unsafe { c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(smooth_platform::util::hwnd(show), false)? };
        let root = c.CreateContainerVisual()?;
        target.SetRoot(&root)?;
        let (ground, bars, panels) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?, c.CreateContainerVisual()?);
        let glow = st.pal.accent;
        let touch = Touch::new(gfx, (620.0 * scale, 150.0 * scale), glow.alpha(0.55))?;
        root.Children()?.InsertAtTop(&touch.visual)?;
        root.Children()?.InsertAtTop(&ground)?;
        root.Children()?.InsertAtTop(&bars)?;
        root.Children()?.InsertAtTop(&panels)?;
        let o = Overlay {
            ctx: Ctx { apps: 0, split: (0, 0.0), monitor: m.id, w: m.w as f32 / scale, h: m.h as f32 / scale },
            m: m.clone(),
            scale,
            show,
            input,
            gfx: gfx.clone(),
            _target: target,
            ground,
            bars,
            aside: (0, 0),
            panels,
            touch,
            style: GlassStyle::new(gfx, Backdrop::Solid, scale, Self::shadow(st))?,
            wall: None,
            lens: Lens::new(gfx)?,
            thumbs: Thumbs::new(show),
            thumbs_at: None,
            thumbs_in: Duration::ZERO,
            strip: None,
            below: None,
            bar: vec![],
            slab: None,
            carriers: vec![],
            pop: None,
            sheet: None,
            menu: None,
            tip: None,
            cargo: None,
            resume: None,
            target: None,
            shown: None,
            leaving: vec![],
            fading_drags: vec![],
            shot_flight: None,
            held: None,
            region: vec![],
            side: Side::Here,
            docked: false,
            alone: false,
            unseen: false,
            kept_off: false,
            hide_at: None,
            hello: false,
        };
        win::visible(show, true);
        win::visible(input, true);
        Ok(o)
    }
    fn shadow(st: &State) -> f32 {
        // Windows begin right below the bar at the top, and a shadow would lie on their titles.
        if views::bar::mac(st) {
            0.0
        } else if st.pal.dark {
            1.0
        } else {
            0.55
        }
    }
    /// Pixels of the window as units of the interface.
    pub fn point(&self, x: i32, y: i32) -> (f32, f32) {
        (x as f32 / self.scale, y as f32 / self.scale)
    }

    /// Glass made of a blurred picture of the wallpaper; `None` for live blur or a plain colour.
    /// The new colours spread from `from`, a point of this screen in pixels.
    pub fn restyle(&mut self, st: &State, motion: Motion, solid: bool, wall: Option<&Rc<Bitmap>>, from: Option<(f32, f32)>) -> Result<()> {
        let backdrop = match wall {
            _ if solid => Backdrop::Solid,
            Some(b) => {
                let l = self.gfx.layer()?;
                l.paint(b.w as f32, b.h as f32, 1.0, |p| p.image(b, p.area(), 0.0, 1.0))?;
                l.stretch()?;
                let brush = l.brush().cast()?;
                self.wall = Some(l);
                Backdrop::Wallpaper(brush)
            }
            None => Backdrop::Live,
        };
        self.style = GlassStyle::new(&self.gfx, backdrop, self.scale, Self::shadow(st))?;
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        // One circle for all of it, until it is at the corner that is farthest away.
        let (w, h) = (self.m.w as f32, self.m.h as f32);
        let over = from.map(|(x, y)| ((x, y), x.max(w - x).hypot(y.max(h - y))));
        for (_, s) in &mut self.bar {
            s.redo(&cx, &self.style, over, self.slab.is_none())?;
        }
        for s in [&mut self.pop, &mut self.sheet, &mut self.menu, &mut self.tip, &mut self.cargo].into_iter().flatten() {
            s.redo(&cx, &self.style, over, true)?;
        }
        if let Some(s) = &mut self.slab {
            s.dim();
            s.glass.style(&self.style, &st.pal)?;
            if let Some(w) = over.filter(|_| s.glass.visible()) {
                let (at, long) = (px(s.rect, self.scale), crate::surface::CREST * self.scale);
                let t = tide(motion, at, w);
                s.glass.melt(t.after, melting(&t))?;
                let light = t.crest(&self.gfx, st.pal.accent.alpha(0.4), long, at)?;
                s.glass.content.Children()?.InsertAtTop(&light)?;
                s.light = Some((Instant::now() + t.end(long), light));
            }
        }
        self.target = None;
        self.shown = None;
        Ok(())
    }

    /// How far the open panel has been scrolled.
    pub fn scrolled(&self, w: &What) -> f32 {
        [&self.pop, &self.sheet].into_iter().flatten().find(|s| s.what == *w).map_or(0.0, |s| s.page.scrolled())
    }

    /// Keep maximised windows off the bar.
    pub fn reserve(&mut self, st: &State, on: bool) {
        let (bar, dock) = if on { layout::reserved(st) } else { (None, None) };
        self.below = match dock {
            Some(h) => {
                let s = self.below.take().unwrap_or_else(|| Strip::new(self.input, win::STRIP));
                s.set(&self.m, false, (h * self.scale).round() as i32);
                Some(s)
            }
            None => None,
        };
        self.strip = match bar {
            Some(h) => {
                let s = self.strip.take().unwrap_or_else(|| Strip::new(self.show, win::STRIP));
                s.set(&self.m, st.cfg.bar.edge == Edge::Top, (h * self.scale).round() as i32);
                Some(s)
            }
            None => None,
        };
    }
    /// The part of the monitor the bar needs, or the dock where there is one, down to the edge: `left, top, right, bottom`.
    pub fn area(&self, st: &State) -> (i32, i32, i32, i32) {
        let (m, h) = (&self.m, (layout::depth(st) * self.scale).round() as i32);
        if layout::apps_low(st) {
            (m.x, m.y + m.h - h, m.x + m.w, m.y + m.h)
        } else {
            (m.x, m.y, m.x + m.w, m.y + h)
        }
    }
    pub fn forget_strip(&mut self) {
        (self.strip, self.below) = (None, None);
    }
    /// Where on the screen the icon of this app is.
    pub fn icon_at(&self, id: &str) -> Option<(i32, i32)> {
        let i = [Island::Apps, Island::Tasks].into_iter().find(|i| self.shows(*i) && self.island(*i).is_some())?;
        let f = self.surface(Slot::Bar(i))?;
        let n = f.page.spots().iter().position(|s| matches!(&s.act, Act::App(a) if a == id))?;
        let r = f.page.spots()[n].r.offset(f.rect.x, f.rect.y);
        Some((self.m.x + (r.cx() * self.scale).round() as i32, self.m.y + (r.cy() * self.scale).round() as i32))
    }
    /// Whether an island can be seen.
    pub fn shows(&self, i: Island) -> bool {
        self.side.shows(i)
            && match i {
                Island::Apps => !self.docked,
                Island::Tasks => self.docked,
                _ => true,
            }
    }
    /// Whether the pointer can call something back at the edge.
    pub fn hides(&self) -> bool {
        self.side != Side::Here || self.docked
    }

    /// Bring everything on this screen in line with the state.
    pub fn refresh(&mut self, st: &State, motion: Motion, shown: &Shown, dirty: u32) -> Result<()> {
        let sh = self.gfx.shared.clone();
        let mine = |p: &Option<Panel>| p.clone().filter(|p| p.monitor == self.m.id);
        let (panel, menu, tip) = (mine(&shown.panel), mine(&shown.menu), mine(&shown.picker).or_else(|| mine(&shown.tip)));
        let grown = panel.as_ref().and_then(|p| Some((grows_from(st, &p.what)?, views::size(st, &sh, self.ctx, &p.what))));
        let split = self.ctx.split;
        let mut places = layout::islands(st, &sh, &mut self.ctx, grown);
        // Before the pill goes to the middle and an island follows the pointer: the strip does neither.
        let slab = layout::slab(st, self.ctx, &places);
        if self.alone {
            if let Some(p) = places.iter_mut().find(|p| p.0 == Island::Pill) {
                p.1.x = ((self.ctx.w - p.1.w) / 2.0).round();
            }
        }
        if let Some((i, x)) = shown.held {
            if let Some(p) = places.iter_mut().find(|p| p.0 == i) {
                p.1.x = x - p.1.w / 2.0;
            }
        }
        let ctx = self.ctx;
        let low = |r: &Rect| layout::low(st, ctx, r.cy());
        let edge = |r: &Rect| if low(r) { (0.5, 1.0) } else { (0.5, 0.0) };
        // Panels without a place of their own belong to the pill.
        let bottom = st.cfg.bar.edge == Edge::Bottom;
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        let size = (self.m.w as f32, self.m.h as f32);
        let first = self.bar.is_empty();
        let unseen = std::mem::take(&mut self.unseen);

        // A panel that closes while another one opens elsewhere becomes that one.
        let flows = st.cfg.look.fx.flow && !motion.reduced;
        let flowing = |w: &What| flows && !glides(w) && !matches!(w, What::Switcher | What::Keys | What::Windows(_) | What::Shot | What::Island(_));
        let next = panel.as_ref().map(|p| &p.what).filter(|w| flowing(w));
        let mut becomes = None;
        if next.is_some_and(|w| grows_from(st, w).is_none()) {
            becomes = self.bar.iter().map(|b| &b.1).find(|s| flowing(&s.what)).map(|s| s.glass.target());
        }

        let mut old = std::mem::take(&mut self.bar);
        for (i, r) in &places {
            let what = panel.as_ref().map(|p| &p.what).filter(|w| grows_from(st, w) == Some(*i)).cloned().unwrap_or(What::Island(*i));
            match old.iter().position(|b| b.0 == *i) {
                Some(k) => {
                    let (_, mut s) = old.remove(k);
                    let held = shown.held.is_some_and(|h| h.0 == *i);
                    let opens = matches!(s.what, What::Island(_)) && !matches!(what, What::Island(_));
                    // Growing swings a little, going back does not.
                    let spring = match panel {
                        _ if held || unseen => None,
                        None if r.w <= s.rect.w && r.h <= s.rect.h => motion.retreat(),
                        _ => motion.panel(),
                    };
                    let other = *i == Island::Tasks && split != ctx.split;
                    s.update(&cx, &what, *r, if other { dirty | views::topic::APPS } else { dirty }, spring)?;
                    if opens || held {
                        s.glass.lift(0.0, motion.feedback())?;
                        // Panels lie above the other islands.
                        if let Some((_, c)) = self.carriers.iter().find(|c| c.0 == *i) {
                            self.bars.Children()?.Remove(&c.visual)?;
                            self.bars.Children()?.InsertAtTop(&c.visual)?;
                        }
                    }
                    if *i == Island::Apps {
                        s.page.turn(&cx, panel.as_ref().is_some_and(|p| p.what == What::Start))?;
                    }
                    self.bar.push((*i, s));
                }
                None => {
                    let s = Surface::new(&cx, &self.style, size, &what, *r, edge(r))?;
                    let c = Carrier::new(&self.gfx, &s.glass)?;
                    self.bars.Children()?.InsertAtTop(&c.visual)?;
                    if first || !self.shows(*i) {
                        c.stow()?;
                        s.glass.show()?;
                    } else {
                        s.glass.pop_in(px(*r, self.scale).center_point(), motion.popover())?;
                    }
                    self.carriers.push((*i, c));
                    self.bar.push((*i, s));
                }
            }
        }
        for (i, s) in old {
            s.glass.pop_out(motion.popover())?;
            let c = self.carriers.iter().position(|c| c.0 == i).map(|k| self.carriers.remove(k).1);
            self.leaving.push((s, c));
        }

        self.wander(st)?;
        self.lay(st, motion, slab, first || unseen)?;
        self.shine(st, motion, places.iter().find(|p| p.0 == Island::Pill).map(|p| p.1))?;
        self.bare(st, motion, shown.held.map(|h| h.0))?;
        if first && !self.hello {
            self.carry(st, motion, None, |i| self.shows(i).then_some(true));
        }
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };

        // What floats: at most one popover, one sheet, one menu, one tooltip.
        let floating = |p: &Option<Panel>, sheet: bool| p.clone().filter(|p| grows_from(st, &p.what).is_none() && in_the_middle(&p.what) == sheet);
        let apps = places.iter().find(|i| i.0 == Island::Apps && st.cfg.bar.magnify).map(|i| i.1);
        let start = panel.as_ref().filter(|p| p.what == What::Start).map(|p| layout::above(st, cx.ctx, p.from, views::size(st, &sh, cx.ctx, &p.what), 10.0));
        let rect_of = |p: &Panel| {
            let s = views::size(st, &sh, cx.ctx, &p.what);
            match &p.what {
                // Close to where the music is on the bar, whether that is there or not.
                w if glides(w) => layout::above(st, cx.ctx, layout::middle(cx.ctx, (0.0, 0.0)).offset(0.0, if bottom { cx.ctx.h } else { -cx.ctx.h }), s, 12.0),
                w if in_the_middle(w) => layout::middle(cx.ctx, s),
                What::Menu(_) => layout::at(st, cx.ctx, p.from.x, p.from.y, s),
                What::Tip(_) if start.is_some_and(|r| views::start::outside(st, cx.ctx, r, p.from, s).is_some()) => views::start::outside(st, cx.ctx, start.unwrap(), p.from, s).unwrap(),
                // Magnified apps reach above the bar.
                What::Tip(_) => layout::above(st, cx.ctx, p.from, s, if apps.is_some_and(|a| a.contains(p.from.cx(), p.from.cy())) { 19.0 * views::bar::zoom(st) } else { 9.0 }),
                _ => layout::above(st, cx.ctx, p.from, s, 10.0),
            }
        };
        let stop = panel.as_ref().and_then(|p| (matches!(p.what, What::Tour(_)) && !in_the_middle(&p.what)).then_some(p.from)).filter(|r| r.w > 0.0);
        // The player comes from behind the edge the bar is at, and goes back there.
        let beyond = |r: Rect| if bottom { cx.ctx.h - r.y + 8.0 } else { -r.bottom() - 8.0 } * self.scale;
        let from = |p: &Option<Panel>| p.as_ref().map_or((0.5, 0.5), |p| edge(&p.from));
        let (pop_at, tip_at) = (from(&panel), from(&tip));
        let slots = [(&mut self.pop, floating(&panel, false), pop_at), (&mut self.sheet, floating(&panel, true), (0.5, 0.5)), (&mut self.menu, menu, (0.0, 0.0)), (&mut self.tip, tip, tip_at)];
        // Whichever of the two is there and will not be.
        let ends = match &slots {
            [(pop, None, _), (_, Some(_), _), ..] => pop.as_ref(),
            [(_, Some(_), _), (sheet, None, _), ..] => sheet.as_ref(),
            _ => None,
        };
        let becomes = becomes.or(ends.filter(|s| flowing(&s.what)).map(|s| s.glass.target()));
        for (slot, want, anchor) in slots {
            match (slot.as_mut(), want) {
                (Some(s), Some(p)) => {
                    let r = rect_of(&p);
                    let jump = matches!(p.what, What::Menu(_)) && s.what != p.what;
                    s.update(&cx, &p.what, r, dirty, if jump { None } else { motion.follow().filter(|_| s.what == p.what).or(motion.panel()) })?;
                }
                (None, Some(p)) => {
                    let r = rect_of(&p);
                    let mut s = Surface::new(&cx, &self.style, size, &p.what, r, anchor)?;
                    if let Some((_, y)) = self.resume.take_if(|(w, _)| *w == p.what) {
                        s.page.stand(&cx, &p.what, y)?;
                    }
                    self.panels.Children()?.InsertAtTop(&s.glass.root)?;
                    let at = match &p.what {
                        What::Menu(_) => (p.from.x, p.from.y),
                        _ if anchor == (0.5, 0.5) => (r.cx(), r.cy()),
                        _ => (p.from.cx(), if low(&p.from) { r.bottom() } else { r.y }),
                    };
                    let time = if p.what == What::Switcher { motion.popover().mul_f32(0.6) } else { motion.popover() };
                    match motion.panel().filter(|_| glides(&p.what)) {
                        _ if becomes.is_some() && flowing(&p.what) => s.follow(&cx, becomes.unwrap())?,
                        Some(on) => s.glass.slide_in(beyond(r), on)?,
                        None => s.glass.pop_in((at.0 * self.scale, at.1 * self.scale), time)?,
                    }
                    *slot = Some(s);
                }
                (Some(_), None) => {
                    let s = slot.take().unwrap();
                    match motion.retreat().filter(|_| glides(&s.what)) {
                        Some(on) => s.glass.slide_out(beyond(s.rect), on, Duration::from_secs_f32(on.settle(0.005)))?,
                        // The next one lies on it already.
                        None if becomes.is_some() && flowing(&s.what) => s.glass.pop_out(motion.content_out())?,
                        None => s.glass.pop_out(motion.popover())?,
                    }
                    self.leaving.push((s, None));
                }
                (None, None) => {}
            }
        }
        if let Some(s) = self.surface(Slot::Bar(Island::Pill)) {
            let line = st.thread().filter(|_| matches!(s.what, What::Island(_)));
            let on_strip = layout::joined(st);
            // Clear of the edge of the strip.
            s.glass.thread(line.map(|l| l.0), line.map_or(st.pal.accent, |l| l.1), (1.5 * self.scale).max(1.0), if on_strip { 2.0 * self.scale } else { 0.0 }, motion.popover())?;
        }
        self.frame(st, motion, stop)?;
        self.haul(st, motion, shown.cargo.as_ref(), dirty)?;
        if self.cargo.is_none() {
            self.pictures(motion);
        }
        self.mask(st);
        Ok(())
    }

    /// Where something of the guide is, if it is on this bar.
    pub fn stop(&self, n: u8) -> Option<Rect> {
        let (i, name) = views::tour::STOPS.get(n as usize)?.as_ref()?;
        let at = self.island(*i)?;
        let page = &self.bar.iter().find(|b| b.0 == *i)?.1.page;
        if name.is_empty() {
            return Some(at);
        }
        let s = page.spots().iter().find(|s| s.label == smooth_core::i18n::tr(name))?;
        Some(s.r.offset(at.x, at.y))
    }
    /// A frame around that, which goes along from one thing to the next.
    fn frame(&mut self, st: &State, motion: Motion, to: Option<Rect>) -> Result<()> {
        let k = self.scale;
        let Some(r) = to else {
            for f in self.shown.iter().flatten() {
                f.hide(motion.popover())?;
            }
            return Ok(());
        };
        if self.shown.is_none() {
            let (size, accent) = ((self.m.w as f32, self.m.h as f32), st.pal.accent);
            let f = [Frame::new(&self.gfx, size, (2.0 * k).round(), accent)?, Frame::new(&self.gfx, size, 0.0, accent.alpha(0.14))?];
            for f in &f {
                self.panels.Children()?.InsertAtBottom(&f.visual)?;
            }
            self.shown = Some(f);
        }
        let r = r.inset(-3.0, -3.0);
        for f in self.shown.iter().flatten() {
            f.go(px(r, k), (r.h / 2.0).min(24.0) * k, motion.panel(), motion.popover())?;
        }
        Ok(())
    }

    /// The bar moves by a pixel now and then, so that nothing of it burns in. What reaches from one side
    /// of the screen to the other stays, or there would be a gap.
    fn wander(&mut self, st: &State) -> Result<()> {
        let to = if st.cfg.tools.spare { aside(st.now.div_euclid(180)) } else { (0, 0) };
        if to != self.aside {
            let v = windows_numerics::Vector3 { X: to.0 as f32, Y: to.1 as f32, Z: 0.0 };
            self.bars.SetOffset(v)?;
            let whole = matches!(st.cfg.bar.shape, smooth_core::config::Shape::Full | smooth_core::config::Shape::Mac);
            self.ground.SetOffset(if whole { Default::default() } else { v })?;
            self.aside = to;
        }
        Ok(())
    }

    /// Put the glass of a strip where the islands are.
    fn lay(&mut self, st: &State, motion: Motion, to: Option<(Rect, f32)>, jump: bool) -> Result<()> {
        let Some((r, q)) = to else {
            if let Some(s) = self.slab.take() {
                self.ground.Children()?.Remove(&s.carrier.visual)?;
            }
            return Ok(());
        };
        let shape = Shape { rect: px(r, self.scale), radius: q * self.scale };
        if let Some(s) = &mut self.slab {
            s.rect = r;
            return s.glass.move_to(shape, if jump { None } else { motion.retreat() });
        }
        let glass = Glass::new(&self.gfx, (self.m.w as f32, self.m.h as f32))?;
        glass.style(&self.style, &st.pal)?;
        glass.set_anchor(0.5, if layout::low(st, self.ctx, r.cy()) { 1.0 } else { 0.0 })?;
        glass.move_to(shape, None)?;
        let carrier = Carrier::new(&self.gfx, &glass)?;
        carrier.stow()?;
        self.ground.Children()?.InsertAtBottom(&carrier.visual)?;
        glass.show()?;
        self.slab = Some(Slab { glass, carrier, rect: r, glow: None, gone: vec![], light: None });
        if self.hello {
            return Ok(());
        }
        self.carry_slab(st, motion, self.side == Side::Here)
    }
    /// Now that it is known what is on the bar, let it put itself together: the strip unrolls from the
    /// middle, and what is on it follows.
    pub fn greet(&mut self, st: &State, motion: Motion) {
        if !self.hello {
            return;
        }
        if self.side == Side::Here {
            if let Some(s) = &self.slab {
                let r = s.rect;
                let small = r.h * 2.0;
                let _ = s.glass.grow_from(Shape { rect: px(rect(r.cx() - small / 2.0, r.y, small, r.h), self.scale), radius: r.h / 2.0 * self.scale }, motion.unroll());
            }
            let _ = self.carry_slab(st, motion, true);
        }
        self.carry(st, motion, None, |i| self.shows(i).then_some(true));
        self.hello = false;
    }
    /// The music lights the strip around it, in the colour of its cover.
    fn shine(&mut self, st: &State, motion: Motion, pill: Option<Rect>) -> Result<()> {
        let Some(s) = &mut self.slab else { return Ok(()) };
        let on = st.cfg.look.album_glow && st.pill() == Pill::Media && st.track.as_ref().is_some_and(|t| t.playing);
        let want = st.cover.as_ref().and_then(|c| c.2).zip(pill).filter(|_| on).map(|(c, p)| {
            // Far to the sides, and as if it came from behind the bar.
            let r = rect(p.x - 420.0, s.rect.cy() - s.rect.h * 1.25, p.w + 840.0, s.rect.h * 2.5);
            (c.alpha(if st.pal.dark { 0.5 } else { 0.4 }), Shape { rect: px(r, self.scale), radius: 0.0 })
        });
        let time = motion.popover() * 3;
        let kids = s.glass.content.Children()?;
        s.gone.retain(|(g, t)| t.elapsed() < time * 2 || kids.Remove(&g.visual).is_err());
        match (&mut s.glow, want) {
            (Some(g), Some((c, at))) if g.fits(c, at) => {
                if g.at != at {
                    g.go(at, motion.retreat())?;
                }
            }
            (g, want) => {
                if let Some(old) = g.take() {
                    fade(&old.visual, None, 0.0, time, Duration::ZERO)?;
                    s.gone.push((old, Instant::now()));
                }
                if let Some((c, at)) = want {
                    let new = Glow::new(&self.gfx, c, at, time)?;
                    kids.InsertAtBottom(&new.visual)?;
                    *g = Some(new);
                }
            }
        }
        Ok(())
    }
    fn carry_slab(&self, st: &State, motion: Motion, on: bool) -> Result<()> {
        let Some(s) = &self.slab else { return Ok(()) };
        let y = if layout::low(st, self.ctx, s.rect.cy()) { 76.0 } else { -76.0 } * self.scale;
        let away = Away { x: 0.0, y, scale: 1.0 };
        if on {
            s.carrier.enter(away, motion.retreat(), Duration::ZERO, motion.content_out())
        } else {
            s.carrier.leave(away, motion.sink(), Duration::ZERO, motion.popover())
        }
    }
    /// Islands on a strip have no glass of their own, except where they leave it: the pill with a
    /// message on it or without the rest of the bar, and what is being dragged.
    fn bare(&self, st: &State, motion: Motion, held: Option<Island>) -> Result<()> {
        for (i, s) in &self.bar {
            let plain = *i == Island::Apps && !st.cfg.bar.backing && held != Some(*i);
            let on = plain || layout::joined(st) && self.side != Side::Pill && held != Some(*i) && s.rect.h <= views::bar::height(st, *i) && !(views::bar::mac(st) && *i == Island::Apps);
            s.glass.bare(on, motion.popover())?;
        }
        Ok(())
    }
    /// The glass under the pointer lights up there.
    pub fn gleam(&self, st: &State, motion: Motion, at: Option<(f32, f32)>) {
        let at = at.filter(|_| st.cfg.look.fx.gleam);
        let k = self.scale;
        let p = &st.pal;
        let col = p.accent.mix(Color::WHITE, if p.dark { 0.55 } else { 0.2 }).alpha(if p.dark { 0.75 } else { 0.6 });
        let lit = |g: &Glass, r: Rect| {
            let on = at.filter(|(x, y)| r.contains(*x, *y)).map(|(x, y)| (x * k, y * k));
            let _ = g.gleam(on, col, 120.0 * k, (1.4 * k).max(1.0), motion.popover());
        };
        for s in self.bar.iter().map(|b| &b.1).chain([&self.pop, &self.sheet, &self.menu].into_iter().flatten()) {
            lit(&s.glass, s.rect);
        }
        if let Some(s) = &self.slab {
            lit(&s.glass, s.rect);
        }
    }
    /// Whether a point is on the strip under the islands.
    pub fn on_slab(&self, x: f32, y: f32) -> bool {
        self.side == Side::Here && self.slab.as_ref().is_some_and(|s| s.rect.contains(x, y))
    }

    /// The picture of a carried window, if any of it is on this screen.
    fn card(&self, c: &Cargo) -> Option<Rect> {
        let (x, y) = self.point(c.at.0 - self.m.x, c.at.1 - self.m.y);
        let (w, h) = views::widgets::PREVIEW;
        let r = rect(x - c.grip.0, y - c.grip.1, w, h);
        (r.right() > 0.0 && r.x < self.ctx.w && r.bottom() > 0.0 && r.y < self.ctx.h).then_some(r)
    }
    pub fn concerns(&self, c: &Cargo) -> bool {
        c.to.is_some_and(|l| l.monitor == self.m.id) || self.card(c).is_some()
    }
    /// The pointer moves with a window, or without one again. Screens next to each other each show
    /// their part of the picture.
    pub fn haul(&mut self, st: &State, motion: Motion, cargo: Option<&Cargo>, dirty: u32) -> Result<()> {
        if cargo.is_none() && self.cargo.is_none() && self.target.is_none() {
            return Ok(());
        }
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        let size = (self.m.w as f32, self.m.h as f32);
        let card = cargo.and_then(|c| Some((What::Carried(c.win), self.card(c)?)));
        match (self.cargo.as_mut(), &card) {
            (Some(s), Some((what, r))) => s.update(&cx, what, *r, dirty, None)?,
            (None, Some((what, r))) => {
                // At once: it takes the place of what the pointer was on.
                let s = Surface::new(&cx, &self.style, size, what, *r, (0.0, 0.0))?;
                self.panels.Children()?.InsertAtTop(&s.glass.root)?;
                s.glass.show()?;
                self.cargo = Some(s);
            }
            (Some(_), None) => {
                let s = self.cargo.take().unwrap();
                s.glass.pop_out(motion.popover())?;
                self.leaving.push((s, None));
                self.thumbs.clear(Duration::ZERO);
            }
            (None, None) => {}
        }
        if self.cargo.is_some() {
            self.thumbs_at = None;
            let list = self.wanted_pictures();
            self.thumbs.ride(None);
            self.thumbs.show(&list, 9.0 * self.scale, Duration::ZERO);
        }

        let k = self.scale;
        let to = cargo.and_then(|c| c.to).filter(|l| l.monitor == self.m.id).map(|l| l.seen.offset(-self.m.x as f32, -self.m.y as f32).inset(3.0 * k, 3.0 * k));
        match (to, &self.target) {
            (Some(to), t) => {
                if t.is_none() {
                    let accent = st.pal.accent;
                    let f = [Frame::new(&self.gfx, size, (2.0 * k).round(), accent)?, Frame::new(&self.gfx, size, 0.0, accent.alpha(0.12))?];
                    for f in &f {
                        self.panels.Children()?.InsertAtBottom(&f.visual)?;
                    }
                    self.target = Some(f);
                }
                for f in self.target.iter().flatten() {
                    // It opens out of the picture.
                    if let (None, Some((_, r))) = (f.at(), &card) {
                        f.go(px(*r, k), 15.0 * k, None, motion.popover())?;
                    }
                    f.go(to, 11.0 * k, motion.follow(), motion.popover())?;
                }
            }
            (None, Some(t)) => {
                for f in t {
                    f.hide(motion.popover())?;
                }
            }
            (None, None) => {}
        }
        Ok(())
    }
    /// The open popover and what is between it and the edge, on the desktop.
    pub fn nest(&self, st: &State) -> Option<Rect> {
        let r = self.pop.as_ref()?.rect;
        let r = if layout::low(st, self.ctx, r.cy()) { rect(r.x, r.y, r.w, self.ctx.h - r.y) } else { rect(r.x, 0.0, r.w, r.bottom()) };
        Some(px(r, self.scale).offset(self.m.x as f32, self.m.y as f32))
    }
    /// Live pictures of windows belong to the compositor, not to our glass, so they are placed by hand.
    fn pictures(&mut self, motion: Motion) {
        let list = self.wanted_pictures();
        let path = self.pop.as_ref().filter(|_| self.sheet.is_none()).map(|p| p.glass.path());
        if list.is_empty() {
            // On its way out too it goes where the glass goes.
            if path.is_some() && !self.thumbs.empty() {
                self.thumbs.ride(path);
            }
            self.thumbs.clear(motion.content_out());
            self.thumbs_at = None;
        } else if path.is_some() && !self.thumbs.empty() {
            // From one app to the next: the old picture goes and the new one comes while the glass moves.
            self.thumbs_at = None;
            self.thumbs.ride(path);
            self.thumbs.show(&list, 9.0 * self.scale, motion.content_in());
        } else {
            self.thumbs_in = motion.content_out();
            self.thumbs_at = Some(Instant::now() + if self.sheet.is_some() { motion.content_out() / 2 } else { motion.popover() });
        }
    }
    fn wanted_pictures(&self) -> Vec<(isize, Rect)> {
        let k = self.scale;
        [&self.sheet, &self.pop, &self.cargo].into_iter().flatten().flat_map(|s| s.page.out.thumbs.iter().map(move |(h, r)| (*h, px(r.offset(s.rect.x, s.rect.y), k)))).collect()
    }

    /// Take clicks exactly where there is glass.
    fn mask(&mut self, st: &State) {
        let k = self.scale;
        let mut v: Vec<_> = vec![];
        if self.hides() && !self.kept_off {
            // A thread at the edge brings the bar back.
            let strip = (2.0 * k).round().max(2.0) as i32;
            let y = if layout::apps_low(st) { self.m.h - strip } else { 0 };
            v.push((0, y, self.m.w, y + strip, 0));
        }
        if let Some(s) = self.slab.as_ref().filter(|_| self.side == Side::Here) {
            let r = px(self.to_the_edge(st, s.rect), k);
            let q = px(s.rect, k);
            v.push((r.x as i32, r.y as i32, r.right() as i32, r.bottom() as i32, 0));
            v.push((q.x as i32, q.y as i32, q.right() as i32, q.bottom() as i32, (s.glass.target().radius) as i32));
        }
        let resting: Vec<Rect> = self.bar.iter().filter(|b| self.shows(b.0) && matches!(b.1.what, What::Island(_))).map(|b| b.1.rect).collect();
        for r in resting {
            let r = px(self.to_the_edge(st, r), k);
            v.push((r.x as i32, r.y as i32, r.right() as i32, r.bottom() as i32, 0));
        }
        for s in self.bar.iter().filter(|b| self.shows(b.0)).map(|b| &b.1).chain([&self.pop, &self.sheet, &self.menu].into_iter().flatten()) {
            let r = px(s.rect, k);
            v.push((r.x as i32, r.y as i32, r.right() as i32, r.bottom() as i32, (views::radius(&s.what, s.rect.h) * k) as i32));
        }
        if v != self.region {
            win::region(self.input, &v);
            self.region = v;
        }
    }

    /// The part between the middle of an island and the edge of the screen. It belongs to the island
    /// too: the edge is easy to hit, and the pointer is there when it has called the bar.
    fn to_the_edge(&self, st: &State, r: Rect) -> Rect {
        if layout::low(st, self.ctx, r.cy()) {
            // Below a dock may be the bar.
            let end = if layout::of_dock(st, self.ctx, r.cy()) { self.ctx.h - layout::under(st) } else { self.ctx.h };
            rect(r.x, r.cy(), r.w, end - r.cy())
        } else {
            rect(r.x, 0.0, r.w, r.cy())
        }
    }

    /// The places whose list changed under its chrome since anyone asked.
    pub fn swapped(&mut self) -> Vec<Slot> {
        let mut out = vec![];
        for (i, s) in &mut self.bar {
            if std::mem::take(&mut s.swapped) {
                out.push(Slot::Bar(*i));
            }
        }
        for (slot, s) in [(Slot::Pop, &mut self.pop), (Slot::Sheet, &mut self.sheet), (Slot::Menu, &mut self.menu)] {
            if let Some(s) = s {
                if std::mem::take(&mut s.swapped) {
                    out.push(slot);
                }
            }
        }
        for s in [&mut self.tip, &mut self.cargo].into_iter().flatten() {
            s.swapped = false;
        }
        out
    }
    pub fn surface(&self, s: Slot) -> Option<&Surface> {
        match s {
            Slot::Menu => self.menu.as_ref(),
            Slot::Sheet => self.sheet.as_ref(),
            Slot::Pop => self.pop.as_ref(),
            Slot::Bar(i) => self.bar.iter().find(|b| b.0 == i).map(|b| &b.1),
        }
    }
    /// Do something to a surface that may paint.
    pub fn with<R>(&mut self, st: &State, motion: Motion, s: Slot, f: impl FnOnce(&Cx, &mut Surface) -> R) -> Option<R> {
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        let surface = match s {
            Slot::Menu => self.menu.as_mut(),
            Slot::Sheet => self.sheet.as_mut(),
            Slot::Pop => self.pop.as_mut(),
            Slot::Bar(i) => self.bar.iter_mut().find(|b| b.0 == i).map(|b| &mut b.1),
        }?;
        Some(f(&cx, surface))
    }
    /// What is at a point, from the top layer down.
    pub fn hit(&self, st: &State, x: f32, y: f32) -> Option<(Slot, Option<Place>)> {
        let mut slots = vec![Slot::Menu, Slot::Sheet, Slot::Pop];
        // An open panel covers its neighbours.
        let (open, rest): (Vec<_>, Vec<_>) = self.bar.iter().filter(|b| self.shows(b.0)).partition(|b| !matches!(b.1.what, What::Island(_)));
        let (dock, rest): (Vec<_>, Vec<_>) = rest.into_iter().partition(|b| b.0 == Island::Apps);
        slots.extend(open.into_iter().chain(rest).chain(dock).map(|b| Slot::Bar(b.0)));
        slots.into_iter().find_map(|s| {
            let f = self.surface(s)?;
            // The pill lies between the small apps.
            if s == Slot::Bar(Island::Tasks) && !self.on_tasks(x, y) {
                return None;
            }
            let below = || matches!(f.what, What::Island(_)).then(|| self.to_the_edge(st, f.rect)).filter(|e| e.contains(x, y)).map(|_| (x - f.rect.x, f.rect.h / 2.0));
            let (lx, ly) = f.local(x, y).or_else(below)?;
            Some((s, f.page.hit(lx, ly)))
        })
    }
    pub fn spot(&self, s: Slot, p: Place) -> Option<(&Spot, Rect)> {
        let f = self.surface(s)?;
        Some((f.page.spot(p)?, f.page.place(p)?.offset(f.rect.x, f.rect.y)))
    }
    pub fn island(&self, i: Island) -> Option<Rect> {
        self.bar.iter().find(|b| b.0 == i).map(|b| b.1.rect)
    }

    /// The pointer is over the apps, at `x` in units of the interface, or no longer there.
    pub fn magnify(&self, x: Option<f32>, motion: Motion) {
        let _ = match x {
            Some(x) => {
                let left = self.island(Island::Apps).map_or(0.0, |r| r.x);
                self.lens.follow((x - left) * self.scale)
            }
            None => Ok(()),
        }
        .and_then(|_| self.lens.strength(x.is_some() as u8 as f32, motion.popover()));
    }
    pub fn lens_to(&self, x: f32) {
        let left = self.island(Island::Apps).map_or(0.0, |r| r.x);
        let _ = self.lens.follow((x - left) * self.scale);
    }

    pub fn levels(&self, v: &[f32; smooth_compose::parts::BARS], time: Duration) {
        for (_, s) in &self.bar {
            s.page.levels(v, time);
        }
        for s in [&self.pop, &self.sheet].into_iter().flatten() {
            s.page.levels(v, time);
        }
    }
    pub fn has_wave(&self) -> bool {
        self.bar.iter().any(|b| self.shows(b.0) && b.1.page.has_wave()) || [&self.pop, &self.sheet].into_iter().flatten().any(|s| s.page.has_wave())
    }

    /// Send islands over the edge (`false`) or bring them back (`true`), in a wave that starts at
    /// `from`, a place along the bar, or ends there. Returns how long the last one is on its way.
    fn carry(&self, st: &State, motion: Motion, from: Option<f32>, which: impl Fn(Island) -> Option<bool>) -> Duration {
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        let x = from.unwrap_or(self.ctx.w / 2.0);
        // Far enough for a dock too.
        let dy = |r: Rect| if layout::low(st, self.ctx, r.cy()) { 36.0 + r.h.min(views::bar::DOCK_H) + if layout::of_dock(st, self.ctx, r.cy()) { layout::under(st) } else { 0.0 } } else { -76.0 } * self.scale;
        // The pill alone comes out from below itself.
        let far = |r: Rect| if self.alone { 0.0 } else { (r.x - x).max(x - r.right()).max(0.0) };
        let list: Vec<_> = self.bar.iter().filter_map(|(i, s)| Some((*i, s, &self.carriers.iter().find(|c| c.0 == *i)?.1, which(*i)?))).collect();
        let (first, last) = list.iter().map(|l| far(l.1.rect)).fold((f32::MAX, 0.0f32), |a, f| (a.0.min(f), a.1.max(f)));
        let mut longest = Duration::ZERO;
        for (i, s, c, on) in list {
            if i == Island::Tasks && !self.hello {
                // Out of the way at once, straight down.
                let below = Away { x: 0.0, y: (s.rect.h + 8.0) * self.scale, scale: 1.0 };
                let _ = if on { c.enter(below, motion.dart(), motion.wave(200.0), motion.content_out()) } else { c.leave(below, motion.dart(), Duration::ZERO, motion.popover()) };
                continue;
            }
            let f = far(s.rect);
            // Gathered under the pointer, from where they spread out.
            let pull = if self.alone { 0.0 } else { ((x - s.rect.cx()) * 0.24).clamp(-150.0, 150.0) * self.scale };
            let _ = if on {
                let after = if self.hello { motion.gather(f / x.max(1.0)) } else { motion.wave(f - first) };
                if i == Island::Apps {
                    let _ = s.page.emerge(&cx, x - s.rect.x, after);
                }
                // What grows from less swings further, so the place of the pointer stands out.
                let near = (1.0 - f / 600.0).max(0.0);
                c.enter(Away { x: pull, y: dy(s.rect), scale: 0.66 - 0.36 * near }, motion.emerge(near), after, motion.content_out())
            } else {
                // The furthest go first, the last one is where the pointer was.
                let after = motion.wave((last - f) * 0.4);
                longest = longest.max(after);
                c.leave(Away { x: pull * 0.6, y: dy(s.rect), scale: 0.72 }, motion.sink(), after, motion.popover())
            };
        }
        longest + motion.popover()
    }

    /// Step aside, or come back. `from`: where along the bar the pointer is, if it is on this screen.
    pub fn step_aside(&mut self, st: &State, motion: Motion, side: Side, docked: bool, from: Option<f32>) {
        let seen: Vec<Island> = Island::ALL.iter().copied().filter(|i| self.shows(*i)).collect();
        let was = std::mem::replace(&mut self.side, side);
        if std::mem::replace(&mut self.docked, docked) == docked && was == side {
            return;
        }
        if side.shows(Island::Pill) {
            let alone = side == Side::Pill;
            self.unseen |= !was.shows(Island::Pill) && self.alone != alone;
            self.alone = alone;
        }
        if (was == Side::Here) != (side == Side::Here) {
            let _ = self.carry_slab(st, motion, side == Side::Here);
        }
        let _ = self.bare(st, motion, None);
        // Between a dock and the bar below it the apps go from one to the other.
        let fold = was == Side::Here && side == Side::Here && st.cfg.bar.arrive == Arrive::Fly && self.island(Island::Tasks).is_some();
        if fold {
            let _ = self.fold(st, motion);
        } else if self.shows(Island::Apps) && !seen.contains(&Island::Apps) {
            let _ = self.unfold(st, motion);
        }
        let time = self.carry(st, motion, from, |i| Some(self.shows(i)).filter(|on| *on != seen.contains(&i) && !(fold && matches!(i, Island::Apps | Island::Tasks))));
        if side == was {
            // Only the dock came or went.
        } else if side == Side::Gone {
            // Gone from the screen altogether, so the system can hand it to the video or the game.
            self.hide_at = Some(Instant::now() + time + Duration::from_millis(60));
            if !self.kept_off {
                win::raise(self.input);
            }
        } else if was == Side::Gone {
            self.wake();
        }
        self.mask(st);
    }
    fn carrier(&self, i: Island) -> Option<&Carrier> {
        self.carriers.iter().find(|c| c.0 == i).map(|c| &c.1)
    }
    /// The apps of the dock become the small ones on the bar, or the other way round.
    fn fold(&self, st: &State, motion: Motion) -> Result<()> {
        let find = |i| Some((self.surface(Slot::Bar(i))?, self.carrier(i)?));
        let (Some((dock, big)), Some((row, little))) = (find(Island::Apps), find(Island::Tasks)) else { return Ok(()) };
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        let small = row.page.out.sprites.iter().map(|s| (s.key.clone(), (s.r.offset(row.rect.x - dock.rect.x, row.rect.y - dock.rect.y), s.draw.seen()))).collect();
        let open = Shape { rect: px(dock.rect, self.scale), radius: views::radius(&dock.what, dock.rect.h) * self.scale };
        let r = open.rect;
        let (w, h) = (r.h, (r.h * 0.4).round());
        let closed = Shape { rect: rect(r.cx() - w / 2.0, r.bottom() - h, w, h), radius: open.radius };
        if self.docked {
            let landed = dock.page.fold(&cx, &small, true, false)?;
            dock.glass.veil(true, false, Duration::ZERO, motion.popover() + motion.content_out())?;
            dock.glass.move_to(closed, motion.retreat())?;
            // The small ones take over once the large ones are as small and lie still.
            little.appear(landed, motion.content_out())?;
            big.leave(Away { x: 0.0, y: 0.0, scale: 1.0 }, None, landed, motion.content_out())
        } else {
            little.stow()?;
            let fresh = big.stand()?;
            // The tray opens to both sides while they fly in.
            if fresh {
                dock.glass.move_to(closed, None)?;
            }
            dock.glass.move_to(open, motion.emerge(0.0))?;
            dock.glass.veil(false, fresh, motion.content_in(), motion.content_in())?;
            dock.page.fold(&cx, &small, false, fresh).map(|_| ())
        }
    }
    /// Everything in the dock where it belongs, for when it comes as a whole.
    fn unfold(&self, st: &State, motion: Motion) -> Result<()> {
        let Some(dock) = self.surface(Slot::Bar(Island::Apps)) else { return Ok(()) };
        let cx = Cx { gfx: &self.gfx, st, motion: Motion { reduced: true, ..motion }, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        dock.glass.move_to(Shape { rect: px(dock.rect, self.scale), radius: views::radius(&dock.what, dock.rect.h) * self.scale }, None)?;
        dock.glass.veil(false, false, Duration::ZERO, Duration::ZERO)?;
        dock.page.fold(&cx, &Default::default(), false, false).map(|_| ())
    }
    /// Whether a point is on the small apps, or below them.
    pub fn on_tasks(&self, x: f32, y: f32) -> bool {
        self.shows(Island::Tasks) && self.island(Island::Tasks).is_some_and(|r| views::bar::row_parts(self.ctx, r).iter().flatten().any(|r| x >= r.x && x < r.right() && y >= r.y))
    }
    fn wake(&mut self) {
        self.hide_at = None;
        win::visible(self.show, true);
        win::raise(self.show);
        win::raise(self.input);
    }
    /// Leave the edge to what is full screen: neither the pointer nor clicks end up with us there.
    pub fn keep_off(&mut self, st: &State, on: bool) {
        if std::mem::replace(&mut self.kept_off, on) != on {
            self.mask(st);
        }
    }
    /// The pointer touches the edge where the bar is hidden: answer at once.
    pub fn touched(&mut self, st: &State, motion: Motion, x: f32) {
        let time = motion.bloom();
        if time.is_zero() || !self.hides() {
            return;
        }
        if self.side == Side::Gone {
            self.wake();
            self.hide_at = Some(Instant::now() + time);
        }
        let _ = self.touch.at(x * self.scale, if layout::apps_low(st) { self.m.h as f32 } else { 0.0 }, time);
    }
    /// An island rises to meet the pointer.
    pub fn lift(&self, st: &State, i: Island, up: bool, motion: Motion) {
        // On a strip only the words would rise, without anything under them.
        let up = up && !layout::joined(st);
        let Some(s) = self.surface(Slot::Bar(i)).filter(|s| i != Island::Apps && (!up || matches!(s.what, What::Island(_)))) else { return };
        let dy = if layout::low(st, self.ctx, s.rect.cy()) { -3.0 } else { 3.0 } * self.scale;
        let _ = s.glass.lift(if up && !motion.reduced { dy.round() } else { 0.0 }, motion.follow());
    }
    /// Would something of this size show here, with the pointer there on the desktop?
    pub fn touches(&self, (w, h): (f32, f32), at: (i32, i32)) -> bool {
        // As it leans, it takes a little more.
        let (x, y, r) = (at.0 - self.m.x, at.1 - self.m.y, (w.max(h) * self.scale) as i32 + 40);
        x > -r && x < self.m.w + r && y > -r && y < self.m.h + r
    }
    /// Something of the stash hangs on the pointer. Screens next to each other show their part of it.
    pub fn hold(&mut self, motion: Motion, b: &Bitmap, size: (f32, f32), at: (i32, i32), lean: f32) -> Result<()> {
        let k = self.scale;
        if self.held.is_none() {
            if !self.touches(size, at) {
                return Ok(());
            }
            let (w, h) = ((size.0 * k).round(), (size.1 * k).round());
            // By its lower part, so that the place it goes to can be seen.
            let v = Held::new(&self.gfx, b, (w, h), (w / 2.0, h * 0.86), k, motion.follow())?;
            self.panels.Children()?.InsertAtTop(&v.root)?;
            self.held = Some(v);
            // Over windows that stay on top as well.
            self.raise();
        }
        let v = self.held.as_ref().unwrap();
        v.at((at.0 - self.m.x) as f32, (at.1 - self.m.y) as f32)?;
        v.lean(lean, motion.swing())
    }
    /// The button is up. What was held goes into the program below, or is gone at once.
    pub fn let_go(&mut self, motion: Motion, gently: bool) {
        let Some(v) = self.held.take() else { return };
        let time = if gently { motion.popover() } else { Duration::ZERO };
        if !time.is_zero() {
            let _ = v.leave(motion.retreat(), time);
        }
        self.fading_drags.push((v.root, Instant::now() + time));
    }
    pub fn end_flight(&mut self) -> bool {
        let Some(v) = self.shot_flight.take() else { return false };
        let _ = self.panels.Children().and_then(|c| c.Remove(&v));
        true
    }
    /// The picture of a screenshot flies from the pointer into the pill. Says when it is there; `None`
    /// if it cannot go.
    pub fn fly(&mut self, st: &State, motion: Motion, f: &Flight) -> Option<Duration> {
        if st.pill() != Pill::Shot {
            return None;
        }
        let (b, at) = (&f.picture, f.at);
        let time = motion.flight();
        let k = self.scale;
        let pill = self.surface(Slot::Bar(Island::Pill)).filter(|s| !time.is_zero() && self.shows(Island::Pill) && matches!(s.what, What::Island(_)))?.rect;
        let to = px(views::bar::shot_place(st)?.offset(pill.x, pill.y), k);
        // As large as the pointer can hold, and all of it on the screen.
        let w = (f.width * k).min(self.m.w as f32 / 3.0);
        let h = w * to.h / to.w;
        let on = |at: i32, size: f32, all: i32| (at as f32 - size / 2.0).clamp(12.0 * k, (all as f32 - size - 12.0 * k).max(12.0 * k));
        let from = rect(on(at.0 - self.m.x, w, self.m.w), on(at.1 - self.m.y, h, self.m.h), w, h);
        let v = smooth_compose::play::fly(&self.gfx, b, k, from, to, views::bar::SHOT_ROUND * k, f.fresh, time).ok()?;
        self.panels.Children().and_then(|c| c.InsertAtTop(&v)).ok()?;
        self.shot_flight = Some(v);
        Some(time)
    }
    /// Something has landed in an island: it gives way for a moment.
    pub fn land(&self, i: Island, motion: Motion) {
        if let Some(s) = self.surface(Slot::Bar(i)).filter(|_| !motion.reduced && self.shows(i)) {
            let _ = s.glass.press(true, None).and_then(|_| s.glass.press(false, motion.bounce()));
        }
    }
    /// For games: not even the thread at the edge stays.
    pub fn vanish(&self, gone: bool) {
        win::visible(self.input, !gone);
    }

    /// Finish what was scheduled. Returns when to look again.
    pub fn tick(&mut self, now: Instant) -> Option<Instant> {
        let mut next: Option<Instant> = None;
        let mut soon = |t: Option<Instant>| {
            if let Some(t) = t {
                next = Some(next.map_or(t, |n| n.min(t)));
            }
        };
        for s in self.bar.iter_mut().map(|b| &mut b.1).chain([&mut self.pop, &mut self.sheet, &mut self.menu, &mut self.tip, &mut self.cargo].into_iter().flatten()) {
            soon(s.tick(now));
        }
        self.leaving.retain_mut(|(s, c)| {
            let t = s.tick(now);
            soon(t);
            // A surface on its way out lives until its glass is hidden.
            let keep = s.glass.leaving();
            if !keep {
                let _ = match c {
                    Some(c) => self.bars.Children().and_then(|k| k.Remove(&c.visual)),
                    None => self.panels.Children().and_then(|k| k.Remove(&s.glass.root)),
                };
            }
            keep
        });
        if let Some(s) = self.slab.as_mut() {
            if s.light.as_ref().is_some_and(|l| now >= l.0) {
                s.dim();
            }
            soon(s.light.as_ref().map(|l| l.0));
        }
        if self.thumbs_at.is_some_and(|t| now >= t) {
            self.thumbs_at = None;
            let list = self.wanted_pictures();
            self.thumbs.ride(self.pop.as_ref().filter(|_| self.sheet.is_none()).map(|p| p.glass.path()));
            self.thumbs.show(&list, 9.0 * self.scale, self.thumbs_in);
        }
        soon(self.thumbs_at);
        soon(self.thumbs.tick(now));
        let panels = &self.panels;
        self.fading_drags.retain(|(v, t)| {
            if now >= *t {
                let _ = panels.Children().and_then(|c| c.Remove(v));
            }
            now < *t
        });
        soon(self.fading_drags.iter().map(|f| f.1).min());
        if self.hide_at.is_some_and(|t| now >= t) {
            self.hide_at = None;
            win::visible(self.show, false);
        }
        soon(self.hide_at);
        next
    }
    pub fn raise(&self) {
        if self.side != Side::Gone {
            win::raise(self.show);
            win::raise(self.input);
        } else if !self.kept_off {
            win::raise(self.input);
        }
    }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        self.thumbs.clear(Duration::ZERO);
        self.strip = None;
        crate::uia::forget(self.input);
        crate::drop::refuse(self.input);
        win::destroy(self.input);
        win::destroy(self.show);
    }
}

/// One pixel further every time, back and forth.
fn aside(n: i64) -> (i32, i32) {
    let swing = |n: i64, by: i64| (by - (n.rem_euclid(by * 4) - by * 2).abs()) as i32;
    (swing(n, 2), swing(n.div_euclid(8), 1))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_bar_leaves_only_when_nobody_needs_it() {
        let away = Scene { away: true, ..Default::default() };
        assert_eq!(Side::of(Scene { news: true, middle: true, ..Default::default() }), Side::Here);
        assert_eq!(Side::of(away), Side::Gone);
        assert_eq!(Side::of(Scene { revealed: true, ..away }), Side::Here);
        assert_eq!(Side::of(Scene { used: true, news: true, ..away }), Side::Here);
        assert_eq!(Side::of(Scene { news: true, middle: true, ..away }), Side::Pill);
        assert_eq!(Side::of(Scene { middle: true, ..away }), Side::Panel);
        assert!(Side::Pill.shows(Island::Pill) && !Side::Pill.shows(Island::Apps));
    }
    #[test]
    fn the_bar_wanders_by_single_pixels() {
        let v: Vec<_> = (0..64).map(super::aside).collect();
        assert!(v.windows(2).all(|p| (p[0].0 - p[1].0).abs() <= 1 && (p[0].1 - p[1].1).abs() <= 1));
        for (x, y) in [(-2, -1), (2, 1), (-2, 1), (2, -1)] {
            assert!(v.contains(&(x, y)));
        }
        assert!(v.iter().all(|p| p.0.abs() <= 2 && p.1.abs() <= 1));
    }
}
