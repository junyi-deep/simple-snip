use crate::InputMode;
use objc2::MainThreadMarker;
use objc2_app_kit::NSWorkspace;
use objc2_core_foundation::{
    CFArray, CFDictionary, CFGetTypeID, CFNotificationCenter, CFNotificationSuspensionBehavior,
    CFRange, CFRetained, CFString, CFType, CFTypeID, CGPoint, CGRect, CGSize,
};
use objc2_core_graphics::{CGEventFlags, CGEventSource, CGEventSourceStateID};
use snip_core::geometry::Point;
use std::{
    ffi::c_void,
    ptr::{NonNull, from_mut, from_ref, null, null_mut},
    sync::atomic::{AtomicU8, Ordering},
    time::{Duration, Instant},
};

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn TISCopyCurrentKeyboardInputSource() -> *mut CFType;
    fn TISGetInputSourceProperty(source: &CFType, key: &CFString) -> *const CFType;
    static kTISPropertyInputSourceID: &'static CFString;
    static kTISPropertyInputSourceLanguages: &'static CFString;
}

#[derive(Default)]
pub struct InputModeReader {
    squirrel: Option<Squirrel>,
}

impl InputModeReader {
    pub fn sample(&mut self, focused_pid: Option<i32>) -> Option<InputMode> {
        MainThreadMarker::new()?;
        // SAFETY: TIS returns an owned source and borrowed, typed CF properties.
        let (source_id, language) = unsafe {
            let source = CFRetained::from_raw(NonNull::new(TISCopyCurrentKeyboardInputSource())?);
            let id = TISGetInputSourceProperty(&source, kTISPropertyInputSourceID)
                .as_ref()?
                .downcast_ref::<CFString>()?
                .to_string();
            let languages = TISGetInputSourceProperty(&source, kTISPropertyInputSourceLanguages)
                .as_ref()
                .and_then(|value| value.downcast_ref::<CFArray>());
            let language = languages
                .filter(|values| !values.is_empty())
                .and_then(|values| values.value_at_index(0).cast::<CFType>().as_ref())
                .and_then(|value| value.downcast_ref::<CFString>())
                .map_or_else(|| "und".to_owned(), ToString::to_string);
            (id, language)
        };
        let rime_mode = if is_squirrel(&source_id) {
            if self.squirrel.is_none() {
                self.squirrel = Squirrel::observe();
            }
            self.squirrel
                .as_mut()
                .and_then(|squirrel| squirrel.ascii_mode(focused_pid))
        } else {
            self.squirrel = None;
            None
        };
        Some(InputMode {
            language: input_language(&source_id, &language, rime_mode),
            caps_lock: CGEventSource::flags_state(CGEventSourceStateID::CombinedSessionState)
                .contains(CGEventFlags::MaskAlphaShift),
        })
    }
}

pub fn foreground_application_pid() -> Option<i32> {
    NSWorkspace::sharedWorkspace()
        .frontmostApplication()
        .map(|app| app.processIdentifier())
}

fn is_squirrel(source: &str) -> bool {
    const ID: &str = "im.rime.inputmethod.Squirrel";
    source == ID
        || source
            .strip_prefix(ID)
            .is_some_and(|tail| tail.starts_with('.'))
}

fn input_language(source: &str, language: &str, ascii: Option<bool>) -> String {
    if is_squirrel(source) && ascii == Some(true) {
        "en".to_owned()
    } else {
        language
            .split(['-', '_'])
            .next()
            .unwrap_or("und")
            .to_ascii_lowercase()
    }
}

struct Squirrel {
    center: CFRetained<CFNotificationCenter>,
    request: CFRetained<CFString>,
    response: CFRetained<CFString>,
    received: Box<AtomicU8>,
    focused_pid: Option<i32>,
    last_request: Option<Instant>,
    sample: Option<(bool, Instant)>,
}

impl Squirrel {
    fn observe() -> Option<Self> {
        let center = CFNotificationCenter::distributed_center()?;
        let observer = Self {
            center,
            request: CFString::from_str("SquirrelGetASCIIModeNotification"),
            response: CFString::from_str("SquirrelASCIIModeResponse"),
            received: Box::new(AtomicU8::new(0)),
            focused_pid: None,
            last_request: None,
            sample: None,
        };
        // SAFETY: A boxed observer remains stable until the main-run-loop
        // registration is removed in Drop. Distributed notifications use CF strings.
        unsafe {
            observer.center.add_observer(
                from_ref(observer.received.as_ref()).cast(),
                Some(squirrel_response),
                Some(&observer.response),
                null(),
                CFNotificationSuspensionBehavior::DeliverImmediately,
            );
        }
        Some(observer)
    }

    fn ascii_mode(&mut self, focused_pid: Option<i32>) -> Option<bool> {
        let now = Instant::now();
        if self.focused_pid != focused_pid {
            self.focused_pid = focused_pid;
            self.last_request = None;
            self.sample = None;
            self.received.store(0, Ordering::Relaxed);
        }
        match self.received.swap(0, Ordering::Relaxed) {
            1 => self.sample = Some((true, now)),
            2 => self.sample = Some((false, now)),
            _ => {}
        }
        if self
            .last_request
            .is_none_or(|time| time.elapsed() >= Duration::from_millis(150))
        {
            self.last_request = Some(now);
            // SAFETY: This is the same read-only request as Squirrel's --getascii.
            unsafe {
                self.center
                    .post_notification(Some(&self.request), null(), None, true)
            };
        }
        self.sample
            .filter(|(_, time)| now.duration_since(*time) < Duration::from_millis(600))
            .map(|(ascii, _)| ascii)
    }
}

impl Drop for Squirrel {
    fn drop(&mut self) {
        // SAFETY: Remove precisely this registration before releasing its context.
        unsafe {
            self.center.remove_observer(
                from_ref(self.received.as_ref()).cast(),
                Some(&self.response),
                null(),
            );
        }
    }
}

unsafe extern "C-unwind" fn squirrel_response(
    _: *mut CFNotificationCenter,
    observer: *mut c_void,
    _: *const CFString,
    object: *const c_void,
    _: *const CFDictionary,
) {
    // SAFETY: The registered context and callback object outlive this callback.
    let (Some(received), Some(mode)) = (unsafe {
        (
            observer.cast::<AtomicU8>().as_ref(),
            object.cast::<CFString>().as_ref(),
        )
    }) else {
        return;
    };
    match mode.to_string().as_str() {
        "ascii" => received.store(1, Ordering::Relaxed),
        "nascii" => received.store(2, Ordering::Relaxed),
        _ => {}
    }
}

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXUIElementCreateSystemWide() -> *mut CFType;
    fn AXUIElementCreateApplication(pid: i32) -> *mut CFType;
    fn AXUIElementGetTypeID() -> CFTypeID;
    fn AXUIElementSetMessagingTimeout(element: &CFType, seconds: f32) -> i32;
    fn AXUIElementCopyAttributeValue(
        element: &CFType,
        attribute: &CFString,
        out: *mut *mut CFType,
    ) -> i32;
    fn AXUIElementCopyParameterizedAttributeValue(
        element: &CFType,
        attribute: &CFString,
        value: &CFType,
        out: *mut *mut CFType,
    ) -> i32;
    fn AXValueCreate(kind: u32, value: *const c_void) -> *mut CFType;
    fn AXValueGetValue(value: &CFType, kind: u32, out: *mut c_void) -> bool;
    fn AXValueGetTypeID() -> CFTypeID;
}

const AX_POINT: u32 = 1;
const AX_SIZE: u32 = 2;
const AX_RECT: u32 = 3;
const AX_RANGE: u32 = 4;

fn attribute(element: &CFType, name: &str) -> Option<CFRetained<CFType>> {
    let mut out = null_mut();
    // SAFETY: A successful AX copy hands ownership of its result to this call.
    unsafe {
        if AXUIElementCopyAttributeValue(element, &CFString::from_str(name), &mut out) != 0 {
            return None;
        }
        Some(CFRetained::from_raw(NonNull::new(out)?))
    }
}

fn parameterized(element: &CFType, name: &str, value: &CFType) -> Option<CFRetained<CFType>> {
    let mut out = null_mut();
    // SAFETY: The value is retained by the caller until the AX copy returns.
    unsafe {
        if AXUIElementCopyParameterizedAttributeValue(
            element,
            &CFString::from_str(name),
            value,
            &mut out,
        ) != 0
        {
            return None;
        }
        Some(CFRetained::from_raw(NonNull::new(out)?))
    }
}

trait AxValue: Sized {
    const KIND: u32;
    fn empty() -> Self;
}

impl AxValue for CFRange {
    const KIND: u32 = AX_RANGE;
    fn empty() -> Self {
        Self::new(0, 0)
    }
}
impl AxValue for CGPoint {
    const KIND: u32 = AX_POINT;
    fn empty() -> Self {
        Self::default()
    }
}
impl AxValue for CGSize {
    const KIND: u32 = AX_SIZE;
    fn empty() -> Self {
        Self::default()
    }
}
impl AxValue for CGRect {
    const KIND: u32 = AX_RECT;
    fn empty() -> Self {
        Self::default()
    }
}

fn value_at<T: AxValue>(value: &CFType) -> Option<T> {
    let mut output = T::empty();
    // SAFETY: Private AxValue implementations pair each output with its C
    // layout. AXValueGetValue checks that the wrapped value has that kind.
    unsafe {
        if CFGetTypeID(Some(value)) == AXValueGetTypeID()
            && AXValueGetValue(value, T::KIND, from_mut(&mut output).cast())
        {
            Some(output)
        } else {
            None
        }
    }
}

fn focused_element(root: &CFType) -> Option<CFRetained<CFType>> {
    let value = attribute(root, "AXFocusedUIElement")?;
    // SAFETY: The value is a live CF object copied by the AX API.
    (CFGetTypeID(Some(&value)) == unsafe { AXUIElementGetTypeID() }).then_some(value)
}

pub fn caret_position(foreground_pid: Option<i32>) -> Option<Point> {
    if !crate::accessibility_permission() {
        return None;
    }
    // SAFETY: Both AX create calls return owned AX elements. Keep messaging off
    // the GUI thread and bound calls to an unresponsive foreground app.
    let element = unsafe {
        foreground_pid
            .and_then(|pid| NonNull::new(AXUIElementCreateApplication(pid)))
            .and_then(|app| {
                let app = CFRetained::from_raw(app);
                AXUIElementSetMessagingTimeout(&app, 0.12);
                focused_element(&app)
            })
            .or_else(|| {
                let system = CFRetained::from_raw(NonNull::new(AXUIElementCreateSystemWide())?);
                AXUIElementSetMessagingTimeout(&system, 0.12);
                focused_element(&system)
            })?
    };
    unsafe { AXUIElementSetMessagingTimeout(&element, 0.12) };
    if attribute(&element, "AXSubrole")
        .and_then(|value| value.downcast::<CFString>().ok())
        .is_some_and(|role| role.to_string() == "AXSecureTextField")
    {
        return None;
    }
    let selected =
        attribute(&element, "AXSelectedTextRange").and_then(|value| value_at::<CFRange>(&value));
    locate_caret(
        selected,
        |range| {
            // SAFETY: The range pointer is valid for the duration of AXValueCreate.
            let input = unsafe {
                CFRetained::from_raw(NonNull::new(AXValueCreate(
                    AX_RANGE,
                    from_ref(&range).cast(),
                ))?)
            };
            value_at(&*parameterized(&element, "AXBoundsForRange", &input)?)
        },
        || {
            let markers = attribute(&element, "AXSelectedTextMarkerRange")?;
            value_at(&*parameterized(
                &element,
                "AXBoundsForTextMarkerRange",
                &markers,
            )?)
        },
        || empty_text_anchor(&element),
    )
}

fn usable(rect: CGRect) -> Option<CGRect> {
    (rect.origin.x.is_finite()
        && rect.origin.y.is_finite()
        && rect.size.height.is_finite()
        && rect.size.height > 0.
        && rect.size.width.is_finite()
        && rect.size.width >= 0.)
        .then_some(rect)
}

fn locate_caret(
    selected: Option<CFRange>,
    mut range_bounds: impl FnMut(CFRange) -> Option<CGRect>,
    marker_bounds: impl FnOnce() -> Option<CGRect>,
    empty_anchor: impl FnOnce() -> Option<Point>,
) -> Option<Point> {
    let anchor = |rect: CGRect, end: bool| {
        Point::new(
            (rect.origin.x + if end { rect.size.width } else { 0. }) as f32,
            (rect.origin.y + rect.size.height) as f32,
        )
    };
    let offset = selected
        .filter(|r| r.location >= 0 && r.length >= 0)
        .and_then(|r| r.location.checked_add(r.length));
    if let Some(caret) = offset
        && let Some(rect) = range_bounds(CFRange::new(caret, 0)).and_then(usable)
    {
        return Some(anchor(rect, false));
    }
    if let Some(rect) = marker_bounds().and_then(usable) {
        return Some(anchor(rect, true));
    }
    if let Some(caret) = offset {
        if let Some(rect) = range_bounds(CFRange::new(caret, 1)).and_then(usable) {
            return Some(anchor(rect, false));
        }
        if caret > 0
            && let Some(rect) = range_bounds(CFRange::new(caret - 1, 1)).and_then(usable)
        {
            return Some(anchor(rect, true));
        }
    }
    empty_anchor()
}

fn empty_text_anchor(element: &CFType) -> Option<Point> {
    use objc2_core_foundation::CFNumber;
    let role = attribute(element, "AXRole")?
        .downcast::<CFString>()
        .ok()?
        .to_string();
    if !matches!(role.as_str(), "AXTextField" | "AXTextArea" | "AXComboBox") {
        return None;
    }
    let count = attribute(element, "AXNumberOfCharacters")?
        .downcast::<CFNumber>()
        .ok()?;
    if count.as_i64()? != 0 {
        return None;
    }
    let position: CGPoint = value_at(&*attribute(element, "AXPosition")?)?;
    let size: CGSize = value_at(&*attribute(element, "AXSize")?)?;
    usable(CGRect::new(position, size))?;
    let line_bottom = if role == "AXTextArea" {
        size.height.min(22.)
    } else {
        size.height * 0.75
    };
    Some(Point::new(
        (position.x + size.width.min(6.)) as f32,
        (position.y + line_bottom) as f32,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn squirrel_internal_switch_overrides_an_unchanged_system_source() {
        let rime = "im.rime.inputmethod.Squirrel.Hans";
        assert_eq!(input_language(rime, "zh-Hans", Some(true)), "en");
        assert_eq!(input_language(rime, "zh-Hans", Some(false)), "zh");
        assert_eq!(input_language(rime, "zh-Hans", None), "zh");
        assert_eq!(
            input_language("com.apple.inputmethod.Kotoeri", "ja", Some(true)),
            "ja"
        );
    }

    #[test]
    fn empty_range_falls_back_to_browser_markers_or_an_adjacent_glyph() {
        let rect = CGRect::new(CGPoint::new(140., 80.), CGSize::new(10., 18.));
        let selected = Some(CFRange::new(3, 2));
        assert_eq!(
            locate_caret(
                selected,
                |_| Some(CGRect::default()),
                || Some(rect),
                || None
            ),
            Some(Point::new(150., 98.)),
        );
        assert_eq!(
            locate_caret(
                selected,
                |range| (range.location == 4 && range.length == 1).then_some(rect),
                || None,
                || None,
            ),
            Some(Point::new(150., 98.)),
        );
        assert_eq!(
            locate_caret(None, |_| None, || None, || Some(Point::new(12., 32.))),
            Some(Point::new(12., 32.)),
        );
    }
}
