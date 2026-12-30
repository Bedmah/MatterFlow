//! Clipboard source on the focused winit connection. Dispatch source requests
//! even when the compositor withholds redraws (e.g. another app covers us).
use super::*;
use eframe::egui::ColorImage;
use image::ImageEncoder;
use std::{
    fs::File,
    io::Write,
    os::fd::AsRawFd,
    sync::{Arc, OnceLock},
};
use wayland_client::protocol::{
    wl_data_source::{self, WlDataSource},
    wl_keyboard::{self, WlKeyboard},
    wl_pointer::{self, WlPointer},
    wl_seat,
};

const PNG: &str = "image/png";
struct Publisher {
    manager: WlDataDeviceManager,
    device: WlDataDevice,
    serial: u32,
    queue: EventQueue<Writer>,
}
thread_local! {
    static OUTPUT: RefCell<Option<Publisher>> = const { RefCell::new(None) };
}
pub(super) fn clear() {
    OUTPUT.set(None);
}
pub(crate) fn pump_wayland_output() {
    OUTPUT.with_borrow_mut(|out| {
        if let Some(p) = out {
            let _ = p.queue.dispatch_pending(&mut Writer);
        }
    });
}
pub(in crate::ui) fn copy_image(img: &Arc<ColorImage>) -> bool {
    OUTPUT.with_borrow_mut(|out| {
        let Some(p) = out else { return false };
        let data = Arc::new(Picture {
            frame: img.clone(),
            png: OnceLock::new(),
        });
        let source = p.manager.create_data_source(&p.queue.handle(), data);
        source.offer(PNG.into());
        p.device.set_selection(Some(&source), p.serial);
        p.queue.flush().is_ok()
    })
}

impl State {
    // Compositors validate selection ownership against an input event serial.
    // Use this seat's actual key/button serial, including detached viewers.
    fn input_serial(&self, conn: &Connection, serial: u32) {
        let (Some(manager), Some(device)) = (&self.manager, &self.device) else {
            return;
        };
        OUTPUT.with_borrow_mut(|out| {
            out.get_or_insert_with(|| Publisher {
                manager: manager.clone(),
                device: device.clone(),
                serial,
                queue: conn.new_event_queue(),
            })
            .serial = serial;
        });
    }
}
impl Dispatch<WlSeat, ()> for State {
    fn event(
        s: &mut Self,
        seat: &WlSeat,
        ev: wl_seat::Event,
        _: &(),
        _: &Connection,
        q: &QueueHandle<Self>,
    ) {
        use wl_seat::Capability;
        let wl_seat::Event::Capabilities {
            capabilities: wayland_client::WEnum::Value(caps),
        } = ev
        else {
            return;
        };
        if caps.contains(Capability::Keyboard) {
            s.keyboard.get_or_insert_with(|| seat.get_keyboard(q, ()));
        } else if let Some(k) = s.keyboard.take()
            && k.version() >= 3
        {
            k.release();
        }
        if caps.contains(Capability::Pointer) {
            s.pointer.get_or_insert_with(|| seat.get_pointer(q, ()));
        } else if let Some(p) = s.pointer.take()
            && p.version() >= 3
        {
            p.release();
        }
    }
}
impl Dispatch<WlKeyboard, ()> for State {
    fn event(
        s: &mut Self,
        _: &WlKeyboard,
        ev: wl_keyboard::Event,
        _: &(),
        conn: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_keyboard::Event::Key { serial, .. } = ev {
            s.input_serial(conn, serial);
        }
    }
}
impl Dispatch<WlPointer, ()> for State {
    fn event(
        s: &mut Self,
        _: &WlPointer,
        ev: wl_pointer::Event,
        _: &(),
        conn: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_pointer::Event::Button { serial, .. } = ev {
            s.input_serial(conn, serial);
        }
    }
}

struct Writer;
struct Picture {
    frame: Arc<ColorImage>,
    png: OnceLock<Option<Vec<u8>>>,
}
impl Picture {
    fn encode(&self) -> Option<&[u8]> {
        self.png
            .get_or_init(|| {
                let [w, h] = self.frame.size;
                let mut pixels = Vec::with_capacity(self.frame.pixels.len() * 4);
                for color in &self.frame.pixels {
                    pixels.extend_from_slice(&color.to_srgba_unmultiplied());
                }
                let mut png = Vec::new();
                image::codecs::png::PngEncoder::new(&mut png)
                    .write_image(&pixels, w as u32, h as u32, image::ExtendedColorType::Rgba8)
                    .ok()?;
                Some(png)
            })
            .as_deref()
    }
}

// A receiving client supplies a pipe or socket. Never block the UI, even
// when pasting back into our own window or if the receiver stops draining.
fn transfer(mut file: File, mut bytes: &[u8]) -> io::Result<()> {
    let fd = file.as_raw_fd();
    // SAFETY: file owns fd for both calls. F_GETFL takes no extra argument
    // and F_SETFL takes an integer of flags, preserving the existing flags.
    unsafe {
        let flags = libc::fcntl(fd, libc::F_GETFL);
        if flags < 0 || libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) < 0 {
            return Err(io::Error::last_os_error());
        }
    }
    let deadline = Instant::now() + Duration::from_secs(8);
    while !bytes.is_empty() {
        if Instant::now() > deadline {
            return Err(io::ErrorKind::TimedOut.into());
        }
        match file.write(bytes) {
            Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
            Ok(n) => bytes = &bytes[n..],
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(1))
            }
            Err(e) => return Err(e),
        }
    }
    Ok(())
}
impl Dispatch<WlDataSource, Arc<Picture>> for Writer {
    fn event(
        _: &mut Self,
        source: &WlDataSource,
        ev: wl_data_source::Event,
        picture: &Arc<Picture>,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match ev {
            wl_data_source::Event::Cancelled => source.destroy(),
            wl_data_source::Event::Send { mime_type, fd } if mime_type == PNG => {
                static SENDERS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);
                let Ok(permit) = SENDERS.try_acquire() else {
                    return;
                };
                let pic = picture.clone();
                let _ = std::thread::Builder::new()
                    .name("clipboard-png".into())
                    .spawn(move || {
                        let _permit = permit;
                        if let Some(bytes) = pic.encode() {
                            let _ = transfer(File::from(fd), bytes);
                        }
                    });
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn copied_png_keeps_alpha_and_supports_repeated_paste() {
        let rgba = [255, 0, 0, 128, 0, 0, 255, 255];
        let pic = Picture {
            frame: Arc::new(ColorImage::from_rgba_unmultiplied([2, 1], &rgba)),
            png: OnceLock::new(),
        };
        for _ in 0..2 {
            let png = pic.encode().unwrap();
            let result = image::load_from_memory(png).unwrap().to_rgba8();
            assert_eq!(result.dimensions(), (2, 1));
            assert_eq!(result.as_raw().as_slice(), rgba);
        }
    }
    #[test]
    fn larger_than_socket_capacity_survives_backpressure() {
        use std::os::fd::OwnedFd;
        let (mut reader, writer) = UnixStream::pair().unwrap();
        let sending = std::thread::spawn(move || {
            transfer(File::from(OwnedFd::from(writer)), &vec![42; 1024 * 1024]).unwrap();
        });
        let mut bytes = vec![];
        reader.read_to_end(&mut bytes).unwrap();
        sending.join().unwrap();
        assert_eq!(bytes, vec![42; 1024 * 1024]);
    }
}
