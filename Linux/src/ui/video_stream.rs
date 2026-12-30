//! Seekable, session-scoped video buffer. Only the authenticated HTTP worker
//! touches Mattermost. GStreamer reads from an unlinked, private buffer.
use eframe::egui::Context;
use matterflow::api::{Api, Error, Result};
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom, Write},
    os::unix::fs::OpenOptionsExt,
    sync::{Arc, Condvar, Mutex},
    time::{Duration, Instant},
};
use tokio::sync::Notify;

const START: u64 = 128 << 10;
const AHEAD: u64 = 8 << 20;
const SMALL: u64 = 1 << 20;
#[derive(Default)]
struct Map {
    // Sorted, disjoint half-open byte ranges, including any MP4 tail index.
    spans: Vec<(u64, u64)>,
    pending: Vec<(u64, u64)>,
    cursor: u64,
    closed: bool,
    preview: bool,
    poster_bytes: u64,
    last_change: Option<Instant>,
}
impl Map {
    fn add(&mut self, mut a: u64, mut b: u64) {
        let first = self.spans.partition_point(|&(_, end)| end < a);
        let mut next = first;
        while let Some(&(lo, hi)) = self.spans.get(next)
            && lo <= b
        {
            a = a.min(lo);
            b = b.max(hi);
            next += 1;
        }
        self.spans.splice(first..next, [(a, b)]);
        self.last_change = Some(Instant::now());
    }
    fn gap(&self, pos: u64, end: u64) -> Option<(u64, u64)> {
        let mut at = pos;
        for &(lo, hi) in &self.spans {
            if at >= end {
                return None;
            }
            if lo > at {
                return Some((at, end.min(lo)));
            }
            at = at.max(hi);
        }
        (at < end).then_some((at, end))
    }
    fn demand(&self) -> Option<(u64, u64)> {
        self.pending.iter().find_map(|&(a, b)| self.gap(a, b))
    }
    fn plan(&self, size: u64) -> Option<(u64, u64)> {
        let at = if self.spans.is_empty() {
            0
        } else if let Some((a, _)) = self.demand() {
            a
        } else {
            if self.preview {
                return None;
            }
            let end = size.min(self.cursor + AHEAD);
            let (a, b) = self.gap(self.cursor, end)?;
            if b < size && b - a < (SMALL / 4) && b == end {
                return None;
            }
            return Some((a, b.min(a + (4 << 20))));
        };
        let block = if self.preview {
            SMALL / 2
        } else if at == 0 {
            SMALL
        } else {
            4 << 20
        };
        self.gap(at, size.min(at + block))
    }
}
pub(super) struct Buffer {
    pub size: u64,
    pub ranged:std::sync::atomic::AtomicBool,
    file: Mutex<Option<File>>,
    map: Mutex<Map>,
    written: Condvar,
    wake: Notify,
}
impl Buffer {
    pub fn new(size: u64, preview: bool) -> Arc<Self> {
        Arc::new(Self {
            size,
            file: Mutex::new(None),
            ranged:Default::default(),
            map: Mutex::new(Map {
                preview,
                ..Default::default()
            }),
            written: Condvar::new(),
            wake: Notify::new(),
        })
    }
    pub fn promote(&self) {
        self.map.lock().unwrap().preview = false;
        self.wake.notify_one();
    }
    pub fn cancel(&self) {
        self.map.lock().unwrap().closed = true;
        self.written.notify_all();
        self.wake.notify_one();
    }
    pub fn metrics(&self) -> (f32, bool) {
        let m = self.map.lock().unwrap();
        (
            m.spans.iter().map(|(a, b)| b - a).sum::<u64>() as f32 / self.size.max(1) as f32,
            m.demand().is_some(),
        )
    }
    pub fn ranges(&self) -> Vec<(u64, u64)> {
        self.map.lock().unwrap().spans.clone()
    }
    // Called by the system decoder on its worker threads. A hole in the file
    // must never appear to be a string of zeros, or a permanent end of stream.
    pub fn read_at(&self, at: u64, buf: &mut [u8]) -> bool {
        let Some(end) = at.checked_add(buf.len() as u64) else {
            return false;
        };
        if end > self.size {
            return false;
        }
        let Ok(mut m) = self.map.lock() else {
            return false;
        };
        if m.closed {
            return false;
        }
        if m.gap(at, end).is_some() {
            m.pending.push((at, end));
            self.wake.notify_one();
            let start = Instant::now();
            while !m.closed && m.gap(at, end).is_some() {
                let Ok((guard, _)) = self.written.wait_timeout(m, Duration::from_secs(2)) else {
                    return false;
                };
                m = guard;
                if m.last_change.unwrap_or(start).max(start).elapsed() > Duration::from_secs(65) {
                    break;
                }
            }
            if let Some(pos) = m.pending.iter().position(|&r| r == (at, end)) {
                m.pending.remove(pos);
            }
            if m.closed || m.gap(at, end).is_some() {
                return false;
            }
        }
        m.cursor = end;
        drop(m);
        self.wake.notify_one();
        let Ok(mut file) = self.file.lock() else {
            return false;
        };
        file.as_mut().is_some_and(|f| {
            f.seek(SeekFrom::Start(at))
                .and_then(|_| f.read_exact(buf))
                .is_ok()
        })
    }
    fn write_at(&self, pos: u64, bytes: &[u8]) -> Result<()> {
        let mut file = self.file.lock().unwrap();
        let f = file.as_mut().ok_or(Error::LocalFile)?;
        f.seek(SeekFrom::Start(pos))
            .and_then(|_| f.write_all(bytes))
            .map_err(|_| Error::LocalFile)?;
        drop(file);
        self.map.lock().unwrap().add(pos, pos + bytes.len() as u64);
        self.written.notify_all();
        Ok(())
    }
    async fn part(
        &self,
        api: &Api,
        id: &str,
        ext: &str,
        from: u64,
        to: u64,
        ready: &mut Option<tokio::sync::oneshot::Sender<()>>,
        ctx: &Context,
    ) -> Result<()> {
        let (mut res, ranged) = api.video_range(id, self.size, from, to - 1).await?;
        self.ranged.store(ranged,std::sync::atomic::Ordering::Release);
        let (mut at, end) = if ranged { (from, to) } else { (0, self.size) };
        let mut last_ui = Instant::now();
        let mut header = Vec::new();
        loop {
            if self.map.lock().unwrap().closed {
                return Err(Error::LocalFile);
            }
            // If Range was ignored, stop consuming a large body while the
            // first frame is being decoded. Resume on a real read or play.
            if !ranged && at >= SMALL / 2 {
                let wait = {
                    let m = self.map.lock().unwrap();
                    m.preview && m.demand().is_none()
                };
                if wait {
                    self.wake.notified().await;
                    continue;
                }
            }
            let result = tokio::time::timeout(Duration::from_secs(18), res.chunk())
                .await
                .map_err(|_| Error::Timeout)??;
            let Some(bytes) = result else { break };
            {
                let mut m = self.map.lock().unwrap();
                if m.preview {
                    m.poster_bytes += bytes.len() as u64;
                    if m.poster_bytes > 2 * SMALL {
                        return Err(Error::TooLarge);
                    }
                }
            }
            let next = at + bytes.len() as u64;
            if next > end {
                return Err(Error::Protocol);
            }
            if at < 12 {
                header.extend_from_slice(&bytes[..bytes.len().min(12 - at as usize)]);
                if header.len() < 12 {
                    at = next;
                    continue;
                }
                if !super::video::valid_container(&header, ext) {
                    return Err(Error::Protocol);
                }
                if at > 0 {
                    self.write_at(0, &header[..at as usize])?;
                }
            }
            self.write_at(at, &bytes)?;
            at = next;
            if ready.is_some()
                && self
                    .map
                    .lock()
                    .unwrap()
                    .gap(0, START.min(self.size))
                    .is_none()
            {
                if let Some(tx) = ready.take() {
                    let _ = tx.send(());
                }
            }
            if last_ui.elapsed() >= Duration::from_millis(180) || at == end {
                ctx.request_repaint();
                last_ui = Instant::now()
            }
            // Pre-empt speculative read-ahead for a far seek or a tail index.
            // A server returning 200 instead must keep its one sequential response.
            if ranged
                && at < end
                && let Some((need, _)) = self.map.lock().unwrap().demand()
                && (need < at || need > at + 256 * 1024)
            {
                return Ok(());
            }
        }
        if at != end {
            return Err(Error::Network);
        }
        Ok(())
    }
    // Runs on a dedicated blocking worker, never on egui or an async I/O executor.
    pub async fn fill(
        &self,
        api: Api,
        id: String,
        ext: &str,
        tx: tokio::sync::oneshot::Sender<()>,
        ctx: &Context,
    ) -> Result<()> {
        if !(12..=512 << 20).contains(&self.size) {
            return Err(Error::Protocol);
        }
        let path =
            std::env::temp_dir().join(format!("MatterFlow-{:032x}.buffer", rand::random::<u128>()));
        let f = File::options()
            .create_new(true)
            .read(true)
            .write(true)
            
            .mode(0o600)
            .open(&path)
            .map_err(|_| Error::LocalFile)?;
        std::fs::remove_file(path).map_err(|_|Error::LocalFile)?;
        *self.file.lock().unwrap() = Some(f);
        let mut ready = Some(tx);
        let mut failures = 0;
        loop {
            let plan = {
                let m = self.map.lock().unwrap();
                if m.closed || m.gap(0, self.size).is_none() {
                    return Ok(());
                }
                m.plan(self.size)
            };
            let Some((a, b)) = plan else {
                self.wake.notified().await;
                continue;
            };
            match self.part(&api, &id, ext, a, b, &mut ready, ctx).await {
                Ok(()) => failures = 0,
                Err(Error::Network | Error::Timeout | Error::Server(500..=599)) if failures < 2 => {
                    failures += 1;
                    tokio::time::sleep(Duration::from_millis(350 * failures)).await;
                }
                Err(e) => return Err(e),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader},
        net::TcpListener,
    };

    #[test]
    fn holes_and_seek_take_priority_over_prefetch() {
        let mut m = Map::default();
        let size = 64 * SMALL;
        assert_eq!(m.plan(size), Some((0, SMALL)));
        m.add(0, SMALL);
        m.add(size - 12, size);
        m.pending.push((size - 100, size));
        assert_eq!(m.plan(size), Some((size - 100, size - 12)));
        m.add(size - 100, size - 12);
        assert_eq!(m.spans.len(), 2);
        m.add(SMALL, AHEAD);
        assert_eq!(m.plan(size), None);
        m.cursor = SMALL;
        assert_eq!(m.plan(size), Some((AHEAD, AHEAD + SMALL)));
        m.add(SMALL, size);
        assert_eq!(m.spans, [(0, size)]);
        assert_eq!(m.plan(size), None);
    }
    #[test]
    fn close_releases_pending_decoder() {
        let src = Buffer::new(900, false);
        let reader = src.clone();
        let job = std::thread::spawn(move || reader.read_at(5, &mut [0; 15]));
        let start = Instant::now();
        while !src.metrics().1 {
            assert!(start.elapsed() < Duration::from_secs(2));
            std::thread::yield_now()
        }
        src.cancel();
        assert!(!job.join().unwrap());
        assert!(!src.read_at(u64::MAX, &mut [0; 6]));
    }
    fn serve(script: Vec<(&'static str, &'static str)>) -> (Result<()>, Arc<Buffer>, bool) {
        let socket = TcpListener::bind("127.0.0.1:0").unwrap();
        let api = Api::new(&format!("http://{}", socket.local_addr().unwrap())).unwrap();
        let job = std::thread::spawn(move || {
            for (expected, reply) in script {
                socket.set_nonblocking(true).unwrap();
                let start = Instant::now();
                let mut client = loop {
                    if let Ok((conn, _)) = socket.accept() {
                        break conn;
                    }
                    assert!(start.elapsed() < Duration::from_secs(5));
                    std::thread::sleep(Duration::from_millis(5));
                };
                client.set_nonblocking(false).unwrap();
                client
                    .set_read_timeout(Some(Duration::from_secs(2)))
                    .unwrap();
                let mut input = BufReader::new(&client);
                let mut request = String::new();
                while !request.ends_with("\r\n\r\n") {
                    assert!(input.read_line(&mut request).unwrap() > 0);
                }
                assert!(request.to_ascii_lowercase().contains(expected));
                client.write_all(reply.as_bytes()).unwrap();
            }
        });
        let (tx, mut rx) = tokio::sync::oneshot::channel();
        let src = Buffer::new(20, false);
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let result = rt.block_on(src.fill(api, "a".repeat(26), "mp4", tx, &Context::default()));
        job.join().unwrap();
        (result, src, rx.try_recv().is_ok())
    }
    #[test]
    fn resumes_after_disconnect_without_reloading_prefix() {
        let (result, src, started) = serve(vec![
            (
                "range: bytes=0-19",
                "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-19/20\r\nContent-Length: 20\r\n\r\n0000ftypisom",
            ),
            (
                "range: bytes=12-19",
                "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 12-19/20\r\nContent-Length: 8\r\n\r\n12345678",
            ),
        ]);
        assert_eq!(result, Ok(()));
        assert!(started);
        for _ in 0..2 {
            let mut data = [0; 20];
            assert!(src.read_at(0, &mut data));
            assert_eq!(&data, b"0000ftypisom12345678");
        }
    }
    #[test]
    fn refuses_wrong_range_bad_container_and_denied_access() {
        for (msg, err) in [
            (
                "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 1-20/21\r\nContent-Length: 20\r\n\r\n0000ftypisom12345678",
                Error::Protocol,
            ),
            (
                "HTTP/1.1 200 OK\r\nContent-Length: 20\r\n\r\n#EXTM3Unotavideo1234",
                Error::Protocol,
            ),
            (
                "HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n",
                Error::Forbidden,
            ),
        ] {
            let (result, src, started) = serve(vec![("range: bytes=0-19", msg)]);
            assert_eq!(result, Err(err));
            assert!(!started);
            assert!(src.ranges().is_empty());
        }
    }
}
