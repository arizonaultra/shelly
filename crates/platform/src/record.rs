//! Films of a part of the screen: MP4 with what is heard, or GIF. Everything happens on one thread
//! that lives as long as the recording.
use crate::image::wic;
use crate::Post;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::StructuredStorage::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Debug)]
pub struct Want {
    /// Left, top, width and height on the desktop.
    pub area: [i32; 4],
    pub gif: bool,
    pub sound: bool,
    pub path: String,
}
/// A recording that goes on until it is told to stop, or dropped.
pub struct Recording {
    stop: Arc<AtomicBool>,
    done: Arc<AtomicBool>,
    pub since: Instant,
    pub gif: bool,
}
impl Recording {
    pub fn stop(&self) {
        self.stop.store(true, Relaxed);
    }
    /// Stop, and wait until the file can be played, but not forever.
    pub fn finish(self, most: Duration) {
        self.stop();
        let from = Instant::now();
        while !self.done.load(Relaxed) && from.elapsed() < most {
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    /// Goes up when it is over.
    pub fn flag(&self) -> Arc<AtomicBool> {
        self.stop.clone()
    }
}
impl Drop for Recording {
    fn drop(&mut self) {
        self.stop();
    }
}

/// A GIF grows quickly and nobody watches a long one.
const GIF_MOST: Duration = Duration::from_secs(60);
const GIF_WIDTH: i32 = 800;
const GIF_RATE: f64 = 12.0;
const RATE: f64 = 30.0;

/// The answer is the file, or what went wrong.
pub fn start(w: Want, post: Post<std::result::Result<String, String>>) -> Recording {
    let (stop, done) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
    let r = Recording { stop: stop.clone(), done: done.clone(), since: Instant::now(), gif: w.gif };
    crate::util::thread("record", move || {
        let made = if w.gif { gif(&w, &stop) } else { film(&w, &stop) };
        stop.store(true, Relaxed);
        if made.is_err() {
            // Half a film cannot be played.
            let _ = std::fs::remove_file(&w.path);
        }
        done.store(true, Relaxed);
        post(made.map(|_| w.path.clone()).map_err(|e| e.message()));
    });
    r
}

/// Memory that GDI can paint on, top row first.
struct Sheet {
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
    w: i32,
    h: i32,
}
impl Sheet {
    fn new(w: i32, h: i32) -> Result<Sheet> {
        unsafe {
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            let bmp = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
            let dc = CreateCompatibleDC(None);
            let old = SelectObject(dc, bmp.into());
            Ok(Sheet { dc, bmp, old, bits: bits as *mut u8, w, h })
        }
    }
    fn bytes(&self) -> &[u8] {
        unsafe {
            let _ = GdiFlush();
            std::slice::from_raw_parts(self.bits, (self.w * self.h * 4) as usize)
        }
    }
}
impl Drop for Sheet {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bmp.into());
            let _ = DeleteDC(self.dc);
        }
    }
}
/// What is on that part of the desktop now, with the pointer.
fn look(s: &Sheet, x: i32, y: i32) -> Result<()> {
    unsafe {
        let screen = GetDC(None);
        let r = BitBlt(s.dc, 0, 0, s.w, s.h, Some(screen), x, y, SRCCOPY);
        ReleaseDC(None, screen);
        r?;
        let mut c = CURSORINFO { cbSize: size_of::<CURSORINFO>() as u32, ..Default::default() };
        if GetCursorInfo(&mut c).is_ok() && c.flags == CURSOR_SHOWING {
            let mut i = ICONINFO::default();
            if GetIconInfo(c.hCursor.into(), &mut i).is_ok() {
                let _ = DrawIconEx(s.dc, c.ptScreenPos.x - x - i.xHotspot as i32, c.ptScreenPos.y - y - i.yHotspot as i32, c.hCursor.into(), 0, 0, 0, None, DI_NORMAL);
                for b in [i.hbmMask, i.hbmColor] {
                    if !b.is_invalid() {
                        let _ = DeleteObject(b.into());
                    }
                }
            }
        }
        Ok(())
    }
}
/// Wait for the next picture. One that is late is left out rather than made up for.
fn beat(start: Instant, n: &mut u64, rate: f64) {
    let now = start.elapsed().as_secs_f64() * rate;
    *n = (*n + 1).max(now as u64);
    let wait = *n as f64 / rate - start.elapsed().as_secs_f64();
    if wait > 0.0 {
        std::thread::sleep(Duration::from_secs_f64(wait));
    }
}

fn film(w: &Want, stop: &AtomicBool) -> Result<()> {
    unsafe {
        MFStartup(MF_VERSION, MFSTARTUP_LITE)?;
        let r = write_film(w, stop);
        let _ = MFShutdown();
        r
    }
}
fn pair(a: u32, b: u32) -> u64 {
    (a as u64) << 32 | b as u64
}
fn picture_type(sub: &GUID, w: i32, h: i32) -> Result<IMFMediaType> {
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        t.SetGUID(&MF_MT_SUBTYPE, sub)?;
        t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        t.SetUINT64(&MF_MT_FRAME_SIZE, pair(w as u32, h as u32))?;
        t.SetUINT64(&MF_MT_FRAME_RATE, pair(RATE as u32, 1))?;
        t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1))?;
        Ok(t)
    }
}
fn sound_type(sub: &GUID) -> Result<IMFMediaType> {
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        t.SetGUID(&MF_MT_SUBTYPE, sub)?;
        t.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
        t.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, HZ)?;
        t.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2)?;
        Ok(t)
    }
}
fn sample(bytes: &[u8], at: i64, long: i64) -> Result<IMFSample> {
    unsafe {
        let b = MFCreateMemoryBuffer(bytes.len() as u32)?;
        let mut p = std::ptr::null_mut();
        b.Lock(&mut p, None, None)?;
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
        b.Unlock()?;
        b.SetCurrentLength(bytes.len() as u32)?;
        let s = MFCreateSample()?;
        s.AddBuffer(&b)?;
        s.SetSampleTime(at)?;
        s.SetSampleDuration(long)?;
        Ok(s)
    }
}
fn write_film(want: &Want, stop: &AtomicBool) -> Result<()> {
    unsafe {
        let [x, y, w, h] = want.area;
        // The encoder works in pairs of pixels.
        let (w, h) = ((w & !1).max(64), (h & !1).max(64));
        let mut a = None;
        MFCreateAttributes(&mut a, 1)?;
        let a = a.ok_or(Error::from(E_FAIL))?;
        a.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)?;
        let out = MFCreateSinkWriterFromURL(&HSTRING::from(&want.path), None, &a)?;
        let t = picture_type(&MFVideoFormat_H264, w, h)?;
        t.SetUINT32(&MF_MT_AVG_BITRATE, (w as f64 * h as f64 * RATE * 0.13).clamp(3e6, 45e6) as u32)?;
        t.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_High.0 as u32)?;
        let film = out.AddStream(&t)?;
        let t = picture_type(&MFVideoFormat_RGB32, w, h)?;
        t.SetUINT32(&MF_MT_DEFAULT_STRIDE, (w * 4) as u32)?;
        out.SetInputMediaType(film, &t, None)?;
        // Without a device to listen to it is a silent film.
        let mut ear = want.sound.then(Ear::new).and_then(|e| e.ok());
        let mut heard = 0;
        if ear.is_some() {
            let t = sound_type(&MFAudioFormat_AAC)?;
            t.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, 24000)?;
            heard = out.AddStream(&t)?;
            let t = sound_type(&MFAudioFormat_PCM)?;
            t.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 4)?;
            t.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, HZ * 4)?;
            out.SetInputMediaType(heard, &t, None)?;
        }
        out.BeginWriting()?;
        let s = Sheet::new(w, h)?;
        if let Some(e) = &ear {
            e.client.Start()?;
        }
        let start = Instant::now();
        let mut n = 0;
        loop {
            let last = stop.load(Relaxed);
            look(&s, x, y)?;
            let at = (n as f64 / RATE * 1e7) as i64;
            out.WriteSample(film, &sample(s.bytes(), at, (1e7 / RATE) as i64)?)?;
            if let Some(e) = &mut ear {
                let pcm = e.take(start.elapsed())?;
                if !pcm.is_empty() {
                    let at = |f: u64| (f as f64 / HZ as f64 * 1e7) as i64;
                    let frames = pcm.len() as u64 / 4;
                    out.WriteSample(heard, &sample(&pcm, at(e.written), at(frames))?)?;
                    e.written += frames;
                }
            }
            if last {
                break;
            }
            beat(start, &mut n, RATE);
        }
        out.Finalize()
    }
}

const HZ: u32 = 48000;
/// What the speakers play, in the form the film wants.
struct Ear {
    client: IAudioClient,
    capture: IAudioCaptureClient,
    written: u64,
}
impl Ear {
    fn new() -> Result<Ear> {
        unsafe {
            let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let client: IAudioClient = all.GetDefaultAudioEndpoint(eRender, eMultimedia)?.Activate(CLSCTX_ALL, None)?;
            let f = WAVEFORMATEX { wFormatTag: WAVE_FORMAT_PCM as u16, nChannels: 2, nSamplesPerSec: HZ, nAvgBytesPerSec: HZ * 4, nBlockAlign: 4, wBitsPerSample: 16, cbSize: 0 };
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, 10_000_000, 0, &f, None)?;
            Ok(Ear { capture: client.GetService()?, client, written: 0 })
        }
    }
    /// What came since the last time. While nothing plays nothing comes, and silence has to be made.
    fn take(&mut self, since: Duration) -> Result<Vec<u8>> {
        unsafe {
            let mut v = vec![];
            while self.capture.GetNextPacketSize()? > 0 {
                let (mut p, mut n, mut flags) = (std::ptr::null_mut(), 0u32, 0u32);
                self.capture.GetBuffer(&mut p, &mut n, &mut flags, None, None)?;
                let bytes = n as usize * 4;
                if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || p.is_null() {
                    v.resize(v.len() + bytes, 0);
                } else {
                    v.extend_from_slice(std::slice::from_raw_parts(p, bytes));
                }
                self.capture.ReleaseBuffer(n)?;
            }
            let due = (since.as_secs_f64() * HZ as f64) as u64;
            let have = self.written + v.len() as u64 / 4;
            const LATE: u64 = HZ as u64 / 5;
            if due > have + LATE {
                // It was quiet before what has come now.
                let gap = ((due - have - LATE / 2) * 4) as usize;
                v.splice(0..0, std::iter::repeat_n(0, gap));
            }
            Ok(v)
        }
    }
}

fn gif(want: &Want, stop: &AtomicBool) -> Result<()> {
    unsafe {
        let [x, y, w, h] = want.area;
        let k = (GIF_WIDTH as f64 / w as f64).min(1.0);
        let (sw, sh) = (((w as f64 * k) as i32).max(8), ((h as f64 * k) as i32).max(8));
        let (large, small) = (Sheet::new(w, h)?, Sheet::new(sw, sh)?);
        SetStretchBltMode(small.dc, HALFTONE);
        let f = wic()?;
        let stream = f.CreateStream()?;
        stream.InitializeFromFilename(&HSTRING::from(&want.path), GENERIC_WRITE.0)?;
        let e = f.CreateEncoder(&GUID_ContainerFormatGif, std::ptr::null())?;
        e.Initialize(&stream, WICBitmapEncoderNoCache)?;
        // Over and over again.
        let m = e.GetMetadataQueryWriter()?;
        let bytes = |b: &[u8]| InitPropVariantFromBuffer(b.as_ptr() as _, b.len() as u32);
        m.SetMetadataByName(w!("/appext/Application"), &bytes(b"NETSCAPE2.0")?)?;
        m.SetMetadataByName(w!("/appext/Data"), &bytes(&[3, 1, 0, 0, 0])?)?;
        let start = Instant::now();
        let mut n = 0;
        // A picture is written when the next one differs, because only then is it known how long it stays.
        let mut held: Option<(Vec<u8>, f64)> = None;
        let mut spent = 0u64;
        let mut put = |b: &[u8], until: f64| -> Result<()> {
            let due = (until * 100.0).round() as u64;
            let delay = due.saturating_sub(spent).clamp(2, 65535);
            spent += delay;
            gif_frame(&f, &e, b, sw as u32, sh as u32, delay as u16)
        };
        loop {
            let last = stop.load(Relaxed) || start.elapsed() > GIF_MOST;
            look(&large, x, y)?;
            let _ = StretchBlt(small.dc, 0, 0, sw, sh, Some(large.dc), 0, 0, w, h, SRCCOPY);
            let now = start.elapsed().as_secs_f64();
            if held.as_ref().is_none_or(|h| h.0 != small.bytes()) {
                if let Some((b, _)) = held.replace((small.bytes().to_vec(), now)) {
                    put(&b, now)?;
                }
            }
            if last {
                break;
            }
            beat(start, &mut n, GIF_RATE);
        }
        if let Some((b, _)) = held {
            put(&b, start.elapsed().as_secs_f64() + 0.1)?;
        }
        e.Commit()?;
        stream.Commit(STGC_DEFAULT)
    }
}
fn gif_frame(f: &IWICImagingFactory, e: &IWICBitmapEncoder, b: &[u8], w: u32, h: u32, delay: u16) -> Result<()> {
    unsafe {
        let src = f.CreateBitmapFromMemory(w, h, &GUID_WICPixelFormat32bppBGR, w * 4, b)?;
        let colours = f.CreatePalette()?;
        colours.InitializeFromBitmap(&src, 256, false)?;
        let c = f.CreateFormatConverter()?;
        c.Initialize(&src, &GUID_WICPixelFormat8bppIndexed, WICBitmapDitherTypeErrorDiffusion, &colours, 0.0, WICBitmapPaletteTypeCustom)?;
        let mut fr = None;
        e.CreateNewFrame(&mut fr, std::ptr::null_mut())?;
        let fr = fr.ok_or(Error::from(E_FAIL))?;
        fr.Initialize(None)?;
        fr.SetSize(w, h)?;
        let mut format = GUID_WICPixelFormat8bppIndexed;
        fr.SetPixelFormat(&mut format)?;
        fr.SetPalette(&colours)?;
        fr.GetMetadataQueryWriter()?.SetMetadataByName(w!("/grctlext/Delay"), &PROPVARIANT::from(delay))?;
        fr.WriteSource(&c, std::ptr::null())?;
        fr.Commit()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Takes a small corner of whatever screen there is; without one there is nothing to test.
    fn try_out(gif: bool) -> Option<Vec<u8>> {
        let path = std::env::temp_dir().join(format!("shelly-record-{}.{}", std::process::id(), if gif { "gif" } else { "mp4" }));
        let (tx, rx) = std::sync::mpsc::channel();
        let tx = std::sync::Mutex::new(tx);
        let r = start(Want { area: [0, 0, 129, 97], gif, sound: true, path: path.to_string_lossy().into() }, Arc::new(move |x| tx.lock().unwrap().send(x).unwrap()));
        std::thread::sleep(Duration::from_millis(700));
        r.stop();
        let done = rx.recv_timeout(Duration::from_secs(20)).unwrap();
        if let Err(e) = &done {
            eprintln!("nothing recorded here: {e}");
            return None;
        }
        let b = std::fs::read(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        Some(b)
    }
    #[test]
    fn a_film_is_a_film() {
        if let Some(b) = try_out(false) {
            assert_eq!(&b[4..8], b"ftyp");
            assert!(b.windows(4).any(|w| w == b"moov"));
        }
    }
    #[test]
    fn a_gif_goes_round() {
        if let Some(b) = try_out(true) {
            assert_eq!(&b[..6], b"GIF89a");
            assert_eq!((b[6], b[8]), (129, 97));
            assert!(b.windows(11).any(|w| w == b"NETSCAPE2.0"));
        }
    }
}
