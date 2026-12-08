use crate::{IndicatorFocus, InputMode};
use anyhow::{Result, ensure};
use snip_core::geometry::{Point, Rect};
use std::{
    cell::RefCell,
    os::windows::ffi::OsStrExt,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, LPARAM, POINT, RECT, WPARAM},
        Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONULL, MONITORINFO, MonitorFromPoint},
        System::{
            Registry::*,
            WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
        },
        UI::{
            Input::{
                Ime::{IME_CMODE_NATIVE, ImmGetDefaultIMEWnd, ImmIsIME},
                KeyboardAndMouse::{GetKeyState, GetKeyboardLayout, HKL, VK_CAPITAL},
            },
            WindowsAndMessaging::*,
        },
    },
    core::{PCWSTR, w},
};

pub fn caps_lock_active() -> bool {
    // SAFETY: GetKeyState accepts a virtual key code. Bit 0 is its toggle state.
    unsafe { GetKeyState(i32::from(VK_CAPITAL.0)) & 1 != 0 }
}

pub fn configure_login_item(enabled: bool) -> Result<()> {
    let executable = std::env::current_exe()?;
    let mut command = vec![b'"' as u16];
    command.extend(executable.as_os_str().encode_wide());
    command.extend([b'"' as u16, 0]);
    let run = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
    let name = w!("DeskFacet");
    let legacy_name = w!("Simple Snip");
    // SAFETY: The registered command uses the current user's Run key and a
    // NUL-terminated REG_SZ. Handles returned by RegOpenKeyExW are owned here.
    unsafe {
        let mut key = HKEY::default();
        if !enabled {
            let status = RegOpenKeyExW(HKEY_CURRENT_USER, run, None, KEY_SET_VALUE, &mut key);
            if status != ERROR_FILE_NOT_FOUND {
                status.ok()?;
                let removed = [name, legacy_name].map(|value| RegDeleteValueW(key, value));
                let _ = RegCloseKey(key);
                for status in removed {
                    if status != ERROR_FILE_NOT_FOUND {
                        status.ok()?;
                    }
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
        let unchanged = status.is_ok() && current.get(..length as usize) == Some(bytes);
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
        let applied = if unchanged {
            Ok(())
        } else {
            RegSetValueExW(key, name, None, REG_SZ, Some(bytes)).ok()
        };
        let removed = applied
            .as_ref()
            .ok()
            .map(|_| RegDeleteValueW(key, legacy_name));
        let _ = RegCloseKey(key);
        applied?;
        if let Some(status) = removed.filter(|status| *status != ERROR_FILE_NOT_FOUND) {
            status.ok()?;
        }
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct IndicatorLayout(usize);

impl IndicatorLayout {
    pub fn language(self) -> Option<&'static str> {
        match self.0 & 0x03ff {
            0x04 => Some("zh"),
            0x09 => Some("en"),
            _ => None,
        }
    }

    pub fn needs_resolution(self) -> bool {
        matches!(self.0 & 0xffff, 0x007f) || self.0 & 0x03ff == 0
    }
}

pub fn input_layout(focus: IndicatorFocus) -> IndicatorLayout {
    let read = |hwnd| unsafe {
        let thread = GetWindowThreadProcessId(hwnd, None);
        if thread == 0 {
            0
        } else {
            GetKeyboardLayout(thread).0 as usize
        }
    };
    let focused = read(focus.control());
    IndicatorLayout(if focused != 0 {
        focused
    } else {
        read(focus.window())
    })
}

#[derive(Clone, Copy)]
pub enum ResolvedIndicatorMode {
    Bilingual(InputMode),
    OtherLanguage,
}

fn language_tag_mode(tag: &str) -> Option<ResolvedIndicatorMode> {
    let language = tag
        .split(['-', '_'])
        .next()
        .filter(|tag| !tag.is_empty() && *tag != "und")?;
    Some(
        InputMode::from_language(&language.to_ascii_lowercase()).map_or(
            ResolvedIndicatorMode::OtherLanguage,
            ResolvedIndicatorMode::Bilingual,
        ),
    )
}

fn system_input_mode() -> Option<ResolvedIndicatorMode> {
    // The ambiguity is resolved on the indicator worker, never in the paint loop.
    unsafe {
        RoInitialize(RO_INIT_MULTITHREADED).ok()?;
        let tag = windows::Globalization::Language::CurrentInputMethodLanguageTag();
        RoUninitialize();
        language_tag_mode(&tag.ok()?.to_string_lossy())
    }
}

pub fn input_mode(
    focus: IndicatorFocus,
    observed: IndicatorLayout,
) -> Option<ResolvedIndicatorMode> {
    // The layout belongs to the focused app's thread. Query its IME window
    // with timeouts, since a foreign application can be stalled or elevated.
    unsafe {
        let foreground = focus.window();
        if GetForegroundWindow() != foreground || input_layout(focus) != observed {
            return None;
        }
        let mode = match observed.language() {
            Some(language) => InputMode::from_language(language)?,
            None if observed.needs_resolution() => return system_input_mode(),
            None => return Some(ResolvedIndicatorMode::OtherLanguage),
        };
        let layout = HKL(observed.0 as *mut _);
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
                    return InputMode::from_language("en").map(ResolvedIndicatorMode::Bilingual);
                }
            }
        }
        Some(ResolvedIndicatorMode::Bilingual(mode))
    }
}

pub fn indicator_on_taskbar(point: Point) -> bool {
    thread_local! {
        static TASKBARS: RefCell<(Option<Instant>, Vec<RECT>)> = const { RefCell::new((None, Vec::new())) };
    }
    TASKBARS.with_borrow_mut(|(checked, bars)| {
        if checked.is_none_or(|time| time.elapsed() >= Duration::from_millis(100)) {
            *checked = Some(Instant::now());
            bars.clear();
            read_taskbars(bars);
        }
        bars.iter().any(|rect| {
            point.x >= rect.left as f32
                && point.x < rect.right as f32
                && point.y >= rect.top as f32
                && point.y < rect.bottom as f32
        })
    })
}

fn read_taskbars(bars: &mut Vec<RECT>) {
    unsafe {
        let mut add_visible = |window| {
            let mut bounds = RECT::default();
            if IsWindowVisible(window).as_bool() && GetWindowRect(window, &mut bounds).is_ok() {
                bars.push(bounds);
            }
        };
        if let Ok(primary) = FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()) {
            add_visible(primary);
        }
        let mut previous = None;
        while let Ok(window) =
            FindWindowExW(None, previous, w!("Shell_SecondaryTrayWnd"), PCWSTR::null())
        {
            add_visible(window);
            previous = Some(window);
        }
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

#[cfg(test)]
mod tests {
    use super::{IndicatorLayout, ResolvedIndicatorMode, language_tag_mode};

    #[test]
    fn temporary_ime_layouts_can_be_resolved_without_mislabeling_other_languages() {
        assert!(IndicatorLayout(0).needs_resolution());
        assert!(IndicatorLayout(0x0c00).needs_resolution());
        assert_eq!(IndicatorLayout(0xe0010804).language(), Some("zh"));
        assert_eq!(IndicatorLayout(0x0409).language(), Some("en"));
        assert!(!IndicatorLayout(0x0411).needs_resolution());
        assert!(
            matches!(language_tag_mode("zh-Hans-CN"), Some(ResolvedIndicatorMode::Bilingual(mode)) if mode.language == "zh")
        );
        assert!(matches!(
            language_tag_mode("ja-JP"),
            Some(ResolvedIndicatorMode::OtherLanguage)
        ));
        assert!(language_tag_mode("und").is_none());
    }
}
