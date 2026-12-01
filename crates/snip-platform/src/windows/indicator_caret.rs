use snip_core::geometry::Point;
use windows::{
    Win32::{
        Foundation::{POINT, RECT},
        Graphics::Gdi::ClientToScreen,
        System::{
            Com::{
                CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
                CoTaskMemFree, CoUninitialize, SAFEARRAY,
            },
            Ole::SafeArrayDestroy,
        },
        UI::{Accessibility::*, WindowsAndMessaging::*},
    },
    core::{BOOL, Interface},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct IndicatorFocus {
    window: isize,
    control: isize,
}

impl IndicatorFocus {
    pub fn window_only(self) -> Self {
        Self { control: 0, ..self }
    }
}

pub fn indicator_focus(read_caret: bool) -> Option<(IndicatorFocus, Option<Point>)> {
    // Win32 coordinates here are in physical desktop pixels for this DPI-aware app.
    unsafe {
        let window = GetForegroundWindow();
        if window.is_invalid() {
            return None;
        }
        let mut focus = IndicatorFocus {
            window: window.0 as isize,
            control: 0,
        };
        if !read_caret {
            return Some((focus, None));
        }
        let mut info = GUITHREADINFO {
            cbSize: size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        let thread = GetWindowThreadProcessId(window, None);
        if thread == 0 || GetGUIThreadInfo(thread, &mut info).is_err() {
            return Some((focus, None));
        }
        focus.control = info.hwndFocus.0 as isize;
        let caret = info.rcCaret;
        let mut point = POINT {
            x: caret.left,
            y: caret.bottom,
        };
        let position = (!info.hwndCaret.is_invalid()
            && caret.bottom > caret.top
            && ClientToScreen(info.hwndCaret, &mut point).as_bool())
        .then(|| Point::new(point.x as f32, point.y as f32));
        Some((focus, position))
    }
}

struct ComApartment;

impl Drop for ComApartment {
    fn drop(&mut self) {
        // SAFETY: On the worker thread that successfully initialized COM.
        unsafe { CoUninitialize() };
    }
}

/// Owned by a windowless worker for UI Automation's blocking cross-process calls.
pub struct WindowsCaretReader {
    automation: IUIAutomation,
    _apartment: ComApartment,
}

impl WindowsCaretReader {
    pub fn new() -> Option<Self> {
        // SAFETY: Initialize an MTA on the dedicated worker and keep it alive
        // until after the automation client is released.
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().ok()?;
            let apartment = ComApartment;
            let automation: IUIAutomation =
                CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER).ok()?;
            let client = automation.cast::<IUIAutomation2>().ok()?;
            client.SetConnectionTimeout(100).ok()?;
            client.SetTransactionTimeout(100).ok()?;
            Some(Self {
                automation,
                _apartment: apartment,
            })
        }
    }

    pub fn position(&self, focus: IndicatorFocus) -> Option<Point> {
        let current_focus = || indicator_focus(true).map(|(target, _)| target);
        if current_focus()? != focus {
            return None;
        }
        // SAFETY: UI Automation interfaces stay on the worker that created them.
        let point = unsafe { self.focused_position()? };
        (current_focus()? == focus).then_some(point)
    }

    unsafe fn focused_position(&self) -> Option<Point> {
        unsafe {
            let element = self.automation.GetFocusedElement().ok()?;
            if !element.CurrentHasKeyboardFocus().ok()?.as_bool()
                || !element.CurrentIsEnabled().ok()?.as_bool()
                || element.CurrentIsPassword().unwrap_or_default().as_bool()
            {
                return None;
            }
            let text = element
                .GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)
                .ok();
            let caret = if let Ok(pattern) =
                element.GetCurrentPatternAs::<IUIAutomationTextPattern2>(UIA_TextPattern2Id)
            {
                let mut active = BOOL::default();
                let caret = pattern.GetCaretRange(&mut active).ok()?;
                active.as_bool().then_some(caret)?
            } else {
                let selection = text.as_ref()?.GetSelection().ok()?;
                if selection.Length().ok()? != 1 {
                    return None;
                }
                let range = selection.GetElement(0).ok()?;
                if !is_empty(&range)? {
                    return None;
                }
                range
            };
            if let Some(rect) = self.range_rect(&caret) {
                return Some(anchor(rect, false));
            }
            // Providers can return no rectangle for a zero-length range. Use
            // the leading edge of the next glyph or trailing edge of the last.
            let next = caret.Clone().ok()?;
            if next
                .MoveEndpointByUnit(TextPatternRangeEndpoint_End, TextUnit_Character, 1)
                .ok()?
                > 0
                && let Some(rect) = self.range_rect(&next)
            {
                return Some(anchor(rect, false));
            }
            if caret
                .MoveEndpointByUnit(TextPatternRangeEndpoint_Start, TextUnit_Character, -1)
                .ok()?
                < 0
                && let Some(rect) = self.range_rect(&caret)
            {
                return Some(anchor(rect, true));
            }
            // A genuinely empty edit may have no glyph bounds at all.
            if element.CurrentControlType().ok()? != UIA_EditControlTypeId
                || !is_empty(&text?.DocumentRange().ok()?)?
                || element
                    .GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
                    .ok()
                    .and_then(|value| value.CurrentIsReadOnly().ok())
                    .is_some_and(|readonly| readonly.as_bool())
            {
                return None;
            }
            let bounds = element.CurrentBoundingRectangle().ok()?;
            if bounds.right <= bounds.left || bounds.bottom <= bounds.top {
                return None;
            }
            let dpi = windows::Win32::UI::HiDpi::GetDpiForWindow(GetForegroundWindow());
            let units = if dpi == 0 { 1. } else { dpi as f32 / 96. };
            Some(Point::new(
                bounds.left as f32 + (5. * units).min((bounds.right - bounds.left) as f32 / 2.),
                bounds.top as f32 + (19. * units).min((bounds.bottom - bounds.top) as f32 * 0.75),
            ))
        }
    }

    fn range_rect(&self, range: &IUIAutomationTextRange) -> Option<RECT> {
        // SAFETY: The caller owns the SAFEARRAY and converted CoTaskMem buffer.
        unsafe {
            let array = RectArray(range.GetBoundingRectangles().ok()?);
            if array.0.is_null() {
                return None;
            }
            let mut rects = TaskRects(std::ptr::null_mut());
            let count = self
                .automation
                .SafeArrayToRectNativeArray(array.0, &mut rects.0)
                .ok()?;
            if count <= 0 {
                return None;
            }
            let rect = *rects.0.as_ref()?;
            (rect.bottom > rect.top && rect.right >= rect.left).then_some(rect)
        }
    }
}

fn is_empty(range: &IUIAutomationTextRange) -> Option<bool> {
    unsafe {
        range
            .CompareEndpoints(
                TextPatternRangeEndpoint_Start,
                range,
                TextPatternRangeEndpoint_End,
            )
            .ok()
            .map(|ordering| ordering == 0)
    }
}

fn anchor(rect: RECT, trailing: bool) -> Point {
    Point::new(
        if trailing { rect.right } else { rect.left } as f32,
        rect.bottom as f32,
    )
}

struct RectArray(*mut SAFEARRAY);

impl Drop for RectArray {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = SafeArrayDestroy(self.0);
            }
        }
    }
}

struct TaskRects(*mut RECT);

impl Drop for TaskRects {
    fn drop(&mut self) {
        unsafe {
            CoTaskMemFree(Some(self.0.cast()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::WindowsCaretReader;

    #[test]
    fn ui_automation_client_initializes_on_the_worker_thread() {
        std::thread::spawn(|| assert!(WindowsCaretReader::new().is_some()))
            .join()
            .unwrap();
    }
}
