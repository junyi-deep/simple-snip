use crate::app::{self, Runtime};
use gpui_kit::prelude::*;
use gpui_kit::*;
use snip_core::{
    config::{TrailAnimation, TrailConfig},
    geometry::Point as ImagePoint,
    trail::Trail,
};
use std::time::{Duration, Instant};
pub struct TrailView {
    trail: Trail,
    visible: bool,
    capture_excluded: bool,
    start: Instant,
    config: TrailConfig,
}
pub fn start(cx: &mut App) {
    if !cx.global::<Runtime>().trails.is_empty() {
        return;
    }
    let config = cx.global::<Runtime>().config.trail.clone();
    let mut handles = vec![];
    for display in cx.displays() {
        let bounds = display.bounds();
        let result = crate::window_pool::open(
            crate::window_pool::Role::Trail,
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: None,
                kind: WindowKind::PopUp,
                focus: false,
                is_resizable: false,
                is_movable: false,
                is_minimizable: false,
                window_background: WindowBackgroundAppearance::Transparent,
                display_id: Some(display.id()),
                ..Default::default()
            },
            cx,
            |window, cx| {
                app::apply_style(
                    window,
                    snip_platform::WindowStyle {
                        click_through: true,
                        no_activate: true,
                        desktop_overlay: true,
                        ..Default::default()
                    },
                );
                #[cfg(target_os = "windows")]
                let capture_excluded = {
                    let excluded = !config.show_in_capture;
                    match app::raw(window)
                        .and_then(|raw| snip_platform::set_capture_excluded(raw, excluded))
                    {
                        Ok(()) => excluded,
                        Err(error) => {
                            tracing::warn!("设置拖尾捕获策略失败: {error}");
                            false
                        }
                    }
                };
                #[cfg(target_os = "macos")]
                let capture_excluded = false;
                let view = cx.new(|_| TrailView {
                    trail: Trail::new(config.lifetime_ms as f64 / 1000.),
                    visible: true,
                    capture_excluded,
                    start: Instant::now(),
                    config: config.clone(),
                });
                let weak = view.downgrade();
                let fps = config.fps;
                let handle = window.window_handle();
                cx.spawn(async move |cx| {
                    let interval = Duration::from_secs_f64(1. / f64::from(fps));
                    let mut was_inside = false;
                    #[cfg(target_os = "windows")]
                    let mut raised_at: Option<Instant> = None;
                    loop {
                        let started = Instant::now();
                        let frame = handle.update(cx, |_, w, cx| {
                            weak.update(cx, |v, cx| {
                                if !v.visible {
                                    was_inside = false;
                                    return Duration::from_millis(80);
                                }
                                let size = w.viewport_size();
                                let position = cursor_in_window(w).ok().filter(|p| {
                                    p.x >= 0.
                                        && p.y >= 0.
                                        && p.x < f32::from(size.width)
                                        && p.y < f32::from(size.height)
                                });
                                let time = v.start.elapsed().as_secs_f64();
                                let had_points = !v.trail.points.is_empty();
                                if let Some(position) = position {
                                    if !was_inside {
                                        v.trail.clear();
                                    }
                                    #[cfg(target_os = "windows")]
                                    if (!was_inside
                                        || raised_at.is_none_or(|last| {
                                            last.elapsed() >= Duration::from_millis(100)
                                        }))
                                        && let Ok(raw) = app::raw(w)
                                    {
                                        // Settings/taskbar can be raised without activating us.
                                        // Avoid competing with other topmost overlays every frame.
                                        let _ = snip_platform::raise_overlay(raw);
                                        raised_at = Some(Instant::now());
                                    }
                                    v.trail.update(position, time);
                                } else {
                                    v.trail.expire(time);
                                }
                                was_inside = position.is_some();
                                let has_points = !v.trail.points.is_empty();
                                if had_points || has_points {
                                    cx.notify();
                                }
                                if has_points {
                                    interval
                                } else {
                                    interval.max(Duration::from_millis(16))
                                }
                            })
                        });
                        let Ok(Ok(delay)) = frame else {
                            break;
                        };
                        smol::Timer::after(
                            delay
                                .saturating_sub(started.elapsed())
                                .max(Duration::from_millis(1)),
                        )
                        .await;
                    }
                })
                .detach();
                view
            },
        );
        match result {
            Ok((h, view)) => handles.push((h, view)),
            Err(e) => app::status(cx, format!("鼠标拖尾窗口创建失败: {e}")),
        }
    }
    cx.global_mut::<Runtime>().trails = handles;
    if cx.global::<Runtime>().capture_task.is_some()
        || cx.global::<Runtime>().capture_busy
        || (!cfg!(target_os = "windows") && !cx.global::<Runtime>().overlays.is_empty())
    {
        app::set_trails_visible(cx, false);
    }
}

pub fn stop(cx: &mut App) {
    for (h, _) in std::mem::take(&mut cx.global_mut::<Runtime>().trails) {
        let _ = h.update(cx, |_, w, cx| {
            crate::window_pool::park(crate::window_pool::Role::Trail, w, cx)
        });
    }
}
fn cursor_in_window(window: &Window) -> anyhow::Result<ImagePoint> {
    #[cfg(target_os = "windows")]
    {
        snip_platform::cursor_in_window(app::raw(window)?, window.scale_factor())
    }
    #[cfg(target_os = "macos")]
    {
        let p = snip_platform::cursor_position()?;
        let origin = window.bounds().origin;
        Ok(ImagePoint::new(
            p.x - f32::from(origin.x),
            p.y - f32::from(origin.y),
        ))
    }
}

pub fn raise(cx: &mut App) {
    #[cfg(target_os = "windows")]
    if let Some(runtime) = cx.try_global::<Runtime>() {
        let trails = runtime.trails.clone();
        for (handle, view) in trails {
            if view.read(cx).visible {
                let _ = handle.update(cx, |_, w, _| {
                    if let Ok(raw) = app::raw(w) {
                        let _ = snip_platform::raise_overlay(raw);
                    }
                });
            }
        }
    }
    #[cfg(target_os = "macos")]
    let _ = cx;
}

impl TrailView {
    pub fn set_capture_visible(
        &mut self,
        visible: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        #[cfg(target_os = "windows")]
        {
            // Only exclude globally while our own capture is active, or when
            // the user explicitly opts out of screen sharing. Always reset the
            // affinity on pooled windows when sharing is enabled again.
            let excluded = !visible || !self.config.show_in_capture;
            match app::raw(window)
                .and_then(|raw| snip_platform::set_capture_excluded(raw, excluded))
            {
                Ok(()) => self.capture_excluded = excluded,
                Err(error) => tracing::warn!("切换拖尾捕获策略失败: {error}"),
            }
        }
        #[cfg(target_os = "macos")]
        let _ = window;
        self.set_visible(visible, cx);
    }
    #[cfg(target_os = "windows")]
    pub fn is_visible(&self) -> bool {
        self.visible
    }
    pub fn set_visible(&mut self, visible: bool, cx: &mut Context<Self>) {
        // WDA_EXCLUDEFROMCAPTURE keeps the effect visible to the user while
        // omitting it from screenshots/recordings. Fall back to suspension if
        // Windows refused that capability; never bake a trail into the image.
        let visible = visible || self.capture_excluded;
        if self.visible != visible {
            self.visible = visible;
            self.trail = Trail::new(self.trail.lifetime);
            cx.notify();
        }
    }
}
impl Render for TrailView {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        trail_canvas(
            &self.trail,
            self.start.elapsed().as_secs_f64(),
            self.config.clone(),
        )
    }
}
/// Settings preview uses the same geometry and painter as the desktop overlay.
pub fn preview(config: TrailConfig) -> impl IntoElement {
    let life = config.lifetime_ms as f64 / 1000.;
    let mut trail = Trail::new(life);
    for i in 0..48 {
        let t = i as f32 / 47.;
        trail.update(
            ImagePoint::new(24. + t * 440., 78. + (t * 8.).sin() * 28.),
            t as f64 * life,
        );
    }
    div()
        .w_full()
        .h(px(160.))
        .rounded_md()
        .overflow_hidden()
        .bg(rgb(0x101c30))
        .child(trail_canvas(&trail, life, config))
}
fn trail_canvas(trail: &Trail, time: f64, config: TrailConfig) -> impl IntoElement {
    let ribbon = if matches!(
        config.animation,
        TrailAnimation::Ribbon | TrailAnimation::Comet
    ) {
        trail.ribbon()
    } else {
        Vec::new()
    };
    let points: Vec<_> = trail.points.iter().copied().collect();
    let life = trail.lifetime;
    let width = config.width;
    let palette = config.palette();
    let is_ribbon = config.animation == TrailAnimation::Ribbon;
    canvas(
        move |_, _, _| (),
        move |bounds, _, window, _| {
            let color = |time_at: f64, opacity: f32| {
                let fade = (1. - (time - time_at) / life).clamp(0., 1.) as f32;
                let phase = 1. - fade;
                let [r, g, b, alpha] = palette(if is_ribbon { phase / 0.85 } else { phase });
                let fade = if is_ribbon {
                    fade.sqrt() * fade.sqrt().sqrt()
                } else {
                    fade
                };
                rgba(
                    ((r as u32) << 24)
                        | ((g as u32) << 16)
                        | ((b as u32) << 8)
                        | ((fade * opacity * alpha as f32) as u32),
                )
            };
            let at = |p: ImagePoint| bounds.origin + point(px(p.x), px(p.y));
            if config.animation == TrailAnimation::Particles {
                for (index, p) in points.iter().enumerate().rev().step_by(2).take(64) {
                    let age = ((time - p.time) / life).clamp(0., 1.) as f32;
                    let origin = at(ImagePoint::new(
                        p.point.x + (index as f32 * 2. + age * 12.).sin() * age * width * 0.75,
                        p.point.y - age * width * 2.,
                    ));
                    let radius = (width * 0.3 * (1. - age) + 0.5).max(0.5);
                    for (r, opacity) in [(radius * 2.5, 0.1), (radius, 0.9)] {
                        window.paint_quad(
                            fill(
                                Bounds::new(
                                    origin - point(px(r), px(r)),
                                    size(px(r * 2.), px(r * 2.)),
                                ),
                                color(p.time, opacity),
                            )
                            .corner_radii(px(r)),
                        );
                    }
                }
                return;
            }
            if config.animation == TrailAnimation::Ripple {
                for p in points
                    .iter()
                    .rev()
                    .step_by((points.len() / 8).max(1))
                    .take(8)
                {
                    let age = ((time - p.time) / life).clamp(0., 1.) as f32;
                    let radius = width * (0.5 + age * 3.);
                    let origin = at(p.point);
                    window.paint_quad(
                        outline(
                            Bounds::new(
                                origin - point(px(radius), px(radius)),
                                size(px(radius * 2.), px(radius * 2.)),
                            ),
                            color(p.time, (1. - age) * 0.8),
                            BorderStyle::Solid,
                        )
                        .border_widths(px((width * 0.12).max(1.)))
                        .corner_radii(px(radius)),
                    );
                }
                return;
            }
            let soft_ribbon: &[(f32, f32)] = &[(2.4, 0.06), (1.55, 0.14), (1., 0.78)];
            let layers = if is_ribbon {
                soft_ribbon
            } else {
                &[(2., 0.08), (1., 0.8)]
            };
            let head = ribbon.last();
            let half_width = |p: &snip_core::trail::RibbonPoint| {
                let fade = (1. - (time - p.time) / life).clamp(0., 1.) as f32;
                let fade = match config.animation {
                    TrailAnimation::Comet => fade * fade,
                    TrailAnimation::Ribbon => fade.sqrt(),
                    _ => fade,
                };
                let tip = head
                    .filter(|head| is_ribbon && head.time - p.time < 0.02)
                    .map_or(1., |head| {
                        let distance = (head.point.x - p.point.x).hypot(head.point.y - p.point.y);
                        (distance / (width * 0.66)).clamp(0., 1.).sqrt()
                    });
                width * fade * tip / 2.
            };
            for pair in ribbon.windows(2) {
                let widths = [half_width(&pair[0]), half_width(&pair[1])];
                for &(scale, opacity) in layers {
                    let edge = |index: usize, sign: f32| {
                        let p = pair[index];
                        let offset = widths[index] * scale * sign;
                        at(ImagePoint::new(
                            p.point.x + p.normal.x * offset,
                            p.point.y + p.normal.y * offset,
                        ))
                    };
                    let mut path = PathBuilder::fill();
                    path.move_to(edge(0, 1.));
                    path.line_to(edge(1, 1.));
                    path.line_to(edge(1, -1.));
                    path.line_to(edge(0, -1.));
                    path.close();
                    if let Ok(path) = path.build() {
                        let gradient = ribbon_gradient(
                            path.bounds,
                            at(pair[0].point),
                            at(pair[1].point),
                            color(pair[0].time, opacity),
                            color(pair[1].time, opacity),
                        );
                        window.paint_path(path, gradient);
                    }
                }
            }
            if config.animation == TrailAnimation::Comet
                && let Some(p) = points.last()
            {
                let fade = (1. - (time - p.time) / life).clamp(0., 1.) as f32;
                let radius = width * 0.65 * fade;
                let origin = at(p.point);
                window.paint_quad(
                    fill(
                        Bounds::new(
                            origin - point(px(radius), px(radius)),
                            size(px(radius * 2.), px(radius * 2.)),
                        ),
                        color(p.time, 0.95),
                    )
                    .corner_radii(px(radius)),
                );
            }
        },
    )
    .size_full()
}

// Match GPUI's gradient projection so both ends of adjoining ribbon pieces
// have exactly the same color/alpha, including steep and reverse directions.
fn ribbon_gradient(
    bounds: Bounds<Pixels>,
    a: Point<Pixels>,
    b: Point<Pixels>,
    from: Rgba,
    to: Rgba,
) -> Background {
    let width = f32::from(bounds.size.width).max(0.001);
    let height = f32::from(bounds.size.height).max(0.001);
    let dx = f32::from(b.x - a.x);
    let dy = f32::from(b.y - a.y);
    let length = dx.hypot(dy).max(0.001);
    let (ux, uy) = (dx / length, dy / length);
    let (sx, sy) = if width > height {
        (1., height / width)
    } else {
        (width / height, 1.)
    };
    let angle = ((uy / sy).atan2(ux / sx).to_degrees() + 90.).rem_euclid(360.);
    let size = if ux.abs() > uy.abs() { width } else { height };
    let cx = f32::from(bounds.origin.x) + width / 2.;
    let cy = f32::from(bounds.origin.y) + height / 2.;
    let at = |p: Point<Pixels>| {
        (((f32::from(p.x) - cx) * ux + (f32::from(p.y) - cy) * uy) / size + 0.5).clamp(0., 1.)
    };
    linear_gradient(
        angle,
        linear_color_stop(from, at(a)),
        linear_color_stop(to, at(b).max(at(a) + 0.0001)),
    )
}

#[cfg(test)]
mod tests {
    use super::{ImagePoint, Instant, Trail, TrailConfig, TrailView};
    use gpui_kit::{AppContext, TestAppContext};
    #[gpui_kit::test]
    fn every_animation_and_palette_uses_the_actual_preview_painter(cx: &mut TestAppContext) {
        use gpui_kit::*;
        struct Preview(TrailConfig);
        impl Render for Preview {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                super::preview(self.0.clone())
            }
        }
        cx.update(gpui_kit::init);
        let (handle, view) = cx.update(|cx| {
            gpui_kit::open_window(WindowOptions::default(), cx, |_, cx| {
                cx.new(|_| Preview(TrailConfig::default()))
            })
            .unwrap()
        });
        for animation in [
            super::TrailAnimation::Ribbon,
            super::TrailAnimation::Comet,
            super::TrailAnimation::Particles,
            super::TrailAnimation::Ripple,
        ] {
            for color in [
                snip_core::config::TrailColorMode::Rainbow,
                snip_core::config::TrailColorMode::Solid,
                snip_core::config::TrailColorMode::Gradient,
            ] {
                cx.update(|cx| {
                    handle
                        .update(cx, |_, w, cx| {
                            view.update(cx, |v, cx| {
                                v.0.animation = animation;
                                v.0.color_mode = color;
                                cx.notify();
                            });
                            let _ = w.draw(cx);
                        })
                        .unwrap()
                });
            }
        }
    }

    #[gpui_kit::test]
    fn capture_exclusion_keeps_trail_visible_during_screenshot(cx: &mut TestAppContext) {
        let view = cx.new(|_| TrailView {
            trail: Trail::new(0.3),
            visible: true,
            capture_excluded: true,
            start: Instant::now(),
            config: TrailConfig::default(),
        });
        view.update(cx, |v, cx| {
            v.trail.update(ImagePoint::new(20., 30.), 0.);
            v.set_visible(false, cx);
            assert!(v.visible);
            assert_eq!(v.trail.points.len(), 1);
        });
    }

    #[gpui_kit::test]
    fn capture_pause_and_resume_do_not_join_to_old_trail(cx: &mut TestAppContext) {
        let view = cx.new(|_| TrailView {
            trail: Trail::new(0.3),
            visible: true,
            capture_excluded: false,
            start: Instant::now(),
            config: TrailConfig::default(),
        });
        view.update(cx, |v, cx| {
            v.trail.update(ImagePoint::new(20., 30.), 0.);
            v.trail.update(ImagePoint::new(80., 40.), 0.01);
            assert!(!v.trail.ribbon().is_empty());
            v.set_visible(false, cx);
            assert!(v.trail.ribbon().is_empty());
            v.set_visible(true, cx);
            v.trail.update(ImagePoint::new(300., 400.), 0.02);
            assert_eq!(v.trail.points.len(), 1);
            assert!(v.trail.ribbon().is_empty());
            v.trail.update(ImagePoint::new(320., 410.), 0.03);
            assert_eq!(v.trail.curves()[0].start, ImagePoint::new(300., 400.));
        });
    }
}
