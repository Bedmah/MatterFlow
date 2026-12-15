//! Windows notification area. Keep a snapshot while TrackPopupMenu runs its nested loop.
use super::{
    Lang,
    services::{Page, Services},
};
use std::cell::{Cell, RefCell};
use windows_sys::Win32::{Foundation::*, UI::WindowsAndMessaging::*};
pub(super) const RESTORE: u32 = 1;
pub(super) const SETTINGS: u32 = 2;
pub(super) const CHECK: u32 = 3;
pub(super) const QUIT: u32 = 4;
pub(super) const UNHIDE: u32 = 5;
pub(super) const ADD: u32 = 6;
pub(super) const RESUME: u32 = 7;
pub(super) const HALF: u32 = 8;
pub(super) const HOUR: u32 = 9;
pub(super) const TOMORROW: u32 = 10;
pub(super) const SERVICE: u32 = 100;
#[derive(Default, Clone)]
pub(super) struct Snapshot {
    pub lang: bool,
    pub tabs: Vec<(Page, String)>,
    pub until: i64,
    pub permitted: bool,
    pub offer: Option<String>,
    pub hidden: bool,
}
thread_local! {
 pub static MENU:RefCell<Snapshot>=RefCell::default();
 pub static SELECTED:RefCell<Snapshot>=RefCell::default();
 static ACTIVE:Cell<bool>=const{Cell::new(false)};
}
pub(super) fn profile_label(d: &Services, p: Page) -> String {
    if p == Page::Mattermost {
        return "Mattermost".into();
    }
    let Some(i) = d.cfg.accounts.iter().position(|a| a.id == p) else {
        return "eXpress".into();
    };
    let alias = d.name(p).trim();
    if alias.is_empty()
        || alias == "eXpress"
        || alias.len() > 60
        || alias
            .chars()
            .any(|c| !c.is_alphabetic() && !c.is_ascii_digit() && !" -_".contains(c))
    {
        format!("eXpress · {}", i + 1)
    } else {
        format!("eXpress · {} · {alias}", i + 1)
    }
}
pub(super) fn deadline(cmd: u32, now: &jiff::Zoned) -> i64 {
    let ms = now.timestamp().as_millisecond();
    match cmd {
        HALF => ms + 1_800_000,
        HOUR => ms + 3_600_000,
        TOMORROW => now
            .date()
            .tomorrow()
            .ok()
            .and_then(|d| d.at(9, 0, 0, 0).to_zoned(now.time_zone().clone()).ok())
            .map_or(ms, |z| z.timestamp().as_millisecond()),
        _ => 0,
    }
}
fn append(menu: HMENU, flags: u32, id: usize, label: &str) {
    let w = super::desktop::wide(&label.replace('&', "&&"));
    unsafe {
        AppendMenuW(menu, flags, id, w.as_ptr());
    }
}
pub(super) fn show(hwnd: HWND) -> u32 {
    if ACTIVE.replace(true) {
        return 0;
    }
    let state = MENU.with_borrow(Clone::clone);
    let l = Lang(state.lang);
    let t = |a, b| l.t(a, b);
    // SAFETY: handles are created and owned by this UI thread for the duration of the menu.
    let result = unsafe {
        let menu = CreatePopupMenu();
        let services = CreatePopupMenu();
        let pause = CreatePopupMenu();
        if menu.is_null() || services.is_null() || pause.is_null() {
            for m in [menu, services, pause] {
                if !m.is_null() {
                    DestroyMenu(m);
                }
            }
            0
        } else {
            let item = |menu, cmd: u32, label: &str| append(menu, MF_STRING, cmd as usize, label);
            item(menu, RESTORE, t("Открыть MatterFlow", "Open MatterFlow"));
            SetMenuDefaultItem(menu, RESTORE, 0);
            for (i, (_, label)) in state.tabs.iter().enumerate() {
                item(services, SERVICE + i as u32, label)
            }
            if state.tabs.is_empty() {
                item(services, ADD, t("Добавить сервис…", "Add service…"))
            }
            append(menu, MF_POPUP, services as usize, t("Сервисы", "Services"));
            let until = if state.until > jiff::Timestamp::now().as_millisecond() {
                item(pause, RESUME, t("Возобновить", "Resume"));
                format!(
                    "{} {}",
                    t("Пауза до", "Paused until"),
                    crate::controller::planner::local_time(state.until).strftime("%d.%m %H:%M")
                )
            } else {
                t("Приостановить уведомления", "Pause notifications").to_owned()
            };
            item(pause, HALF, t("На 30 минут", "For 30 minutes"));
            item(pause, HOUR, t("На 1 час", "For 1 hour"));
            item(
                pause,
                TOMORROW,
                t("До завтра 09:00", "Until tomorrow 09:00"),
            );
            append(menu, MF_POPUP, pause as usize, &until);
            if state.hidden {
                item(menu, UNHIDE, t("Показать панель", "Show bar"))
            }
            item(menu, SETTINGS, t("Настройки", "Settings"));
            let update = state
                .offer
                .as_ref()
                .map(|v| format!("{} {v} ↗", t("Скачать", "Download")))
                .unwrap_or_else(|| t("Проверить обновления", "Check for updates").into());
            append(
                menu,
                if state.permitted {
                    MF_STRING
                } else {
                    MF_GRAYED
                },
                CHECK as usize,
                &update,
            );
            append(menu, MF_SEPARATOR, 0, "");
            item(menu, QUIT, t("Выход", "Quit"));
            #[cfg(feature = "lab")]
            if std::env::var_os("FLOW_TRAY_CHECK").is_some() {
                for (m, level) in [(menu, 0), (services, 1), (pause, 2)] {
                    for i in 0..GetMenuItemCount(m) {
                        let mut text = [0u16; 128];
                        let n = GetMenuStringW(m, i as u32, text.as_mut_ptr(), 128, MF_BYPOSITION);
                        println!(
                            "MENU {level} {}",
                            String::from_utf16_lossy(&text[..n as usize])
                        );
                    }
                }
            }
            let mut p = POINT::default();
            GetCursorPos(&mut p);
            SetForegroundWindow(hwnd);
            let cmd = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY,
                p.x,
                p.y,
                0,
                hwnd,
                std::ptr::null(),
            );
            PostMessageW(hwnd, WM_NULL, 0, 0);
            DestroyMenu(menu);
            cmd as u32
        }
    };
    if result != 0 {
        SELECTED.set(state)
    }
    ACTIVE.set(false);
    result
}
#[test]
fn pause_until_morning() {
    let now = "2026-12-15T20:45:00+03:00[Europe/Moscow]".parse().unwrap();
    assert_eq!(
        deadline(TOMORROW, &now),
        "2026-12-16T06:00:00Z"
            .parse::<jiff::Timestamp>()
            .unwrap()
            .as_millisecond()
    );
    assert_eq!(deadline(RESUME, &now), 0)
}
