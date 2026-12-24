//! Windows may suppress paints for an invisible HWND. A pending winit
//! redraw then leaves eframe polling with no frame to consume that request.
use eframe::{EframeWinitApplication, UserEvent};
use std::time::{Duration, Instant};
use winit::{
    application::ApplicationHandler,
    event::{DeviceEvent, DeviceId, StartCause, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    window::WindowId,
};

pub fn run(
    name: &str,
    mut options: eframe::NativeOptions,
    creator: eframe::AppCreator<'static>,
) -> eframe::Result {
    let mut builder = EventLoop::<UserEvent>::with_user_event();
    if let Some(hook) = options.event_loop_builder.take() {
        hook(&mut builder);
    }
    let event_loop = builder.build()?;
    let app = eframe::create_native(name, options, creator, &event_loop);
    let mut runner = Runner {
        app,
        root: None,
        next: Instant::now(),
    };
    event_loop.run_app(&mut runner)?;
    Ok(())
}
struct Runner {
    app: EframeWinitApplication<'static>,
    root: Option<WindowId>,
    next: Instant,
}
impl ApplicationHandler<UserEvent> for Runner {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        self.app.resumed(el)
    }
    fn suspended(&mut self, el: &ActiveEventLoop) {
        self.app.suspended(el)
    }
    fn exiting(&mut self, el: &ActiveEventLoop) {
        self.app.exiting(el)
    }
    fn memory_warning(&mut self, el: &ActiveEventLoop) {
        self.app.memory_warning(el)
    }
    fn new_events(&mut self, el: &ActiveEventLoop, cause: StartCause) {
        self.app.new_events(el, cause)
    }
    fn device_event(&mut self, el: &ActiveEventLoop, id: DeviceId, e: DeviceEvent) {
        self.app.device_event(el, id, e)
    }
    fn user_event(&mut self, el: &ActiveEventLoop, e: UserEvent) {
        self.app.user_event(el, e)
    }
    fn window_event(&mut self, el: &ActiveEventLoop, id: WindowId, e: WindowEvent) {
        // The root draws before any immediate or deferred child can be created.
        if matches!(e, WindowEvent::RedrawRequested) {
            let root = *self.root.get_or_insert(id);
            if root == id && crate::ui::in_tray() {
                // A real paint already pumps the queues. Do not follow it with
                // a second forced frame when the fallback deadline expires.
                self.next = Instant::now() + Duration::from_millis(250);
            }
        }
        self.app.window_event(el, id, e);
    }
    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        self.app.about_to_wait(el);
        let Some(id) = self.root else { return };
        if el.exiting() || !crate::ui::in_tray() {
            return;
        }
        let now = Instant::now();
        if now >= self.next {
            self.next = now + Duration::from_millis(250);
            // Give account, tray and notification queues a bounded turn even
            // when the OS is withholding redraws. Never send a native WM_PAINT.
            self.app.window_event(el, id, WindowEvent::RedrawRequested);
        }
        if crate::ui::in_tray() && !el.exiting() {
            let wake = match el.control_flow() {
                ControlFlow::WaitUntil(t) => t.min(self.next),
                _ => self.next,
            };
            el.set_control_flow(ControlFlow::WaitUntil(wake));
        }
    }
}
