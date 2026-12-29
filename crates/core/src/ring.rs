//! When the ring around a program goes, though nobody takes it away.

use std::collections::HashMap;
use std::time::{Duration, Instant};

/// So long a full ring is still seen.
pub const FULL: Duration = Duration::from_secs(3);
/// So long one that is all but full waits for another word.
pub const STILL: Duration = Duration::from_secs(60);
/// So long a program whose ring is full may still be writing its file.
const WRITES: Duration = Duration::from_secs(120);

struct End {
    v: f32,
    /// Since when it is full, and when it last said anything.
    full: Option<Instant>,
    word: Instant,
}

/// Windows whose work is at its end, or all but, and those that have not begun.
#[derive(Default)]
pub struct Ends(HashMap<isize, End>);

impl Ends {
    /// A window says how far it is; `None` when it is not at work or has stopped. `shown`: it has a ring now.
    /// Whether that ring is to be shown: one that has gone stays away until there is something new.
    pub fn say(&mut self, h: isize, v: Option<f32>, shown: bool, now: Instant) -> bool {
        let Some(v) = v.filter(|v| *v >= 0.95 || *v <= 0.0) else {
            self.0.remove(&h);
            return true;
        };
        let was = self.0.get(&h);
        let gone = !shown && was.is_some_and(|w| w.full.is_some() && v >= 0.99 || w.v == v);
        // Counted from the first time: some say it over and over.
        let full = was.and_then(|w| w.full).or(Some(now)).filter(|_| v >= 0.99);
        // One that says nought over and over has nothing to do.
        let word = was.filter(|w| v <= 0.0 && w.v == v).map_or(now, |w| w.word);
        self.0.insert(h, End { v, full, word });
        !gone
    }
    fn over(e: &End) -> Instant {
        e.full.map_or(e.word + STILL, |f| f + FULL)
    }
    /// Those whose ring goes now.
    pub fn over_by(&self, now: Instant) -> Vec<isize> {
        self.0.iter().filter(|e| Self::over(e.1) <= now).map(|e| *e.0).collect()
    }
    /// When to look again.
    pub fn next(&self, now: Instant) -> Option<Instant> {
        self.0.values().map(Self::over).filter(|t| *t > now).min()
    }
    pub fn writing(&self, now: Instant) -> bool {
        self.0.values().filter(|e| e.v > 0.0).any(|e| {
            let from = if e.v >= 1.0 { e.full.unwrap_or(e.word) } else { e.word };
            now.duration_since(from) < WRITES
        })
    }
    pub fn keep(&mut self, f: impl Fn(isize) -> bool) {
        self.0.retain(|h, _| f(*h));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn a_hundred_right_after_ninety_nine_goes_too() {
        let (t, mut e) = (Instant::now(), Ends::default());
        assert!(e.say(1, Some(0.6), true, t) && e.next(t).is_none());
        assert!(e.say(1, Some(0.99), true, t));
        assert!(e.say(1, Some(1.0), true, t + ms(400)));
        assert_eq!(e.next(t + ms(400)), Some(t + FULL));
        assert_eq!(e.over_by(t + FULL), [1]);
    }
    #[test]
    fn saying_it_over_and_over_does_not_keep_it() {
        let (t, mut e) = (Instant::now(), Ends::default());
        for n in 0..40 {
            assert!(e.say(1, Some(1.0), true, t + ms(n * 100)));
        }
        assert_eq!(e.over_by(t + ms(4000)), [1]);
        assert!(!e.say(1, Some(1.0), false, t + ms(4100)), "and it does not come back");
        assert!(e.say(1, Some(0.1), false, t + ms(5000)), "the next work does");
        assert!(e.say(1, Some(1.0), true, t + ms(6000)));
        assert!(e.over_by(t + ms(6100)).is_empty(), "and is seen full for a while again");
    }
    #[test]
    fn stuck_just_before_the_end() {
        let (t, mut e) = (Instant::now(), Ends::default());
        assert!(e.say(1, Some(0.97), true, t));
        assert!(e.over_by(t + ms(59_000)).is_empty());
        assert_eq!(e.over_by(t + STILL), [1]);
        assert!(!e.say(1, Some(0.97), false, t + ms(61_000)));
        assert!(e.say(1, Some(0.98), false, t + ms(62_000)), "it goes on after all");
    }
    #[test]
    fn nought_all_the_time_is_no_work() {
        let (t, mut e) = (Instant::now(), Ends::default());
        assert!(e.say(1, Some(0.0), false, t));
        assert!(e.say(1, Some(0.0), true, t + ms(50_000)));
        assert!(!e.writing(t + ms(50_000)));
        assert_eq!(e.over_by(t + STILL), [1]);
        assert!(!e.say(1, Some(0.0), false, t + ms(61_000)));
        assert!(e.say(1, Some(0.02), false, t + ms(62_000)), "now it begins");
    }
    #[test]
    fn the_file_may_still_be_written() {
        let (t, mut e) = (Instant::now(), Ends::default());
        e.say(1, Some(1.0), true, t);
        e.say(1, Some(1.0), false, t + ms(110_000));
        assert!(e.writing(t + ms(119_000)) && !e.writing(t + ms(121_000)));
        e.say(1, None, false, t + ms(5000));
        assert!(!e.writing(t + ms(5000)));
    }
}
