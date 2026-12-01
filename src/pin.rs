use crate::{
    app::{self, Event, Runtime},
    editor::{EditorHost, EditorView},
};
use gpui_kit::{component::menu::*, prelude::*, *};
use image::RgbaImage;
use snip_core::{annotation::Document, geometry::ImageTransform};
use std::sync::Arc;
pub struct PinView {
    pub id: u64,
    pub doc: Document,
    shown: Arc<RgbaImage>,
    texture: Arc<RenderImage>,
    scale: f32,
    rotation: u8,
    flip_x: bool,
    flip_y: bool,
    opacity: f32,
    pub click_through: bool,
    focus: FocusHandle,
    editor: Option<Entity<EditorView>>,
    toolbar: Option<AnyWindowHandle>,
    handle: AnyWindowHandle,
    generation: u64,
    notice: Option<String>,
    notice_id: u64,
    border_visible: bool,
    shadow_override: Option<bool>,
    animation: Option<crate::animation::Playback>,
    display_scale: f32,
    display_revision: u64,
    highlighted: bool,
    highlight_task: Option<Task<()>>,
}
pub fn schedule_blur(id: u64, cx: &mut App) {
    let Some(view) = cx
        .global::<Runtime>()
        .pins
        .get(&id)
        .map(|p| p.view.downgrade())
    else {
        return;
    };
    let timer = cx
        .background_executor()
        .timer(std::time::Duration::from_millis(100));
    cx.spawn(async move |cx| {
        timer.await;
        let _ = view.update(cx, |v, cx| v.finish_if_inactive(cx));
    })
    .detach();
}
impl PinView {
    pub fn matches_content(&self, image: &Arc<RgbaImage>) -> bool {
        // Compare full-resolution pixels, excluding frame/opacity/zoom. An
        // animated pin's current frame must not swallow a static image paste.
        self.animation.is_none()
            && (Arc::ptr_eq(&self.shown, image)
                || (self.shown.dimensions() == image.dimensions()
                    && self.shown.as_raw() == image.as_raw()))
    }
    pub fn reveal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.set_visible(true);
        self.click_through = false;
        self.style(window);
        if let Ok(raw) = app::raw(window) {
            let _ = snip_platform::show_window(raw, true);
        }
        window.activate_window();
        self.focus.focus(window, cx);
        self.highlighted = true;
        let timer = cx
            .background_executor()
            .timer(std::time::Duration::from_millis(1000));
        self.highlight_task = Some(cx.spawn(async move |this, cx| {
            timer.await;
            let _ = this.update(cx, |v, cx| {
                v.highlighted = false;
                cx.notify();
            });
        }));
        cx.notify();
    }
    fn update_display_texture(&mut self, w: &Window, cx: &mut Context<Self>) {
        let scale = (self.scale * w.scale_factor()).clamp(0.01, 1.);
        if let Some(animation) = &self.animation {
            animation
                .display_scale
                .store(scale.to_bits(), std::sync::atomic::Ordering::Relaxed);
            return;
        }
        if self.editor.is_some() || (scale - self.display_scale).abs() < 0.01 {
            return;
        }
        self.display_scale = scale;
        self.display_revision += 1;
        let revision = self.display_revision;
        let source = self.shown.clone();
        let image = source.clone();
        let worker = cx
            .background_executor()
            .spawn(async move { app::texture_scaled(&image, scale) });
        cx.spawn(async move |this, cx| {
            let texture = worker.await;
            let _ = this.update(cx, |v, cx| {
                if revision == v.display_revision
                    && Arc::ptr_eq(&source, &v.shown)
                    && v.animation.is_none()
                {
                    let old = std::mem::replace(&mut v.texture, texture);
                    app::retire_texture(v.handle, old, cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }
    pub fn set_visible(&self, visible: bool) {
        if let Some(animation) = &self.animation {
            animation
                .paused
                .store(!visible, std::sync::atomic::Ordering::Relaxed);
        }
    }
    fn frame_config(&self, cx: &App) -> snip_core::config::PinConfig {
        let mut config = cx.global::<Runtime>().config.pin.clone();
        if let Some(shadow) = self.shadow_override {
            config.shadow = shadow;
        }
        if !self.border_visible {
            config.border_width = 0.;
        }
        config
    }
    fn toggle_shadow(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let before = self.frame_config(cx);
        self.shadow_override = Some(!before.shadow);
        let offset = before.margin() - self.frame_config(cx).margin();
        let origin = w.bounds().origin + point(px(offset), px(offset));
        self.refresh_frame(w, cx);
        if let Ok(raw) = app::raw(w) {
            let _ = snip_platform::move_window(
                raw,
                f32::from(origin.x),
                f32::from(origin.y),
                w.scale_factor(),
            );
        }
        cx.notify();
    }
    pub fn open(
        id: u64,
        image: Arc<RgbaImage>,
        edit: bool,
        cx: &mut App,
    ) -> anyhow::Result<(AnyWindowHandle, Entity<Self>)> {
        Self::open_at(id, image, edit, None, cx)
    }
    pub fn open_at(
        id: u64,
        image: Arc<RgbaImage>,
        edit: bool,
        placement: Option<Bounds<Pixels>>,
        cx: &mut App,
    ) -> anyhow::Result<(AnyWindowHandle, Entity<Self>)> {
        Self::open_prepared(id, app::PreparedImage::new(image), edit, placement, cx)
    }
    pub fn open_prepared(
        id: u64,
        prepared: app::PreparedImage,
        edit: bool,
        placement: Option<Bounds<Pixels>>,
        cx: &mut App,
    ) -> anyhow::Result<(AnyWindowHandle, Entity<Self>)> {
        let app::PreparedImage {
            pixels: image,
            texture,
            original_size,
        } = prepared;
        let size_to_source = original_size && placement.is_none();
        let scale = (680. / image.width() as f32)
            .min(500. / image.height() as f32)
            .min(1.);
        let margin = cx.global::<Runtime>().config.pin.margin();
        let bounds = Bounds::centered(
            None,
            size(
                px(image.width() as f32 * scale + margin * 2.),
                px(image.height() as f32 * scale + margin * 2.),
            ),
            cx,
        );
        // A captured region is already sized in logical display coordinates.
        // Preserve its content rect, with transparent frame padding outside it.
        let (bounds, scale) = if let Some(content) = placement {
            (
                Bounds::new(
                    content.origin - point(px(margin), px(margin)),
                    size(
                        content.size.width + px(margin * 2.),
                        content.size.height + px(margin * 2.),
                    ),
                ),
                f32::from(content.size.width) / image.width() as f32,
            )
        } else {
            (bounds, scale)
        };
        let display_id = placement.and_then(|content| {
            let center = content.origin + point(content.size.width / 2., content.size.height / 2.);
            cx.displays()
                .into_iter()
                .find(|d| d.bounds().contains(&center))
                .map(|d| d.id())
        });
        let (handle, view) = crate::window_pool::open(
            crate::window_pool::Role::Pin,
            WindowOptions {
                display_id,
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: None,
                kind: WindowKind::Normal,
                show: !size_to_source,
                focus: !size_to_source,
                is_resizable: cfg!(target_os = "macos"),
                is_minimizable: cfg!(target_os = "macos"),
                app_owns_titlebar_drag: true,
                window_background: WindowBackgroundAppearance::Transparent,
                ..Default::default()
            },
            cx,
            |window, cx| {
                window.set_window_title(&format!("Simple Snip · 贴图 {id}"));
                let focus = cx.focus_handle();
                focus.focus(window, cx);
                app::apply_style(window, snip_platform::WindowStyle::default());
                window.on_window_should_close(cx, move |_, cx| {
                    app::send(cx, Event::ClosePin(id));
                    false
                });
                let doc = Document::new(image.clone());
                let editor = if edit {
                    Some(cx.new(|cx| {
                        EditorView::new(
                            doc.clone(),
                            crate::editor::identity(&image),
                            EditorHost::Pin(id),
                            image.clone(),
                            Bounds::new(
                                point(px(margin), px(margin)),
                                size(
                                    window.viewport_size().width - px(margin * 2.),
                                    window.viewport_size().height - px(margin * 2.),
                                ),
                            ),
                            window,
                            cx,
                        )
                    }))
                } else {
                    None
                };
                cx.new(|cx| {
                    cx.observe_window_activation(window, |v: &mut Self, w, cx| {
                        #[cfg(target_os = "windows")]
                        snip_platform::pin_wheel_target(
                            v.id,
                            w.is_window_active() && v.editor.is_none() && !v.click_through,
                        );
                        if w.is_window_active() && v.editor.is_none() {
                            v.focus.focus(w, cx);
                        }
                        if w.is_window_active() {
                            cx.defer(crate::effects::raise);
                        } else if v.editor.is_some() {
                            schedule_blur(v.id, cx);
                        }
                        cx.notify();
                    })
                    .detach();
                    Self {
                        id,
                        doc,
                        shown: image.clone(),
                        texture,
                        scale,
                        rotation: 0,
                        flip_x: false,
                        flip_y: false,
                        opacity: 1.,
                        click_through: false,
                        focus,
                        editor,
                        toolbar: None,
                        handle: window.window_handle(),
                        generation: 0,
                        notice: None,
                        notice_id: 0,
                        border_visible: true,
                        shadow_override: None,
                        animation: None,
                        display_scale: if original_size { 1. } else { 0. },
                        display_revision: 0,
                        highlighted: false,
                        highlight_task: None,
                    }
                })
            },
        )?;
        if size_to_source {
            handle.update(cx, |_, w, cx| {
                view.update(cx, |v, cx| {
                    // A source pixel maps to one physical display pixel at
                    // opening, including on HiDPI and Retina displays.
                    v.scale = 1. / w.scale_factor();
                    let dimensions = size(
                        px(image.width() as f32 * v.scale + margin * 2.),
                        px(image.height() as f32 * v.scale + margin * 2.),
                    );
                    let initial = w.bounds();
                    let screen = w.display(cx).map(|d| d.bounds()).unwrap_or(initial);
                    let x =
                        screen.origin.x + ((screen.size.width - dimensions.width) / 2.).max(px(0.));
                    let y = screen.origin.y
                        + ((screen.size.height - dimensions.height) / 2.).max(px(0.));
                    #[cfg(target_os = "windows")]
                    if app::raw(w).is_ok() {
                        cx.defer(move |cx| {
                            crate::window_pool::present(
                                handle,
                                Some(WindowBounds::Windowed(Bounds::new(point(x, y), dimensions))),
                                true,
                                true,
                                cx,
                            )
                        });
                    } else {
                        w.resize(dimensions);
                        w.bounds_changed(cx);
                        w.activate_window();
                    }
                    #[cfg(target_os = "macos")]
                    {
                        w.resize(dimensions);
                        if let Ok(raw) = app::raw(w) {
                            let _ = snip_platform::move_window(
                                raw,
                                f32::from(x),
                                f32::from(y),
                                w.scale_factor(),
                            );
                            let _ = snip_platform::show_window(raw, true);
                        }
                        w.activate_window();
                    }
                    cx.notify();
                });
            })?;
        }
        if edit {
            let _ = handle.update(cx, |_, w, cx| {
                view.update(cx, |v, cx| v.open_toolbar(w, cx))
            });
        }
        Ok((handle, view))
    }
    pub(crate) fn editor(&self) -> Option<Entity<EditorView>> {
        self.editor.clone()
    }
    fn open_toolbar(&mut self, w: &Window, cx: &mut Context<Self>) {
        if let Some(editor) = &self.editor {
            match crate::editor::open_toolbar(editor.clone(), w, cx) {
                Ok(handle) => self.toolbar = Some(handle),
                Err(e) => app::status(cx, e.to_string()),
            }
        }
    }
    fn is_selected(&self, w: &Window, cx: &App) -> bool {
        !self.click_through && (w.is_window_active() || self.owns_focus(cx))
    }
    fn owns_focus(&self, cx: &App) -> bool {
        cx.active_window() == Some(self.handle)
            || self.toolbar.is_some_and(|h| Some(h) == cx.active_window())
            || cx
                .try_global::<PinMenuWindow>()
                .and_then(|m| m.0)
                .is_some_and(|(id, h)| id == self.id && Some(h) == cx.active_window())
    }
    fn open_menu(&self, position: Point<Pixels>, w: &Window, cx: &mut Context<Self>) {
        let (id, owner, handle, position) = (
            self.id,
            cx.entity().downgrade(),
            self.handle,
            w.bounds().origin + position,
        );
        // Menu construction reads this pin's checked states. Wait until the
        // mouse listener has released its mutable entity borrow.
        cx.defer(move |cx| {
            if let Ok(Err(error)) =
                handle.update(cx, |_, w, cx| open_pin_menu(id, owner, position, w, cx))
            {
                app::status(cx, error.to_string());
            }
        });
    }
    fn remove_toolbar(&mut self, cx: &mut App) -> bool {
        self.toolbar = None;
        crate::editor::hide_toolbar(self.id, cx)
    }
    fn restore_focus(&self, cx: &mut App) {
        let focus = self.focus.clone();
        let _ = self.handle.update(cx, |_, w, cx| {
            focus.focus(w, cx);
            w.activate_window();
        });
    }
    pub fn focus_canvas(&self, cx: &mut App) {
        if let Some(editor) = self.editor.clone() {
            let _ = self.handle.update(cx, |_, w, cx| {
                editor.update(cx, |v, cx| v.focus_canvas(w, cx));
                w.activate_window();
            });
        }
    }
    pub fn focus_toolbar(&self, cx: &mut App) {
        if self.toolbar.is_some()
            && let Some((handle, view)) = cx.global::<Runtime>().annotation_toolbar.clone()
        {
            let _ = handle.update(cx, |_, w, cx| {
                view.update(cx, |v, cx| v.focus_tools(w, cx));
            });
        }
    }
    pub fn show_notice(&mut self, message: String, cx: &mut Context<Self>) {
        self.notice = Some(message);
        self.notice_id += 1;
        let id = self.notice_id;
        cx.spawn(async move |this, cx| {
            smol::Timer::after(std::time::Duration::from_secs(4)).await;
            let _ = this.update(cx, |v, cx| {
                if v.notice_id == id {
                    v.notice = None;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }
    pub fn refresh_frame(&self, w: &mut Window, cx: &mut Context<Self>) {
        let margin = self.frame_config(cx).margin();
        app::resize_pin(
            w,
            size(
                px(self.shown.width() as f32 * self.scale + margin * 2.),
                px(self.shown.height() as f32 * self.scale + margin * 2.),
            ),
            cx,
        );
        cx.notify();
    }
    pub fn style(&self, w: &Window) {
        #[cfg(target_os = "windows")]
        snip_platform::pin_wheel_target(
            self.id,
            w.is_window_active() && self.editor.is_none() && !self.click_through,
        );
        app::apply_style(
            w,
            snip_platform::WindowStyle {
                opacity: self.opacity,
                click_through: self.click_through,
                ..Default::default()
            },
        );
    }
    pub fn wheel(&mut self, delta: f32, opacity: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.editor.is_some() || self.click_through || delta == 0. {
            return;
        }
        if opacity {
            self.opacity = (self.opacity + delta.signum() * 0.05).clamp(0.1, 1.);
            self.style(w);
        } else {
            self.scale = (self.scale * (1. + delta.signum() * 0.05)).clamp(0.05, 6.);
            app::resize_pin(
                w,
                size(
                    px(self.shown.width() as f32 * self.scale
                        + self.frame_config(cx).margin() * 2.),
                    px(self.shown.height() as f32 * self.scale
                        + self.frame_config(cx).margin() * 2.),
                ),
                cx,
            );
        }
        cx.notify();
    }
    fn transform(&self) -> ImageTransform {
        ImageTransform {
            width: self.doc.original.width() as f32,
            height: self.doc.original.height() as f32,
            scale: 1.,
            quarter_turns: self.rotation,
            flip_x: self.flip_x,
            flip_y: self.flip_y,
        }
    }
    fn freeze_animation(&mut self) {
        if self.animation.take().is_some() {
            self.doc = Document::new(self.shown.clone());
            self.rotation = 0;
            self.flip_x = false;
            self.flip_y = false;
        }
    }
    fn edit(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        tracing::debug!(pin = self.id, "enter pin annotation");
        self.freeze_animation();
        let transform = self.transform();
        let doc = self.doc.clone();
        let image = self.shown.clone();
        let id = self.id;
        let margin = self.frame_config(cx).margin();
        #[cfg(target_os = "windows")]
        snip_platform::pin_wheel_target(self.id, false);
        self.editor = Some(cx.new(|cx| {
            EditorView::new(
                doc,
                transform,
                EditorHost::Pin(id),
                image,
                Bounds::new(
                    point(px(margin), px(margin)),
                    size(
                        w.viewport_size().width - px(margin * 2.),
                        w.viewport_size().height - px(margin * 2.),
                    ),
                ),
                w,
                cx,
            )
        }));
        self.open_toolbar(w, cx);
        cx.notify();
    }
    pub fn play_gif(&mut self, source: crate::animation::Source, cx: &mut Context<Self>) {
        let playback = crate::animation::Playback::new(source);
        let receiver = playback.receiver.clone();
        self.animation = Some(playback);
        cx.spawn(async move |this, cx| {
            while let Ok(frame) = receiver.recv().await {
                let started = std::time::Instant::now();
                let frame = match frame {
                    Ok(frame) => frame,
                    Err(error) => {
                        let _ = this.update(cx, |v, cx| v.show_notice(error, cx));
                        break;
                    }
                };
                let delay = frame.delay;
                if this
                    .update(cx, |v, cx| {
                        v.shown = frame.pixels;
                        let old = std::mem::replace(&mut v.texture, frame.texture);
                        app::retire_texture(v.handle, old, cx);
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
                cx.background_executor()
                    .timer(delay.saturating_sub(started.elapsed()))
                    .await;
            }
        })
        .detach();
    }
    pub fn apply_document(&mut self, doc: Document, image: Arc<RgbaImage>, cx: &mut Context<Self>) {
        self.doc = doc;
        self.shown = image;
        self.display_scale = 0.;
        let old = std::mem::replace(&mut self.texture, app::texture(&self.shown));
        app::retire_texture(self.handle, old, cx);
        self.editor = None;
        let own_focus = self.owns_focus(cx);
        if self.remove_toolbar(cx) && own_focus {
            self.restore_focus(cx);
        }
        cx.notify();
    }
    pub fn close_editor(&mut self, cx: &mut Context<Self>) {
        self.editor = None;
        if self.remove_toolbar(cx) {
            self.restore_focus(cx);
        }
        cx.notify();
    }
    fn finish_if_inactive(&mut self, cx: &mut Context<Self>) {
        if self.owns_focus(cx)
            || self
                .editor
                .as_ref()
                .is_some_and(|e| e.read(cx).keeps_toolbar_on_blur())
        {
            return;
        }
        if self.editor.is_some() && self.toolbar.is_some() {
            self.remove_toolbar(cx);
            app::send(cx, Event::FinishPinEditor(self.id));
            cx.notify();
        }
    }
    pub fn finish_editor(&self, cx: &mut Context<Self>) {
        if let Some(editor) = &self.editor {
            editor.update(cx, |v, cx| v.export(3, cx));
        }
    }
    fn transformed(&mut self, cx: &mut Context<Self>) {
        self.generation += 1;
        let generation = self.generation;
        let doc = self.doc.clone();
        let transform = self.transform();
        let handle = self.handle;
        cx.spawn(async move |this, cx| {
            let result =
                smol::unblock(move || crate::editor::render_document(doc, transform)).await;
            let _ = this.update(cx, |v, cx| {
                if generation != v.generation {
                    return;
                }
                match result {
                    Ok((doc, image)) => {
                        v.doc = doc;
                        v.shown = image;
                        v.display_scale = 0.;
                        let old = std::mem::replace(&mut v.texture, app::texture(&v.shown));
                        app::retire_texture(v.handle, old, cx);
                        let dimensions = size(
                            px(v.shown.width() as f32 * v.scale + v.frame_config(cx).margin() * 2.),
                            px(v.shown.height() as f32 * v.scale
                                + v.frame_config(cx).margin() * 2.),
                        );
                        let _ = handle.update(cx, |_, w, cx| app::resize_pin(w, dimensions, cx));
                    }
                    Err(e) => app::status(cx, e.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
    }
}
impl Render for PinView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.update_display_texture(window, cx);
        let config = self.frame_config(cx);
        let margin = config.margin();
        let border = config.color().unwrap_or(0x1688ff);
        let selected = self.is_selected(window, cx);
        let highlighted = self.highlighted;
        let content = if let Some(editor) = &self.editor {
            editor.clone().into_any_element()
        } else {
            img(self.texture.clone())
                .size_full()
                .object_fit(ObjectFit::Fill)
                .into_any_element()
        };
        let frame = div()
            .size_full()
            .relative()
            .when(config.shadow, |d| d.shadow_md())
            .child(content)
            .child(
                canvas(
                    move |_, _, _| (),
                    move |bounds, _, w, _| {
                        if highlighted || (selected && config.border_width > 0.) {
                            let thickness = px(if highlighted { 3. } else { config.border_width });
                            w.paint_quad(
                                outline(
                                    Bounds::new(
                                        bounds.origin + point(thickness / 2., thickness / 2.),
                                        size(
                                            (bounds.size.width - thickness).max(px(0.)),
                                            (bounds.size.height - thickness).max(px(0.)),
                                        ),
                                    ),
                                    rgb(if highlighted {
                                        crate::ui::IMAGE_FOCUS
                                    } else {
                                        border
                                    }),
                                    BorderStyle::Solid,
                                )
                                .border_widths(thickness),
                            );
                        }
                    },
                )
                .absolute()
                .inset_0()
                .size_full(),
            );
        if self.editor.is_some() {
            return div()
                .id(("pin-editor", self.id))
                .key_context("PinWindow")
                .track_focus(&self.focus)
                .size_full()
                .p(px(margin))
                .bg(transparent_black())
                .child(frame)
                .on_action(cx.listener(|v, _: &app::CloseSelectedPin, _, cx| {
                    app::send(cx, Event::ClosePin(v.id));
                    cx.stop_propagation();
                }))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(|v, e: &MouseDownEvent, w, cx| v.open_menu(e.position, w, cx)),
                )
                .into_any_element();
        }
        let notice = self.notice.clone();
        div()
            .id(("pin", self.id))
            .track_focus(&self.focus)
            .key_context("PinWindow")
            .size_full()
            .relative()
            .bg(gpui_kit::transparent_black())
            .p(px(margin))
            .child(frame)
            .children(notice.map(|text| {
                crate::ui::image_label()
                    .absolute()
                    .bottom_2()
                    .right_2()
                    .px_2()
                    .py_1()
                    .child(text)
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|v, _: &MouseDownEvent, w, cx| {
                    tracing::debug!(pin = v.id, "pin received mouse down");
                    if !w.is_window_active() {
                        cx.activate(true);
                        w.activate_window();
                    }
                    v.focus.focus(w, cx);
                    cx.notify();
                    if app::raw(w).is_ok() {
                        #[cfg(target_os = "macos")]
                        w.start_window_move();
                        #[cfg(target_os = "windows")]
                        {
                            let handle = w.window_handle();
                            cx.spawn(async move |this, cx| {
                                if let Ok(Ok(raw)) = handle.update(cx, |_, w, _| app::raw(w))
                                    && let Ok(drag) = snip_platform::begin_window_drag(raw)
                                {
                                    loop {
                                        if this.update(cx, |_, _| ()).is_err() {
                                            break;
                                        }
                                        let valid = handle
                                            .update(cx, |_, w, _| app::raw(w))
                                            .ok()
                                            .and_then(Result::ok);
                                        let Some(raw) = valid else {
                                            break;
                                        };
                                        if !snip_platform::step_window_drag(raw, &drag)
                                            .unwrap_or(false)
                                        {
                                            break;
                                        }
                                        smol::Timer::after(std::time::Duration::from_millis(8))
                                            .await;
                                    }
                                }
                            })
                            .detach();
                        }
                    }
                }),
            )
            .on_action(cx.listener(|v, _: &app::CloseSelectedPin, _, cx| {
                app::send(cx, Event::ClosePin(v.id));
                cx.stop_propagation();
            }))
            .on_scroll_wheel(cx.listener(|v, e: &ScrollWheelEvent, w, cx| {
                let delta = f32::from(e.delta.pixel_delta(px(20.)).y);
                v.wheel(delta, e.modifiers.control || e.modifiers.platform, w, cx);
                cx.notify();
            }))
            .on_key_down(cx.listener(|v, e: &KeyDownEvent, w, cx| {
                if matches!(e.keystroke.key.as_str(), "space" | "escape") {
                    tracing::debug!(
                        pin = v.id,
                        key = e.keystroke.key.as_str(),
                        "pin received edit key"
                    );
                }
                let modifier = if cfg!(target_os = "macos") {
                    e.keystroke.modifiers.platform
                } else {
                    e.keystroke.modifiers.control
                };
                match e.keystroke.key.as_str() {
                    "escape" => {
                        app::send(cx, Event::ClosePin(v.id));
                    }
                    "space" => v.edit(w, cx),
                    "1" => {
                        v.freeze_animation();
                        v.rotation = (v.rotation + 1) % 4;
                        v.transformed(cx);
                    }
                    "2" => {
                        v.freeze_animation();
                        v.flip_x = !v.flip_x;
                        v.transformed(cx);
                    }
                    "3" => {
                        v.freeze_animation();
                        v.flip_y = !v.flip_y;
                        v.transformed(cx);
                    }
                    "t" => {
                        v.click_through = !v.click_through;
                        v.style(w);
                        app::status(cx, "穿透贴图可从托盘「恢复全部贴图交互」恢复");
                    }
                    "h" => {
                        v.set_visible(false);
                        if let Ok(raw) = app::raw(w) {
                            let _ = snip_platform::show_window(raw, false);
                        }
                    }
                    "s" if modifier => app::save_image(v.shown.clone(), cx),
                    "c" if modifier => {
                        let image = v.shown.clone();
                        let tx = cx.global::<Runtime>().tx.clone();
                        let id = v.id;
                        std::thread::spawn(move || {
                            use snip_platform::ClipboardProvider;
                            let message = match snip_platform::NativeClipboard.write_image(&image) {
                                Ok(()) => "贴图已复制".into(),
                                Err(e) => format!("复制失败: {e}"),
                            };
                            let _ = tx.send_blocking(Event::PinNotice(id, message));
                        });
                    }
                    _ => {}
                }
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|v, e: &MouseDownEvent, w, cx| v.open_menu(e.position, w, cx)),
            )
            .into_any_element()
    }
}

#[inline(never)]
fn pin_menu(menu: PopupMenu, owner: WeakEntity<PinView>, cx: &App) -> PopupMenu {
    let Some(view) = owner.upgrade() else {
        return menu;
    };
    let border = view.read(cx).border_visible;
    let shadow = view.read(cx).frame_config(cx).shadow;
    let border_owner = owner.clone();
    let shadow_owner = owner.clone();
    let save_owner = owner.clone();
    menu.item(
        PopupMenuItem::new("显示边框")
            .checked(border)
            .on_click(move |_, _, cx| {
                let _ = border_owner.update(cx, |v, cx| {
                    v.border_visible = !v.border_visible;
                    cx.notify();
                });
            }),
    )
    .item(
        PopupMenuItem::new("显示阴影")
            .checked(shadow)
            .on_click(move |_, _, cx| {
                if let Some(view) = shadow_owner.upgrade() {
                    let handle = view.read(cx).handle;
                    let _ = handle.update(cx, |_, w, cx| {
                        view.update(cx, |v, cx| v.toggle_shadow(w, cx))
                    });
                }
            }),
    )
    .item(PopupMenuItem::new("另存为…").on_click(move |_, _, cx| {
        let _ = save_owner.update(cx, |v, cx| {
            if let Some(editor) = &v.editor {
                editor.update(cx, |v, cx| v.export(1, cx));
            } else if let Some(animation) = &v.animation {
                app::save_gif(animation.source.clone(), v.id, cx);
            } else {
                app::save_image(v.shown.clone(), cx);
            }
        });
    }))
    .separator()
    .item(PopupMenuItem::new("关闭贴图").on_click(move |_, _, cx| {
        let _ = owner.update(cx, |v, cx| app::send(cx, Event::ClosePin(v.id)));
    }))
}

struct PinMenuWindow(Option<(u64, AnyWindowHandle)>);
impl Global for PinMenuWindow {}
struct PinMenuRoot {
    menu: Entity<PopupMenu>,
    _dismiss: Subscription,
}
impl Render for PinMenuRoot {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .bg(transparent_black())
            .child(self.menu.clone())
    }
}
fn close_pin_menu(handle: AnyWindowHandle, restore: Option<WeakEntity<PinView>>, cx: &mut App) {
    if cx
        .try_global::<PinMenuWindow>()
        .and_then(|m| m.0)
        .is_none_or(|(_, h)| h != handle)
    {
        return;
    }
    let had_focus = cx.active_window() == Some(handle);
    cx.global_mut::<PinMenuWindow>().0 = None;
    let _ = handle.update(cx, |_, w, cx| {
        crate::window_pool::park(crate::window_pool::Role::Menu, w, cx)
    });
    if had_focus && let Some(owner) = restore {
        let _ = owner.update(cx, |v, cx| {
            if v.editor.is_some() {
                v.focus_canvas(cx);
            } else {
                v.restore_focus(cx);
            }
        });
    }
}
fn open_pin_menu(
    id: u64,
    owner: WeakEntity<PinView>,
    position: Point<Pixels>,
    pin_window: &Window,
    cx: &mut App,
) -> anyhow::Result<()> {
    if let Some((_, old)) = cx.try_global::<PinMenuWindow>().and_then(|m| m.0) {
        close_pin_menu(old, None, cx);
    }
    let screen = pin_window
        .display(cx)
        .map(|d| d.bounds())
        .unwrap_or(pin_window.bounds());
    let origin = point(
        position.x.clamp(
            screen.left() + px(4.),
            (screen.right() - px(214.)).max(screen.left() + px(4.)),
        ),
        position.y.clamp(
            screen.top() + px(4.),
            (screen.bottom() - px(176.)).max(screen.top() + px(4.)),
        ),
    );
    let (handle, _) = crate::window_pool::open(
        crate::window_pool::Role::Menu,
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                origin,
                size(px(210.), px(172.)),
            ))),
            titlebar: None,
            kind: WindowKind::PopUp,
            focus: true,
            is_resizable: false,
            is_movable: false,
            window_background: WindowBackgroundAppearance::Transparent,
            display_id: pin_window.display(cx).map(|d| d.id()),
            ..Default::default()
        },
        cx,
        |w, cx| {
            app::apply_style(w, snip_platform::WindowStyle::default());
            let handle = w.window_handle();
            let menu_owner = owner.clone();
            let menu = PopupMenu::build(w, cx, move |menu, _, cx| pin_menu(menu, menu_owner, cx));
            menu.focus_handle(cx).focus(w, cx);
            cx.new(|cx| {
                let dismiss_owner = owner.clone();
                let subscription = cx.subscribe(
                    &menu,
                    move |_: &mut PinMenuRoot, _, _: &DismissEvent, cx| {
                        let owner = dismiss_owner.clone();
                        cx.defer(move |cx| close_pin_menu(handle, Some(owner), cx));
                    },
                );
                cx.observe_window_activation(w, move |_: &mut PinMenuRoot, w, cx| {
                    if !w.is_window_active() {
                        cx.defer(move |cx| close_pin_menu(handle, None, cx));
                        schedule_blur(id, cx);
                    }
                })
                .detach();
                PinMenuRoot {
                    menu,
                    _dismiss: subscription,
                }
            })
        },
    )?;
    let _ = handle.update(cx, |_, w, cx| crate::window_pool::transparent_root(w, cx));
    cx.set_global(PinMenuWindow(Some((id, handle))));
    Ok(())
}

impl Drop for PinView {
    fn drop(&mut self) {
        #[cfg(target_os = "windows")]
        snip_platform::pin_wheel_target(self.id, false);
    }
}

#[cfg(test)]
mod tests {
    use super::{Arc, Event, PinView, RgbaImage, Runtime, app};
    use gpui_kit::{
        AnyWindowHandle, Entity, MouseButton, TestAppContext, VisualTestContext, point, px,
    };

    fn setup(cx: &mut TestAppContext) -> async_channel::Receiver<Event> {
        let (tx, rx) = async_channel::bounded(16);
        cx.update(|cx| {
            gpui_kit::init(cx);
            crate::window_pool::init(cx);
            app::bind_keys(cx);
            cx.set_global(Runtime {
                recordings: vec![],
                config: Default::default(),
                status: String::new(),
                tx,
                pins: Default::default(),
                next_pin: 3,
                overlays: vec![],
                capture_busy: false,
                permission_prompt: false,
                settings: None,
                hotkeys: None,
                tray: None,
                trails: vec![],
                annotation_toolbar: None,
                capture_task: None,
            });
        });
        rx
    }

    fn pin(cx: &mut TestAppContext, id: u64, edit: bool) -> (AnyWindowHandle, Entity<PinView>) {
        cx.update(|cx| {
            let (handle, view) =
                PinView::open(id, Arc::new(RgbaImage::new(240, 160)), edit, cx).unwrap();
            cx.global_mut::<Runtime>().pins.insert(
                id,
                app::PinRecord {
                    handle,
                    view: view.clone(),
                },
            );
            (handle, view)
        })
    }

    #[gpui_kit::test]
    fn capture_pin_preserves_content_rect_instead_of_centering_or_fitting(cx: &mut TestAppContext) {
        setup(cx);
        cx.update(|cx| {
            let margin = cx.global::<Runtime>().config.pin.margin();
            let selected = gpui_kit::Bounds::new(
                point(px(160.), px(100.)),
                gpui_kit::size(px(1000.), px(600.)),
            );
            let (handle, view) = PinView::open_at(
                1,
                Arc::new(RgbaImage::new(2000, 1200)),
                false,
                Some(selected),
                cx,
            )
            .unwrap();
            handle
                .update(cx, |_, w, cx| {
                    assert_eq!(
                        w.bounds().origin + point(px(margin), px(margin)),
                        selected.origin
                    );
                    assert_eq!(
                        w.viewport_size().width - px(margin * 2.),
                        selected.size.width
                    );
                    assert_eq!(
                        w.viewport_size().height - px(margin * 2.),
                        selected.size.height
                    );
                    assert_eq!(
                        view.read(cx).scale,
                        0.5,
                        "retain Retina display scale above the old fit limit"
                    );
                })
                .unwrap();
        });
    }

    #[gpui_kit::test]
    fn clicking_inactive_pin_selects_it_and_escape_closes_only_that_pin(cx: &mut TestAppContext) {
        let rx = setup(cx);
        let (first, view) = pin(cx, 1, false);
        let (second, second_view) = pin(cx, 2, false);
        let mut visual = VisualTestContext::from_window(first, cx);
        cx.update(|cx| {
            second.update(cx, |_, w, _| w.activate_window()).unwrap();
            first
                .update(cx, |_, w, cx| assert!(!view.read(cx).is_selected(w, cx)))
                .unwrap();
        });
        visual.update(|w, cx| {
            let _ = w.draw(cx);
        });
        visual.simulate_mouse_down(
            point(px(80.), px(80.)),
            MouseButton::Left,
            Default::default(),
        );
        visual.simulate_mouse_up(
            point(px(80.), px(80.)),
            MouseButton::Left,
            Default::default(),
        );
        visual.update(|w, cx| {
            assert!(view.read(cx).is_selected(w, cx));
            assert!(view.read(cx).focus.is_focused(w));
        });
        cx.update(|cx| {
            second
                .update(cx, |_, w, cx| {
                    assert!(!second_view.read(cx).is_selected(w, cx))
                })
                .unwrap();
        });
        let weak = view.downgrade();
        cx.simulate_keystrokes(first, "escape");
        assert!(matches!(rx.try_recv(), Ok(Event::ClosePin(1))));
        cx.update(|cx| app::close_pin(1, cx));
        drop(view);
        cx.update(|cx| {
            assert!(
                weak.upgrade().is_none(),
                "closed pin must release its image entity"
            );
            assert!(cx.global::<Runtime>().pins.contains_key(&2));
        });
    }

    #[gpui_kit::test]
    fn escape_cancels_editing_from_canvas_and_toolbar_keeps_pin(cx: &mut TestAppContext) {
        let rx = setup(cx);
        let (window, view) = pin(cx, 1, true);
        let mut visual = VisualTestContext::from_window(window, cx);
        visual.update(|w, cx| {
            let _ = w.draw(cx);
        });
        cx.simulate_keystrokes(window, "escape");
        assert!(matches!(rx.try_recv(), Ok(Event::ClosePinEditor(1))));
        cx.update(|cx| view.update(cx, |v, cx| v.focus_toolbar(cx)));
        let toolbar = cx.update(|cx| {
            cx.global::<Runtime>()
                .annotation_toolbar
                .as_ref()
                .unwrap()
                .0
        });
        let mut tools = VisualTestContext::from_window(toolbar, cx);
        tools.update(|w, cx| {
            let _ = w.draw(cx);
        });
        cx.simulate_keystrokes(toolbar, "escape");
        assert!(matches!(rx.try_recv(), Ok(Event::ClosePinEditor(1))));
        cx.update(|cx| {
            view.update(cx, |v, cx| v.close_editor(cx));
            assert!(view.read(cx).editor.is_none());
            assert!(cx.global::<Runtime>().pins.contains_key(&1));
            assert!(view.read(cx).doc.objects.is_empty());
        });
    }

    #[gpui_kit::test]
    fn open_ocr_result_keeps_the_toolbar_when_the_pin_loses_focus(cx: &mut TestAppContext) {
        let rx = setup(cx);
        let (_, view) = pin(cx, 1, true);
        let (other, _) = pin(cx, 2, false);
        cx.update(|cx| {
            let editor = view.read(cx).editor.clone().unwrap();
            editor.update(cx, |editor, cx| editor.fixture_ocr_result(cx));
            other.update(cx, |_, w, _| w.activate_window()).unwrap();
            view.update(cx, |v, cx| v.finish_if_inactive(cx));
            assert!(view.read(cx).toolbar.is_some());
            assert!(rx.try_recv().is_err());
        });
    }

    #[gpui_kit::test]
    fn pending_ocr_keeps_the_pin_editor_when_focus_changes(cx: &mut TestAppContext) {
        let rx = setup(cx);
        let (_, view) = pin(cx, 1, true);
        let (other, _) = pin(cx, 2, false);
        cx.update(|cx| {
            let editor = view.read(cx).editor.clone().unwrap();
            editor.update(cx, |editor, _| {
                assert!(editor.begin_recognition().is_some())
            });
            other.update(cx, |_, w, _| w.activate_window()).unwrap();
            view.update(cx, |v, cx| v.finish_if_inactive(cx));
            assert!(
                view.read(cx).toolbar.is_some(),
                "switching apps closed the OCR toolbar during a scan"
            );
            assert!(rx.try_recv().is_err());
        });
    }

    #[gpui_kit::test]
    fn f3_commits_open_pin_toolbar_then_reads_clipboard_after_it_closes(cx: &mut TestAppContext) {
        let rx = setup(cx);
        let (_window, view) = pin(cx, 1, true);
        cx.update(|cx| {
            app::read_clipboard_command(app::Command::Paste, cx, || {
                panic!("visible toolbar owns F3")
            })
        });
        let event = app::clipboard_test_event(&rx, cx);
        assert!(matches!(&event, Event::ApplyPin(1, ..)));
        cx.update(|cx| app::handle(event, cx));
        let event = app::clipboard_test_event(&rx, cx);
        assert!(matches!(&event, Event::RevealPin(1)));
        cx.update(|cx| {
            app::handle(event, cx);
            assert!(view.read(cx).editor.is_none());
            assert!(view.read(cx).highlighted);
            assert_eq!(cx.global::<Runtime>().pins.len(), 1);
            app::read_clipboard_command(app::Command::Paste, cx, || {
                Ok(Arc::new(RgbaImage::from_pixel(
                    9,
                    6,
                    image::Rgba([17, 31, 47, 255]),
                )))
            });
        });
        let Event::Pin(image, _) = app::clipboard_test_event(&rx, cx) else {
            panic!("expected clipboard pin with toolbar closed");
        };
        assert_eq!(image.pixels.dimensions(), (9, 6));
        assert_eq!(image.pixels.get_pixel(0, 0).0, [17, 31, 47, 255]);
    }

    #[gpui_kit::test]
    fn clipboard_pin_keeps_large_images_at_original_physical_size(cx: &mut TestAppContext) {
        setup(cx);
        cx.update(|cx| {
            let image = app::PreparedImage::from_clipboard(Arc::new(RgbaImage::new(1600, 1030)));
            app::handle(Event::Pin(image, None), cx);
        });
        cx.run_until_parked();
        cx.update(|cx| {
            let pin = &cx.global::<Runtime>().pins[&3];
            let handle = pin.handle;
            let view = pin.view.clone();
            let margin = px(cx.global::<Runtime>().config.pin.margin() * 2.);
            handle
                .update(cx, |_, w, cx| {
                    let scale = w.scale_factor();
                    let content = w.viewport_size();
                    assert!((f32::from(content.width - margin) * scale - 1600.).abs() < 1.);
                    assert!((f32::from(content.height - margin) * scale - 1030.).abs() < 1.);
                    assert_eq!(view.read(cx).shown.dimensions(), (1600, 1030));
                })
                .unwrap();
        });
    }

    #[gpui_kit::test]
    fn duplicate_pin_is_revealed_highlighted_and_not_created_twice(cx: &mut TestAppContext) {
        setup(cx);
        let (window, view) = pin(cx, 1, false);
        cx.update(|cx| {
            view.update(cx, |v, _| {
                v.click_through = true;
                v.border_visible = false;
            });
            window
                .update(cx, |_, w, cx| view.update(cx, |v, _| v.style(w)))
                .unwrap();
            app::handle(
                Event::Pin(
                    app::PreparedImage::new(Arc::new(RgbaImage::new(240, 160))),
                    None,
                ),
                cx,
            );
        });
        cx.update(|cx| {
            assert_eq!(cx.global::<Runtime>().pins.len(), 1);
            assert_eq!(cx.global::<Runtime>().next_pin, 3);
            assert_eq!(cx.active_window(), Some(window));
            assert!(!view.read(cx).click_through);
            assert!(view.read(cx).highlighted);
        });
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(600));
        cx.run_until_parked();
        cx.update(|cx| {
            app::handle(
                Event::Pin(
                    app::PreparedImage::new(Arc::new(RgbaImage::new(240, 160))),
                    None,
                ),
                cx,
            )
        });
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(600));
        cx.run_until_parked();
        cx.update(|cx| assert!(view.read(cx).highlighted));
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(500));
        cx.run_until_parked();
        cx.update(|cx| {
            assert!(!view.read(cx).highlighted);
            let mut different = RgbaImage::new(240, 160);
            different.put_pixel(239, 159, image::Rgba([1, 2, 3, 255]));
            app::handle(
                Event::Pin(app::PreparedImage::new(Arc::new(different)), None),
                cx,
            );
            assert_eq!(cx.global::<Runtime>().pins.len(), 2);
        });
    }

    #[gpui_kit::test]
    fn switching_between_pin_and_tools_keeps_editing_but_other_window_finishes_without_refocus(
        cx: &mut TestAppContext,
    ) {
        let rx = setup(cx);
        let (window, view) = pin(cx, 1, true);
        cx.update(|cx| {
            view.update(cx, |v, cx| v.focus_toolbar(cx));
            view.update(cx, |v, cx| v.finish_if_inactive(cx));
            assert!(view.read(cx).toolbar.is_some());
            assert!(rx.try_recv().is_err());
        });
        let (other, _) = pin(cx, 2, false);
        cx.update(|cx| {
            other.update(cx, |_, w, _| w.activate_window()).unwrap();
            view.update(cx, |v, cx| v.finish_if_inactive(cx));
            assert!(view.read(cx).toolbar.is_none());
            assert!(matches!(rx.try_recv(), Ok(Event::FinishPinEditor(1))));
            let image = view.read(cx).shown.clone();
            let doc = view.read(cx).doc.clone();
            view.update(cx, |v, cx| v.apply_document(doc, image, cx));
            assert_eq!(cx.active_window(), Some(other));
            assert!(view.read(cx).editor.is_none());
            assert_ne!(cx.active_window(), Some(window));
        });
    }

    #[gpui_kit::test]
    fn pin_frame_menu_overrides_are_independent_and_do_not_change_pixels(cx: &mut TestAppContext) {
        setup(cx);
        let (window, first) = pin(cx, 1, false);
        let (_, second) = pin(cx, 2, false);
        cx.update(|cx| {
            let image = first.read(cx).shown.clone();
            let default_shadow = cx.global::<Runtime>().config.pin.shadow;
            window
                .update(cx, |_, w, cx| {
                    first.update(cx, |v, cx| {
                        v.border_visible = false;
                        v.toggle_shadow(w, cx);
                        assert_eq!(v.frame_config(cx).border_width, 0.);
                        assert_eq!(v.frame_config(cx).shadow, !default_shadow);
                        assert!(Arc::ptr_eq(&v.shown, &image));
                        assert_eq!(v.doc.original.dimensions(), image.dimensions());
                    })
                })
                .unwrap();
            assert!(second.read(cx).frame_config(cx).border_width > 0.);
            assert_eq!(second.read(cx).frame_config(cx).shadow, default_shadow);
            assert_eq!(cx.global::<Runtime>().config.pin.shadow, default_shadow);
        });
    }

    #[gpui_kit::test]
    fn small_pin_uses_a_separate_menu_surface_and_keeps_editing_while_menu_is_active(
        cx: &mut TestAppContext,
    ) {
        setup(cx);
        let (window, view) = pin(cx, 1, true);
        cx.update(|cx| {
            window
                .update(cx, |_, w, cx| {
                    w.resize(gpui_kit::size(px(60.), px(40.)));
                    view.update(cx, |v, cx| v.open_menu(point(px(5.), px(5.)), w, cx));
                })
                .unwrap();
        });
        let menu = cx.update(|cx| {
            let menu = cx.global::<super::PinMenuWindow>().0.unwrap().1;
            menu.update(cx, |_, w, cx| {
                w.activate_window();
                let _ = w.draw(cx);
                assert!(w.viewport_size().width >= px(200.));
                assert!(w.viewport_size().height >= px(160.));
            })
            .unwrap();
            view.update(cx, |v, cx| v.finish_if_inactive(cx));
            assert!(view.read(cx).toolbar.is_some());
            assert!(view.read(cx).border_visible);
            menu
        });
        cx.simulate_keystrokes(menu, "down enter");
        cx.run_until_parked();
        cx.update(|cx| {
            assert!(!view.read(cx).border_visible);
            assert!(cx.global::<super::PinMenuWindow>().0.is_none());
            assert_eq!(cx.active_window(), Some(window));
        });
    }

    #[gpui_kit::test]
    fn close_window_shortcut_works_from_pin_editor_and_toolbar(cx: &mut TestAppContext) {
        let rx = setup(cx);
        let (window, view) = pin(cx, 1, true);
        let mut visual = VisualTestContext::from_window(window, cx);
        visual.update(|w, cx| {
            let _ = w.draw(cx);
        });
        #[cfg(target_os = "macos")]
        let shortcut = "cmd-w";
        #[cfg(target_os = "windows")]
        let shortcut = "ctrl-w";
        cx.simulate_keystrokes(window, shortcut);
        assert!(matches!(rx.try_recv(), Ok(Event::ClosePin(1))));
        // Moving focus into the independent toolbar must retain selection and
        // route the same local action to its owning pin, never another image.
        cx.update(|cx| view.update(cx, |v, cx| v.focus_toolbar(cx)));
        let toolbar = cx.update(|cx| {
            cx.global::<Runtime>()
                .annotation_toolbar
                .as_ref()
                .unwrap()
                .0
        });
        let mut tools = VisualTestContext::from_window(toolbar, cx);
        tools.update(|w, cx| {
            let _ = w.draw(cx);
        });
        visual.update(|w, cx| assert!(view.read(cx).is_selected(w, cx)));
        cx.simulate_keystrokes(toolbar, shortcut);
        assert!(matches!(rx.try_recv(), Ok(Event::ClosePin(1))));
        cx.update(|cx| app::close_pin(1, cx));
        cx.update(|cx| {
            assert!(cx.global::<Runtime>().pins.is_empty());
        });
    }
}
