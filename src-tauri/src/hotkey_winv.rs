//! Permanent Win+V low-level keyboard hook interceptor (`WH_KEYBOARD_LL`).
//!
//! Runs on a dedicated OS thread with its own Win32 message loop and dispatches
//! trigger callbacks asynchronously on a separate worker thread so the hook
//! procedure always returns well below Windows' `LowLevelHooksTimeout`.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::sync::mpsc::{self, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use once_cell::sync::Lazy;
use windows::Win32::Foundation::{HINSTANCE, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS,
    KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_CONTROL, VK_LCONTROL, VK_LMENU, VK_LWIN, VK_MENU,
    VK_RCONTROL, VK_RMENU, VK_RWIN, VK_V,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetMessageW, PeekMessageW, PostThreadMessageW,
    SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx, HC_ACTION, HHOOK, KBDLLHOOKSTRUCT,
    LLKHF_INJECTED, MSG, PM_NOREMOVE, WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP, WM_QUIT,
    WM_SYSKEYDOWN, WM_SYSKEYUP,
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

static LWIN_DOWN: AtomicBool = AtomicBool::new(false);
static RWIN_DOWN: AtomicBool = AtomicBool::new(false);
static SUPPRESS_WIN_RELEASE: AtomicBool = AtomicBool::new(false);
static WINV_SWALLOWED_V: AtomicBool = AtomicBool::new(false);

/// Non-blocking channel sender used by the hook proc to notify the dispatcher thread.
/// Only locked briefly during start/stop; the hook proc uses `try_lock()` so it never blocks.
static DISPATCH_TX: Lazy<Mutex<Option<SyncSender<()>>>> = Lazy::new(|| Mutex::new(None));

/// Handle controlling the lifetime of the installed `Win+V` keyboard hook.
///
/// Dropping this handle automatically posts `WM_QUIT` to the hook thread,
/// unhooks `WH_KEYBOARD_LL`, and joins both worker threads.
pub struct WinVHookHandle {
    thread_id: Arc<AtomicU32>,
    hook_thread: Mutex<Option<JoinHandle<()>>>,
    dispatch_thread: Mutex<Option<JoinHandle<()>>>,
    stopped: AtomicBool,
}

impl WinVHookHandle {
    /// Gracefully stops the keyboard hook and joins its OS threads.
    ///
    /// Safe to call multiple times (idempotent).
    pub fn stop(&self) {
        if self.stopped.swap(true, Ordering::SeqCst) {
            return;
        }

        let tid = self.thread_id.load(Ordering::SeqCst);
        if tid != 0 {
            // SAFETY: `tid` belongs to our hook message-loop thread, which creates
            // its queue before publishing `tid`. Ignoring the error handles the
            // case where the thread has already exited.
            unsafe {
                let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }

        // Closing the sender wakes and terminates the dispatcher thread.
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
}

/// Returns whether `Win+V` interception is currently enabled.
pub fn is_hook_enabled() -> bool {
    HOOK_ENABLED.load(Ordering::SeqCst)
}

/// Returns whether the low-level `WH_KEYBOARD_LL` hook is currently installed and running.
pub fn is_hook_active() -> bool {
    HOOK_ACTIVE.load(Ordering::SeqCst)
}

/// Installs a permanent global `WH_KEYBOARD_LL` hook on a dedicated OS thread
/// that intercepts `Win+V` (without `Ctrl` or `Alt`), suppresses the Windows
/// Start Menu activation, and invokes `on_trigger` asynchronously.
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
    // SAFETY: All Win32 calls execute on this dedicated hook thread with valid arguments.
    unsafe {
        let mut msg = MSG::default();
        // Force creation of this thread's message queue before signaling readiness
        // so an immediate `PostThreadMessageW(WM_QUIT)` cannot race and get dropped.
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

        let hook = match SetWindowsHookExW(WH_KEYBOARD_LL, Some(low_level_keyboard_proc), hinstance, 0)
        {
            Ok(h) => h,
            Err(err) => {
                let _ = ready_tx.send(Err(format!("SetWindowsHookExW(WH_KEYBOARD_LL) failed: {err}")));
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

    // SAFETY: Windows guarantees `l_param` points to a valid `KBDLLHOOKSTRUCT`
    // when `n_code == HC_ACTION` and `l_param != 0`.
    let kb = &*(l_param.0 as *const KBDLLHOOKSTRUCT);

    // Ignore injected events (including our own 0xFF Start Menu suppressor).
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

    if vk == VK_LWIN.0 {
        if is_keydown {
            LWIN_DOWN.store(true, Ordering::SeqCst);
        } else if is_keyup {
            LWIN_DOWN.store(false, Ordering::SeqCst);
            if !RWIN_DOWN.load(Ordering::SeqCst)
                && SUPPRESS_WIN_RELEASE.swap(false, Ordering::SeqCst)
            {
                send_dummy_mask_key();
            }
        }
        // Always let Win key events pass through so Windows never sees a stuck Win key.
        return CallNextHookEx(hhk, n_code, w_param, l_param);
    }

    if vk == VK_RWIN.0 {
        if is_keydown {
            RWIN_DOWN.store(true, Ordering::SeqCst);
        } else if is_keyup {
            RWIN_DOWN.store(false, Ordering::SeqCst);
            if !LWIN_DOWN.load(Ordering::SeqCst)
                && SUPPRESS_WIN_RELEASE.swap(false, Ordering::SeqCst)
            {
                send_dummy_mask_key();
            }
        }
        return CallNextHookEx(hhk, n_code, w_param, l_param);
    }

    if vk == VK_V.0 {
        if is_keyup {
            if WINV_SWALLOWED_V.swap(false, Ordering::SeqCst) {
                return LRESULT(1);
            }
            return CallNextHookEx(hhk, n_code, w_param, l_param);
        }

        if is_keydown {
            let win_down = LWIN_DOWN.load(Ordering::SeqCst)
                || RWIN_DOWN.load(Ordering::SeqCst)
                || is_vk_down(VK_LWIN)
                || is_vk_down(VK_RWIN);
            let ctrl_down =
                is_vk_down(VK_CONTROL) || is_vk_down(VK_LCONTROL) || is_vk_down(VK_RCONTROL);
            let alt_down = is_vk_down(VK_MENU) || is_vk_down(VK_LMENU) || is_vk_down(VK_RMENU);

            if win_down && !ctrl_down && !alt_down {
                // Swallow auto-repeat 'V' keydowns without re-triggering the callback.
                if WINV_SWALLOWED_V.load(Ordering::SeqCst) {
                    return LRESULT(1);
                }

                if HOOK_ENABLED.load(Ordering::SeqCst) {
                    SUPPRESS_WIN_RELEASE.store(true, Ordering::SeqCst);
                    WINV_SWALLOWED_V.store(true, Ordering::SeqCst);

                    // Cancel Start Menu activation immediately while Win is still held.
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

/// Injects a harmless unassigned `0xFF` key down+up pair tagged with
/// `SELF_EXTRA_INFO` so Windows suppresses Start Menu activation on Win release.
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
    // Non-blocking `try_lock` + `try_send` keeps hook execution strictly <1ms.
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
    LWIN_DOWN.store(false, Ordering::SeqCst);
    RWIN_DOWN.store(false, Ordering::SeqCst);
    SUPPRESS_WIN_RELEASE.store(false, Ordering::SeqCst);
    WINV_SWALLOWED_V.store(false, Ordering::SeqCst);
}
