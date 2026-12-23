//! An optional locally distributed mask. No downloads, URLs for assets or executable content.
use super::*;
use crate::controller::conversation;
use sha2::{Digest, Sha256};
use std::io::Read;
use std::time::SystemTime;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    format: u8,
    enabled: bool,
    server: String,
    #[serde(default)]
    aliases: Vec<String>,
    name: String,
    name_en: String,
    width: u32,
    height: u32,
    sha256: String,
    #[serde(default)]
    previous_sha256: Option<String>,
    #[serde(default)]
    legacy_sha256: Option<String>,
    #[serde(default)]
    repeat_width: Option<u16>,
    dark: [u8; 3],
    light: [u8; 3],
    opacity: [u8; 2],
}
type Version = [(SystemTime, u64); 2];
fn stamp(path: &Path) -> Option<(SystemTime, u64)> {
    let m = path.symlink_metadata().ok()?;
    (m.is_file() && m.file_type().is_file()).then_some((m.modified().ok()?, m.len()))
}
fn revision(dir: &Path) -> Option<Version> {
    let [config, alpha] = [
        stamp(&dir.join("appearance.json"))?,
        stamp(&dir.join("pattern.a8"))?,
    ];
    if !(32..=4096).contains(&config.1) || !(1..=4_194_304).contains(&alpha.1) {
        return None;
    }
    Some([config, alpha])
}
fn local(dir: &Path, name: &str, size: u64) -> Option<Vec<u8>> {
    let mut data = Vec::new();
    std::fs::File::open(dir.join(name))
        .ok()?
        .take(size + 1)
        .read_to_end(&mut data)
        .ok()?;
    (data.len() == size as usize).then_some(data)
}
fn allowed(requested: &str, active: &str) -> bool {
    requested
        .trim()
        .get(..8)
        .is_some_and(|s| s.eq_ignore_ascii_case("https://"))
        && active.starts_with("https://")
        && matterflow::api::normalize(requested).is_ok_and(|v| v == active)
}
impl Manifest {
    fn matches(&self, active: &str) -> bool {
        self.aliases.len() <= 8
            && (allowed(&self.server, active)
                || self.aliases.iter().any(|url| allowed(url, active)))
    }
}
// Managed installations keep immutable packages in Style-<manifest SHA256>.
// Only inspect direct children of the local profile, once per account/session.
// Match exact HTTPS bases before loading pixels. This never grants network trust.
fn deployed(parent: &Path, base: &str) -> Option<Loaded> {
    matterflow::files::local(parent).ok()?;
    let mut candidates = Vec::new();
    for entry in std::fs::read_dir(parent).ok()?.flatten().take(1024) {
        let name = entry.file_name();
        let Some(hash) = name.to_str().and_then(|n| n.strip_prefix("Style-")) else {
            continue;
        };
        if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            continue;
        }
        let dir = entry.path();
        if !entry.file_type().is_ok_and(|t| t.is_dir()) || matterflow::files::local(&dir).is_err() {
            continue;
        }
        let Some(v) = revision(&dir) else { continue };
        candidates.push((v[0].0, dir, hash.to_owned()));
        if candidates.len() == 32 {
            break;
        }
    }
    candidates.sort_unstable_by(|a, b| b.cmp(a));
    candidates.into_iter().find_map(|(_, dir, hash)| {
        let v = revision(&dir)?;
        let config = local(&dir, "appearance.json", v[0].1)?;
        if !format!("{:x}", Sha256::digest(&config)).eq_ignore_ascii_case(&hash) {
            return None;
        }
        let result = read(dir, base)?;
        (result.version == v).then_some(result)
    })
}
struct Ready {
    managed: bool,
    info: Manifest,
    texture: TextureHandle,
    path: PathBuf,
    version: Version,
}
struct Loaded {
    managed: bool,
    info: Manifest,
    image: ColorImage,
    path: PathBuf,
    version: Version,
}
fn directory() -> Option<PathBuf> {
    Some(
        PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
            .join("MatterFlow")
            .join("Appearance"),
    )
}
static REVISION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
fn read(dir: PathBuf, base: &str) -> Option<Loaded> {
    matterflow::files::local(&dir).ok()?;
    let version = revision(&dir)?;
    let info: Manifest =
        serde_json::from_slice(&local(&dir, "appearance.json", version[0].1)?).ok()?;
    if info.format != 1
        || !info.enabled
        || info
            .repeat_width
            .is_some_and(|w| !(240..=1600).contains(&w))
        || info
            .previous_sha256
            .as_ref()
            .is_some_and(|v| v.len() != 64 || !v.bytes().all(|b| b.is_ascii_hexdigit()))
        || info
            .legacy_sha256
            .as_ref()
            .is_some_and(|s| s.len() != 64 || !s.bytes().all(|b| b.is_ascii_hexdigit()))
        || !info.matches(base)
        || [&info.name, &info.name_en].iter().any(|label| {
            label.trim().is_empty()
                || label.chars().count() > 40
                || label.chars().any(char::is_control)
        })
        || !(16..=4096).contains(&info.width)
        || !(16..=4096).contains(&info.height)
        || info.width as u64 * info.height as u64 != version[1].1
        || info.opacity.iter().any(|i| *i > 35)
    {
        return None;
    }
    let data = local(&dir, "pattern.a8", version[1].1)?;
    if format!("{:x}", Sha256::digest(&data)) != info.sha256 || revision(&dir) != Some(version) {
        return None;
    }
    let pixels = data.into_iter().map(Color32::from_white_alpha).collect();
    let image = ColorImage::new([info.width as usize, info.height as usize], pixels);
    Some(Loaded {
        managed: directory().is_some_and(|manual| manual != dir),
        info,
        image,
        path: dir,
        version,
    })
}
// A previous installer may have provisioned a package that the same user
// also imported manually. Preserve its automatic default without replacing
// the manually selected files. Do all disk access on the loader thread.
fn from_profile(dir: &Path, base: &str) -> Option<Loaded> {
    let parent = dir.parent()?;
    if let Some(mut item) = read(dir.to_owned(), base) {
        let config = local(dir, "appearance.json", item.version[0].1)?;
        let sibling = parent.join(format!("Style-{:x}", Sha256::digest(&config)));
        item.managed = matterflow::files::local(&sibling).is_ok()
            && revision(&sibling).is_some_and(|rev| {
                rev[1].1 == item.version[1].1
                    && local(&sibling, "appearance.json", rev[0].1).as_ref() == Some(&config)
            });
        return Some(item);
    }
    deployed(parent, base)
}
#[derive(Default)]
pub(super) struct Package {
    generation: u64,
    mismatch: bool,
    session: Option<(u8, u64, String, String, String)>,
    pending: Option<Receiver<(Option<Loaded>, bool)>>,
    ready: Option<Ready>,
    checked: Option<std::time::Instant>,
    retry: Option<std::time::Instant>,
}
impl Package {
    pub fn sync(&mut self, ui: &Ui, s: &Controller, wanted: bool) {
        let version = REVISION.load(std::sync::atomic::Ordering::Acquire);
        let Some(base) = s.api.as_ref().map(|api| &api.base).filter(|b| {
            b.starts_with("https://")
                && !s.paused
                && !s.chat.me.id.is_empty()
                && !s.chat.dm_scope.is_empty()
        }) else {
            *self = Default::default();
            return;
        };
        if wanted && self.retry.is_some_and(|t| std::time::Instant::now() >= t) {
            self.session = None;
        }
        if !self
            .session
            .as_ref()
            .is_some_and(|(slot, session, url, key, user)| {
                self.generation == version
                    && *slot == s.slot
                    && *session == s.serial_session
                    && url == base
                    && key == &s.chat.dm_scope
                    && user == &s.chat.me.id
            })
        {
            *self = Default::default();
            if conversation::scope(base, &s.chat.me.id) != s.chat.dm_scope {
                return;
            }
            let Some(dir) = directory() else { return };
            self.generation = version;
            let host = base.clone();
            let ctx = ui.ctx().clone();
            let (tx, rx) = mpsc::sync_channel(1);
            self.session = Some((
                s.slot,
                s.serial_session,
                host.clone(),
                s.chat.dm_scope.clone(),
                s.chat.me.id.clone(),
            ));
            self.pending = Some(rx);
            s.rt.spawn_blocking(move || {
                let data = from_profile(&dir, &host).or_else(|| {
                    let path = std::env::current_exe().ok()?.parent()?.join("Appearance");
                    read(path, &host)
                });
                let mismatch = data.is_none()
                    && directory()
                        .and_then(|d| manifest(&d))
                        .is_some_and(|v| v.enabled && !v.matches(&host));
                if tx.send((data, mismatch)).is_ok() {
                    ctx.request_repaint();
                }
            });
        }
        if let Some(rx) = &self.pending
            && let Some(value) = match rx.try_recv() {
                Ok(v) => Some(v),
                Err(mpsc::TryRecvError::Disconnected) => Some((None, false)),
                Err(mpsc::TryRecvError::Empty) => None,
            }
        {
            self.pending = None;
            self.mismatch = value.1;
            if value.0.is_none() {
                let wait = Duration::from_secs(30);
                self.retry = Some(std::time::Instant::now() + wait);
                if wanted && s.foreground {
                    ui.ctx().request_repaint_after(wait);
                }
            }
            self.ready = value.0.map(|v| Ready {
                managed: v.managed,
                info: v.info,
                path: v.path,
                version: v.version,
                texture: ui.ctx().load_texture(
                    "local-pattern",
                    v.image,
                    TextureOptions::LINEAR_REPEAT,
                ),
            });
        }
        let now = std::time::Instant::now();
        if let Some(entry) = &self.ready
            && self
                .checked
                .is_none_or(|t| now.duration_since(t).as_secs() >= 2)
        {
            self.checked = Some(now);
            if revision(&entry.path) != Some(entry.version) {
                self.ready = None;
                self.session = None;
                ui.ctx().request_repaint();
            }
        }
    }
    // Do not expose a cached package across slots, logins or service changes.
    pub fn team<'a>(&self, s: &'a Controller) -> Option<&'a Team> {
        let p = self.ready.as_ref()?;
        let (slot, serial, url, key, user) = self.session.as_ref()?;
        if s.paused
            || s.slot != *slot
            || s.serial_session != *serial
            || &s.api.as_ref()?.base != url
            || s.chat.me.id.is_empty()
            || &s.chat.dm_scope != key
            || user != &s.chat.me.id
            || self.generation != REVISION.load(std::sync::atomic::Ordering::Acquire)
        {
            return None;
        }
        s.chat.teams.iter().find(|t| {
            t.id == s.chat.team
                && t.name.eq_ignore_ascii_case(&p.info.name_en)
                && !t.name.is_empty()
                && t.name
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
        })
    }
    pub fn managed(&self) -> bool {
        self.ready.as_ref().is_some_and(|p| p.managed)
    }
    pub fn mismatch(&self) -> bool {
        self.mismatch
    }
    pub fn waiting(&self) -> bool {
        self.pending.is_some()
    }
    pub fn available(&self, style: &Style) -> bool {
        self.ready.as_ref().is_some_and(|p| {
            style.package.as_ref().is_some_and(|id| {
                id == &p.info.sha256
                    || Some(id) == p.info.previous_sha256.as_ref()
                    || Some(id) == p.info.legacy_sha256.as_ref()
            })
        })
    }
    pub fn choice(&self, light: bool, l: Lang) -> Option<(String, Style)> {
        let v = &self.ready.as_ref()?.info;
        let st = Style {
            pattern: None,
            package: Some(v.sha256.clone()),
            opacity: v.opacity[light as usize].min(10),
            ..Style::preset(light, 0)
        };
        Some((
            if l.0 {
                v.name_en.clone()
            } else {
                v.name.clone()
            },
            st,
        ))
    }
    pub fn paint(&self, p: &Painter, r: Rect, style: &Style, light: bool, preview: f32) {
        let Some(v) = self.ready.as_ref().filter(|_| self.available(style)) else {
            return;
        };
        let tint = color(if light { v.info.light } else { v.info.dark })
            .gamma_multiply(style.opacity.min(35) as f32 / 100.);
        let original = v.texture.size_vec2();
        if let Some(width) = v.info.repeat_width {
            let ppp = p.pixels_per_point();
            let px = (width as f32 * preview * ppp * style.scale.clamp(60, 160) as f32 / 100.)
                .round()
                .max(1.);
            let uv =
                Rect::from_min_size(Pos2::ZERO, r.size() * ppp / (original * (px / original.x)));
            p.image(v.texture.id(), r, uv, tint);
            return;
        }
        let factor = (r.size() / original).min_elem() * style.scale.clamp(60, 160) as f32 / 100.;
        let area = Rect::from_center_size(r.center(), original * factor);
        p.image(
            v.texture.id(),
            area,
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            tint,
        );
    }
}
fn manifest(dir: &Path) -> Option<Manifest> {
    let v = revision(dir)?;
    serde_json::from_slice(&local(dir, "appearance.json", v[0].1)?).ok()
}
fn mount(from: &Path, dest: &Path, base: &str) -> Option<bool> {
    matterflow::files::local(from).ok()?;
    matterflow::files::local(dest).ok()?;
    let cfg = manifest(from)?;
    let canonical = matterflow::api::normalize(&cfg.server).ok()?;
    let verified = read(from.to_path_buf(), &canonical)?;
    let data = local(from, "pattern.a8", verified.version[1].1)?;
    let config = local(from, "appearance.json", verified.version[0].1)?;
    let parent = dest.parent()?;
    std::fs::create_dir_all(parent).ok()?;
    if !parent.symlink_metadata().ok()?.is_dir() {
        return None;
    }
    let stage = parent.join(format!("pack-{:016x}", rand::random::<u64>()));
    std::fs::create_dir(&stage).ok()?;
    let save = || {
        std::fs::write(stage.join("pattern.a8"), data).ok()?;
        std::fs::write(stage.join("appearance.json"), config).ok()?;
        read(stage.clone(), &canonical)?;
        let backup = parent.join(format!("Appearance-{:016x}.bak", rand::random::<u64>()));
        let prior = dest.try_exists().ok()?;
        if prior {
            if !dest.symlink_metadata().ok()?.is_dir() {
                return None;
            }
            std::fs::rename(dest, &backup).ok()?;
        }
        if std::fs::rename(&stage, dest).is_err() {
            if prior {
                let _ = std::fs::rename(&backup, dest);
            }
            return None;
        }
        REVISION.fetch_add(1, std::sync::atomic::Ordering::Release);
        Some(verified.info.matches(base))
    };
    let result = save();
    if result.is_none() {
        for f in ["appearance.json", "pattern.a8"] {
            let _ = std::fs::remove_file(stage.join(f));
        }
        let _ = std::fs::remove_dir(stage);
    }
    result
}
pub(super) fn choose(base: &str) -> Option<Option<bool>> {
    let file = rfd::FileDialog::new()
        .add_filter("appearance.json", &["json"])
        .pick_file()?;
    Some((|| {
        if file.file_name()?.to_str()? != "appearance.json" {
            return None;
        }
        mount(file.parent()?, &directory()?, base)
    })())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires an offline appearance fixture"]
    fn package22_offline_graphite() {
        let folder = PathBuf::from(std::env::var_os("MF_TEST_PACKAGE").unwrap());
        let meta = manifest(&folder).unwrap();
        let ctx = Context::default();
        let mut a = App::new(&ctx, false);
        a.state.isolated = true;
        a.state.chat.dm_scope = "fixture".into();
        let mut wall = Cache::default();
        let mut cfg = services::Prefs::default();
        for base in std::iter::once(&meta.server).chain(meta.aliases.iter()) {
            let item = read(folder.clone(), &matterflow::api::normalize(base).unwrap()).unwrap();
            let texture = ctx.load_texture("fixture", item.image, TextureOptions::LINEAR_REPEAT);
            let id = texture.id();
            wall.local.ready = Some(Ready {
                managed: false,
                info: item.info,
                path: item.path,
                version: item.version,
                texture,
            });
            let (_, mut st) = wall.local.choice(true, Lang(false)).unwrap();
            st.scale = 110;
            cfg.local_overlays.clear();
            cfg.local_overlays.insert(scope(&a.state, true), st.clone());
            for (tone, light) in [
                (Some(2), false),
                (None, true),
                (None, false),
                (Some(5), false),
            ] {
                graphite::replace(tone);
                let key = existing_key(&a.state, &cfg, light);
                let selected = wall.selected(&cfg, &key, light).unwrap();
                assert!(wall.local.available(&selected));
                assert_eq!(selected.scale, 110);
                assert_eq!(
                    selected.colors(),
                    (Style::preset(light, 0).start, Style::preset(light, 0).end)
                );
                let out = ctx.run(RawInput::default(), |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        wall.paint(
                            ui,
                            &a.state,
                            ui.available_rect_before_wrap(),
                            &selected,
                            light,
                            1.,
                        );
                    });
                });
                assert!(ctx.tessellate(out.shapes,1.).iter().any(|p|matches!(&p.primitive,eframe::egui::epaint::Primitive::Mesh(m) if m.texture_id==id)));
                wall.apply(&mut cfg, &a.state, &selected);
                cfg = serde_json::from_slice(&serde_json::to_vec(&cfg).unwrap()).unwrap();
            }
            graphite::replace(None);
        }
        assert!(read(folder, "https://wrong.invalid").is_none());
    }
    #[test]
    fn appearance_origin_and_mask() {
        let origin = "https://chat.example.invalid:9443/base";
        assert!(allowed("HTTPS://CHAT.example.invalid:9443/base/", origin));
        for wrong in [
            "https://chat.example.invalid/base",
            "https://chat.example.invalid:9443/Base",
            "https://chat.example.invalid:9443/base2",
            "https://chat.example.invalid.copy.invalid:9443/base",
            "http://chat.example.invalid:9443/base",
            "https://chat.example.invalid:9443/base?x",
            "chat.example.invalid:9443/base",
        ] {
            assert!(!allowed(wrong, origin));
        }
        assert!(!allowed(origin, ""));
        let dir = std::env::temp_dir().join(format!("mf-local-mask-{}", rand::random::<u64>()));
        std::fs::create_dir(&dir).unwrap();
        let mask = vec![95u8; 256];
        let path = dir.join("pattern.a8");
        let settings = dir.join("appearance.json");
        let mut meta = serde_json::json!({"format":1,"enabled":true,"server":origin,"width":16,"height":16,"sha256":format!("{:x}",Sha256::digest(&mask)),"dark":[100,180,210],"light":[41,54,112],"opacity":[12,8],"name":"Sample","name_en":"Sample"});
        assert!(read(dir.clone(), origin).is_none());
        std::fs::write(&path, &mask).unwrap();
        std::fs::write(&settings, meta.to_string()).unwrap();
        assert!(read(dir.clone(), origin).is_some());
        assert!(read(dir.clone(), "https://chat.example.invalid:9443").is_none());
        let alias = "https://mirror.example.invalid";
        meta["aliases"] = serde_json::json!(["HTTPS://MIRROR.example.invalid:443/"]);
        let config = meta.to_string();
        std::fs::write(&settings, &config).unwrap();
        let managed = dir.join(format!("Style-{:x}", Sha256::digest(config.as_bytes())));
        assert_eq!(mount(&dir, &managed, alias), Some(true));
        for base in [origin, alias] {
            assert!(deployed(&dir, base).is_some());
        }
        for other in [
            "https://mirror.example.invalid.evil",
            "http://mirror.example.invalid",
            "https://mirror.example.invalid:444",
            "https://mirror.example.invalid/other",
        ] {
            assert!(deployed(&dir, other).is_none());
        }
        let manual = dir.join("Appearance");
        assert_eq!(mount(&dir, &manual, alias), Some(true));
        assert!(from_profile(&manual, alias).unwrap().managed);
        assert!(from_profile(&manual, "https://mirror.example.invalid.fake").is_none());
        std::fs::write(managed.join("appearance.json"), format!("{config} ")).unwrap();
        assert!(!from_profile(&manual, alias).unwrap().managed);
        assert!(deployed(&dir, alias).is_none());
        let mounted = dir.join("Appearance");
        assert_eq!(mount(&dir, &mounted, origin), Some(true));
        assert_eq!(mount(&dir, &mounted, "https://other.invalid"), Some(false));
        assert!(read(mounted.clone(), origin).is_some());
        assert!(allowed(
            "https://CHAT.example.invalid:443/",
            "https://chat.example.invalid"
        ));
        std::fs::write(&path, [72; 256]).unwrap();
        assert_eq!(mount(&dir, &mounted, origin), None);
        assert!(read(mounted.clone(), origin).is_some());
        for entry in std::fs::read_dir(&dir).unwrap().flatten() {
            if entry.path().is_dir() {
                std::fs::remove_dir_all(entry.path()).unwrap();
            }
        }
        assert!(read(dir.clone(), origin).is_none());
        std::fs::write(&path, &mask).unwrap();
        meta["enabled"] = false.into();
        std::fs::write(&settings, meta.to_string()).unwrap();
        assert!(read(dir.clone(), origin).is_none());
        std::fs::remove_file(path).unwrap();
        std::fs::remove_file(settings).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
}
