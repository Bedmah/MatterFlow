//! Frame server for local, authenticated videos. No browser, URLs or player shell.
use eframe::egui::{Color32, ColorImage, Context};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};
use windows::{
    Foundation::{TimeSpan, TypedEventHandler},
    Graphics::{DirectX::DirectXPixelFormat, Imaging::BitmapPixelFormat},
    Media::{Core::MediaSource, Playback::MediaPlayer, VideoFrame},
    Storage::Streams::{Buffer, DataReader},
    Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
    core::{HSTRING, Result},
};

#[derive(Default)]
pub(super) struct Output {
    pub frame: Option<ColorImage>,
    pub position: f64,
    pub duration: f64,
    pub ended: bool,
    pub failed: bool,
    pub issue: Option<matterflow::api::Error>,
}
pub(super) type Shared = Arc<Mutex<Output>>;
pub(super) enum Command {
    Play(bool),
    Seek(f64),
    Mute(bool),
}
struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: balanced on the same dedicated worker thread.
        unsafe { RoUninitialize() }
    }
}
struct Player(MediaPlayer);
impl Drop for Player {
    fn drop(&mut self) {
        let _ = self.0.Pause();
        let _ = self.0.Close();
    }
}
struct Surfaces {
    gpu: VideoFrame,
    cpu: VideoFrame,
    buffer: Buffer,
    pixels: Vec<u8>,
    size: [usize; 2],
}
impl Surfaces {
    fn new(width: u32, height: u32, poster: bool) -> Result<Self> {
        let w = if poster { 640_f64 } else { 1280. };
        let ratio = (w / width as f64).min(w * 0.5625 / height as f64).min(1.);
        let w = ((width as f64 * ratio).round() as i32).max(2);
        let h = ((height as f64 * ratio).round() as i32).max(2);
        let count = (w * h * 4) as u32;
        Ok(Self {
            gpu: VideoFrame::CreateAsDirect3D11SurfaceBacked(
                DirectXPixelFormat::B8G8R8A8UIntNormalized,
                w,
                h,
            )?,
            cpu: VideoFrame::Create(BitmapPixelFormat::Bgra8, w, h)?,
            buffer: Buffer::Create(count)?,
            pixels: vec![0; count as usize],
            size: [w as usize, h as usize],
        })
    }
    fn image(&mut self, player: &MediaPlayer) -> Result<ColorImage> {
        player.CopyFrameToVideoSurface(&self.gpu.Direct3DSurface()?)?;
        self.gpu.CopyToAsync(&self.cpu)?.join()?;
        self.cpu.SoftwareBitmap()?.CopyToBuffer(&self.buffer)?;
        DataReader::FromBuffer(&self.buffer)?.ReadBytes(&mut self.pixels)?;
        let pixels = self
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| Color32::from_rgb(p[2], p[1], p[0]))
            .collect();
        Ok(ColorImage::new(self.size, pixels))
    }
}
pub(super) fn play(
    source: Arc<super::video_stream::Buffer>,
    mime: &str,
    preview: bool,
    rx: mpsc::Receiver<Command>,
    output: Shared,
    ctx: &Context,
) -> Result<()> {
    // SAFETY: dedicated MTA, no UI work or COM object escapes the thread.
    unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
    let _apartment = Apartment;
    use windows::Win32::System::WinRT::{BSOS_DEFAULT, CreateRandomAccessStreamOverStream};
    let reader = super::transfer::video_reader(source.clone());
    let stream: windows::Storage::Streams::IRandomAccessStream =
        unsafe { CreateRandomAccessStreamOverStream(&reader, BSOS_DEFAULT)? };
    let src = MediaSource::CreateFromStream(&stream, &HSTRING::from(mime))?;
    let owner = Player(MediaPlayer::new()?);
    let player = &owner.0;
    player.SetIsVideoFrameServerEnabled(true)?;
    let new_frame = Arc::new(AtomicBool::new(false));
    let failed = Arc::new(AtomicBool::new(false));
    let ended = Arc::new(AtomicBool::new(false));
    let signal = new_frame.clone();
    player.VideoFrameAvailable(&TypedEventHandler::new(move |_, _| {
        signal.store(true, Ordering::Release);
        Ok(())
    }))?;
    let signal = failed.clone();
    player.MediaFailed(&TypedEventHandler::new(move |_, _| {
        signal.store(true, Ordering::Release);
        Ok(())
    }))?;
    let signal = ended.clone();
    player.MediaEnded(&TypedEventHandler::new(move |_, _| {
        signal.store(true, Ordering::Release);
        Ok(())
    }))?;
    let session = player.PlaybackSession()?;
    player.SetIsMuted(preview)?;
    player.SetSource(&src)?;
    player.Play()?;
    let mut opened = Instant::now();
    let mut skipped = 0;
    let mut surfaces = None;
    let mut playing = true;
    let mut last = None::<Instant>;
    let mut poster = preview;
    loop {
        let wait = if playing { 8 } else { 60 };
        match rx.recv_timeout(Duration::from_millis(wait)) {
            Ok(Command::Play(on)) => {
                if on {
                    if poster {
                        player.SetIsMuted(false)?;
                        poster = false;
                        surfaces = None;
                    }
                    player.Play()?;
                } else {
                    player.Pause()?;
                }
                playing = on;
            }
            Ok(Command::Seek(s)) => session.SetPosition(TimeSpan {
                Duration: (s * 10_000_000.) as i64,
            })?,
            Ok(Command::Mute(v)) => player.SetIsMuted(v)?,
            Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        if last.is_none() && source.metrics().1 {
            opened = Instant::now();
        }
        if failed.load(Ordering::Acquire) || (last.is_none() && opened.elapsed().as_secs() >= 18) {
            output.lock().unwrap().failed = true;
            ctx.request_repaint();
            break;
        }
        if ended.swap(false, Ordering::AcqRel) {
            playing = false;
            output.lock().unwrap().ended = true;
            ctx.request_repaint();
        }
        if last.is_some_and(|t| t.elapsed().as_millis() < 30)
            || !new_frame.swap(false, Ordering::AcqRel)
        {
            continue;
        }
        let (w, h) = (session.NaturalVideoWidth()?, session.NaturalVideoHeight()?);
        if w == 0 || h == 0 {
            continue;
        }
        if surfaces.is_none() {
            surfaces = Some(Surfaces::new(w, h, poster)?);
        }
        let frame = match surfaces.as_mut().unwrap().image(player) {
            Ok(frame) => {
                skipped = 0;
                frame
            }
            Err(_) if skipped < 3 => {
                skipped += 1;
                continue;
            }
            Err(err) => return Err(err),
        };
        if poster && playing {
            player.Pause()?;
            playing = false;
        }
        let mut state = output.lock().unwrap();
        state.frame = Some(frame);
        state.position = session.Position()?.Duration as f64 / 10_000_000.;
        state.duration = session.NaturalDuration()?.Duration as f64 / 10_000_000.;
        drop(state);
        last = Some(Instant::now());
        ctx.request_repaint();
    }
    Ok(())
}
