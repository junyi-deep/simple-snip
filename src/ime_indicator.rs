use crate::app::{self, Runtime};
use gpui_kit::{prelude::*, *};
use snip_core::{
    geometry::{Point as DesktopPoint, Rect},
    ime::{IndicatorConfig, IndicatorPosition, caret_indicator_origin, indicator_origin},
};
use std::time::Duration;

const WIDTH: f32 = 58.;
const HEIGHT: f32 = 32.;
const SAMPLE_INTERVAL: Duration = Duration::from_millis(50);

#[derive(Default)]
struct Indicator {
    task: Option<Task<()>>,
    popup: Option<(AnyWindowHandle, Entity<Badge>)>,
}
impl Global for Indicator {}

#[derive(PartialEq)]
struct Appearance {
    color: u32,
    label: Option<String>,
    diameter: u8,
}

struct Badge {
    appearance: Appearance,
    origin: Option<DesktopPoint>,
    visible: bool,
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
    let task = cx.spawn(async move |cx| {
        #[cfg(target_os = "macos")]
        let mut input_reader = snip_platform::InputModeReader::default();
        #[cfg(target_os = "macos")]
        let (caret_tx, caret_rx) = async_channel::bounded(1);
        #[cfg(target_os = "macos")]
        let mut caret_pending = false;
        #[cfg(target_os = "macos")]
        let mut last_caret = None;
        loop {
            smol::Timer::after(SAMPLE_INTERVAL).await;
            let config = cx.update(|cx| {
                let runtime = cx.global::<Runtime>();
                (!capture_active(runtime)).then(|| runtime.config.ime.clone())
            });
            let Some(config) = config else {
                cx.update(hide);
                continue;
            };
            let read_caret = config.position != IndicatorPosition::Pointer;
            #[cfg(target_os = "macos")]
            let (mode, caret) = {
                let (mode, foreground_pid) = cx.update(|_| {
                    let pid = snip_platform::foreground_application_pid();
                    (input_reader.sample(pid), pid)
                });
                if let Ok(sample) = caret_rx.try_recv() {
                    caret_pending = false;
                    last_caret = Some(sample);
                }
                if read_caret && !caret_pending {
                    caret_pending = true;
                    let tx = caret_tx.clone();
                    cx.spawn(async move |_| {
                        let position =
                            smol::unblock(move || snip_platform::caret_position(foreground_pid))
                                .await;
                        let _ = tx.try_send((foreground_pid, position));
                    })
                    .detach();
                }
                // Slow accessibility calls must not delay reading the IME state.
                let caret = last_caret
                    .filter(|(pid, _)| read_caret && *pid == foreground_pid)
                    .and_then(|(_, position)| position);
                (mode, caret)
            };
            #[cfg(target_os = "windows")]
            let (mode, caret) = smol::unblock(move || {
                (
                    snip_platform::input_mode(),
                    read_caret.then(snip_platform::caret_position).flatten(),
                )
            })
            .await;
            cx.update(move |cx| {
                let runtime = cx.global::<Runtime>();
                if capture_active(runtime)
                    || !runtime.config.ime.enabled
                    || runtime.config.ime != config
                {
                    return;
                }
                if let Some(mode) = mode {
                    present(&config, mode, caret, cx);
                } else {
                    hide(cx);
                }
            });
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
    let bounds = Bounds::centered(None, size(px(WIDTH), px(HEIGHT)), cx);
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
            })
        },
    )
}

fn display_at(point: DesktopPoint, _cx: &App) -> Option<Rect> {
    #[cfg(target_os = "windows")]
    {
        snip_platform::indicator_display_at(point)
    }
    #[cfg(target_os = "macos")]
    {
        _cx.displays()
            .into_iter()
            .map(|display| {
                let b = display.bounds();
                Rect::new(
                    b.origin.x.into(),
                    b.origin.y.into(),
                    b.size.width.into(),
                    b.size.height.into(),
                )
            })
            .find(|screen| screen.contains(point))
    }
}

fn present(
    config: &IndicatorConfig,
    mode: snip_platform::InputMode,
    caret: Option<DesktopPoint>,
    cx: &mut App,
) {
    let caret = caret.filter(|p| display_at(*p, cx).is_some());
    let follows_caret = caret.is_some() && config.position != IndicatorPosition::Pointer;
    let pointer = (config.position == IndicatorPosition::Pointer
        || (config.position == IndicatorPosition::CaretOrPointer && caret.is_none()))
    .then(|| snip_platform::cursor_position().ok())
    .flatten();
    let Some(anchor) = config.anchor(caret, pointer) else {
        hide(cx);
        return;
    };
    let Some(screen) = display_at(anchor, cx) else {
        hide(cx);
        return;
    };
    let (color, label) = config.appearance(&mode.language, mode.caps_lock);
    let appearance = Appearance {
        color,
        label: config.show_label.then_some(label),
        diameter: config.diameter,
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
        let origin = if follows_caret {
            caret_indicator_origin(
                anchor,
                screen,
                WIDTH * units,
                HEIGHT * units,
                4. * units,
                (4. + f32::from(config.diameter) / 2.) * units,
            )
        } else {
            indicator_origin(anchor, screen, WIDTH * units, HEIGHT * units, 9. * units)
        };
        let (show, move_window) = view.update(cx, |v, cx| {
            let show = !v.visible;
            let move_window = v.origin != Some(origin);
            v.visible = true;
            v.origin = Some(origin);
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
        if move_window || show {
            let _ = raw;
            cx.spawn(async move |cx| {
                let native = handle.update(cx, |_, w, cx| {
                    (view.read(cx).visible && view.read(cx).origin == Some(origin))
                        .then(|| app::raw(w).ok())
                        .flatten()
                });
                if let Ok(Some(raw)) = native {
                    let _ = snip_platform::move_window(raw, origin.x, origin.y, 1.);
                    if !snip_platform::window_visible(raw).unwrap_or(false) {
                        let _ = snip_platform::show_window(raw, true);
                    }
                }
            })
            .detach();
        }
    });
}

pub fn badge(color: u32, label: Option<String>, diameter: u8) -> Div {
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap_1()
        .px_1()
        .py_1()
        .rounded_full()
        .when(label.is_some(), |d| d.bg(rgba(0x182130e8)))
        .child(
            div()
                .size(px(f32::from(diameter)))
                .flex_shrink_0()
                .rounded_full()
                .border_1()
                .border_color(rgba(0xffffffbb))
                .bg(rgba(color)),
        )
        .when_some(label, |d, label| {
            d.child(div().text_size(px(11.)).text_color(white()).child(label))
        })
}

impl Render for Badge {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let a = &self.appearance;
        div()
            .size_full()
            .child(badge(a.color, a.label.clone(), a.diameter))
    }
}
