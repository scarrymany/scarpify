//! Thumbnail toolbar on the Windows taskbar preview: previous, play/pause, next.
//!
//! `TaskbarButtonCreated` is sent when the taskbar button appears, which is
//! before this handler is attached, and Windows drops it unless the window
//! allows the message through. Waiting for that message alone therefore never
//! calls `ThumbBarAddButtons`. After the window is shown, the buttons are
//! added on the top-level HWND at 500 ms, 1 s and 2 s until the call returns
//! `S_OK`. The same message is still handled so a restarted Explorer gets the
//! buttons again. COM runs on the UI thread, and no lock is held across a COM
//! call. A failure leaves the window without buttons and never stops playback.

use crate::audio::engine::PlayerEvent;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};
use windows::core::{BOOL, GUID, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateBitmap, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC,
    ReleaseDC, SelectObject, SetPixel,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::Diagnostics::Debug::OutputDebugStringW;
use windows::Win32::UI::Shell::{
    DefSubclassProc, ITaskbarList3, SetWindowSubclass, THBF_ENABLED, THBN_CLICKED, THB_FLAGS,
    THB_ICON, THUMBBUTTON,
};
use windows::Win32::UI::WindowsAndMessaging::{
    ChangeWindowMessageFilterEx, CreateIconIndirect, GetAncestor, PostMessageW,
    RegisterWindowMessageW, GA_ROOT, HICON, ICONINFO, MSGFLT_ALLOW, WM_APP, WM_COMMAND,
};

const TASKBAR_BUTTON_CREATED: [u16; 21] = [
    b'T' as u16,
    b'a' as u16,
    b's' as u16,
    b'k' as u16,
    b'b' as u16,
    b'a' as u16,
    b'r' as u16,
    b'B' as u16,
    b'u' as u16,
    b't' as u16,
    b't' as u16,
    b'o' as u16,
    b'n' as u16,
    b'C' as u16,
    b'r' as u16,
    b'e' as u16,
    b'a' as u16,
    b't' as u16,
    b'e' as u16,
    b'd' as u16,
    0,
];

const PREV: u32 = 1;
const TOGGLE: u32 = 2;
const NEXT: u32 = 3;
const INSTALL: u32 = WM_APP + 1;
const TASKBAR_LIST: GUID = GUID::from_u128(0x56FDF344_FD6D_11d0_958A_006097C9A090);
const PLAY_UNKNOWN: u8 = 0;
const PLAY_PLAYING: u8 = 1;
const PLAY_PAUSED: u8 = 2;
const RETRY_AT: [Duration; 3] = [
    Duration::from_millis(500),
    Duration::from_millis(1_000),
    Duration::from_millis(2_000),
];

struct Thumb {
    taskbar: ITaskbarList3,
    hwnd: HWND,
}

// COM pointers are not marked Send. The object is created on the UI thread and
// every later call is dispatched there; the marker only lets the handle sit in a mutex.
unsafe impl Send for Thumb {}

static THUMB: Mutex<Option<Thumb>> = Mutex::new(None);
static APP: Mutex<Option<AppHandle>> = Mutex::new(None);
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);
static ADDED: AtomicBool = AtomicBool::new(false);
static BUSY: AtomicBool = AtomicBool::new(false);
static FORCE_PENDING: AtomicBool = AtomicBool::new(false);
static RETRIES: AtomicBool = AtomicBool::new(false);
static HOOKED: Mutex<Vec<usize>> = Mutex::new(Vec::new());
static PLAY_STATE: AtomicU8 = AtomicU8::new(PLAY_UNKNOWN);

pub fn attach(app: &AppHandle) {
    {
        let mut slot = APP.lock().unwrap();
        if slot.is_some() {
            return;
        }
        *slot = Some(app.clone());
    }
    let created = unsafe { RegisterWindowMessageW(PCWSTR(TASKBAR_BUTTON_CREATED.as_ptr())) };
    if created == 0 {
        log_result(
            "RegisterWindowMessageW",
            Err(windows::core::Error::from_thread()),
        );
    } else {
        TASKBAR_CREATED.store(created, Ordering::Relaxed);
        log_hr("RegisterWindowMessageW", 0);
    }
    if let Some(targets) = window_targets() {
        for hwnd in targets {
            ensure_hook(hwnd);
        }
    } else {
        log_line("main window HWND is not ready");
    }
    schedule_retries(app.clone());
}

fn schedule_retries(app: AppHandle) {
    if RETRIES.swap(true, Ordering::AcqRel) {
        return;
    }
    std::thread::Builder::new()
        .name("thumbbar-retry".into())
        .spawn(move || {
            let mut elapsed = Duration::ZERO;
            for mark in RETRY_AT {
                std::thread::sleep(mark.saturating_sub(elapsed));
                elapsed = mark;
                let app = app.clone();
                let queued = app.run_on_main_thread(move || try_install(false));
                if let Err(err) = queued {
                    log_line(&format!("run_on_main_thread failed: {err}"));
                }
            }
            RETRIES.store(false, Ordering::Release);
        })
        .map(|_| ())
        .unwrap_or_else(|_| RETRIES.store(false, Ordering::Release));
}

/// `force` is set when Explorer (re)created the taskbar button. The call is
/// always made on the UI thread: timers arrive through `run_on_main_thread`,
/// and `TaskbarButtonCreated` only posts `INSTALL` so this does not run inside
/// that handler.
fn try_install(force: bool) {
    if BUSY.swap(true, Ordering::AcqRel) {
        if force {
            FORCE_PENDING.store(true, Ordering::Release);
        }
        return;
    }
    let mut force = force;
    let mut retry = false;
    loop {
        if FORCE_PENDING.swap(false, Ordering::AcqRel) {
            force = true;
        }
        if let Err(again) = install_once(force) {
            retry = retry || again;
        }
        force = false;
        if !FORCE_PENDING.load(Ordering::Acquire) {
            break;
        }
    }
    BUSY.store(false, Ordering::Release);
    if retry {
        if let Some(app) = APP.lock().unwrap().clone() {
            schedule_retries(app);
        }
    }
}

fn install_once(force: bool) -> Result<(), bool> {
    if !force && ADDED.load(Ordering::Acquire) {
        return Ok(());
    }
    let Some(targets) = window_targets() else {
        log_line("no top-level HWND yet");
        return Err(force);
    };
    for hwnd in targets {
        ensure_hook(hwnd);
    }
    let mut saw_error = false;
    let primary = targets[0];
    for (index, hwnd) in targets.into_iter().enumerate() {
        if index == 1 && hwnd == primary {
            continue;
        }
        log_line(&format!("ThumbBarAddButtons on HWND {:X}", hwnd.0 as usize));
        let playing = PLAY_STATE.load(Ordering::Relaxed) == PLAY_PLAYING;
        let icons = [
            glyph(Glyph::Previous),
            glyph(if playing { Glyph::Pause } else { Glyph::Play }),
            glyph(Glyph::Next),
        ];
        if icons.iter().any(HICON::is_invalid) {
            log_line("icon creation failed");
            return Err(force);
        }
        let buttons = [
            button(PREV, icons[0]),
            button(TOGGLE, icons[1]),
            button(NEXT, icons[2]),
        ];
        match unsafe { add_buttons(hwnd, &buttons) } {
            Ok(taskbar) => {
                {
                    let mut guard = THUMB.lock().unwrap();
                    *guard = Some(Thumb { taskbar, hwnd });
                }
                ADDED.store(true, Ordering::Release);
                apply_known_toggle();
                return Ok(());
            }
            Err(_) => saw_error = true,
        }
    }
    if !saw_error {
        return Err(force);
    }
    let have = THUMB.lock().unwrap().is_some();
    if have && !force {
        // A startup retry lost the race with an add that already succeeded.
        ADDED.store(true, Ordering::Release);
        Ok(())
    } else {
        if force {
            ADDED.store(false, Ordering::Release);
        }
        Err(force)
    }
}

unsafe fn add_buttons(hwnd: HWND, buttons: &[THUMBBUTTON]) -> windows::core::Result<ITaskbarList3> {
    // S_FALSE means this thread is already an STA. RPC_E_CHANGED_MODE is logged
    // and ignored: WebView2 initializes the UI thread, and a failed init must not hang startup.
    // Returns S_OK, S_FALSE when the thread is already an STA, or a failure such
    // as RPC_E_CHANGED_MODE. WebView2 initializes this thread, so a failure is logged and ignored.
    let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    log_hr("CoInitializeEx", init.0);
    let taskbar: ITaskbarList3 = match CoCreateInstance(&TASKBAR_LIST, None, CLSCTX_INPROC_SERVER) {
        Ok(taskbar) => taskbar,
        Err(err) => {
            log_hr("CoCreateInstance", err.code().0);
            return Err(err);
        }
    };
    match taskbar.HrInit() {
        Ok(()) => log_hr("HrInit", 0),
        Err(err) => {
            log_hr("HrInit", err.code().0);
            return Err(err);
        }
    }
    match taskbar.ThumbBarAddButtons(hwnd, buttons) {
        Ok(()) => {
            log_hr("ThumbBarAddButtons", 0);
            Ok(taskbar)
        }
        Err(err) => {
            log_hr("ThumbBarAddButtons", err.code().0);
            Err(err)
        }
    }
}

fn apply_known_toggle() {
    match PLAY_STATE.load(Ordering::Relaxed) {
        PLAY_PLAYING => update_toggle(true),
        PLAY_PAUSED => update_toggle(false),
        _ => {}
    }
}

fn update_toggle(playing: bool) {
    let snapshot = {
        let guard = THUMB.lock().unwrap();
        guard
            .as_ref()
            .map(|thumb| (thumb.taskbar.clone(), thumb.hwnd))
    };
    let Some((taskbar, hwnd)) = snapshot else {
        return;
    };
    let icon = glyph(if playing { Glyph::Pause } else { Glyph::Play });
    if icon.is_invalid() {
        return;
    }
    let buttons = [button(TOGGLE, icon)];
    let updated = unsafe { taskbar.ThumbBarUpdateButtons(hwnd, &buttons) };
    match updated {
        Ok(()) => log_hr("ThumbBarUpdateButtons", 0),
        Err(err) => log_hr("ThumbBarUpdateButtons", err.code().0),
    }
}

pub fn on_player_event(event: &PlayerEvent) {
    let playing = matches!(event, PlayerEvent::Playing { .. });
    let paused = matches!(
        event,
        PlayerEvent::Paused { .. }
            | PlayerEvent::Ended
            | PlayerEvent::Stopped
            | PlayerEvent::Error { .. }
    );
    if !playing && !paused {
        return;
    }
    PLAY_STATE.store(
        if playing { PLAY_PLAYING } else { PLAY_PAUSED },
        Ordering::Relaxed,
    );
    let Some(app) = APP.lock().unwrap().clone() else {
        return;
    };
    let _ = app.run_on_main_thread(move || update_toggle(playing));
}

/// Top-level window first, then Tauri's own HWND when that is a child.
fn window_targets() -> Option<[HWND; 2]> {
    let app = APP.lock().unwrap().clone()?;
    let window = app.get_webview_window("main")?;
    let native = window.hwnd().ok()?;
    let top = top_level(native);
    if top != native {
        log_line(&format!(
            "window HWND {:X} is not top-level, also trying {:X}",
            native.0 as usize, top.0 as usize
        ));
        Some([top, native])
    } else {
        Some([top, top])
    }
}

fn top_level(hwnd: HWND) -> HWND {
    let root = unsafe { GetAncestor(hwnd, GA_ROOT) };
    if root.is_invalid() {
        hwnd
    } else {
        root
    }
}

fn ensure_hook(hwnd: HWND) {
    let key = hwnd.0 as usize;
    if key == 0 || HOOKED.lock().unwrap().contains(&key) {
        return;
    }
    let created = TASKBAR_CREATED.load(Ordering::Relaxed);
    if created != 0 {
        match unsafe { ChangeWindowMessageFilterEx(hwnd, created, MSGFLT_ALLOW, None) } {
            Ok(()) => log_hr("ChangeWindowMessageFilterEx", 0),
            Err(err) => log_hr("ChangeWindowMessageFilterEx", err.code().0),
        }
    }
    let installed = unsafe { SetWindowSubclass(hwnd, Some(subclass), 1, 0) };
    log_result("SetWindowSubclass", installed.ok().map(|_| ()));
    if installed.as_bool() {
        HOOKED.lock().unwrap().push(key);
        log_line(&format!("subclassed HWND {key:X}"));
    }
}

unsafe extern "system" fn subclass(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    let created = TASKBAR_CREATED.load(Ordering::Relaxed);
    if created != 0 && msg == created {
        // Explorer is waiting for this procedure to return. Adding the buttons
        // here deadlocks, so the add is posted and runs on a later turn.
        log_line("TaskbarButtonCreated");
        ADDED.store(false, Ordering::Release);
        let _ = PostMessageW(Some(hwnd), INSTALL, WPARAM(1), LPARAM(0));
        return DefSubclassProc(hwnd, msg, wparam, lparam);
    }
    if msg == INSTALL {
        try_install(wparam.0 != 0);
        return DefSubclassProc(hwnd, msg, wparam, lparam);
    }
    if msg == WM_COMMAND && ((wparam.0 >> 16) as u32) == THBN_CLICKED {
        let action = match (wparam.0 & 0xffff) as u32 {
            PREV => Some("previous"),
            TOGGLE => Some("toggle"),
            NEXT => Some("next"),
            _ => None,
        };
        if let Some(action) = action {
            let app = APP.lock().unwrap().clone();
            if let Some(app) = app {
                let _ = app.emit("thumbbar", action);
            }
        }
    }
    DefSubclassProc(hwnd, msg, wparam, lparam)
}

fn button(id: u32, icon: HICON) -> THUMBBUTTON {
    THUMBBUTTON {
        dwMask: THB_ICON | THB_FLAGS,
        iId: id,
        hIcon: icon,
        dwFlags: THBF_ENABLED,
        ..Default::default()
    }
}

fn log_result(op: &str, result: windows::core::Result<()>) {
    match result {
        Ok(()) => log_hr(op, 0),
        Err(err) => log_hr(op, err.code().0),
    }
}

fn log_hr(op: &str, code: i32) {
    log_line(&format!("{op} HRESULT=0x{code:08X}"));
}

fn log_line(message: &str) {
    let line = format!("scarpify thumbbar: {message}\n");
    eprintln!("{line}");
    let wide: Vec<u16> = line.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe { OutputDebugStringW(PCWSTR(wide.as_ptr())) };
}

#[derive(Clone, Copy)]
enum Glyph {
    Previous,
    Play,
    Pause,
    Next,
}

fn glyph(kind: Glyph) -> HICON {
    unsafe {
        let screen = GetDC(None);
        let color_dc = CreateCompatibleDC(Some(screen));
        let mask_dc = CreateCompatibleDC(Some(screen));
        let color = CreateCompatibleBitmap(screen, 16, 16);
        let bits: Option<*const core::ffi::c_void> = None;
        let mask = CreateBitmap(16, 16, 1, 1, bits);
        let old_color = SelectObject(color_dc, color.into());
        let old_mask = SelectObject(mask_dc, mask.into());
        let white = COLORREF(0x00FFFFFF);
        let black = COLORREF(0);
        for y in 0..16 {
            for x in 0..16 {
                let on = lit(kind, x, y);
                SetPixel(color_dc, x, y, if on { white } else { black });
                SetPixel(mask_dc, x, y, if on { black } else { white });
            }
        }
        SelectObject(color_dc, old_color);
        SelectObject(mask_dc, old_mask);
        let info = ICONINFO {
            fIcon: BOOL(1),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask,
            hbmColor: color,
        };
        let icon = match CreateIconIndirect(&info) {
            Ok(icon) => icon,
            Err(err) => {
                log_hr("CreateIconIndirect", err.code().0);
                HICON::default()
            }
        };
        let _ = DeleteObject(color.into());
        let _ = DeleteObject(mask.into());
        let _ = DeleteDC(color_dc);
        let _ = DeleteDC(mask_dc);
        ReleaseDC(None, screen);
        icon
    }
}

fn lit(kind: Glyph, x: i32, y: i32) -> bool {
    let body = (3..=12).contains(&y);
    if !body {
        return false;
    }
    match kind {
        Glyph::Play => {
            let reach = 12 - (y - 7).unsigned_abs() as i32;
            (5..=reach).contains(&x)
        }
        Glyph::Pause => (4..=6).contains(&x) || (9..=11).contains(&x),
        Glyph::Previous => {
            x == 3 || {
                let reach = 5 + (y - 7).unsigned_abs() as i32;
                (5..=11).contains(&x) && x <= reach.max(8)
            }
        }
        Glyph::Next => {
            x == 12 || {
                let reach = 10 - (y - 7).unsigned_abs() as i32;
                (4..=10).contains(&x) && x >= reach.min(7)
            }
        }
    }
}
