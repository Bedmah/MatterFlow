//! Short transitions. Only the composer changes panel height, with synchronized hit targets.
use super::*;
use std::time::{Duration, Instant};
const FAST: f32 = 0.083;
const NORMAL: f32 = 0.150;
const LIMIT: usize = 160;

#[cfg(windows)]
fn system_enabled() -> bool {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn SystemParametersInfoW(action: u32, param: u32, out: *mut i32, flags: u32) -> i32;
    }
    const SPI_GETCLIENTAREAANIMATION: u32 = 0x1042;
    let mut enabled = 0;
    // SAFETY: this read-only query writes one BOOL into a live, aligned i32.
    let ok = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, &mut enabled, 0) };
    ok != 0 && enabled != 0
}
#[cfg(not(windows))]
fn system_enabled() -> bool {
    unsafe extern "C" {fn mf_motion()->bool;} unsafe{mf_motion()}
}

#[derive(Clone, Copy)]
struct Preference {
    checked: Instant,
    focused: bool,
    system: bool,
}
fn preference() -> Id {
    Id::new("motion-system")
}
fn bank() -> Id {
    Id::new("motion-bank")
}

pub(super) fn begin(ctx: &Context, allow: bool, hidden: bool) {
    let (focused, minimized) = ctx.input(|i| (i.focused, i.viewport().minimized == Some(true)));
    let last = ctx.data(|d| d.get_temp::<Preference>(preference()));
    // No timer. Refresh only while already rendering, and immediately on focus.
    let visible = !hidden && !minimized;
    let os = if visible
        && last
            .is_none_or(|v| v.checked.elapsed() >= Duration::from_secs(2) || focused && !v.focused)
    {
        let system = system_enabled();
        ctx.data_mut(|d| {
            d.insert_temp(
                preference(),
                Preference {
                    checked: Instant::now(),
                    focused,
                    system,
                },
            )
        });
        system
    } else if let Some(v) = last {
        if v.focused != focused {
            ctx.data_mut(|d| d.insert_temp(preference(), Preference { focused, ..v }));
        }
        v.system
    } else {
        false
    };
    apply(ctx, allow && os && visible)
}
fn apply(ctx: &Context, enabled: bool) {
    // Native egui menus, popovers and collapsing regions use this same value.
    let time = if enabled { 0.125 } else { 0. };
    if ctx.style().animation_time != time {
        ctx.style_mut(|s| {
            s.animation_time = time;
            // Programmatic jumps have a separate egui clock from popups.
            s.scroll_animation = if enabled {
                style::ScrollAnimation::default()
            } else {
                style::ScrollAnimation::none()
            };
        });
        ctx.data_mut(|d| d.remove::<Bank>(bank()));
        ctx.clear_animations();
    }
}
pub(super) fn setting(ui: &mut Ui, l: Lang, allow: &mut bool) {
    let system = ui.ctx().data(|d| {
        d.get_temp::<Preference>(preference())
            .is_none_or(|v| v.system)
    });
    let caption = if system {
        l.t(
            desktop_text!("Учитывать настройки анимации Windows","Учитывать настройку «Уменьшение движения» в macOS"),
            desktop_text!("Respects Windows animation settings","Respects Reduce Motion in macOS"),
        )
    } else {
        l.t(
            desktop_text!("Отключены в параметрах Windows","В macOS включено «Уменьшение движения»"),
            desktop_text!("Disabled in Windows settings","Reduce Motion is enabled in macOS"),
        )
    };
    if kit::setting(
        ui,
        "panels-top-left",
        l.t("Анимации интерфейса", "Interface animations"),
        caption,
        allow,
    )
    .changed()
    {
        apply(ui.ctx(), *allow && system);
    }
}
#[derive(Clone, Copy)]
struct Tween {
    start: f64,
    from: f32,
    to: f32,
    frame: u64,
}
impl Tween {
    fn at(&self, now: f64, span: f32) -> f32 {
        let t = ((now - self.start) as f32 / span).clamp(0., 1.);
        if t >= 1. {
            return self.to;
        }
        self.to + (self.from - self.to) * (1. - t).powi(3)
    }
}
#[derive(Default, Clone)]
struct Bank(std::collections::HashMap<Id, Tween>);
impl Bank {
    fn value(&mut self, key: Id, on: bool, now: f64, frame: u64, span: f32) -> (f32, bool) {
        let target = if on { 1. } else { 0. };
        if self.0.len() >= LIMIT && !self.0.contains_key(&key) {
            self.0.retain(|_, v| v.frame.saturating_add(1) >= frame);
            if self.0.len() >= LIMIT {
                return (target, false);
            }
        }
        let initial = Tween {
            from: target,
            to: target,
            start: now,
            frame,
        };
        let v = self.0.entry(key).or_insert(initial);
        if frame > v.frame.saturating_add(1) || now < v.start {
            *v = initial;
        }
        v.frame = frame;
        if v.to != target {
            v.from = v.at(now, span);
            v.start = now;
            v.to = target;
        }
        if v.from == v.to {
            return (target, false);
        }
        let value = v.at(now, span);
        if (value - target).abs() < 0.002 {
            v.from = target;
            return (target, false);
        }
        (value, true)
    }
}
pub(super) fn level(ctx: &Context, id: Id, active: bool, fast: bool) -> f32 {
    if ctx.style().animation_time <= 0. {
        return if active { 1. } else { 0. };
    }
    let now = ctx.input(|i| i.time);
    let frame = ctx.cumulative_frame_nr();
    let key = id.with(ctx.viewport_id());
    let (k, running) = ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<Bank>(bank()).value(
            key,
            active,
            now,
            frame,
            if fast { FAST } else { NORMAL },
        )
    });
    if running {
        ctx.request_repaint();
    }
    k
}
// The text and the bottom panel use the same height on every pass.
// Retarget from the current value when the user types or deletes rapidly.
pub(super) fn composer_lift(ctx: &Context, id: Id, goal: f32, width: f32) -> f32 {
    let key = Id::new(("composer-lift", ctx.viewport_id(), id));
    let frame = ctx.cumulative_frame_nr();
    let now = ctx.input(|i| i.time);
    let span = 0.145;
    let enabled = ctx.style().animation_time > 0.;
    let (value, active) = ctx.data_mut(|d| {
        let init = (
            Tween {
                start: now,
                from: goal,
                to: goal,
                frame,
            },
            width,
        );
        let (v, old) = d.get_temp_mut_or_insert_with(key, || init);
        if !enabled || now < v.start || frame > v.frame + 1 || (*old - width).abs() > 1. {
            (*v, *old) = init;
        }
        v.frame = frame;
        if v.to != goal {
            v.from = v.at(now, span);
            v.to = goal;
            v.start = now;
        }
        let y = v.at(now, span);
        if (goal - y).abs() < 0.3 {
            v.from = goal;
            (goal, false)
        } else {
            (y, true)
        }
    });
    if active {
        ctx.request_repaint();
    }
    (value * ctx.pixels_per_point()).round() / ctx.pixels_per_point()
}
pub(super) fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    if t <= 0. {
        return a;
    }
    if t >= 1. {
        return b;
    }
    let lerp = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_premultiplied(
        lerp(a.r(), b.r()),
        lerp(a.g(), b.g()),
        lerp(a.b(), b.b()),
        lerp(a.a(), b.a()),
    )
}
pub(super) fn selection(ui: &Ui, id: Id, r: Rect, radius: u8, active: bool, hover: bool) {
    let k = level(ui.ctx(), id.with("chosen"), active, false);
    if hover || k > 0. {
        let base = if hover {
            field_color()
        } else {
            Color32::TRANSPARENT
        };
        ui.painter()
            .rect_filled(r, radius, mix(base, selected_color(), k));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn uninterrupted_idle_reversal_and_skipped_frames() {
        let mut b = Bank::default();
        let k = Id::new("x");
        assert_eq!(b.value(k, false, 0., 0, NORMAL), (0., false));
        assert_eq!(b.value(k, true, 90., 1, NORMAL), (0., true));
        let (part, more) = b.value(k, true, 90.04, 2, NORMAL);
        assert!(part > 0.4 && part < 0.8 && more);
        assert!((b.value(k, false, 90.04, 2, NORMAL).0 - part).abs() < 0.0001);
        assert!(b.value(k, false, 90.06, 3, NORMAL).0 < part);
        assert_eq!(b.value(k, false, 90.20, 4, NORMAL), (0., false));
        assert_eq!(b.value(k, true, 90.22, 7, NORMAL), (1., false));
        for n in 0..10000 {
            b.value(k.with(n), true, 92., 8, NORMAL);
        }
        assert!(b.0.len() <= LIMIT);
    }
    #[test]
    fn idle_disabled_and_hidden_never_schedule_motion() {
        let ctx = Context::default();
        let id = Id::new("switch");
        let mut frames = 0;
        for i in 0..45 {
            let time = i as f64 / 60.;
            let out = ctx.run(
                RawInput {
                    time: Some(time),
                    ..Default::default()
                },
                |ctx| {
                    if i == 0 {
                        apply(ctx, true);
                    }
                    if i == 21 {
                        begin(ctx, true, true);
                    }
                    if i == 32 {
                        begin(ctx, false, false);
                    }
                    let target = (3..20).contains(&i) || i % 2 == 0 && i >= 21;
                    let v = level(ctx, id, target, false);
                    if i >= 21 {
                        assert_eq!(ctx.style().animation_time, 0.);
                        assert_eq!(ctx.style().scroll_animation, style::ScrollAnimation::none());
                        assert_eq!(v, if target { 1. } else { 0. });
                    }
                    if i == 7 {
                        assert!(v > 0. && v < 1.);
                    }
                },
            );
            let redraw = out.viewport_output[&ViewportId::ROOT].repaint_delay;
            if (3..15).contains(&i) && redraw.is_zero() {
                frames += 1;
            }
            if (16..20).contains(&i) || i >= 25 {
                assert_eq!(redraw, Duration::MAX, "idle frame {i}");
            }
        }
        assert!((5..=11).contains(&frames));
    }
    #[test]
    fn preference_migrates_and_survives_restart() {
        let mut p: services::Prefs = serde_json::from_str("{}").unwrap();
        assert!(p.animations);
        p.animations = false;
        let saved = serde_json::to_string(&p).unwrap();
        assert!(
            !serde_json::from_str::<services::Prefs>(&saved)
                .unwrap()
                .animations
        );
    }
}
