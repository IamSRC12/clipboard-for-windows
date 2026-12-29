//! Permanent Win+V low-level keyboard hook interceptor (`WH_KEYBOARD_LL`).
//!
//! Runs on a dedicated OS thread with its own Win32 message loop and dispatches
//! trigger callbacks asynchronously on a separate worker thread so the hook
//! procedure always returns well below Windows' `LowLevelHooksTimeout`.
//!
//! IMPORTANT: Always checks live OS key state via `GetAsyncKeyState(VK_LWIN/VK_RWIN)`
//! instead of cached Win booleans that can stick `true` when `WM_KEYUP` is dropped
//! across elevated (UIPI) windows or focus transitions.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{SystemTime, UNIX_EPOCH};

use once_cell::sync::Lazy;
use windows::Win32::Foundation::{HINSTANCE, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS,
    KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_CONTROL, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MENU,
    VK_RCONTROL, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT, VK_V,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetMessageW, PeekMessageW, PostThreadMessageW,
    SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx, HC_ACTION, HHOOK, KBDLLHOOKSTRUCT,
    LLKHF_INJECTED, MSG, PM_NOREMOVE, WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP, WM_QUIT, WM_SYSKEYDOWN,
    WM_SYSKEYUP,
};

/// Sentinel `dwExtraInfo` tag ("WINV") placed on our dummy key events so the
/// hook immediately recognizes and ignores its own injections.
const SELF_EXTRA_INFO: usize = 0x5749_4E56;

/// Unassigned virtual key code used to suppress Start Menu activation when
/// releasing the Windows key after intercepting `Win+V`.
const DUMMY_VK: u16 = 0xFF;

static HOOK_ENABLED: AtomicBool = AtomicBool::new(true);
static HOOK_ACTIVE: AtomicBool = AtomicBool::new(false);
static HOOK_HANDLE: AtomicIsize = AtomicIsize::new(0);

static SUPPRESS_WIN_RELEASE: AtomicBool = AtomicBool::new(false);
static WINV_SWALLOWED_V: AtomicBool = AtomicBool::new(false);
static LAST_WINV_DOWN_MS: AtomicU64 = AtomicU64::new(0);
static LAST_V_TRIGGER_MS: AtomicU64 = AtomicU64::new(0);

/// Ignore OS key-repeat while holding Win+V; always allow a fresh press after this window.
const REPEAT_SUPPRESS_MS: u64 = 240;
/// Auto-expire swallowed-V keyup guard if Windows dropped WM_KEYUP across focus changes.
const SWALLOW_EXPIRE_MS: u64 = 450;

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Non-blocking channel sender used by the hook proc to notify the dispatcher thread.
static DISPATCH_TX: Lazy<Mutex<Option<SyncSender<()>>>> = Lazy::new(|| Mutex::new(None));

/// Handle controlling the lifetime of the installed `Win+V` keyboard hook.
pub struct WinVHookHandle {
    thread_id: Arc<AtomicU32>,
    hook_thread: Mutex<Option<JoinHandle<()>>>,
    dispatch_thread: Mutex<Option<JoinHandle<()>>>,
    stopped: AtomicBool,
}

impl WinVHookHandle {
    /// Gracefully stops the keyboard hook and joins its OS threads.
    pub fn stop(&self) {
        if self.stopped.swap(true, Ordering::SeqCst) {
            return;
        }

        let tid = self.thread_id.load(Ordering::SeqCst);
        if tid != 0 {
            unsafe {
                let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }

        if let Ok(mut guard) = DISPATCH_TX.lock() {
            *guard = None;
        }

        if let Ok(mut guard) = self.hook_thread.lock() {
            if let Some(handle) = guard.take() {
                if handle.thread().id() != thread::current().id() {
                    let _ = handle.join();
                }
            }
        }

        if let Ok(mut guard) = self.dispatch_thread.lock() {
            if let Some(handle) = guard.take() {
                if handle.thread().id() != thread::current().id() {
                    let _ = handle.join();
                }
            }
        }

        HOOK_ACTIVE.store(false, Ordering::SeqCst);
        reset_key_state();
    }
}

impl Drop for WinVHookHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Enables or pauses `Win+V` interception without uninstalling the hook.
pub fn set_hook_enabled(enabled: bool) {
    HOOK_ENABLED.store(enabled, Ordering::SeqCst);
    if !enabled {
        reset_key_state();
    }
}

/// Returns whether `Win+V` interception is currently enabled.
pub fn is_hook_enabled() -> bool {
    HOOK_ENABLED.load(Ordering::SeqCst)
}

/// Returns whether the low-level `WH_KEYBOARD_LL` hook is currently installed and running.
pub fn is_hook_active() -> bool {
    HOOK_ACTIVE.load(Ordering::SeqCst)
}

/// Clears transient chord state when the popup is hidden/closed.
pub fn clear_transient_state() {
    reset_key_state();
}

/// Installs a permanent global `WH_KEYBOARD_LL` hook on a dedicated OS thread
/// that intercepts pure `Win+V` (without `Ctrl`, `Alt`, or `Shift`), suppresses
/// Windows Start Menu activation, and invokes `on_trigger` asynchronously.
pub fn start_winv_hook<F>(on_trigger: F) -> Result<WinVHookHandle, String>
where
    F: Fn() + Send + Sync + 'static,
{
    if HOOK_ACTIVE.load(Ordering::SeqCst) {
        return Err("Win+V keyboard hook is already active".to_string());
    }

    reset_key_state();

    let callback: Arc<dyn Fn() + Send + Sync> = Arc::new(on_trigger);
    let (dispatch_tx, dispatch_rx) = mpsc::sync_channel::<()>(4);

    {
        let mut guard = DISPATCH_TX
            .lock()
            .map_err(|_| "Failed to lock Win+V dispatcher channel".to_string())?;
        *guard = Some(dispatch_tx);
    }

    let dispatch_handle = thread::Builder::new()
        .name("winv-hook-dispatch".to_string())
        .spawn(move || {
            while dispatch_rx.recv().is_ok() {
                let cb = Arc::clone(&callback);
                let _ = catch_unwind(AssertUnwindSafe(move || {
                    cb();
                }));
            }
        })
        .map_err(|e| {
            clear_dispatch_tx();
            format!("Failed to spawn Win+V dispatcher thread: {e}")
        })?;

    let thread_id = Arc::new(AtomicU32::new(0));
    let thread_id_for_worker = Arc::clone(&thread_id);
    let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<u32, String>>(1);

    let hook_handle = match thread::Builder::new()
        .name("winv-keyboard-hook".to_string())
        .spawn(move || run_hook_thread(thread_id_for_worker, ready_tx))
    {
        Ok(h) => h,
        Err(e) => {
            clear_dispatch_tx();
            let _ = dispatch_handle.join();
            return Err(format!("Failed to spawn Win+V hook thread: {e}"));
        }
    };

    match ready_rx.recv() {
        Ok(Ok(tid)) => {
            thread_id.store(tid, Ordering::SeqCst);
            Ok(WinVHookHandle {
                thread_id,
                hook_thread: Mutex::new(Some(hook_handle)),
                dispatch_thread: Mutex::new(Some(dispatch_handle)),
                stopped: AtomicBool::new(false),
            })
        }
        Ok(Err(err)) => {
            clear_dispatch_tx();
            let _ = hook_handle.join();
            let _ = dispatch_handle.join();
            Err(err)
        }
        Err(_) => {
            clear_dispatch_tx();
            let _ = hook_handle.join();
            let _ = dispatch_handle.join();
            Err("Win+V hook thread exited unexpectedly before initialization".to_string())
        }
    }
}

fn run_hook_thread(thread_id: Arc<AtomicU32>, ready_tx: SyncSender<Result<u32, String>>) {
    unsafe {
        let mut msg = MSG::default();
        let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);

        let tid = GetCurrentThreadId();
        thread_id.store(tid, Ordering::SeqCst);

        let hinstance = match GetModuleHandleW(None) {
            Ok(hmod) => HINSTANCE(hmod.0),
            Err(err) => {
                let _ = ready_tx.send(Err(format!("GetModuleHandleW failed: {err}")));
                return;
            }
        };

        let hook =
            match SetWindowsHookExW(WH_KEYBOARD_LL, Some(low_level_keyboard_proc), hinstance, 0) {
                Ok(h) => h,
                Err(err) => {
                    let _ = ready_tx.send(Err(format!(
                        "SetWindowsHookExW(WH_KEYBOARD_LL) failed: {err}"
                    )));
                    return;
                }
            };

        HOOK_HANDLE.store(hook.0 as isize, Ordering::SeqCst);
        HOOK_ACTIVE.store(true, Ordering::SeqCst);

        let _ = ready_tx.send(Ok(tid));

        loop {
            let ret = GetMessageW(&mut msg, None, 0, 0).0;
            if ret <= 0 {
                break;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        HOOK_ACTIVE.store(false, Ordering::SeqCst);
        HOOK_HANDLE.store(0, Ordering::SeqCst);
        reset_key_state();

        let _ = UnhookWindowsHookEx(hook);
    }
}

unsafe extern "system" fn low_level_keyboard_proc(
    n_code: i32,
    w_param: WPARAM,
    l_param: LPARAM,
) -> LRESULT {
    let raw_hook = HOOK_HANDLE.load(Ordering::Acquire);
    let hhk = HHOOK(raw_hook as *mut _);

    if n_code != HC_ACTION as i32 || l_param.0 == 0 {
        return CallNextHookEx(hhk, n_code, w_param, l_param);
    }

    let kb = &*(l_param.0 as *const KBDLLHOOKSTRUCT);

    // Ignore injected events (including our own 0xFF Start Menu suppressor and Ctrl+V paste).
    if (kb.flags.0 & LLKHF_INJECTED.0) != 0
        || kb.dwExtraInfo == SELF_EXTRA_INFO
        || kb.vkCode == DUMMY_VK as u32
    {
        return CallNextHookEx(hhk, n_code, w_param, l_param);
    }

    let msg = w_param.0 as u32;
    let is_keydown = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
    let is_keyup = msg == WM_KEYUP || msg == WM_SYSKEYUP;
    let vk = kb.vkCode as u16;

    // On any Win key press or release, reset stale V-repeat state.
    // On Win key release after a Win+V chord, inject dummy 0xFF to suppress Start Menu.
    if vk == VK_LWIN.0 || vk == VK_RWIN.0 {
        WINV_SWALLOWED_V.store(false, Ordering::SeqCst);
        if is_keyup {
            let other_win_down = if vk == VK_LWIN.0 {
                is_vk_down(VK_RWIN)
            } else {
                is_vk_down(VK_LWIN)
            };
            if !other_win_down && SUPPRESS_WIN_RELEASE.swap(false, Ordering::SeqCst) {
                send_dummy_mask_key();
            }
        }
        return CallNextHookEx(hhk, n_code, w_param, l_param);
    }

    if vk == VK_V.0 {
        let now = now_ms();
        if is_keyup {
            let last = LAST_WINV_DOWN_MS.load(Ordering::SeqCst);
            let swallowed = WINV_SWALLOWED_V.swap(false, Ordering::SeqCst);
            if swallowed && now.saturating_sub(last) < 2000 {
                return LRESULT(1);
            }
            return CallNextHookEx(hhk, n_code, w_param, l_param);
        }

        if is_keydown {
            // Query live OS key state directly — NEVER rely on cached Win booleans
            // that can stick `true` if a WM_KEYUP was missed across elevated windows.
            let win_down = is_vk_down(VK_LWIN) || is_vk_down(VK_RWIN);
            if !win_down {
                WINV_SWALLOWED_V.store(false, Ordering::SeqCst);
                SUPPRESS_WIN_RELEASE.store(false, Ordering::SeqCst);
                return CallNextHookEx(hhk, n_code, w_param, l_param);
            }

            let ctrl_down =
                is_vk_down(VK_CONTROL) || is_vk_down(VK_LCONTROL) || is_vk_down(VK_RCONTROL);
            let alt_down = is_vk_down(VK_MENU) || is_vk_down(VK_LMENU) || is_vk_down(VK_RMENU);
            let shift_down = is_vk_down(VK_SHIFT) || is_vk_down(VK_LSHIFT) || is_vk_down(VK_RSHIFT);

            if !ctrl_down && !alt_down && !shift_down {
                let last_down = LAST_WINV_DOWN_MS.load(Ordering::SeqCst);
                let last_trigger = LAST_V_TRIGGER_MS.load(Ordering::SeqCst);

                // Auto-expire stale swallowed flag if a previous V keyup was dropped on focus change.
                if WINV_SWALLOWED_V.load(Ordering::SeqCst) {
                    if now.saturating_sub(last_down) < SWALLOW_EXPIRE_MS {
                        return LRESULT(1);
                    }
                    WINV_SWALLOWED_V.store(false, Ordering::SeqCst);
                }

                // Short debounce to suppress OS auto-repeat while still letting a 2nd Win+V close immediately.
                if now.saturating_sub(last_trigger) < REPEAT_SUPPRESS_MS {
                    return LRESULT(1);
                }

                if HOOK_ENABLED.load(Ordering::SeqCst) {
                    LAST_WINV_DOWN_MS.store(now, Ordering::SeqCst);
                    LAST_V_TRIGGER_MS.store(now, Ordering::SeqCst);
                    SUPPRESS_WIN_RELEASE.store(true, Ordering::SeqCst);
                    WINV_SWALLOWED_V.store(true, Ordering::SeqCst);

                    send_dummy_mask_key();
                    trigger_async();
                    return LRESULT(1);
                }
            }
        }
    }

    CallNextHookEx(hhk, n_code, w_param, l_param)
}

#[inline]
unsafe fn is_vk_down(vk: VIRTUAL_KEY) -> bool {
    (GetAsyncKeyState(vk.0 as i32) as u16 & 0x8000) != 0
}

unsafe fn send_dummy_mask_key() {
    let inputs = [
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(DUMMY_VK),
                    wScan: 0,
                    dwFlags: KEYBD_EVENT_FLAGS(0),
                    time: 0,
                    dwExtraInfo: SELF_EXTRA_INFO,
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(DUMMY_VK),
                    wScan: 0,
                    dwFlags: KEYEVENTF_KEYUP,
                    time: 0,
                    dwExtraInfo: SELF_EXTRA_INFO,
                },
            },
        },
    ];

    let _ = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
}

#[inline]
fn trigger_async() {
    if let Ok(guard) = DISPATCH_TX.try_lock() {
        if let Some(tx) = guard.as_ref() {
            let _ = tx.try_send(());
        }
    }
}

fn clear_dispatch_tx() {
    if let Ok(mut guard) = DISPATCH_TX.lock() {
        *guard = None;
    }
}

fn reset_key_state() {
    SUPPRESS_WIN_RELEASE.store(false, Ordering::SeqCst);
    WINV_SWALLOWED_V.store(false, Ordering::SeqCst);
    LAST_WINV_DOWN_MS.store(0, Ordering::SeqCst);
}
