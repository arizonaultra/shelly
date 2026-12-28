//! Quiet little sounds, made here instead of being read from files.
use std::sync::OnceLock;
use windows::core::PCWSTR;
use windows::Win32::Media::Audio::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Chime {
    /// A picture of the screen was taken.
    Shot,
    /// Files have arrived.
    Done,
    /// Time is up.
    Timer,
}
const RATE: u32 = 44_100;

/// One stroke: when it begins, how high it is, how fast it dies away, how loud it is.
type Note = (f32, f32, f32, f32);
fn notes(c: Chime) -> &'static [Note] {
    match c {
        Chime::Shot => &[(0.0, 2600.0, 260.0, 0.16), (0.055, 1900.0, 200.0, 0.2)],
        Chime::Done => &[(0.0, 659.3, 16.0, 0.13), (0.09, 987.8, 11.0, 0.15)],
        Chime::Timer => &[(0.0, 784.0, 9.0, 0.2), (0.18, 987.8, 9.0, 0.2), (0.36, 1174.7, 6.0, 0.22)],
    }
}
fn wave(c: Chime) -> Vec<u8> {
    let v = notes(c);
    // Each one until it cannot be heard any more.
    let len = v.iter().map(|n| n.0 + 7.0 / n.2).fold(0.0, f32::max);
    let n = (len * RATE as f32) as u32;
    let mut out = Vec::with_capacity(44 + n as usize * 2);
    let mut head = |b: &[u8]| out.extend_from_slice(b);
    head(b"RIFF");
    head(&(36 + n * 2).to_le_bytes());
    head(b"WAVEfmt ");
    head(&16u32.to_le_bytes());
    head(&1u16.to_le_bytes());
    head(&1u16.to_le_bytes());
    head(&RATE.to_le_bytes());
    head(&(RATE * 2).to_le_bytes());
    head(&2u16.to_le_bytes());
    head(&16u16.to_le_bytes());
    head(b"data");
    head(&(n * 2).to_le_bytes());
    for i in 0..n {
        let t = i as f32 / RATE as f32;
        let s: f32 = v
            .iter()
            .filter(|x| t >= x.0)
            .map(|(at, high, die, loud)| {
                let t = t - at;
                let turn = std::f32::consts::TAU * high * t;
                // Two milliseconds to rise, so that it does not crack.
                (turn.sin() + 0.25 * (2.0 * turn).sin()) * (-t * die).exp() * (t / 0.002).min(1.0) * loud
            })
            .sum();
        out.extend_from_slice(&((s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16).to_le_bytes());
    }
    out
}
/// Comes back at once; the sound counts as one of Windows for the volume.
pub fn play(c: Chime) {
    static MADE: [OnceLock<Vec<u8>>; 3] = [OnceLock::new(), OnceLock::new(), OnceLock::new()];
    let w = MADE[c as usize].get_or_init(|| wave(c));
    unsafe {
        // It is played from this very memory, which stays.
        let _ = PlaySoundW(PCWSTR(w.as_ptr() as _), None, SND_MEMORY | SND_ASYNC | SND_NODEFAULT | SND_SYSTEM);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sounds_are_short_quiet_and_whole() {
        for c in [Chime::Shot, Chime::Done, Chime::Timer] {
            let w = wave(c);
            let len = u32::from_le_bytes(w[40..44].try_into().unwrap()) as usize;
            assert_eq!(w.len(), 44 + len);
            let v: Vec<i16> = w[44..].as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b)).collect();
            let peak = v.iter().map(|x| x.unsigned_abs()).max().unwrap();
            assert!((2_000..16_000).contains(&peak), "{c:?} {peak}");
            assert!(v.len() < RATE as usize * 2, "{c:?}");
            assert!(v[0] == 0 && v.last().unwrap().abs() < 60, "{c:?} would crack");
        }
    }
}
