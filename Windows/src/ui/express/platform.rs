//! Windows and the loader stay on the eframe STA. No initialization on the native-only path.
use super::{Dispatch, Event};
use std::{cell::RefCell, ffi::c_void, path::Path, sync::OnceLock};
use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2CreateCoreWebView2EnvironmentCompletedHandler;
use windows::core::{HRESULT, Interface, PCWSTR, Result};
use windows_sys::Win32::{
    Foundation::*, Graphics::Gdi::*, System::LibraryLoader::*, UI::WindowsAndMessaging::*,
};

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
type Factory = unsafe extern "system" fn(PCWSTR, PCWSTR, *mut c_void, *mut c_void) -> HRESULT;
static LOADER: OnceLock<Factory> = OnceLock::new();
const DLL: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/WebView2Loader.dll"));
fn loader(root: &Path) -> Option<Factory> {
    if let Some(f) = LOADER.get() {
        return Some(*f);
    }
    let dir = root.join("Loader").join("1.0.3800.47");
    if !dir.is_absolute() {
        return None;
    }
    std::fs::create_dir_all(&dir).ok()?;
    let dst = dir.join("WebView2Loader.dll");
    if !dst.exists() {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&dst)
            .ok()?;
        f.write_all(DLL).ok()?;
    }
    use std::os::windows::fs::OpenOptionsExt;
    let mut locked = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&dst)
        .ok()?;
    if locked.metadata().ok()?.len() != DLL.len() as u64 {
        return None;
    }
    let mut verify = vec![0; DLL.len()];
    std::io::Read::read_exact(&mut locked, &mut verify).ok()?;
    if verify != DLL {
        return None;
    }
    // Absolute path, matched byte for byte with the signed SDK redistributable.
    // Keep this small loader resident so that pending asynchronous callbacks remain valid.
    unsafe {
        let dll = LoadLibraryExW(
            wide(dst.to_str()?).as_ptr(),
            std::ptr::null_mut(),
            LOAD_LIBRARY_SEARCH_SYSTEM32 | LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR,
        );
        if dll.is_null() {
            return None;
        }
        let f = GetProcAddress(
            dll,
            c"CreateCoreWebView2EnvironmentWithOptions".as_ptr().cast(),
        )?;
        let f = std::mem::transmute::<unsafe extern "system" fn() -> isize, Factory>(f);
        Some(*LOADER.get_or_init(|| f))
    }
}
pub struct Apartment;
impl Apartment {
    pub fn init() -> Result<Self> {
        use windows::Win32::System::Com::*;
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? }
        Ok(Self)
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { windows::Win32::System::Com::CoUninitialize() }
    }
}
pub fn start(
    root: &Path,
    profile: &Path,
    callback: &ICoreWebView2CreateCoreWebView2EnvironmentCompletedHandler,
) -> bool {
    let Some(f) = loader(root) else { return false };
    let Some(p) = profile.to_str() else {
        return false;
    };
    unsafe {
        f(
            PCWSTR::null(),
            PCWSTR(wide(p).as_ptr()),
            std::ptr::null_mut(),
            callback.as_raw(),
        )
        .is_ok()
    }
}

thread_local! {static WINDOWS:RefCell<std::collections::HashMap<usize,(Dispatch,u32)>>=RefCell::new(Default::default());}
unsafe extern "system" fn wnd(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let info = WINDOWS.with_borrow(|m| m.get(&(hwnd as usize)).cloned());
    unsafe {
        if let Some((tx, id)) = info {
            match msg {
                WM_PAINT => {
                    let mut paint = PAINTSTRUCT::default();
                    BeginPaint(hwnd, &mut paint);
                    EndPaint(hwnd, &paint);
                    return 0;
                }
                WM_ERASEBKGND => return 1,
                WM_CLOSE => {
                    tx.send(Event::Close(id));
                    return 0;
                }
                WM_EXITSIZEMOVE if id == 0 => tx.send(Event::Dock),
                WM_SIZE | WM_MOVE => {
                    tx.wake();
                }
                WM_DPICHANGED if l != 0 => {
                    let r = *(l as *const RECT);
                    SetWindowPos(
                        hwnd,
                        std::ptr::null_mut(),
                        r.left,
                        r.top,
                        r.right - r.left,
                        r.bottom - r.top,
                        SWP_NOACTIVATE | SWP_NOZORDER,
                    );
                    tx.wake();
                    return 0;
                }
                _ => {}
            }
        }
        DefWindowProcW(hwnd, msg, w, l)
    }
}
pub fn valid(r: [i32; 4]) -> bool {
    let [x, y, w, h] = r;
    let bar = RECT {
        left: x,
        top: y,
        right: x.saturating_add(w.clamp(80, 400)),
        bottom: y.saturating_add(32),
    };
    (300..=12000).contains(&w)
        && (240..=9000).contains(&h)
        && unsafe { !MonitorFromRect(&bar, MONITOR_DEFAULTTONULL).is_null() }
}
pub fn geometry(handle: HWND) -> Option<[i32; 4]> {
    unsafe {
        let mut r = RECT::default();
        if IsZoomed(handle) != 0 || IsIconic(handle) != 0 || GetWindowRect(handle, &mut r) == 0 {
            return None;
        }
        let dims = [r.left, r.top, r.right - r.left, r.bottom - r.top];
        valid(dims).then_some(dims)
    }
}
pub fn activate(handle: HWND) {
    if handle.is_null() {
        return;
    }
    unsafe {
        if IsIconic(handle) != 0 || IsWindowVisible(handle) == 0 {
            ShowWindow(handle, SW_RESTORE);
        }
        SetForegroundWindow(handle);
        windows::Win32::UI::Input::KeyboardAndMouse::SetFocus(Some(
            windows::Win32::Foundation::HWND(handle),
        ))
        .ok();
    }
}
pub struct Float(pub HWND);
impl Float {
    pub(super) fn create(
        tx: Dispatch,
        id: u32,
        label: &str,
        rect: Option<[i32; 4]>,
    ) -> Option<Self> {
        let [x, y, w, h] =
            rect.filter(|v| valid(*v))
                .unwrap_or([CW_USEDEFAULT, CW_USEDEFAULT, 1050, 760]);
        let null = std::ptr::null_mut();
        unsafe {
            let module = GetModuleHandleW(std::ptr::null());
            let class = wide("MatterFlow.ExpressHost");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(wnd),
                hInstance: module,
                hCursor: LoadCursorW(null, IDC_ARROW),
                lpszClassName: class.as_ptr(),
                ..Default::default()
            };
            if RegisterClassW(&wc) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
                return None;
            }
            let hwnd = CreateWindowExW(
                WS_EX_APPWINDOW,
                class.as_ptr(),
                wide(label).as_ptr(),
                WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
                x,
                y,
                w,
                h,
                null,
                null,
                module,
                null,
            );
            if hwnd.is_null() {
                return None;
            }
            WINDOWS.with_borrow_mut(|m| m.insert(hwnd as usize, (tx, id)));
            let icon = LoadIconW(module, 1usize as _);
            SendMessageW(hwnd, WM_SETICON, ICON_BIG as usize, icon as isize);
            Some(Self(hwnd))
        }
    }
    pub fn hide(&self) {
        unsafe {
            ShowWindow(self.0, SW_HIDE);
        }
    }
    pub fn show(&self, max: bool) {
        unsafe {
            ShowWindow(self.0, if max { SW_SHOWMAXIMIZED } else { SW_SHOWNORMAL });
        }
    }
}
impl Drop for Float {
    fn drop(&mut self) {
        WINDOWS.with_borrow_mut(|m| m.remove(&(self.0 as usize)));
        unsafe {
            DestroyWindow(self.0);
        }
    }
}
pub fn client(handle: HWND) -> windows::Win32::Foundation::RECT {
    let mut r = RECT::default();
    unsafe {
        GetClientRect(handle, &mut r);
    }
    windows::Win32::Foundation::RECT {
        left: 0,
        top: 0,
        right: r.right,
        bottom: r.bottom,
    }
}
pub fn question(parent: HWND, text: &str) -> bool {
    unsafe {
        MessageBoxW(
            parent,
            wide(text).as_ptr(),
            wide("MatterFlow  ·  eXpress").as_ptr(),
            MB_YESNO | MB_DEFBUTTON2 | MB_ICONQUESTION,
        ) == IDYES
    }
}
pub fn position(handle: HWND) -> Option<[i32; 4]> {
    let mut r = RECT::default();
    (unsafe { GetWindowRect(handle, &mut r) } != 0).then_some([r.left, r.top, r.right, r.bottom])
}
pub fn over_strip(root: HWND, h: i32) -> bool {
    unsafe {
        let mut p = POINT::default();
        !root.is_null()
            && IsWindowVisible(root) != 0
            && IsIconic(root) == 0
            && GetCursorPos(&mut p) != 0
            && ScreenToClient(root, &mut p) != 0
            && (0..client(root).right).contains(&p.x)
            && (0..h).contains(&p.y)
    }
}
pub fn drag(target: Option<HWND>) -> bool {
    unsafe {
        if windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(1) >= 0 {
            return false;
        }
        let mut p = POINT::default();
        if let Some(window) = target
            && GetCursorPos(&mut p) != 0
        {
            if IsZoomed(window) != 0 || IsIconic(window) != 0 {
                ShowWindow(window, SW_RESTORE);
            }
            SetWindowPos(
                window,
                std::ptr::null_mut(),
                p.x - 110,
                p.y - 16,
                0,
                0,
                SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER,
            );
        }
        true
    }
}
#[cfg(feature = "lab")]
pub fn native_host() -> Option<HWND> {
    account_host("Mattermost  ·  MatterFlow")
}
pub fn account_host(title: &str) -> Option<HWND> {
    unsafe {
        let h = FindWindowW(std::ptr::null(), wide(title).as_ptr());
        let mut pid = 0;
        GetWindowThreadProcessId(h, &mut pid);
        (pid == std::process::id()).then_some(h)
    }
}
#[cfg(feature = "lab")]
#[allow(dead_code)]
pub fn test_mm() -> Option<HWND> {
    native_host()
}
