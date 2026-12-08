use crate::InputMode;
use objc2::MainThreadMarker;
use objc2_app_kit::NSWorkspace;
use objc2_core_foundation::{
    CFArray, CFDictionary, CFEqual, CFGetTypeID, CFNotificationCenter,
    CFNotificationSuspensionBehavior, CFRange, CFRetained, CFString, CFType, CFTypeID, CGPoint,
    CGRect, CGSize,
};
use objc2_core_graphics::{
    CGDisplayBounds, CGEventFlags, CGEventSource, CGEventSourceStateID, CGGetDisplaysWithPoint,
};
use snip_core::geometry::{Point, Rect};
use std::{
    collections::HashSet,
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

#[derive(Clone, Copy)]
pub struct MacInputMode {
    pub layout: InputMode,
    pub wind_input: bool,
}

impl MacInputMode {
    fn from_source(source: &str, language: &str, squirrel_ascii: Option<bool>) -> Option<Self> {
        let wind_input = matches!(
            source,
            "to.feng.inputmethod.WindInput" | "to.feng.inputmethod.WindInput.mode"
        );
        let layout = InputMode::from_language(&input_language(source, language, squirrel_ascii))?;
        Some(Self { layout, wind_input })
    }

    pub fn resolve(self, wind_mode: Option<InputMode>) -> InputMode {
        if self.wind_input {
            wind_mode.unwrap_or(self.layout)
        } else {
            self.layout
        }
    }
}

impl InputModeReader {
    pub fn sample(&mut self, focused_pid: Option<i32>) -> Option<MacInputMode> {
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
        MacInputMode::from_source(&source_id, &language, rime_mode)
    }
}

pub fn foreground_application_pid() -> Option<i32> {
    NSWorkspace::sharedWorkspace()
        .frontmostApplication()
        .map(|app| app.processIdentifier())
}

pub fn caps_lock_active() -> bool {
    CGEventSource::flags_state(CGEventSourceStateID::CombinedSessionState)
        .contains(CGEventFlags::MaskAlphaShift)
}

pub fn indicator_display_at(point: Point) -> Option<Rect> {
    let mut id = 0;
    let mut count = 0;
    let location = CGPoint::new(f64::from(point.x), f64::from(point.y));
    // SAFETY: Both output pointers reference initialized storage; room for one ID.
    let error = unsafe { CGGetDisplaysWithPoint(location, 1, &mut id, &mut count) };
    if error.0 != 0 || count == 0 {
        return None;
    }
    let bounds = CGDisplayBounds(id);
    Some(Rect::new(
        bounds.origin.x as f32,
        bounds.origin.y as f32,
        bounds.size.width as f32,
        bounds.size.height as f32,
    ))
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
    fn AXUIElementIsAttributeSettable(
        element: &CFType,
        attribute: &CFString,
        settable: &mut u8,
    ) -> i32;
    fn AXUIElementSetAttributeValue(element: &CFType, attribute: &CFString, value: &CFType) -> i32;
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

#[derive(Default)]
pub struct MacCaretReader {
    requested_browsers: HashSet<i32>,
}

impl MacCaretReader {
    pub fn position(&mut self, foreground_pid: Option<i32>) -> Option<MacCaretPosition> {
        if !crate::accessibility_permission() {
            return None;
        }
        match focused_caret(foreground_pid) {
            Caret::Found(point) => Some(point),
            Caret::Protected => None,
            Caret::Missing => {
                if let Some(pid) = foreground_pid {
                    self.request_browser_accessibility(pid);
                }
                None
            }
        }
    }

    fn request_browser_accessibility(&mut self, pid: i32) {
        if self.requested_browsers.contains(&pid) {
            return;
        }
        let Some(frontmost) = NSWorkspace::sharedWorkspace().frontmostApplication() else {
            return;
        };
        if frontmost.processIdentifier() != pid {
            return;
        }
        let Some(identifier) = frontmost.bundleIdentifier() else {
            return;
        };
        if !is_chromium_browser(&identifier.to_string()) {
            return;
        }
        self.requested_browsers.insert(pid);
        // SAFETY: The create call returns an owned AX element. Property access
        // happens on the indicator worker and only after Accessibility approval.
        let Some(app) = (unsafe {
            NonNull::new(AXUIElementCreateApplication(pid)).map(|ptr| CFRetained::from_raw(ptr))
        }) else {
            return;
        };
        unsafe { AXUIElementSetMessagingTimeout(&app, 0.12) };
        const ENHANCED: &str = "AXEnhancedUserInterface";
        if attribute(&app, ENHANCED)
            .and_then(|value| value.downcast::<objc2_core_foundation::CFBoolean>().ok())
            .is_some_and(|value| value.value())
        {
            return;
        }
        let name = CFString::from_str(ENHANCED);
        let mut settable = 0;
        // Chromium handles the request before delegating to AppKit and enables
        // renderer accessibility after a debounce. Retrying each tick would
        // repeatedly restart that debounce.
        unsafe {
            if AXUIElementIsAttributeSettable(&app, &name, &mut settable) == 0
                && settable != 0
                && let Some(enabled) = objc2_core_foundation::kCFBooleanTrue
            {
                AXUIElementSetAttributeValue(&app, &name, enabled);
            }
        }
    }
}

fn is_chromium_browser(id: &str) -> bool {
    [
        "com.google.Chrome",
        "org.chromium.Chromium",
        "com.microsoft.edgemac",
        "com.brave.Browser",
    ]
    .into_iter()
    .any(|prefix| {
        id == prefix
            || id
                .strip_prefix(prefix)
                .is_some_and(|variant| variant.starts_with('.'))
    })
}

fn focused_caret(foreground_pid: Option<i32>) -> Caret {
    // AppKit and web renderers can return different proxies from the app and
    // the system-wide focus query. Try the other one if the first has no caret.
    // SAFETY: Both create calls return owned AX objects.
    let system =
        unsafe { NonNull::new(AXUIElementCreateSystemWide()).map(|p| CFRetained::from_raw(p)) };
    let focused = system.as_deref().and_then(|system| {
        unsafe { AXUIElementSetMessagingTimeout(system, 0.12) };
        focused_element(system)
    });
    if let Some(element) = &focused {
        match caret_from_element(element) {
            caret @ (Caret::Found(_) | Caret::Protected) => return caret,
            Caret::Missing => {}
        }
    }
    let element = foreground_pid.and_then(|pid| {
        let app = unsafe { CFRetained::from_raw(NonNull::new(AXUIElementCreateApplication(pid))?) };
        unsafe { AXUIElementSetMessagingTimeout(&app, 0.12) };
        focused_element(&app)
    });
    let Some(element) = element else {
        return Caret::Missing;
    };
    if focused
        .as_ref()
        .is_some_and(|other| CFEqual(Some(other), Some(&element)))
    {
        return Caret::Missing;
    }
    caret_from_element(&element)
}

enum Caret {
    Found(MacCaretPosition),
    Missing,
    Protected,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MacCaretPosition {
    pub bottom: Point,
    pub top: f32,
}

impl MacCaretPosition {
    pub fn display_point(self) -> Point {
        Point::new(
            self.bottom.x,
            self.bottom.y - ((self.bottom.y - self.top) / 2.).clamp(0., 0.5),
        )
    }
}

fn caret_from_element(element: &CFType) -> Caret {
    unsafe { AXUIElementSetMessagingTimeout(element, 0.12) };
    if attribute(element, "AXSubrole")
        .and_then(|value| value.downcast::<CFString>().ok())
        .is_some_and(|role| role.to_string() == "AXSecureTextField")
    {
        return Caret::Protected;
    }
    let selected = attribute(element, "AXSelectedTextRange")
        .and_then(|value| value_at::<CFRange>(&value))
        .or_else(|| {
            let ranges = attribute(element, "AXSelectedTextRanges")?
                .downcast::<CFArray>()
                .ok()?;
            if ranges.len() != 1 {
                return None;
            }
            // SAFETY: The slot is checked above and remains owned by the array.
            value_at(unsafe { ranges.value_at_index(0).cast::<CFType>().as_ref()? })
        });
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
            value_at(&*parameterized(element, "AXBoundsForRange", &input)?)
        },
        || {
            let markers = attribute(element, "AXSelectedTextMarkerRange")?;
            value_at(&*parameterized(
                element,
                "AXBoundsForTextMarkerRange",
                &markers,
            )?)
        },
        || empty_text_anchor(element, selected),
        |point| indicator_display_at(point).is_some(),
    )
    .map_or(Caret::Missing, Caret::Found)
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
    empty_anchor: impl FnOnce() -> Option<MacCaretPosition>,
    visible: impl Fn(Point) -> bool,
) -> Option<MacCaretPosition> {
    let anchor = |rect: Option<CGRect>, end: bool| {
        let rect = rect.and_then(usable)?;
        let caret = MacCaretPosition {
            bottom: Point::new(
                (rect.origin.x + if end { rect.size.width } else { 0. }) as f32,
                (rect.origin.y + rect.size.height) as f32,
            ),
            top: rect.origin.y as f32,
        };
        visible(caret.display_point()).then_some(caret)
    };
    let offset = selected
        .filter(|r| r.location >= 0 && r.length >= 0)
        .and_then(|r| r.location.checked_add(r.length));
    let mut empty_anchor = Some(empty_anchor);
    let mut empty = None;
    let mut nearby = None;
    if let Some(offset) = offset
        && let Some(mut rect) = range_bounds(CFRange::new(offset, 0)).and_then(usable)
    {
        if rect.size.width == 0. {
            let after = range_bounds(CFRange::new(offset, 1)).and_then(usable);
            let before = (offset > 0
                && after.is_none_or(|glyph| (glyph.origin.y - rect.origin.y).abs() > 2.))
            .then(|| range_bounds(CFRange::new(offset - 1, 1)))
            .flatten()
            .and_then(usable);
            nearby = Some((after, before));
            if let Some(line) = appkit_insertion_line(rect, after, before) {
                rect.origin.y = line.origin.y;
                rect.size.height = line.size.height;
            } else if offset == 0 && after.is_none() {
                empty = empty_anchor.take().and_then(|read| read());
                if let Some(field) = empty {
                    let bottom = rect.origin.y + rect.size.height;
                    if rect.origin.y + 2. < f64::from(field.top) && bottom >= f64::from(field.top) {
                        rect.origin.y = bottom;
                    }
                }
            }
        }
        if let Some(point) = anchor(Some(rect), false) {
            return Some(point);
        }
    }
    if let Some(point) = anchor(marker_bounds(), true) {
        return Some(point);
    }
    if let Some(caret) = offset {
        let (after, before) = nearby.unwrap_or_else(|| {
            (
                range_bounds(CFRange::new(caret, 1)),
                (caret > 0)
                    .then(|| range_bounds(CFRange::new(caret - 1, 1)))
                    .flatten(),
            )
        });
        if let Some(point) = anchor(after, false) {
            return Some(point);
        }
        if let Some(point) = anchor(before, true) {
            return Some(point);
        }
    }
    empty
        .or_else(|| empty_anchor.and_then(|read| read()))
        .filter(|caret| visible(caret.display_point()))
}

fn appkit_insertion_line(
    caret: CGRect,
    after: Option<CGRect>,
    before: Option<CGRect>,
) -> Option<CGRect> {
    // NSTextView can return the line above its insertion point for a zero-length
    // range. Adjacent glyph bounds are in the actual line. Require the same
    // horizontal insertion edge and a full line of displacement to recognize it.
    let mut candidates =
        [(after, false), (before, true)]
            .into_iter()
            .filter_map(|(glyph, right)| {
                let glyph = glyph?;
                let edge = glyph.origin.x + if right { glyph.size.width } else { 0. };
                (glyph.size.width > 0. && (edge - caret.origin.x).abs() <= 2.).then_some(glyph)
            });
    if candidates
        .clone()
        .any(|glyph| (glyph.origin.y - caret.origin.y).abs() <= 2.)
    {
        return None;
    }
    candidates.find(|glyph| {
        (glyph.origin.y - (caret.origin.y + caret.size.height)).abs() <= 2.
            && (glyph.size.height - caret.size.height).abs() <= 2.
    })
}

fn empty_text_anchor(element: &CFType, selected: Option<CFRange>) -> Option<MacCaretPosition> {
    use objc2_core_foundation::CFNumber;
    let role = attribute(element, "AXRole")?
        .downcast::<CFString>()
        .ok()?
        .to_string();
    if !matches!(role.as_str(), "AXTextField" | "AXTextArea" | "AXComboBox") {
        return None;
    }
    let count = attribute(element, "AXNumberOfCharacters")
        .and_then(|value| value.downcast::<CFNumber>().ok())
        .and_then(|value| value.as_i64());
    let empty = count.map_or_else(
        || {
            matches!(
                selected,
                Some(CFRange {
                    location: 0,
                    length: 0
                })
            ) && attribute(element, "AXVisibleCharacterRange")
                .and_then(|value| value_at::<CFRange>(&value))
                .is_some_and(|range| range.location == 0 && range.length == 0)
        },
        |count| count == 0,
    );
    if !empty {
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
    Some(MacCaretPosition {
        bottom: Point::new(
            (position.x + size.width.min(6.)) as f32,
            (position.y + line_bottom) as f32,
        ),
        top: position.y as f32,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wind_input_english_overrides_its_chinese_system_locale() {
        let wind = "to.feng.inputmethod.WindInput.mode";
        let sample = MacInputMode::from_source(wind, "zh-Hans", None).unwrap();
        let english = InputMode::from_language("en");
        assert_eq!(sample.resolve(english).language, "en");
        assert_eq!(sample.resolve(None).language, "zh");
        let other = MacInputMode::from_source("unrelated.input.method", "zh-Hans", None).unwrap();
        assert_eq!(other.resolve(english).language, "zh");
    }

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
                || None,
                |_| true,
            ),
            Some(MacCaretPosition {
                bottom: Point::new(150., 98.),
                top: 80.
            }),
        );
        assert_eq!(
            locate_caret(
                selected,
                |range| (range.location == 4 && range.length == 1).then_some(rect),
                || None,
                || None,
                |_| true,
            ),
            Some(MacCaretPosition {
                bottom: Point::new(150., 98.),
                top: 80.
            }),
        );
        let caret = MacCaretPosition {
            bottom: Point::new(12., 32.),
            top: 12.,
        };
        assert_eq!(
            locate_caret(None, |_| None, || None, || Some(caret), |_| true),
            Some(caret),
        );
    }

    #[test]
    fn appkit_collapsed_range_is_aligned_to_the_glyph_line() {
        let collapsed = CGRect::new(CGPoint::new(195., 216.), CGSize::new(0., 56.));
        let glyph = CGRect::new(CGPoint::new(195., 272.), CGSize::new(29.67, 56.));
        let caret = locate_caret(
            Some(CFRange::new(0, 0)),
            |range| Some(if range.length == 0 { collapsed } else { glyph }),
            || None,
            || None,
            |_| true,
        );
        assert_eq!(
            caret,
            Some(MacCaretPosition {
                bottom: Point::new(195., 328.),
                top: 272.
            })
        );
    }

    #[test]
    fn an_empty_appkit_field_uses_the_insertion_height_instead_of_an_estimate() {
        let collapsed = CGRect::new(CGPoint::new(195., 216.), CGSize::new(0., 56.));
        let field = MacCaretPosition {
            bottom: Point::new(186., 282.),
            top: 260.,
        };
        let caret = locate_caret(
            Some(CFRange::new(0, 0)),
            |range| (range.length == 0).then_some(collapsed),
            || None,
            || Some(field),
            |_| true,
        );
        assert_eq!(
            caret,
            Some(MacCaretPosition {
                bottom: Point::new(195., 328.),
                top: 272.
            })
        );
    }

    #[test]
    fn a_browser_range_on_the_right_line_is_preserved() {
        let collapsed = CGRect::new(CGPoint::new(195., 272.), CGSize::new(0., 56.));
        let glyph = CGRect::new(CGPoint::new(195., 272.), CGSize::new(20., 56.));
        let caret = locate_caret(
            Some(CFRange::new(0, 0)),
            |range| Some(if range.length == 0 { collapsed } else { glyph }),
            || None,
            || None,
            |_| true,
        );
        assert_eq!(
            caret,
            Some(MacCaretPosition {
                bottom: Point::new(195., 328.),
                top: 272.
            })
        );
    }

    #[test]
    fn an_offscreen_ax_range_does_not_mask_a_visible_browser_marker() {
        let offscreen = CGRect::new(CGPoint::new(-4000., -4000.), CGSize::new(0., 18.));
        let marker = CGRect::new(CGPoint::new(140., 80.), CGSize::new(10., 18.));
        let screen = Rect::new(0., 0., 1440., 900.);
        assert_eq!(
            locate_caret(
                Some(CFRange::new(0, 0)),
                |_| Some(offscreen),
                || Some(marker),
                || None,
                |point| screen.contains(point)
            ),
            Some(MacCaretPosition {
                bottom: Point::new(150., 98.),
                top: 80.
            })
        );
    }
}
