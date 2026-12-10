//! Low-level capture for Win+V.
//!
//! `RegisterHotKey` cannot claim Win+V on Windows 10/11: the shell owns the
//! gesture and keeps answering it even after clipboard history is turned off,
//! so a plugin registration always fails. A `WH_KEYBOARD_LL` hook sees the key
//! before the shell does — the same technique remappers use — which lets the
//! launcher own the gesture without elevation or extra permissions.
//!
//! The hook thread runs for the lifetime of the process once started; capture
//! itself is a plain atomic flag, so enabling and disabling it costs nothing.

use std::sync::{
    atomic::{AtomicBool, Ordering},
    Mutex,
};

static CAPTURE_ENABLED: AtomicBool = AtomicBool::new(false);
/// True between the swallowed key-down and the matching key-up, so auto-repeat
/// stays swallowed and only the first press fires the toggle.
static SWALLOW_UP: AtomicBool = AtomicBool::new(false);
/// The shell never sees V, so Win would look like a lone tap and open the Start
/// menu on release. The normal fix is an injected inert tap (see
/// `cancel_start_gesture`), which leaves the real Win key-up untouched; this
/// flag is set only when that injection is blocked, and then the Win key-up is
/// swallowed instead so Start stays closed. A real combo keydown disarms it.
static SUPPRESS_WIN_UP: AtomicBool = AtomicBool::new(false);

type Trigger = Box<dyn Fn() + Send + 'static>;
static TRIGGER: Mutex<Option<Trigger>> = Mutex::new(None);

/// Enables or disables Win+V capture. `app` is used to run the same toggle the
/// registered shortcut would; call it on every shortcut refresh so the hook
/// follows the configured binding.
pub fn set_super_v_capture<R: tauri::Runtime>(app: &tauri::AppHandle<R>, enabled: bool) {
    if enabled {
        let app = app.clone();
        let trigger: Trigger =
            Box::new(move || crate::shortcuts::trigger_toggle_panel_from_hook(&app));
        if let Ok(mut guard) = TRIGGER.lock() {
            *guard = Some(trigger);
        }
        ensure_thread();
        CAPTURE_ENABLED.store(true, Ordering::SeqCst);
    } else {
        CAPTURE_ENABLED.store(false, Ordering::SeqCst);
    }
}

#[cfg(not(target_os = "windows"))]
fn ensure_thread() {}

#[cfg(target_os = "windows")]
fn ensure_thread() {
    imp::ensure_thread();
}

#[cfg(target_os = "windows")]
mod imp {
    use super::{CAPTURE_ENABLED, SUPPRESS_WIN_UP, SWALLOW_UP, TRIGGER};
    use std::sync::{
        atomic::{AtomicU32, Ordering},
        Once,
    };
    use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, SendInput, INPUT, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS,
        KEYEVENTF_KEYUP, VK_CONTROL, VK_F13, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MENU, VK_RCONTROL,
        VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT, VK_V,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, DispatchMessageW, GetForegroundWindow, GetMessageW, GetWindowTextW,
        LLKHF_INJECTED, PeekMessageW, PostThreadMessageW, SetWindowsHookExW, TranslateMessage,
        HC_ACTION, KBDLLHOOKSTRUCT, MSG, PM_NOREMOVE, WH_KEYBOARD_LL, WM_APP, WM_KEYDOWN, WM_KEYUP,
        WM_SYSKEYDOWN, WM_SYSKEYUP,
    };

    const TOGGLE_MESSAGE: u32 = WM_APP + 1;
    static HOOK_THREAD_ID: AtomicU32 = AtomicU32::new(0);
    static START: Once = Once::new();

    pub(super) fn ensure_thread() {
        START.call_once(|| {
            let spawned = std::thread::Builder::new()
                .name("win-v-hook".into())
                .spawn(run_message_loop);
            if let Err(err) = spawned {
                println!("[EasyCPTrans] Failed to spawn Win+V hook thread: {}", err);
            }
        });
    }

    fn run_message_loop() {
        unsafe {
            // Create the thread message queue before publishing the id; a
            // PostThreadMessageW into a missing queue would be dropped.
            let mut msg = MSG::default();
            let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
            HOOK_THREAD_ID.store(GetCurrentThreadId(), Ordering::SeqCst);

            match SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook_proc), None, 0) {
                Ok(_hook) => println!("[EasyCPTrans] Win+V keyboard hook installed."),
                Err(err) => {
                    println!("[EasyCPTrans] Failed to install Win+V hook: {}", err);
                    return;
                }
            }

            loop {
                let result = GetMessageW(&mut msg, None, 0, 0);
                if result.0 <= 0 {
                    break;
                }
                if msg.message as u32 == TOGGLE_MESSAGE {
                    if let Ok(guard) = TRIGGER.lock() {
                        if let Some(trigger) = guard.as_ref() {
                            trigger();
                        }
                    }
                    continue;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }

    fn key_down(key: windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY) -> bool {
        unsafe { (GetAsyncKeyState(key.0 as i32) as u16 & 0x8000) != 0 }
    }

    /// Win held, and no Ctrl/Alt/Shift — the plain Win+V gesture.
    fn is_bare_win_combo() -> bool {
        let win_down = key_down(VK_LWIN) || key_down(VK_RWIN);
        if !win_down {
            return false;
        }
        [
            VK_CONTROL, VK_RCONTROL, VK_SHIFT, VK_LSHIFT, VK_RSHIFT, VK_MENU, VK_LMENU, VK_RMENU,
        ]
        .into_iter()
        .all(|key| !key_down(key))
    }

    /// Injects an inert F13 tap so the shell records "Win was used with another
    /// key" and no longer treats the hold as a lone Win tap. The real Win key-up
    /// is left untouched on purpose: swallowing it (the earlier approach) kept
    /// the shell's Win modifier latched, so a later `G` acted as Win+G.
    ///
    /// F13 rather than F24: security/DLP software on some machines registers
    /// Win+F24 (and Win+Ctrl+F24) as a full-screen-capture hotkey, so the tap
    /// arriving while the physical Win is still held triggered a screenshot.
    /// Win+F13 is unclaimed.
    ///
    /// Returns false when the injection was blocked — the foreground app runs at
    /// a higher integrity level — in which case the caller falls back to
    /// swallowing the Win key-up.
    fn cancel_start_gesture() -> bool {
        let mut inputs: [INPUT; 2] = unsafe { std::mem::zeroed() };
        for (input, (vk, flags)) in inputs
            .iter_mut()
            .zip([(VK_F13, KEYBD_EVENT_FLAGS(0)), (VK_F13, KEYEVENTF_KEYUP)])
        {
            input.r#type = INPUT_KEYBOARD;
            input.Anonymous.ki = KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            };
        }
        unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) == inputs.len() as u32 }
    }

    /// Title of the foreground window — logged with each capture so the log
    /// shows which app the gesture was used in.
    fn foreground_title() -> String {
        let mut buf = [0u16; 256];
        let len = unsafe { GetWindowTextW(GetForegroundWindow(), &mut buf) };
        String::from_utf16_lossy(&buf[..len.clamp(0, buf.len() as i32) as usize])
    }

    unsafe extern "system" fn hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code as u32 == HC_ACTION {
            let info = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
            // Our own injected events must pass straight through, or the F13
            // tap would disarm the fallback flag and could feed back into the
            // capture branch.
            if info.flags.0 & LLKHF_INJECTED.0 != 0 {
                return CallNextHookEx(None, code, wparam, lparam);
            }
            let message = wparam.0 as u32;
            let is_down = message == WM_KEYDOWN || message == WM_SYSKEYDOWN;
            let is_up = message == WM_KEYUP || message == WM_SYSKEYUP;

            if info.vkCode == VK_V.0 as u32 {
                if is_down {
                    if CAPTURE_ENABLED.load(Ordering::SeqCst) && is_bare_win_combo() {
                        let first_press = !SWALLOW_UP.swap(true, Ordering::SeqCst);
                        if first_press {
                            let injected = cancel_start_gesture();
                            if !injected {
                                SUPPRESS_WIN_UP.store(true, Ordering::SeqCst);
                            }
                            println!(
                                "[EasyCPTrans] Win+V captured; foreground=\"{}\" inert_tap={}",
                                foreground_title(),
                                injected
                            );
                            let thread_id = HOOK_THREAD_ID.load(Ordering::SeqCst);
                            if thread_id != 0 {
                                let _ = PostThreadMessageW(thread_id, TOGGLE_MESSAGE, WPARAM(0), LPARAM(0));
                            }
                        }
                        return LRESULT(1);
                    }
                } else if is_up && SWALLOW_UP.swap(false, Ordering::SeqCst) {
                    return LRESULT(1);
                }
            } else if is_up && (info.vkCode == VK_LWIN.0 as u32 || info.vkCode == VK_RWIN.0 as u32) {
                if SUPPRESS_WIN_UP.swap(false, Ordering::SeqCst) {
                    return LRESULT(1);
                }
            } else if is_down && SUPPRESS_WIN_UP.load(Ordering::SeqCst) {
                // Another key joined the gesture, so the shell saw a real combo
                // and will not treat the Win release as a Start-menu tap.
                SUPPRESS_WIN_UP.store(false, Ordering::SeqCst);
            }
        }
        CallNextHookEx(None, code, wparam, lparam)
    }
}
