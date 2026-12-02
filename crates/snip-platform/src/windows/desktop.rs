use crate::{IndicatorFocus, InputMode};
use anyhow::{Result, ensure};
use snip_core::geometry::{Point, Rect};
use std::os::windows::ffi::OsStrExt;
use windows::{
    Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, LPARAM, POINT, WPARAM},
        Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONULL, MONITORINFO, MonitorFromPoint},
        System::Registry::*,
        UI::{
            Input::{
                Ime::{IME_CMODE_NATIVE, ImmGetDefaultIMEWnd, ImmIsIME},
                KeyboardAndMouse::GetKeyboardLayout,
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

fn layout_mode(layout: windows::Win32::UI::Input::KeyboardAndMouse::HKL) -> Option<InputMode> {
    match layout.0 as usize & 0x03ff {
        0x04 => InputMode::from_language("zh"),
        0x09 => InputMode::from_language("en"),
        _ => None,
    }
}

pub fn input_layout(focus: IndicatorFocus) -> Option<InputMode> {
    unsafe {
        let thread = GetWindowThreadProcessId(focus.window(), None);
        (thread != 0)
            .then(|| layout_mode(GetKeyboardLayout(thread)))
            .flatten()
    }
}

pub fn input_mode(focus: IndicatorFocus) -> Option<InputMode> {
    // The layout belongs to the focused app's thread. Query its IME window
    // with timeouts, since a foreign application can be stalled or elevated.
    unsafe {
        let foreground = focus.window();
        if GetForegroundWindow() != foreground {
            return None;
        }
        let thread = GetWindowThreadProcessId(foreground, None);
        if thread == 0 {
            return None;
        }
        let layout = GetKeyboardLayout(thread);
        let mode = layout_mode(layout)?;
        if mode.language == "zh" && ImmIsIME(layout).as_bool() {
            let mut ime = ImmGetDefaultIMEWnd(focus.control());
            if ime.is_invalid() {
                ime = ImmGetDefaultIMEWnd(foreground);
            }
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
                    return InputMode::from_language("en");
                }
            }
        }
        Some(mode)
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
