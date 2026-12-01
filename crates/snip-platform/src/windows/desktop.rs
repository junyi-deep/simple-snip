use crate::InputMode;
use anyhow::{Result, ensure};
use snip_core::geometry::{Point, Rect};
use std::os::windows::ffi::OsStrExt;
use windows::{
    Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, LPARAM, POINT, WPARAM},
        Globalization::{GetLocaleInfoW, LOCALE_SISO639LANGNAME},
        Graphics::Gdi::{
            ClientToScreen, GetMonitorInfoW, MONITOR_DEFAULTTONULL, MONITORINFO, MonitorFromPoint,
        },
        System::Registry::*,
        UI::{
            Input::{
                Ime::{IME_CMODE_NATIVE, ImmGetDefaultIMEWnd, ImmIsIME},
                KeyboardAndMouse::{GetKeyState, GetKeyboardLayout, VK_CAPITAL},
            },
            WindowsAndMessaging::*,
        },
    },
    core::w,
};

pub fn configure_login_item(enabled: bool) -> Result<()> {
    let executable = std::env::current_exe()?;
    let mut command = vec![b'"' as u16];
    command.extend(executable.as_os_str().encode_wide());
    command.extend([b'"' as u16, 0]);
    let run = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
    let name = w!("Simple Snip");
    // SAFETY: The registered command uses the current user's Run key and a
    // NUL-terminated REG_SZ. Handles returned by RegOpenKeyExW are owned here.
    unsafe {
        let mut key = HKEY::default();
        if !enabled {
            let status = RegOpenKeyExW(HKEY_CURRENT_USER, run, None, KEY_SET_VALUE, &mut key);
            if status != ERROR_FILE_NOT_FOUND {
                status.ok()?;
                let removed = RegDeleteValueW(key, name);
                let _ = RegCloseKey(key);
                if removed != ERROR_FILE_NOT_FOUND {
                    removed.ok()?;
                }
            }
            return Ok(());
        }
        ensure!(
            command.len() <= 261,
            "应用路径超过 Windows 登录启动命令的长度限制"
        );
        let bytes = command.as_slice().align_to::<u8>().1;
        let mut current = [0_u8; 522];
        let mut length = current.len() as u32;
        let status = RegGetValueW(
            HKEY_CURRENT_USER,
            run,
            name,
            RRF_RT_REG_SZ,
            None,
            Some(current.as_mut_ptr().cast()),
            Some(&mut length),
        );
        if status.is_ok() && current.get(..length as usize) == Some(bytes) {
            return Ok(());
        }
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            run,
            None,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut key,
            None,
        )
        .ok()?;
        let applied = RegSetValueExW(key, name, None, REG_SZ, Some(bytes));
        let _ = RegCloseKey(key);
        applied.ok()?;
    }
    Ok(())
}

pub fn input_mode() -> Option<InputMode> {
    // The layout belongs to the focused app's thread. Query its IME window
    // with timeouts, since a foreign application can be stalled or elevated.
    unsafe {
        let foreground = GetForegroundWindow();
        if foreground.is_invalid() {
            return None;
        }
        let thread = GetWindowThreadProcessId(foreground, None);
        if thread == 0 {
            return None;
        }
        let layout = GetKeyboardLayout(thread);
        let locale = (layout.0 as usize & 0xffff) as u32;
        let mut language = [0_u16; 16];
        let len = GetLocaleInfoW(locale, LOCALE_SISO639LANGNAME, Some(&mut language));
        if len <= 1 {
            return None;
        }
        let mut language = String::from_utf16_lossy(&language[..len as usize - 1]);
        if matches!(language.as_str(), "zh" | "ja" | "ko") && ImmIsIME(layout).as_bool() {
            let ime = ImmGetDefaultIMEWnd(foreground);
            if !ime.is_invalid() {
                const GET_CONVERSION_MODE: usize = 1;
                const GET_OPEN_STATUS: usize = 5;
                let query = |operation| {
                    let mut value = 0;
                    let sent = SendMessageTimeoutW(
                        ime,
                        WM_IME_CONTROL,
                        WPARAM(operation),
                        LPARAM(0),
                        SMTO_ABORTIFHUNG | SMTO_BLOCK,
                        18,
                        Some(&mut value),
                    );
                    (sent.0 != 0).then_some(value)
                };
                if query(GET_OPEN_STATUS) == Some(0)
                    || query(GET_CONVERSION_MODE)
                        .is_some_and(|mode| mode & IME_CMODE_NATIVE.0 as usize == 0)
                {
                    language = "en".into();
                }
            }
        }
        Some(InputMode {
            language,
            caps_lock: GetKeyState(VK_CAPITAL.0 as i32) & 1 != 0,
        })
    }
}

pub fn caret_position() -> Option<Point> {
    let mut info = GUITHREADINFO {
        cbSize: size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    // Only use coordinates returned by the foreground thread for a real caret.
    unsafe {
        GetGUIThreadInfo(0, &mut info).ok()?;
        if info.hwndCaret.is_invalid() || info.rcCaret.bottom <= info.rcCaret.top {
            return None;
        }
        let mut point = POINT {
            x: info.rcCaret.left,
            y: info.rcCaret.bottom,
        };
        ClientToScreen(info.hwndCaret, &mut point).ok().ok()?;
        Some(Point::new(point.x as f32, point.y as f32))
    }
}

pub fn indicator_display_at(point: Point) -> Option<Rect> {
    let point = POINT {
        x: point.x as i32,
        y: point.y as i32,
    };
    // Win32 monitor bounds are physical desktop coordinates, including negatives.
    unsafe {
        let monitor = MonitorFromPoint(point, MONITOR_DEFAULTTONULL);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if monitor.is_invalid() || !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return None;
        }
        let bounds = info.rcMonitor;
        Some(Rect::new(
            bounds.left as f32,
            bounds.top as f32,
            (bounds.right - bounds.left) as f32,
            (bounds.bottom - bounds.top) as f32,
        ))
    }
}
