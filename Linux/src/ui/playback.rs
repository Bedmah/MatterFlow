//! Frame server for local, authenticated videos. No browser, URLs or player shell.
use eframe::egui::{ColorImage, Context};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    time::Duration,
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
use gst::prelude::*;
use gstreamer as gst;
use gstreamer_app as app;
struct Player(gst::Element, Arc<super::video_stream::Buffer>);
impl Drop for Player {
    fn drop(&mut self) {
        self.1.cancel();
        let _ = self.0.set_state(gst::State::Null);
    }
}
pub(super) fn play(
    source: Arc<super::video_stream::Buffer>,
    mime: &str,
    preview: bool,
    rx: mpsc::Receiver<Command>,
    output: Shared,
    ctx: &Context,
) -> Result<(), Box<dyn std::error::Error>> {
    gst::init()?;
    let sink = app::AppSink::builder()
        .caps(
            &gst::Caps::builder("video/x-raw")
                .field("format", "RGBA")
                .field(
                    "width",
                    gst::IntRange::new(1, if preview { 640 } else { 1280 }),
                )
                .field(
                    "height",
                    gst::IntRange::new(1, if preview { 360 } else { 720 }),
                )
                .field("pixel-aspect-ratio", gst::Fraction::new(1, 1))
                .build(),
        )
        .max_buffers(2)
        .drop(true)
        .build();
    let player = gst::ElementFactory::make("playbin")
        .property("video-sink", &sink)
        .property("uri", "appsrc://")
        .build()?;
    let _guard = Player(player.clone(), source.clone());
    // Typefinding probes the end of the stream, even for fast-start MP4.
    // Select the demuxer after the HTTP worker checks the file signature.
    let container = match mime {
        "video/mp4" | "video/quicktime" => "video/quicktime",
        "video/x-msvideo" => "video/x-msvideo",
        "video/webm" => "video/webm",
        _ => "video/x-matroska",
    };
    player.connect("source-setup", false, move |args| {
        let src = args[1].get::<app::AppSrc>().ok()?;
        if source.ranged.load(Ordering::Acquire) {
            src.set_stream_type(app::AppStreamType::RandomAccess);
        } else {
            src.set_caps(Some(&gst::Caps::builder(container).build()));
            src.set_stream_type(app::AppStreamType::Seekable);
        }
        src.set_size(source.size as i64);
        let offset = Arc::new(AtomicU64::new(0));
        let pos = offset.clone();
        let data = source.clone();
        src.set_callbacks(
            app::AppSrcCallbacks::builder()
                .seek_data(move |_, n| {
                    offset.store(n, Ordering::Relaxed);
                    true
                })
                .need_data(move |s, len| {
                    let at = pos.load(Ordering::Relaxed);
                    let n = data.size.saturating_sub(at).min(len as u64).min(4 << 20) as usize;
                    let mut bytes = vec![0; n];
                    if n == 0 || !data.read_at(at, &mut bytes) {
                        let _ = s.end_of_stream();
                        return;
                    }
                    let mut buf = gst::Buffer::from_mut_slice(bytes);
                    if let Some(b) = buf.get_mut() {
                        b.set_offset(at);
                        b.set_offset_end(at + n as u64)
                    }
                    if s.push_buffer(buf).is_ok() {
                        pos.store(at + n as u64, Ordering::Relaxed)
                    }
                })
                .build(),
        );
        None
    });
    let bus = player.bus().ok_or("missing bus")?;
    let state = |play| {
        if play {
            gst::State::Playing
        } else {
            gst::State::Paused
        }
    };
    player.set_state(state(!preview))?;
    let mut playing = !preview;
    let mut refresh = true;
    loop {
        match rx.recv_timeout(Duration::from_millis(if playing || refresh {
            10
        } else {
            100
        })) {
            Ok(Command::Play(p)) => {
                player.set_state(state(p))?;
                playing = p;
                output.lock().unwrap().ended = false;
            }
            Ok(Command::Mute(v)) => player.set_property("mute", v),
            Ok(Command::Seek(v)) => {
                player.seek_simple(
                    gst::SeekFlags::FLUSH | gst::SeekFlags::KEY_UNIT,
                    gst::ClockTime::from_mseconds((v * 1000.) as u64),
                )?;
                refresh = true;
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
            _ => {}
        }
        while let Some(m) = bus.pop() {
            match m.view() {
                gst::MessageView::Error(e) => return Err(e.error().into()),
                gst::MessageView::Eos(_) => {
                    playing = false;
                    output.lock().unwrap().ended = true;
                    ctx.request_repaint();
                }
                _ => {}
            }
        }
        if !playing && !refresh {
            continue;
        }
        let sample = if playing {
            sink.try_pull_sample(gst::ClockTime::ZERO)
        } else {
            sink.try_pull_preroll(gst::ClockTime::ZERO)
        };
        if let Some(sample) = sample {
            let info = gstreamer_video::VideoInfo::from_caps(sample.caps().ok_or("caps")?)?;
            let map = sample.buffer().ok_or("buffer")?.map_readable()?;
            let size = [info.width() as usize, info.height() as usize];
            let stride = info.stride()[0] as usize;
            if stride != 4 * size[0] || map.len() != stride * size[1] {
                return Err("unexpected frame layout".into());
            }
            let frame = ColorImage::from_rgba_unmultiplied(size, &map);
            let duration = player.query_duration::<gst::ClockTime>();
            let position = player.query_position::<gst::ClockTime>();
            let mut out = output.lock().unwrap();
            out.frame = Some(frame);
            if let Some(t) = duration {
                out.duration = t.mseconds() as f64 / 1000.
            }
            if let Some(t) = position {
                out.position = t.mseconds() as f64 / 1000.
            }
            refresh = false;
            ctx.request_repaint();
        }
    }
}
