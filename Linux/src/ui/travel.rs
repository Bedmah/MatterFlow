//! Programmatic navigation only. Native scrolling and history restoration stay immediate.
use super::*;

#[derive(Clone, PartialEq)]
pub(super) enum Destination {
    Tail,
    Post(String),
}

struct Flight {
    start: f64,
    duration: f32,
    from: f32,
    to: f32,
    goal: Destination,
    bridge: bool,
}

impl Flight {
    fn sample(&self, now: f64, height: f32) -> (f32, f32, bool) {
        let t = ((now - self.start) as f32 / self.duration).clamp(0., 1.);
        if t >= 1. {
            return (self.to, 1., true);
        }
        let d = self.to - self.from;
        // A very long history must not flash hundreds of unrelated rows.
        // Leave the current page briefly, then settle inside the destination page.
        if self.bridge {
            let span = d.signum() * height.min(d.abs() * 0.5);
            if t < 0.30 {
                let k = t / 0.30;
                return (self.from + span * 0.16 * k * k, 1. - 0.48 * k * k, false);
            }
            let k = (1. - t) / 0.70;
            return (
                self.to - span * 0.56 * k.powi(3),
                1. - 0.48 * k.powi(3),
                false,
            );
        }
        let k = 1. - t;
        (self.to - d * k * k * (1. + 0.55 * t), 1., false)
    }
}

#[derive(Default)]
pub(super) struct Travel {
    pub offset: f32,
    flight: Option<Flight>,
}

impl Travel {
    pub fn active(&self) -> bool {
        self.flight.is_some()
    }

    pub fn goal(&self) -> Option<&Destination> {
        self.flight.as_ref().map(|f| &f.goal)
    }

    pub fn cancel(&mut self) {
        self.flight = None;
    }

    pub fn start(&mut self, now: f64, goal: Destination, to: f32, height: f32, replaced: bool) {
        if self.goal() == Some(&goal) {
            self.retarget(to);
            return;
        }
        // A fetched page has different coordinates. Enter from the nearest
        // available row instead of interpreting the previous page's offset.
        let from = if replaced {
            (to - height * 0.48).max(0.)
        } else {
            self.offset
        };
        let pages = (to - from).abs() / height.max(1.);
        self.flight = Some(Flight {
            start: now,
            duration: if pages > 2. {
                0.25
            } else {
                0.14 + 0.055 * pages
            },
            from,
            to,
            goal,
            bridge: pages > 2.,
        });
    }
    pub fn retarget(&mut self, to: f32) {
        if let Some(f) = &mut self.flight {
            f.to = to;
        }
    }
    pub fn step(
        &mut self,
        ctx: &Context,
        now: f64,
        height: f32,
    ) -> Option<(f32, f32, Option<Destination>)> {
        let f = self.flight.as_ref()?;
        let (y, alpha, done) = f.sample(now, height);
        if done || ctx.style().animation_time <= 0. || (f.from - f.to).abs() < 2. {
            return Some((f.to, 1., self.flight.take().map(|v| v.goal)));
        }
        ctx.request_repaint();
        Some((y, alpha, None))
    }
}

// One clock per account/team sidebar, independent of filters or reordering.
#[derive(Default)]
pub(super) struct FolderChange {
    last: Option<(Id, usize)>,
    started: Option<(f64, f32)>,
}
impl FolderChange {
    pub fn update(&mut self, ctx: &Context, key: Id, index: usize, enabled: bool) -> (f32, f32) {
        let now = ctx.input(|i| i.time);
        if !enabled || ctx.style().animation_time <= 0. {
            self.started = None;
        } else if let Some((old, i)) = self.last
            && old != key
        {
            let sign = if i < index { -1. } else { 1. };
            self.started = Some((now, sign));
        }
        self.last = Some((key, index));
        let Some((start, sign)) = self.started else {
            return (1., 0.);
        };
        let k = (1. - (now - start) as f32 / 0.145).clamp(0., 1.);
        if k > 0. {
            ctx.request_repaint()
        } else {
            self.started = None
        }
        (1. - 0.34 * k * k, sign * k.powi(3))
    }
}

// No previous chat textures or text are retained. The timestamp starts when
// the destination is ready, not when a network request leaves the client.
#[derive(Default)]
pub(super) struct RoomChange {
    last: Option<(Id, Id)>,
    waiting: Option<f64>,
    shown: bool,
    started: Option<(f64, f32, bool)>,
}
pub(super) struct Reveal {
    pub opacity: f32,
    pub shift: f32,
    pub lift: f32,
}
impl Reveal {
    pub const STILL: Self = Self {
        opacity: 1.,
        shift: 0.,
        lift: 0.,
    };
}
impl RoomChange {
    pub fn update(
        &mut self,
        ui: &Ui,
        scope: Id,
        room: Id,
        empty_load: bool,
        interrupt: bool,
        caption: &str,
    ) -> Reveal {
        let ctx = ui.ctx();
        let now = ctx.input(|i| i.time);
        let previous = self.last.replace((scope, room));
        let changed = previous != self.last;
        let switching = changed && previous.is_some_and(|(s, _)| s == scope);
        if changed {
            self.waiting = None;
            self.shown = false;
            if !switching {
                self.started = None;
            }
        }
        let hidden =
            in_tray() || ctx.input(|i| i.viewport().minimized == Some(true)) || !ui.is_visible();
        let animate = !hidden && !interrupt && ctx.style().animation_time > 0.;
        if empty_load {
            let since = *self.waiting.get_or_insert(now);
            if hidden {
                return Reveal::STILL;
            }
            let age = now - since - 0.145;
            if age < 0. {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64((-age).min(0.145)));
            } else {
                self.shown = true;
                waiting_badge(ui, caption, age as f32, animate);
            }
            return Reveal::STILL;
        }
        let loaded = self.waiting.take().is_some();
        let slow = std::mem::take(&mut self.shown);
        if !animate {
            self.started = None;
            return Reveal::STILL;
        }
        if switching || loaded {
            let rapid = self.started.is_some_and(|(t, _, _)| now - t < 0.145);
            self.started = Some((now, if rapid { 0.42 } else { 1. }, slow));
        }
        let Some((at, gain, slow)) = self.started else {
            return Reveal::STILL;
        };
        let k = (1. - (now - at) as f32 / if slow { 0.20 } else { 0.165 }).clamp(0., 1.);
        if k <= 0. {
            self.started = None;
            return Reveal::STILL;
        }
        ctx.request_repaint();
        let scale = ctx.pixels_per_point();
        let offset = (8. * gain * k.powi(3) * scale).round() / scale;
        Reveal {
            opacity: 1. - if slow { 0.76 } else { 0.42 } * k * k * gain,
            shift: if slow { 0. } else { offset },
            lift: if slow { offset } else { 0. },
        }
    }
}

// Paint only. No placeholder posts, clickable widgets or scrolling geometry.
fn waiting_badge(ui: &Ui, caption: &str, age: f32, animate: bool) {
    let area = ui.max_rect().intersect(ui.clip_rect());
    if area.width() < 30. || area.height() < 16. {
        return;
    }
    let ctx = ui.ctx();
    let time = if animate { age.min(4.5) } else { 4.5 };
    if time < 4.5 {
        // Keep the loading illustration still on long waits. The API response wakes us.
        ctx.request_repaint_after(std::time::Duration::from_millis(if time < 0.28 {
            16
        } else {
            42
        }));
    }
    let p = ui.painter().with_clip_rect(area);
    let center = area.center();
    let large = area.height() >= 152. && area.width() >= 184.;
    let ease = |v: f32| 1. - (1. - v.clamp(0., 1.)).powi(3);
    let fade = ease(time / 0.145);
    let wave = |i: f32| {
        let phase = (time - 0.26 - i * 0.115).max(0.) % 1.35;
        if phase < 0.53 && time < 4.4 {
            (std::f32::consts::PI * phase / 0.53).sin().powi(2)
        } else {
            0.
        }
    };
    if large {
        for (i, (x, y, width)) in [(-18., -47., 80.), (22., -18., 68.), (-28., 11., 48.)]
            .into_iter()
            .enumerate()
        {
            let alpha = ease((time - 0.044 * i as f32) / 0.15);
            let pos = center + vec2(x, y + 6. * (1. - alpha));
            let r = Rect::from_center_size(pos, vec2(width, 24.));
            let own = i == 1;
            let mut corners = CornerRadius::same(11);
            if own {
                corners.se = 3
            } else {
                corners.sw = 3
            }
            let fill = if own {
                feed::outgoing()
            } else {
                feed::incoming()
            };
            p.rect_filled(r, corners, fill.gamma_multiply(alpha));
            p.rect_stroke(
                r,
                corners,
                Stroke::new(
                    1_f32,
                    motion::mix(fill, dim_color(), 0.18).gamma_multiply(alpha),
                ),
                StrokeKind::Inside,
            );
            if i < 2 {
                let ink = if own { acc_color() } else { dim_color() };
                for (offset, len) in [(0., width - 35.), (width - 30., 8.)] {
                    let rect = Rect::from_min_size(
                        r.left_center() + vec2(11. + offset, -2.),
                        vec2(len, 4.),
                    );
                    p.rect_filled(rect, 2, ink.gamma_multiply(alpha * 0.6));
                }
            } else {
                for j in 0..3 {
                    let k = wave(j as f32);
                    p.circle_filled(
                        pos + vec2((j as f32 - 1.) * 9., -3. * k),
                        2.3 + 0.35 * k,
                        acc_color().gamma_multiply(alpha * (0.62 + 0.38 * k)),
                    );
                }
            }
        }
    }
    let title = p.layout_no_wrap(caption.to_owned(), font(13.), txt_color());
    let label = center + vec2(0., if large { 48. } else { 0. });
    let dots = !large || title.size().x + 24. > area.width();
    let width = if dots { 50. } else { title.size().x + 24. };
    let rect = Rect::from_center_size(label, vec2(width, 28.));
    p.rect_filled(rect, 14, feed::incoming().gamma_multiply(fade));
    if dots {
        for j in 0..3 {
            let k = wave(j as f32);
            p.circle_filled(
                label + vec2((j as f32 - 1.) * 9., -3. * k),
                2.4,
                acc_color().gamma_multiply(fade * (0.6 + 0.4 * k)),
            );
        }
    } else {
        p.galley_with_override_text_color(
            label - title.size() * 0.5,
            title,
            txt_color().gamma_multiply(fade),
        );
    }
}

// Reserve the slot before painting the button. On exit, release the
// space only after the glyph is gone. Reverse in place on rapid scrolling.
#[derive(Default)]
pub(super) struct ButtonSlot {
    target: bool,
    start: f64,
    from: f32,
    lane: Option<Id>,
}
impl ButtonSlot {
    pub fn frame(&mut self, ctx: &Context, id: Id, show: bool) -> (f32, f32) {
        let now = ctx.input(|i| i.time);
        if self.lane != Some(id) || ctx.style().animation_time <= 0. {
            self.lane = Some(id);
            self.target = show;
            self.from = if show { 1. } else { 0. };
            self.start = now;
        }
        let dt = ((now - self.start) as f32 / 0.152).max(0.);
        let value = if self.target {
            (self.from + dt).min(1.)
        } else {
            (self.from - dt).max(0.)
        };
        if show != self.target {
            self.from = value;
            self.target = show;
            self.start = now;
        }
        if (show && value < 1.) || (!show && value > 0.) {
            ctx.request_repaint();
        }
        Self::geometry(value)
    }
    fn geometry(value: f32) -> (f32, f32) {
        let smooth = |v: f32| {
            let v = v.clamp(0., 1.);
            v * v * (3. - 2. * v)
        };
        (48. * smooth(value / 0.56), smooth((value - 0.56) / 0.44))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn loading22_reduced_motion_and_long_wait_stop_repainting() {
        for enabled in [true, false] {
            let ctx = Context::default();
            ctx.style_mut(|s| s.animation_time = if enabled { 0.15 } else { 0. });
            let mut change = RoomChange::default();
            for time in [0., 0.4, 0.5, 0.6, 5., 5.1, 5.2, 5.5, 5.8, 5.9, 6.] {
                let mut reveal = Reveal::STILL;
                let output = ctx.run(
                    RawInput {
                        time: Some(time),
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(260., 110.))),
                        ..Default::default()
                    },
                    |ctx| {
                        CentralPanel::default().show(ctx, |ui| {
                            reveal = change.update(
                                ui,
                                Id::new("scope"),
                                Id::new("chat"),
                                time < 5.5,
                                false,
                                "Loading",
                            );
                        });
                    },
                );
                let delay = output.viewport_output[&ViewportId::ROOT].repaint_delay;
                if time == 5.2 || time == 6. || (!enabled && time == 0.6) {
                    assert_eq!(
                        delay,
                        std::time::Duration::MAX,
                        "time={time} enabled={enabled}"
                    );
                }
                if time == 5.5 && enabled {
                    assert!(reveal.lift > 0. && reveal.opacity < 1.)
                } else {
                    assert_eq!((reveal.shift, reveal.lift, reveal.opacity), (0., 0., 1.))
                }
            }
        }
    }
    #[test]
    fn scroll22_buttons_never_share_a_slot() {
        for n in 0..=1000 {
            let (space, alpha) = ButtonSlot::geometry(n as f32 / 1000.);
            assert!(alpha == 0. || space == 48.);
        }
        assert_eq!(ButtonSlot::geometry(0.), (0., 0.));
        assert_eq!(ButtonSlot::geometry(1.), (48., 1.));
    }
    #[test]
    fn scroll22_rapid_folder_changes_and_drag() {
        let ctx = Context::default();
        let mut f = FolderChange::default();
        let mut draw = |t, key, allowed| {
            let mut state = (0., 0.);
            let _ = ctx.run(
                RawInput {
                    time: Some(t),
                    ..Default::default()
                },
                |ctx| state = f.update(ctx, Id::new(key), key, allowed),
            );
            state
        };
        assert_eq!(draw(0., 0, true), (1., 0.));
        let a = draw(0.1, 2, true);
        let b = draw(0.16, 2, true);
        assert!(a.1 < 0. && a.0 > 0.6 && b.0 > a.0 && b.1 > a.1);
        assert!(draw(0.17, 0, true).1 > 0.);
        assert_eq!(draw(0.33, 0, true), (1., 0.));
        assert_eq!(draw(0.34, 1, false), (1., 0.));
        ctx.style_mut(|s| s.animation_time = 0.);
        assert_eq!(draw(0.35, 2, true), (1., 0.));
    }
    #[test]
    fn scroll22_retarget_ends_without_extra_frames() {
        let ctx = Context::default();
        let mut travel = Travel::default();
        for distance in [3., 170., 700., 400_000.] {
            travel.offset = 0.;
            travel.start(0., Destination::Tail, distance, 480., false);
            let mut y = 0.;
            for i in 0..=17 {
                if i == 4 {
                    travel.retarget(distance + 20.)
                }
                if let Some((next, alpha, _)) = travel.step(&ctx, i as f64 / 60., 480.) {
                    assert!(next >= y && next <= distance + 20. && (0.5..=1.).contains(&alpha));
                    y = next;
                }
            }
            assert_eq!(y, distance + 20.);
            assert!(travel.step(&ctx, 0.5, 480.).is_none());
        }
    }
}
