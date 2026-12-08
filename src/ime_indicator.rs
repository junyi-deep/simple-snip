use crate::app::{self, Runtime};
use gpui_kit::{prelude::*, *};
use snip_core::{
    geometry::Point as DesktopPoint,
    ime::{IndicatorConfig, IndicatorPosition, IndicatorShape},
};
use std::time::{Duration, Instant};

const DOT_HOST_SIZE: f32 = 16.;
const MODE_INTERVAL: Duration = Duration::from_millis(32);
const ACCESSIBILITY_INTERVAL: Duration = Duration::from_millis(16);
const MAX_SAMPLE_AGE: Duration = Duration::from_millis(180);
const IDLE_PROBE_INTERVAL: Duration = Duration::from_millis(48);
#[cfg(target_os = "windows")]
const TASKBAR_RESTACK_INTERVAL: Duration = Duration::from_millis(150);

#[cfg(target_os = "macos")]
type CaretPosition = snip_platform::MacCaretPosition;
#[cfg(target_os = "windows")]
type CaretPosition = DesktopPoint;

// Foreign applications can block native accessibility or IME queries. Keep a
// single request in flight and let the desktop frame loop continue independently.
struct Probe<K, V> {
    request: async_channel::Sender<K>,
    response: async_channel::Receiver<(K, Instant, Option<V>)>,
    pending: bool,
    requested: Option<(K, Instant)>,
    latest: Option<(K, Instant, Option<V>)>,
}

impl<K: Copy + Eq + Send + 'static, V: Send + 'static> Probe<K, V> {
    fn start<F>(name: &str, init: impl FnOnce() -> F + Send + 'static) -> Self
    where
        F: FnMut(K) -> Option<V>,
    {
        let (request, requests) = async_channel::bounded(1);
        let (responses, response) = async_channel::bounded(1);
        if let Err(error) = std::thread::Builder::new()
            .name(name.into())
            .spawn(move || {
                let mut query = init();
                while let Ok(key) = requests.recv_blocking() {
                    let result = query(key);
                    if responses.try_send((key, Instant::now(), result)).is_err() {
                        break;
                    }
                }
            })
        {
            tracing::warn!(name, %error, "Could not start input indicator worker");
        }
        Self {
            request,
            response,
            pending: false,
            requested: None,
            latest: None,
        }
    }

    fn sample(&mut self, key: K, interval: Duration) -> Option<&V> {
        if let Ok(result) = self.response.try_recv() {
            self.pending = false;
            self.latest = Some(result);
        }
        let interval = if matches!(&self.latest, Some((target, _, None)) if *target == key) {
            interval.max(IDLE_PROBE_INTERVAL)
        } else {
            interval
        };
        if !self.pending
            && self
                .requested
                .is_none_or(|(target, time)| target != key || time.elapsed() >= interval)
            && self.request.try_send(key).is_ok()
        {
            self.pending = true;
            self.requested = Some((key, Instant::now()));
        }
        self.latest.as_ref().and_then(|(target, time, sample)| {
            (*target == key && time.elapsed() < MAX_SAMPLE_AGE)
                .then_some(sample.as_ref())
                .flatten()
        })
    }
}

#[cfg(target_os = "windows")]
#[derive(Clone, Copy, PartialEq, Eq)]
struct CaretTarget {
    focus: snip_platform::IndicatorFocus,
    revision: u64,
}

#[cfg(target_os = "windows")]
type ModeTarget = (
    snip_platform::IndicatorFocus,
    snip_platform::IndicatorLayout,
);

struct Reader {
    #[cfg(target_os = "windows")]
    caret: Option<Probe<CaretTarget, DesktopPoint>>,
    #[cfg(target_os = "windows")]
    mode: Probe<ModeTarget, snip_platform::ResolvedIndicatorMode>,
    #[cfg(target_os = "windows")]
    focus_events: snip_platform::IndicatorFocusEvents,
    #[cfg(target_os = "windows")]
    last_focus_event: (u64, bool),
    #[cfg(target_os = "windows")]
    caret_revision: u64,
    #[cfg(target_os = "windows")]
    last_layout: Option<snip_platform::IndicatorLayout>,
    #[cfg(target_os = "windows")]
    last_visible_mode: Option<snip_platform::InputMode>,
    #[cfg(target_os = "macos")]
    caret: Option<Probe<Option<i32>, CaretPosition>>,
    #[cfg(target_os = "macos")]
    mode: snip_platform::InputModeReader,
    #[cfg(target_os = "macos")]
    last_mode: Option<(Option<i32>, Instant, Option<snip_platform::MacInputMode>)>,
    #[cfg(target_os = "macos")]
    wind_mode: Option<Probe<Option<i32>, snip_platform::InputMode>>,
}

impl Reader {
    fn new() -> Self {
        Self {
            caret: None,
            #[cfg(target_os = "windows")]
            mode: Probe::start("ime-mode", || {
                |(focus, layout)| snip_platform::input_mode(focus, layout)
            }),
            #[cfg(target_os = "windows")]
            focus_events: snip_platform::IndicatorFocusEvents::watch(),
            #[cfg(target_os = "windows")]
            last_focus_event: (0, false),
            #[cfg(target_os = "windows")]
            caret_revision: 0,
            #[cfg(target_os = "windows")]
            last_layout: None,
            #[cfg(target_os = "windows")]
            last_visible_mode: None,
            #[cfg(target_os = "macos")]
            mode: snip_platform::InputModeReader::default(),
            #[cfg(target_os = "macos")]
            last_mode: None,
            #[cfg(target_os = "macos")]
            wind_mode: None,
        }
    }

    #[cfg(target_os = "windows")]
    fn sample(
        &mut self,
        read_caret: bool,
        interval: Duration,
    ) -> Option<(snip_platform::InputMode, Option<CaretPosition>)> {
        let focus_event = self.focus_events.snapshot();
        if self.last_focus_event != focus_event {
            self.last_focus_event = focus_event;
            self.caret_revision = self.caret_revision.wrapping_add(1);
        }
        let chinese_layout = self
            .last_layout
            .is_some_and(|layout| layout.language() == Some("zh"));
        let Some((focus, source)) = snip_platform::indicator_focus(read_caret || chinese_layout)
        else {
            // A foreground window can be briefly absent during native focus handoffs.
            self.caret_revision = self.caret_revision.wrapping_add(1);
            return self.last_visible_mode.map(|mode| (mode, None));
        };
        use snip_platform::{InputMode, ResolvedIndicatorMode};
        let layout = snip_platform::input_layout(focus);
        let same_layout = self.last_layout == Some(layout);
        self.last_layout = Some(layout);
        let mode = match layout.language() {
            Some("en") => Some(InputMode { language: "en" }),
            language if language.is_some() || layout.needs_resolution() => {
                match self.mode.sample((focus, layout), MODE_INTERVAL).copied() {
                    Some(ResolvedIndicatorMode::Bilingual(mode)) => Some(mode),
                    Some(ResolvedIndicatorMode::OtherLanguage) => None,
                    None if layout.needs_resolution() => self.last_visible_mode,
                    None => self
                        .last_visible_mode
                        .filter(|_| same_layout)
                        .or(Some(InputMode { language: "zh" })),
                }
            }
            _ => None,
        };
        self.last_visible_mode = mode;
        let mode = mode?;
        let caret = if !read_caret {
            self.caret = None;
            None
        } else if focus_event.1 {
            None
        } else {
            match source {
                snip_platform::IndicatorCaret::Unavailable => {
                    self.caret_revision = self.caret_revision.wrapping_add(1);
                    None
                }
                snip_platform::IndicatorCaret::Native(position) => {
                    self.caret_revision = self.caret_revision.wrapping_add(1);
                    Some(position)
                }
                snip_platform::IndicatorCaret::CheckAccessibility(_) => self
                    .caret
                    .get_or_insert_with(|| {
                        Probe::start("ime-uia", || {
                            let reader = snip_platform::WindowsCaretReader::new();
                            move |target: CaretTarget| reader.as_ref()?.position(target.focus)
                        })
                    })
                    .sample(
                        CaretTarget {
                            focus,
                            revision: self.caret_revision,
                        },
                        interval.max(ACCESSIBILITY_INTERVAL),
                    )
                    .copied(),
            }
        };
        Some((mode, caret))
    }

    #[cfg(target_os = "macos")]
    fn sample(
        &mut self,
        read_caret: bool,
        interval: Duration,
    ) -> Option<(snip_platform::InputMode, Option<CaretPosition>)> {
        let pid = snip_platform::foreground_application_pid();
        if self
            .last_mode
            .as_ref()
            .is_none_or(|(last, time, _)| *last != pid || time.elapsed() >= MODE_INTERVAL)
        {
            self.last_mode = Some((pid, Instant::now(), self.mode.sample(pid)));
        }
        let caret = if read_caret {
            self.caret
                .get_or_insert_with(|| {
                    Probe::start("ime-ax", || {
                        let mut reader = snip_platform::MacCaretReader::default();
                        move |pid| reader.position(pid)
                    })
                })
                .sample(pid, interval.max(ACCESSIBILITY_INTERVAL))
                .copied()
        } else {
            self.caret = None;
            None
        };
        let input = self.last_mode.as_ref()?.2?;
        let wind_mode = if input.wind_input {
            self.wind_mode
                .get_or_insert_with(|| {
                    Probe::start("ime-wind", || {
                        let mut reader = snip_platform::WindInputModeReader::default();
                        move |_| reader.sample()
                    })
                })
                .sample(pid, Duration::from_millis(120))
                .copied()
        } else {
            None
        };
        Some((input.resolve(wind_mode), caret))
    }
}

#[derive(Default)]
struct Indicator {
    task: Option<Task<()>>,
    popup: Option<(AnyWindowHandle, Entity<Badge>)>,
}
impl Global for Indicator {}

#[derive(PartialEq)]
struct Appearance {
    color: u32,
    diameter: u8,
    shape: IndicatorShape,
}

struct Badge {
    appearance: Appearance,
    origin: Option<DesktopPoint>,
    visible: bool,
    #[cfg(target_os = "windows")]
    move_pending: bool,
    #[cfg(target_os = "windows")]
    raise_pending: bool,
    #[cfg(target_os = "windows")]
    last_taskbar_raise: Option<Instant>,
}

pub fn display_interval(cx: &App) -> Option<Duration> {
    cx.primary_display()?.refresh_interval()
}

pub fn sync(cx: &mut App) {
    if cx.try_global::<Indicator>().is_none() {
        cx.set_global(Indicator::default());
    }
    if !cx.global::<Runtime>().config.ime.enabled {
        cx.global_mut::<Indicator>().task.take();
        hide(cx);
        return;
    }
    if cx.global::<Indicator>().task.is_some() {
        return;
    }
    let display = display_interval(cx);
    let executor = cx.background_executor().clone();
    let task = cx.spawn(async move |cx| {
        let mut reader = Reader::new();
        let mut config = IndicatorConfig::default();
        let mut last_sample = None;
        #[cfg(target_os = "windows")]
        let mut last_present = None::<Instant>;
        loop {
            let frame_start = Instant::now();
            let interval = cx.update(|cx| {
                let runtime = cx.global::<Runtime>();
                if capture_active(runtime) {
                    last_sample = None;
                    hide(cx);
                    return Duration::from_millis(32);
                }
                if config != runtime.config.ime {
                    last_sample = None;
                    config = runtime.config.ime.clone();
                }
                let interval = config.refresh_interval(display);
                if let Some((mode, caret)) =
                    reader.sample(config.position != IndicatorPosition::Pointer, interval)
                {
                    let pointer = (config.position != IndicatorPosition::CaretOnly)
                        .then(|| snip_platform::cursor_position().ok())
                        .flatten();
                    let caps_lock = snip_platform::caps_lock_active();
                    let sample = (mode, caps_lock, caret, pointer);
                    #[cfg(target_os = "windows")]
                    let refresh_layer = pointer.is_some()
                        && last_present
                            .is_none_or(|time| time.elapsed() >= TASKBAR_RESTACK_INTERVAL);
                    #[cfg(target_os = "macos")]
                    let refresh_layer = false;
                    if last_sample == Some(sample) && visible(cx) && !refresh_layer {
                        return interval.max(Duration::from_millis(16));
                    }
                    last_sample = Some(sample);
                    #[cfg(target_os = "windows")]
                    {
                        last_present = Some(Instant::now());
                    }
                    present(&config, &mode, caps_lock, caret, pointer, cx);
                } else {
                    last_sample = None;
                    hide(cx);
                    return interval.max(Duration::from_millis(16));
                }
                interval
            });
            let remaining = interval.saturating_sub(frame_start.elapsed());
            executor
                .timer(remaining.max(Duration::from_millis(1)))
                .await;
        }
    });
    cx.global_mut::<Indicator>().task = Some(task);
}

fn capture_active(runtime: &Runtime) -> bool {
    runtime.capture_busy || !runtime.overlays.is_empty() || runtime.capture_task.is_some()
}

pub fn visible(cx: &App) -> bool {
    cx.try_global::<Indicator>()
        .and_then(|state| state.popup.as_ref())
        .is_some_and(|(_, view)| view.read(cx).visible)
}

pub fn hide(cx: &mut App) {
    let Some((handle, view)) = cx
        .try_global::<Indicator>()
        .and_then(|state| state.popup.clone())
    else {
        return;
    };
    if view.read(cx).visible {
        let _ = handle.update(cx, |_, w, cx| {
            if let Ok(raw) = app::raw(w) {
                let _ = snip_platform::show_window(raw, false);
            }
            view.update(cx, |v, _| v.visible = false);
        });
    }
}

pub fn stop(cx: &mut App) {
    hide(cx);
    if cx.try_global::<Indicator>().is_some() {
        cx.global_mut::<Indicator>().task.take();
    }
}

fn open(appearance: Appearance, cx: &mut App) -> anyhow::Result<(AnyWindowHandle, Entity<Badge>)> {
    let bounds = Bounds::centered(None, size(px(DOT_HOST_SIZE), px(DOT_HOST_SIZE)), cx);
    crate::window_pool::open(
        crate::window_pool::Role::ImeIndicator,
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: None,
            kind: WindowKind::PopUp,
            focus: false,
            show: false,
            is_resizable: false,
            is_movable: false,
            is_minimizable: false,
            window_background: WindowBackgroundAppearance::Transparent,
            ..Default::default()
        },
        cx,
        |w, cx| {
            app::apply_style(
                w,
                snip_platform::WindowStyle {
                    click_through: true,
                    no_activate: true,
                    desktop_overlay: true,
                    ..Default::default()
                },
            );
            cx.new(|_| Badge {
                appearance,
                origin: None,
                visible: false,
                #[cfg(target_os = "windows")]
                move_pending: false,
                #[cfg(target_os = "windows")]
                raise_pending: false,
                #[cfg(target_os = "windows")]
                last_taskbar_raise: None,
            })
        },
    )
}

fn present(
    config: &IndicatorConfig,
    mode: &snip_platform::InputMode,
    caps_lock: bool,
    caret: Option<CaretPosition>,
    pointer: Option<DesktopPoint>,
    cx: &mut App,
) {
    #[cfg(target_os = "windows")]
    let over_taskbar = pointer.is_some_and(snip_platform::indicator_on_taskbar);
    #[cfg(target_os = "windows")]
    let caret = if over_taskbar { None } else { caret };
    #[cfg(target_os = "windows")]
    let caret_display = caret.and_then(snip_platform::indicator_display_at);
    #[cfg(target_os = "macos")]
    let caret_display =
        caret.and_then(|position| snip_platform::indicator_display_at(position.display_point()));
    #[cfg(target_os = "macos")]
    let caret_line = caret;
    #[cfg(target_os = "macos")]
    let caret = caret.map(|position| position.bottom);
    let caret = caret.filter(|_| caret_display.is_some());
    let Some((anchor, follows_caret)) = config.anchor(caret, pointer) else {
        hide(cx);
        return;
    };
    let screen = if follows_caret {
        caret_display
    } else {
        snip_platform::indicator_display_at(anchor)
    };
    let Some(screen) = screen else {
        hide(cx);
        return;
    };
    let Some(color) = config.color(mode.language) else {
        hide(cx);
        return;
    };
    let appearance = Appearance {
        color,
        diameter: config.diameter,
        shape: config.shape(caps_lock),
    };
    let Some((handle, view)) = cx.global::<Indicator>().popup.clone() else {
        match open(appearance, cx) {
            Ok(popup) => cx.global_mut::<Indicator>().popup = Some(popup),
            Err(error) => {
                app::status(cx, format!("无法打开输入法指示器：{error}"));
                cx.global_mut::<Indicator>().task.take();
            }
        }
        return;
    };

    let _ = handle.update(cx, |_, w, cx| {
        let Ok(raw) = app::raw(w) else { return };
        // Win32 desktop points are physical, while AppKit desktop points are logical.
        let units = if cfg!(target_os = "windows") {
            w.scale_factor()
        } else {
            1.
        };
        let origin = config.origin(anchor, screen, units, follows_caret);
        #[cfg(target_os = "macos")]
        let origin = if follows_caret && let Some(line) = caret_line {
            config.origin_for_caret(anchor, line.top, screen, units)
        } else {
            origin
        };
        let (show, move_window) = view.update(cx, |v, cx| {
            let show = !v.visible;
            let move_window = v.origin != Some(origin);
            v.visible = true;
            v.origin = Some(origin);
            #[cfg(target_os = "windows")]
            {
                if show
                    || (over_taskbar
                        && v.last_taskbar_raise
                            .is_none_or(|time| time.elapsed() >= TASKBAR_RESTACK_INTERVAL))
                {
                    v.raise_pending = true;
                    v.last_taskbar_raise = over_taskbar.then(Instant::now);
                } else if !over_taskbar {
                    v.last_taskbar_raise = None;
                }
            }
            if move_window {
                tracing::trace!(
                    x = origin.x,
                    y = origin.y,
                    follows_caret,
                    "Input indicator moved"
                );
            }
            if v.appearance != appearance {
                v.appearance = appearance;
                cx.notify();
            }
            (show, move_window)
        });
        #[cfg(target_os = "macos")]
        {
            if move_window {
                let _ = snip_platform::move_window(raw, origin.x, origin.y, 1.);
            }
            if show {
                let _ = snip_platform::show_window(raw, true);
            }
        }
        #[cfg(target_os = "windows")]
        if (move_window || show || view.read(cx).raise_pending) && !view.read(cx).move_pending {
            let _ = raw;
            view.update(cx, |v, _| v.move_pending = true);
            cx.spawn(async move |cx| {
                let native = handle.update(cx, |_, w, cx| {
                    let (origin, raise) = view.update(cx, |v, _| {
                        v.move_pending = false;
                        (
                            v.origin.filter(|_| v.visible),
                            std::mem::take(&mut v.raise_pending),
                        )
                    });
                    Some((app::raw(w).ok()?, origin?, raise))
                });
                if let Ok(Some((raw, origin, raise))) = native {
                    let _ = snip_platform::move_window(raw, origin.x, origin.y, 1.);
                    if !snip_platform::window_visible(raw).unwrap_or(false) {
                        let _ = snip_platform::show_window(raw, true);
                    }
                    if raise {
                        let _ = snip_platform::raise_overlay(raw);
                    }
                }
            })
            .detach();
        }
    });
}

pub fn dot(shape: IndicatorShape, color: Hsla, diameter: u8) -> Div {
    use IndicatorShape::*;

    let side = f32::from(diameter);
    let dot = div().size(px(side)).flex_shrink_0();
    match shape {
        Circle => dot.rounded_full().bg(color),
        HollowCircle => dot.rounded_full().border_1().border_color(color),
        Square => dot.bg(color),
        HollowSquare => dot.border_1().border_color(color),
        TriangleUp | HollowTriangleUp | TriangleDown | HollowTriangleDown => {
            let down = matches!(shape, TriangleDown | HollowTriangleDown);
            let hollow = matches!(shape, HollowTriangleUp | HollowTriangleDown);
            dot.child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, w, _| {
                        let mut path = PathBuilder::fill();
                        // The inner contour cuts out the center with the even-odd fill rule.
                        let scales = if hollow { &[1., 0.55][..] } else { &[1.][..] };
                        for &scale in scales {
                            let vertex = |x: f32, y: f32| {
                                let x = 0.5 + (x - 0.5) * scale;
                                let y = 2. / 3. + (y - 2. / 3.) * scale;
                                let y = if down { 1. - y } else { y };
                                bounds.origin + point(px(x * side), px(y * side))
                            };
                            path.move_to(vertex(0.5, 0.));
                            path.line_to(vertex(1., 1.));
                            path.line_to(vertex(0., 1.));
                            path.close();
                        }
                        if let Ok(path) = path.build() {
                            w.paint_path(path, color);
                        }
                    },
                )
                .size_full(),
            )
        }
    }
}

impl Render for Badge {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let a = &self.appearance;
        div()
            .size_full()
            .child(dot(a.shape, rgba(a.color).into(), a.diameter))
    }
}

#[cfg(test)]
mod tests {
    use super::{ACCESSIBILITY_INTERVAL, DesktopPoint, Instant, Probe};

    #[test]
    fn late_caret_from_previous_focus_revision_is_ignored() {
        let (request, requests) = async_channel::bounded(1);
        let (responses, response) = async_channel::bounded(1);
        let mut probe = Probe {
            request,
            response,
            pending: true,
            requested: Some(((7, 0), Instant::now())),
            latest: None,
        };
        responses
            .try_send(((7, 0), Instant::now(), Some(DesktopPoint::new(8., 9.))))
            .unwrap();
        assert!(probe.sample((7, 1), ACCESSIBILITY_INTERVAL).is_none());
        assert_eq!(requests.try_recv().unwrap(), (7, 1));
        let next = DesktopPoint::new(20., 30.);
        responses
            .try_send(((7, 1), Instant::now(), Some(next)))
            .unwrap();
        assert_eq!(probe.sample((7, 1), ACCESSIBILITY_INTERVAL), Some(&next));
    }

    #[test]
    fn slow_accessibility_reply_is_fresh_when_its_position_arrives() {
        let probe = Probe::start("test-ime-ax", || {
            |()| {
                std::thread::sleep(super::MAX_SAMPLE_AGE + std::time::Duration::from_millis(20));
                Some(DesktopPoint::new(32., 48.))
            }
        });
        probe.request.send_blocking(()).unwrap();
        let (_, timestamp, position) = probe.response.recv_blocking().unwrap();
        assert_eq!(position, Some(DesktopPoint::new(32., 48.)));
        assert!(timestamp.elapsed() < super::MAX_SAMPLE_AGE);
    }
}
