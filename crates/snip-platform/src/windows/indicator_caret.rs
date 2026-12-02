use snip_core::geometry::Point;
use std::{
    ptr::null_mut,
    sync::atomic::{AtomicU64, Ordering},
};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, POINT, RECT, WPARAM},
        Graphics::Gdi::ClientToScreen,
        System::{
            Com::{
                CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
                CoTaskMemFree, CoUninitialize, SAFEARRAY,
            },
            Ole::SafeArrayDestroy,
            Variant::VARIANT,
        },
        UI::{
            Accessibility::*,
            Input::KeyboardAndMouse::{GetAsyncKeyState, IsWindowEnabled, VK_LBUTTON, VK_RBUTTON},
            WindowsAndMessaging::*,
        },
    },
    core::{BOOL, Interface},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct IndicatorFocus {
    window: isize,
    control: isize,
}

impl IndicatorFocus {
    pub(super) fn window(self) -> HWND {
        HWND(self.window as *mut _)
    }

    pub(super) fn control(self) -> HWND {
        if self.control == 0 {
            self.window()
        } else {
            HWND(self.control as *mut _)
        }
    }
}

static FOCUS_REVISION: AtomicU64 = AtomicU64::new(0);

/// Created and dropped on the application's message-loop thread.
pub struct IndicatorFocusEvents(HWINEVENTHOOK);

impl IndicatorFocusEvents {
    pub fn watch() -> Self {
        // SAFETY: The callback has static lifetime and is delivered out of process.
        Self(unsafe {
            SetWinEventHook(
                EVENT_OBJECT_FOCUS,
                EVENT_OBJECT_FOCUS,
                None,
                Some(focus_event),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            )
        })
    }

    pub fn snapshot(&self) -> (u64, bool) {
        let pressing = unsafe {
            GetAsyncKeyState(i32::from(VK_LBUTTON.0)) < 0
                || GetAsyncKeyState(i32::from(VK_RBUTTON.0)) < 0
        };
        (FOCUS_REVISION.load(Ordering::Relaxed), pressing)
    }
}

impl Drop for IndicatorFocusEvents {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = UnhookWinEvent(self.0);
            }
        }
    }
}

unsafe extern "system" fn focus_event(
    _: HWINEVENTHOOK,
    _: u32,
    window: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    if !window.is_invalid() && unsafe { GetAncestor(window, GA_ROOT) == GetForegroundWindow() } {
        FOCUS_REVISION.fetch_add(1, Ordering::Relaxed);
    }
}

pub enum IndicatorCaret {
    Unavailable,
    Native(Point),
    CheckAccessibility(Option<Point>),
}

pub fn indicator_focus(read_caret: bool) -> Option<(IndicatorFocus, IndicatorCaret)> {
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
            return Some((focus, IndicatorCaret::Unavailable));
        }
        let mut info = GUITHREADINFO {
            cbSize: size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        let thread = GetWindowThreadProcessId(window, None);
        if thread == 0 || GetGUIThreadInfo(thread, &mut info).is_err() {
            return Some((focus, IndicatorCaret::Unavailable));
        }
        focus.control = info.hwndFocus.0 as isize;
        if info.hwndFocus.is_invalid()
            || !IsWindowVisible(info.hwndFocus).as_bool()
            || !IsWindowEnabled(info.hwndFocus).as_bool()
            || info.flags.0 & (GUI_INMENUMODE | GUI_INMOVESIZE | GUI_POPUPMENUMODE).0 != 0
        {
            return Some((focus, IndicatorCaret::Unavailable));
        }
        let caret = info.rcCaret;
        let mut point = POINT {
            x: caret.left,
            y: caret.bottom,
        };
        let mut client = RECT::default();
        let position = (!info.hwndCaret.is_invalid()
            && (info.hwndCaret == info.hwndFocus
                || IsChild(info.hwndFocus, info.hwndCaret).as_bool())
            && caret.bottom.saturating_sub(caret.top) > 1
            && GetClientRect(info.hwndCaret, &mut client).is_ok()
            && contains_caret(client, Point::new(point.x as f32, point.y as f32))
            && ClientToScreen(info.hwndCaret, &mut point).as_bool())
        .then(|| Point::new(point.x as f32, point.y as f32));
        let mut class = [0; 64];
        let len = GetClassNameW(info.hwndFocus, &mut class) as usize;
        let caret = native_editable(&class[..len], GetWindowLongPtrW(info.hwndFocus, GWL_STYLE));
        let source = match (caret, position) {
            (Some(false), _) => IndicatorCaret::Unavailable,
            (Some(true), Some(position)) => IndicatorCaret::Native(position),
            _ => IndicatorCaret::CheckAccessibility(position),
        };
        Some((focus, source))
    }
}

fn native_editable(class: &[u16], style: isize) -> Option<bool> {
    let starts_with = |prefix: &[u8]| {
        class.get(..prefix.len()).is_some_and(|name| {
            name.iter().zip(prefix).all(|(&wide, &ascii)| {
                u8::try_from(wide).is_ok_and(|ch| ch.eq_ignore_ascii_case(&ascii))
            })
        })
    };
    // A native caret can also belong to a list, tree, or a read-only viewer.
    // Only the stock edit classes can be verified without accessibility.
    ((class.len() == 4 && starts_with(b"edit")) || starts_with(b"richedit"))
        .then_some(style & ES_READONLY as isize == 0)
}

fn contains_caret(rect: RECT, point: Point) -> bool {
    rect.right > rect.left
        && rect.bottom > rect.top
        && point.x >= rect.left as f32
        && point.x <= rect.right as f32
        && point.y > rect.top as f32
        && point.y <= rect.bottom as f32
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
        let revision = FOCUS_REVISION.load(Ordering::Relaxed);
        let (current, source) = indicator_focus(true)?;
        if current != focus {
            return None;
        }
        let IndicatorCaret::CheckAccessibility(native) = source else {
            return None;
        };
        // SAFETY: UI Automation interfaces stay on the worker that created them.
        let point = unsafe { self.focused_position(focus, native)? };
        let (current, source) = indicator_focus(true)?;
        (current == focus
            && matches!(source, IndicatorCaret::CheckAccessibility(_))
            && FOCUS_REVISION.load(Ordering::Relaxed) == revision)
            .then_some(point)
    }

    unsafe fn focused_position(
        &self,
        focus: IndicatorFocus,
        native: Option<Point>,
    ) -> Option<Point> {
        unsafe {
            let element = self.automation.GetFocusedElement().ok()?;
            if !element.CurrentHasKeyboardFocus().ok()?.as_bool()
                || element
                    .CurrentIsEnabled()
                    .is_ok_and(|enabled| !enabled.as_bool())
                || element.CurrentIsOffscreen().unwrap_or_default().as_bool()
                || element.CurrentNativeWindowHandle().is_ok_and(|hwnd| {
                    let control = focus.control();
                    !hwnd.is_invalid()
                        && (GetAncestor(hwnd, GA_ROOT) != focus.window()
                            || (hwnd != control
                                && !IsChild(control, hwnd).as_bool()
                                && !IsChild(hwnd, control).as_bool()))
                })
            {
                return None;
            }
            let kind = element.CurrentControlType().ok()?;
            let text = element
                .GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)
                .ok();
            let value = element
                .GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
                .ok();
            let value_read_only = value
                .as_ref()
                .and_then(|value| value.CurrentIsReadOnly().ok())
                .map(|readonly| readonly.as_bool());
            // A writable ValuePattern alone can describe a selector, such
            // as a non-editable combo box. Allow that fallback only for Edit.
            if value_read_only == Some(true) || (kind != UIA_EditControlTypeId && text.is_none()) {
                return None;
            }
            let active = element
                .GetCurrentPatternAs::<IUIAutomationTextPattern2>(UIA_TextPattern2Id)
                .ok()
                .and_then(|pattern| {
                    let mut active = BOOL::default();
                    let caret = pattern.GetCaretRange(&mut active).ok()?;
                    Some((active.as_bool(), caret))
                });
            let caret = match active {
                Some((false, _)) => return None,
                Some((true, caret)) => Some(caret),
                None => text.as_ref().and_then(|text| {
                    let selection = text.GetSelection().ok()?;
                    if selection.Length().ok()? != 1 {
                        return None;
                    }
                    let range = selection.GetElement(0).ok()?;
                    is_empty(&range)?.then_some(range)
                }),
            };
            let caret_read_only = caret.as_ref().and_then(text_read_only);
            let document = || {
                text.as_ref()
                    .and_then(|pattern| pattern.DocumentRange().ok())
            };
            if !allows_text_anchor(caret_read_only, value_read_only, || {
                document().as_ref().and_then(text_read_only)
            }) {
                return None;
            }
            let bounds = element.CurrentBoundingRectangle().ok()?;
            let inside = |point: &Point| contains_caret(bounds, *point);
            if let Some(point) = caret
                .as_ref()
                .and_then(|range| self.range_position(range))
                .filter(inside)
                .or_else(|| native.filter(inside))
                .or_else(|| msaa_position(focus).filter(inside))
            {
                return Some(point);
            }
            if kind != UIA_EditControlTypeId && kind != UIA_DocumentControlTypeId
                || element.CurrentIsPassword().unwrap_or_default().as_bool()
            {
                return None;
            }
            let empty = document().as_ref().and_then(is_empty).unwrap_or(false)
                || (kind == UIA_EditControlTypeId
                    && value.is_some_and(|value| {
                        value.CurrentValue().is_ok_and(|text| text.is_empty())
                    }));
            empty
                .then(|| empty_edit_position(bounds, focus))
                .filter(inside)
        }
    }

    fn range_position(&self, caret: &IUIAutomationTextRange) -> Option<Point> {
        unsafe {
            if let Some(rect) = self.range_rect(caret) {
                return Some(anchor(rect, false));
            }
            // Providers can return no rectangle for a zero-length range. Use
            // the leading edge of the next glyph or trailing edge of the last.
            let next = caret.Clone().ok()?;
            if next
                .MoveEndpointByUnit(TextPatternRangeEndpoint_End, TextUnit_Character, 1)
                .is_ok_and(|moved| moved > 0)
                && let Some(rect) = self.range_rect(&next)
            {
                return Some(anchor(rect, false));
            }
            let previous = caret.Clone().ok()?;
            if previous
                .MoveEndpointByUnit(TextPatternRangeEndpoint_Start, TextUnit_Character, -1)
                .is_ok_and(|moved| moved < 0)
                && let Some(rect) = self.range_rect(&previous)
            {
                return Some(anchor(rect, true));
            }
            // Chromium providers sometimes only produce bounds after expanding the range.
            let expanded = caret.Clone().ok()?;
            expanded.ExpandToEnclosingUnit(TextUnit_Character).ok()?;
            let at_end = expanded
                .CompareEndpoints(
                    TextPatternRangeEndpoint_End,
                    caret,
                    TextPatternRangeEndpoint_Start,
                )
                .ok()?
                <= 0;
            self.range_rect(&expanded).map(|rect| anchor(rect, at_end))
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
            if count != 1 {
                return None;
            }
            let rect = *rects.0.as_ref()?;
            (rect.bottom > rect.top && rect.right >= rect.left).then_some(rect)
        }
    }
}

fn empty_edit_position(bounds: RECT, focus: IndicatorFocus) -> Point {
    let dpi = unsafe { windows::Win32::UI::HiDpi::GetDpiForWindow(focus.window()) };
    let units = dpi.max(96) as f32 / 96.;
    Point::new(
        bounds.left as f32 + (5. * units).min((bounds.right - bounds.left) as f32 / 2.),
        bounds.top as f32 + (19. * units).min((bounds.bottom - bounds.top) as f32 * 0.75),
    )
}

fn allows_text_anchor(
    caret: Option<bool>,
    value: Option<bool>,
    document: impl FnOnce() -> Option<bool>,
) -> bool {
    // A caret/selection indicates a position. Only an editable range or
    // control allows that position to take precedence over the mouse.
    value != Some(true) && caret.or(value).or_else(document) == Some(false)
}

fn text_read_only(range: &IUIAutomationTextRange) -> Option<bool> {
    unsafe {
        range
            .GetAttributeValue(UIA_IsReadOnlyAttributeId)
            .ok()
            .and_then(|readonly| bool::try_from(&readonly).ok())
    }
}

fn msaa_position(focus: IndicatorFocus) -> Option<Point> {
    let mut object = null_mut();
    let (mut x, mut y, mut width, mut height) = (0, 0, 0, 0);
    // SAFETY: The OBJID_CARET result is an owned IAccessible on this COM worker.
    unsafe {
        if SendMessageTimeoutW(
            focus.control(),
            WM_NULL,
            WPARAM(0),
            LPARAM(0),
            SMTO_ABORTIFHUNG | SMTO_BLOCK,
            32,
            None,
        )
        .0 == 0
        {
            return None;
        }
        AccessibleObjectFromWindow(
            focus.control(),
            OBJID_CARET.0 as u32,
            &IAccessible::IID,
            &mut object,
        )
        .ok()?;
        if object.is_null() {
            return None;
        }
        let caret = IAccessible::from_raw(object);
        caret
            .accLocation(
                &mut x,
                &mut y,
                &mut width,
                &mut height,
                &VARIANT::from(CHILDID_SELF as i32),
            )
            .ok()?;
        let mut bounds = RECT::default();
        GetWindowRect(focus.window(), &mut bounds).ok()?;
        let bottom = y.saturating_add(height);
        (height > 1
            && width >= 0
            && x >= bounds.left
            && x < bounds.right
            && y >= bounds.top
            && bottom <= bounds.bottom)
            .then(|| Point::new(x as f32, bottom as f32))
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
    use super::{
        ES_READONLY, RECT, WindowsCaretReader, allows_text_anchor, contains_caret, native_editable,
    };
    use snip_core::{
        geometry::Point,
        ime::{IndicatorConfig, IndicatorPosition},
    };

    #[test]
    fn ui_automation_client_initializes_on_the_worker_thread() {
        std::thread::spawn(|| assert!(WindowsCaretReader::new().is_some()))
            .join()
            .unwrap();
    }

    #[test]
    fn read_only_and_unverified_positions_keep_the_mouse_indicator() {
        let caret_rect = Point::new(200., 120.);
        let mouse = Point::new(430., 270.);
        let mut config = IndicatorConfig::default();
        for (caret, value, document) in [
            (Some(true), Some(false), Some(false)),
            (Some(false), Some(true), None),
            (None, None, Some(true)),
            (None, None, None),
        ] {
            let position = allows_text_anchor(caret, value, || document).then_some(caret_rect);
            assert_eq!(config.anchor(position, Some(mouse)), Some((mouse, false)));
        }
        config.position = IndicatorPosition::CaretOnly;
        assert_eq!(config.anchor(None, Some(mouse)), None);
        assert!(allows_text_anchor(Some(false), None, || Some(true)));
        assert!(allows_text_anchor(None, Some(false), || None));
    }

    #[test]
    fn native_edit_shortcut_rejects_read_only_controls_and_selection_carets() {
        let wide = |name: &str| name.encode_utf16().collect::<Vec<_>>();
        assert_eq!(native_editable(&wide("Edit"), 0), Some(true));
        assert_eq!(
            native_editable(&wide("RICHEDIT50W"), ES_READONLY as isize),
            Some(false)
        );
        assert_eq!(native_editable(&wide("SysListView32"), 0), None);
        assert_eq!(native_editable(&wide("EditDecoration"), 0), None);
        let rect = RECT {
            left: 30,
            top: 70,
            right: 160,
            bottom: 92,
        };
        assert!(contains_caret(rect, Point::new(160., 92.)));
        assert!(!contains_caret(rect, Point::new(160., 95.)));
    }
}
