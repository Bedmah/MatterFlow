//! Window sizes in egui points. The OS works in pixels and egui shares one
//! zoom factor between viewports, even when only the parent was resized.
use eframe::egui::{Context, Id, Vec2, ViewportCommand, vec2};

fn limits(monitor: Vec2, zoom: f32, minimum: Vec2, root: bool) -> (Vec2, Vec2) {
    // monitor_size includes system panels and decorations. Reserve some room
    // for both and cap the inset on small displays.
    let inset = (vec2(24., 64.) / zoom).min(monitor * 0.15);
    let maximum = (monitor - inset).floor();
    // Main-window minimum stays constant when the UI zoom changes. Other
    // windows must keep enough *content* space at the new zoom.
    let minimum = if root { minimum / zoom } else { minimum };
    (minimum.min(maximum), maximum)
}

fn monitor(ctx: &Context) -> Vec2 {
    let (screen, inner) = ctx.input(|i| (i.viewport().monitor_size, i.viewport().inner_rect));
    let mut screen = screen
        .filter(|s| s.is_finite() && s.min_elem() > 0.)
        .unwrap_or(Vec2::INFINITY);
    // On the first pass with a new zoom egui already rescales the content
    // rect, while winit's monitor and window rects still use the old zoom.
    if let Some(inner) = inner
        && inner.width() > 0.
        && ctx.content_rect().width() > 0.
        && (inner.width() - ctx.content_rect().width()).abs() > 1.
    {
        screen *= ctx.content_rect().width() / inner.width();
    }
    screen
}

pub(super) fn available(ctx: &Context) -> Vec2 {
    limits(monitor(ctx), ctx.zoom_factor(), Vec2::ZERO, false).1
}

pub(super) fn constrain(ctx: &Context, minimum: Vec2, root: bool) {
    let v = ctx.input(|i| i.viewport().clone());
    if v.minimized == Some(true) || v.fullscreen == Some(true) {
        return;
    }
    let zoom = ctx.zoom_factor();
    let (min, max) = limits(monitor(ctx), zoom, minimum, root);
    let id = Id::new(("linux-window-limits", ctx.viewport_id()));
    let spec = (min, max, zoom, v.native_pixels_per_point);
    // Avoid flooding the compositor or fighting manual resizing. Winit's
    // initial minimum is in physical pixels and doesn't track egui zoom.
    let changed = ctx.data_mut(|d| {
        if d.get_temp(id) == Some(spec) {
            false
        } else {
            d.insert_temp(id, spec);
            true
        }
    });
    if !changed {
        return;
    }
    ctx.send_viewport_cmd(ViewportCommand::MinInnerSize(min));
    if v.maximized == Some(true) {
        return;
    }
    let size = ctx.content_rect().size();
    let target = size.max(min).min(max);
    if size.min_elem() > 0. && (target - size).abs().max_elem() > 0.75 {
        ctx.send_viewport_cmd(ViewportCommand::InnerSize(target));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn small_display_wins_over_saved_size() {
        for dpi in [1., 1.25, 1.5, 2.] {
            let screen = vec2(1366., 768.) / dpi;
            let (min, max) = limits(screen, 1., vec2(700., 510.), true);
            let restored = vec2(1800., 980.).max(min).min(max);
            assert!(min.x <= max.x && min.y <= max.y);
            assert!(restored.x < screen.x && restored.y < screen.y);
        }
    }

    #[test]
    fn thread_needs_space_after_parent_zoom() {
        let minimum = vec2(340., 410.);
        let (min, _) = limits(vec2(960., 540.), 2., minimum, false);
        assert_eq!(min * 2., vec2(680., 820.));
    }
}
