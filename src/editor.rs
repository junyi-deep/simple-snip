use crate::app::{self, Event, Runtime};
use crate::ocr_text;
use crate::ui as design;
use gpui_kit::{
    component::{
        button::*,
        color_picker::{ColorPicker, ColorPickerEvent, ColorPickerState},
        input::{Editor, EditorState, Input, InputEvent, InputState, TextareaState},
        menu::*,
        slider::{Slider, SliderEvent, SliderState, SliderValue},
        *,
    },
    prelude::*,
    *,
};
use image::RgbaImage;
use snip_core::{
    annotation::{Annotation, ArrowStyle, Document, TEXT_LINE_HEIGHT, Tool},
    editor_preferences::{EditorPreferences, OcrLanguage},
    geometry::{ImageTransform, Point as ImagePoint, Rect, SelectionHandle, resize_selection},
    ocr::{Cancellation, OcrResult},
    ocr_config::OcrConfig,
};
use snip_platform::{CapturedDisplay, ClipboardProvider};
use std::{path::Path, sync::Arc};

fn load_watermark_image(path: &Path) -> anyhow::Result<Arc<RgbaImage>> {
    let file = std::fs::File::open(path)?;
    anyhow::ensure!(
        file.metadata()?.len() <= 24 * 1024 * 1024,
        "水印图片文件超过 24 MB"
    );
    let mut reader =
        image::ImageReader::new(std::io::BufReader::new(file)).with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(80 * 1024 * 1024);
    reader.limits(limits);
    let decoded = reader.decode()?;
    anyhow::ensure!(decoded.width() > 0 && decoded.height() > 0, "水印图片为空");
    let image = if decoded.width().max(decoded.height()) > 512 {
        decoded.resize(512, 512, image::imageops::FilterType::Triangle)
    } else {
        decoded
    };
    Ok(Arc::new(image.into_rgba8()))
}

#[derive(Clone, Default)]
struct PreferencesStore {
    value: snip_core::editor_preferences::EditorPreferences,
    writer: Option<std::sync::mpsc::Sender<snip_core::editor_preferences::EditorPreferences>>,
}
impl Global for PreferencesStore {}
impl PreferencesStore {
    fn modify(&mut self, change: impl FnOnce(&mut EditorPreferences)) {
        let before = self.value.clone();
        change(&mut self.value);
        if self.value != before
            && let Some(writer) = &self.writer
        {
            let _ = writer.send(self.value.clone());
        }
    }
}

pub(crate) fn remembered_ocr_mode(cx: &App) -> Option<usize> {
    cx.try_global::<PreferencesStore>()
        .and_then(|s| s.value.last_ocr_mode)
}

fn effective_ocr_mode(modes: &OcrConfig, cx: &App) -> usize {
    remembered_ocr_mode(cx)
        .filter(|i| *i < modes.profiles.len())
        .unwrap_or(modes.active)
}

fn remember_ocr_mode(index: usize, cx: &mut App) {
    cx.global_mut::<PreferencesStore>()
        .modify(|prefs| prefs.last_ocr_mode = Some(index));
    cx.refresh_windows();
}

pub(crate) fn use_default_ocr_mode(cx: &mut App) {
    if cx.try_global::<PreferencesStore>().is_some() {
        cx.global_mut::<PreferencesStore>()
            .modify(|prefs| prefs.last_ocr_mode = None);
    }
    cx.refresh_windows();
}
pub fn init_preferences(cx: &mut App) {
    if crate::is_docs_demo() {
        cx.set_global(PreferencesStore::default());
        return;
    }
    let path = snip_core::config::Config::path().with_file_name("editor.toml");
    let value = snip_core::editor_preferences::EditorPreferences::load(&path);
    let (writer, receiver) =
        std::sync::mpsc::channel::<snip_core::editor_preferences::EditorPreferences>();
    std::thread::spawn(move || {
        while let Ok(mut value) = receiver.recv() {
            for newer in receiver.try_iter() {
                value = newer;
            }
            if let Err(error) = value.save(&path) {
                tracing::error!("保存编辑偏好失败: {error}");
            }
        }
    });
    cx.set_global(PreferencesStore {
        value,
        writer: Some(writer),
    });
}

pub fn toast_preferences(cx: &App) -> (bool, u32) {
    let prefs = cx
        .try_global::<PreferencesStore>()
        .map(|s| s.value.clone())
        .unwrap_or_default();
    (prefs.toast_enabled, prefs.toast_delay_ms)
}
pub fn set_toast_preferences(enabled: bool, delay: u32, cx: &mut App) {
    if cx.try_global::<PreferencesStore>().is_none() {
        init_preferences(cx);
    }
    let store = cx.global_mut::<PreferencesStore>();
    store.value.toast_enabled = enabled;
    store.value.toast_delay_ms = delay.clamp(500, 10000);
    if let Some(writer) = &store.writer {
        let _ = writer.send(store.value.clone());
    }
    cx.refresh_windows();
}
#[derive(Clone, Copy)]
pub enum EditorHost {
    Capture,
    Pin(u64),
}
/// One image canvas, embedded in the capture overlay or the existing pin window.
pub struct ActiveCaptureEditor(pub WeakEntity<EditorView>);
impl Global for ActiveCaptureEditor {}

#[derive(Clone, Copy)]
enum GeometryHandle {
    Edge(SelectionHandle),
    Endpoint(usize),
}

struct GeometryDrag {
    handle: GeometryHandle,
    start: ImagePoint,
    bounds: Rect,
    points: Vec<ImagePoint>,
    checkpointed: bool,
}

/// The positions are in source pixels, so both drawing and hit testing can
/// use the same transform for zoomed, rotated, or mirrored pins.
fn geometry_handles(annotation: &Annotation) -> Vec<(GeometryHandle, ImagePoint)> {
    if matches!(annotation.tool, Tool::Line | Tool::Arrow) && annotation.points.len() == 2 {
        return annotation
            .points
            .iter()
            .copied()
            .enumerate()
            .map(|(i, p)| (GeometryHandle::Endpoint(i), p))
            .collect();
    }
    if !(annotation.tool.is_shape()
        || matches!(
            annotation.tool,
            Tool::Polyline | Tool::Curve | Tool::Pen | Tool::Highlight
        ))
        || annotation.points.len() < 2
    {
        return vec![];
    }
    let r = annotation.bounds();
    use SelectionHandle::*;
    [
        (NorthWest, r.x, r.y),
        (North, r.x + r.width * 0.5, r.y),
        (NorthEast, r.right(), r.y),
        (East, r.right(), r.y + r.height * 0.5),
        (SouthEast, r.right(), r.bottom()),
        (South, r.x + r.width * 0.5, r.bottom()),
        (SouthWest, r.x, r.bottom()),
        (West, r.x, r.y + r.height * 0.5),
    ]
    .into_iter()
    .map(|(handle, x, y)| (GeometryHandle::Edge(handle), ImagePoint::new(x, y)))
    .collect()
}

/// It never opens an application editor window.
pub struct EditorView {
    pub doc: Document,
    preferences: snip_core::editor_preferences::EditorPreferences,
    toolbar_rows: [f32; 2],
    toolbar_panel_heights: [f32; 2],
    toolbar_origin: Option<ImagePoint>,
    toolbar_drag: Option<(Point<Pixels>, ImagePoint)>,
    transform: ImageTransform,
    host: EditorHost,
    rendered: Arc<RgbaImage>,
    texture: Arc<RenderImage>,
    texture_window: AnyWindowHandle,
    tool: Tool,
    color: [u8; 4],
    color_picker: Entity<ColorPickerState>,
    _color_subscription: Subscription,
    _color_observer: Subscription,
    pending_annotations: Vec<(Annotation, u64)>,
    popup_open: bool,
    width: f32,
    arrow_style: ArrowStyle,
    pointer: Option<Point<Pixels>>,
    text_anchor: Option<ImagePoint>,
    text_system: Arc<WindowTextSystem>,
    next_number: u32,
    size_input: Entity<InputState>,
    _size_subscription: Subscription,
    capture_context: Option<(CapturedDisplay, Rect)>,
    text_index: Option<usize>,
    text_tool: Tool,
    watermark: snip_core::annotation::WatermarkStyle,
    watermark_input: Entity<InputState>,
    _watermark_subscription: Subscription,
    watermark_angle: Entity<SliderState>,
    _watermark_angle_subscription: Subscription,
    rotating_watermark: bool,
    choosing_watermark_image: bool,
    _text_subscription: Subscription,
    last_wheel: Option<std::time::Instant>,
    draft: Option<Annotation>,
    selected: Option<usize>,
    geometry_drag: Option<GeometryDrag>,
    moving_annotation: bool,
    last: Option<ImagePoint>,
    scale: f32,
    origin: Point<Pixels>,
    view_size: gpui_kit::Size<Pixels>,
    desktop_origin: Point<Pixels>,
    focus: FocusHandle,
    text: Entity<TextareaState>,
    message: String,
    toast_last: String,
    toast_visible: bool,
    toast_generation: u64,
    generation: u64,
    rendering: bool,
    dirty: bool,
    ocr: Option<Arc<OcrResult>>,
    ocr_text: SharedString,
    ocr_field: Entity<EditorState>,
    _ocr_subscription: Subscription,
    ocr_language: OcrLanguage,
    ocr_line_numbers: bool,
    ocr_wrap: bool,
    ocr_loaded: Option<u64>,
    ocr_copied: Option<SharedString>,
    ocr_confirming: bool,
    ocr_size: gpui_kit::Size<Pixels>,
    ocr_resize: Option<(Point<Pixels>, gpui_kit::Size<Pixels>)>,
    ocr_request: u64,
    ocr_scanning: bool,
    cancel: Cancellation,
    session_cancel: Cancellation,
}
impl Drop for EditorView {
    fn drop(&mut self) {
        self.cancel.cancel();
        self.session_cancel.cancel();
    }
}
impl EditorView {
    pub fn new(
        doc: Document,
        transform: ImageTransform,
        host: EditorHost,
        initial: Arc<RgbaImage>,
        view_bounds: Bounds<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        if cx.try_global::<PreferencesStore>().is_none() {
            cx.set_global(PreferencesStore::default());
        }
        let preferences = cx.global::<PreferencesStore>().value.clone();
        let initial_tool = if matches!(host, EditorHost::Pin(_)) {
            Tool::Select
        } else {
            preferences.tool
        };
        let style = preferences.style(initial_tool);
        let focus = cx.focus_handle();
        focus.focus(w, cx);
        let text = cx.new(|cx| TextareaState::new(w, cx).soft_wrap(false));
        let watermark_input = cx.new(|cx| InputState::new(w, cx).placeholder("输入文字水印"));
        let watermark_subscription = cx.subscribe(&watermark_input, |v, field, event, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                v.submit_watermark(field.read(cx).value().to_string(), cx);
            }
        });
        let watermark_angle = cx.new(|_| {
            SliderState::new()
                .min(-180.)
                .max(180.)
                .step(1.)
                .default_value(f32::from(preferences.watermark_angle))
        });
        let watermark_angle_subscription =
            cx.subscribe(&watermark_angle, |v, _, event, cx| match *event {
                SliderEvent::Change(SliderValue::Single(degrees)) => {
                    v.rotate_watermark(degrees.round().clamp(-180., 180.) as i16, cx);
                }
                SliderEvent::Release(_) => v.rotating_watermark = false,
                _ => {}
            });
        let text_subscription = cx.subscribe(&text, |v, _, event: &InputEvent, cx| {
            if v.text_anchor.is_some() && matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        let size_input = cx.new(|cx| {
            InputState::new(w, cx).default_value(format!(
                "{:.1}",
                if preferences.tool.is_typographic() {
                    style.width * 6. + 12.
                } else {
                    style.width
                }
            ))
        });
        let size_subscription = cx.subscribe(&size_input, |v, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change)
                && let Ok(size) = v.size_input.read(cx).value().trim().parse::<f32>()
            {
                v.set_size(size, cx);
            }
        });
        let color_picker = cx.new(|cx| {
            ColorPickerState::new(w, cx).default_value(rgba(u32::from_be_bytes(style.color)))
        });
        let color_subscription =
            cx.subscribe(&color_picker, |v, _, event: &ColorPickerEvent, cx| {
                if let ColorPickerEvent::Change(Some(color)) = event {
                    let color = color.to_rgb();
                    v.color = [
                        (color.r * 255.).round() as u8,
                        (color.g * 255.).round() as u8,
                        (color.b * 255.).round() as u8,
                        (color.a * 255.).round() as u8,
                    ];
                    v.remember_fields(cx, 2);
                    if let Some(i) = v.selected.filter(|i| *i < v.doc.objects.len()) {
                        v.doc.checkpoint();
                        v.doc.objects[i].color = v.color;
                        v.refresh(cx);
                    }
                    cx.notify();
                }
            });
        let color_observer = cx.observe(&color_picker, |_, _, cx| cx.notify());
        let next_number = doc
            .objects
            .iter()
            .filter(|a| a.tool == Tool::Number)
            .filter_map(|a| a.text.parse::<u32>().ok())
            .max()
            .unwrap_or(0)
            .saturating_add(1);
        let ocr_field = cx.new(|cx| {
            EditorState::new(w, cx)
                .soft_wrap(preferences.ocr_wrap)
                .folding(false)
                .auto_close(false)
                .line_number(preferences.ocr_line_numbers)
        });
        let ocr_subscription = cx.subscribe(&ocr_field, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        Self {
            preferences: preferences.clone(),
            toolbar_rows: [0.; 2],
            toolbar_panel_heights: [0.; 2],
            toolbar_origin: None,
            toolbar_drag: None,
            size_input,
            _size_subscription: size_subscription,
            capture_context: None,
            next_number,
            doc,
            transform,
            host,
            rendered: initial.clone(),
            texture: app::texture(&initial),
            tool: initial_tool,
            color: style.color,
            color_picker,
            _color_subscription: color_subscription,
            _color_observer: color_observer,
            pending_annotations: vec![],
            texture_window: w.window_handle(),
            popup_open: false,
            width: style.width,
            arrow_style: style.arrow,
            pointer: None,
            text_anchor: None,
            text_system: w.text_system().clone(),
            text_index: None,
            text_tool: Tool::Text,
            watermark: snip_core::annotation::WatermarkStyle {
                density: snip_core::annotation::WatermarkDensity::Medium,
                angle: preferences.watermark_angle,
                ..Default::default()
            },
            watermark_input,
            _watermark_subscription: watermark_subscription,
            watermark_angle,
            _watermark_angle_subscription: watermark_angle_subscription,
            rotating_watermark: false,
            choosing_watermark_image: false,
            _text_subscription: text_subscription,
            last_wheel: None,
            draft: None,
            selected: None,
            geometry_drag: None,
            moving_annotation: false,
            last: None,
            scale: f32::from(view_bounds.size.width) / initial.width() as f32,
            origin: view_bounds.origin,
            view_size: view_bounds.size,
            desktop_origin: w
                .display(cx)
                .map(|d| d.bounds().origin)
                .unwrap_or(w.bounds().origin),
            focus,
            text,
            message: String::new(),
            toast_last: String::new(),
            toast_visible: false,
            toast_generation: 0,
            generation: 0,
            rendering: false,
            dirty: false,
            ocr: None,
            ocr_text: SharedString::default(),
            ocr_field,
            _ocr_subscription: ocr_subscription,
            ocr_language: preferences.ocr_language,
            ocr_line_numbers: preferences.ocr_line_numbers,
            ocr_wrap: preferences.ocr_wrap,
            ocr_loaded: None,
            ocr_copied: None,
            ocr_confirming: false,
            ocr_size: size(px(0.), px(124.)),
            ocr_resize: None,
            ocr_request: 0,
            ocr_scanning: false,
            cancel: Cancellation::default(),
            session_cancel: Cancellation::default(),
        }
    }
    fn remember(&mut self, cx: &mut Context<Self>) {
        self.remember_fields(cx, 7);
    }
    fn remember_fields(&mut self, cx: &mut Context<Self>, fields: u8) {
        let tool = self.option_tool();
        self.preferences = cx.global::<PreferencesStore>().value.clone();
        self.preferences.tool = self.tool;
        if self.tool.is_shape() {
            self.preferences.shape = self.tool;
        }
        if self.tool.is_line() {
            self.preferences.line = self.tool;
        }
        let mut style = self.preferences.style(tool);
        if fields & 1 != 0 {
            style.width = self.width;
        }
        if fields & 2 != 0 {
            style.color = self.color;
        }
        if fields & 4 != 0 {
            style.arrow = self.arrow_style;
        }
        self.preferences.styles.insert(tool, style);
        let store = cx.global_mut::<PreferencesStore>();
        if store.value != self.preferences {
            store.value = self.preferences.clone();
            if let Some(writer) = &store.writer {
                let _ = writer.send(store.value.clone());
            }
        }
    }
    pub(crate) fn choose_tool(&mut self, tool: Tool, w: &mut Window, cx: &mut Context<Self>) {
        self.commit_text(cx);
        self.finish_path(cx);
        self.preferences = cx.global::<PreferencesStore>().value.clone();
        self.tool = tool;
        self.selected = None;
        self.rotating_watermark = false;
        self.geometry_drag = None;
        self.last = None;
        self.last_wheel = None;
        let style = self.preferences.style(tool);
        self.width = style.width;
        self.color = style.color;
        self.arrow_style = style.arrow;
        if tool == Tool::Watermark {
            self.watermark.angle = self.preferences.watermark_angle;
            self.watermark_angle.update(cx, |slider, cx| {
                slider.set_value(f32::from(self.watermark.angle), w, cx)
            });
        }
        self.color_picker.update(cx, |v, cx| {
            v.set_value(rgba(u32::from_be_bytes(style.color)), w, cx)
        });
        self.clear_ocr();
        self.message.clear();
        self.sync_size(w, cx);
        self.remember(cx);
        cx.notify();
    }
    fn key_down(
        &mut self,
        e: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
        require_canvas: bool,
    ) {
        if self.ocr_focused(w, cx) || self.watermark_input.read(cx).focus_handle(cx).is_focused(w) {
            return;
        }
        if self.text_anchor.is_some() {
            if e.keystroke.key == "escape" {
                self.text_anchor = None;
                self.text_index = None;
                self.refresh(cx);
                self.focus.focus(w, cx);
                cx.notify();
            }
            return;
        }

        if require_canvas && !self.focus.is_focused(w) {
            return;
        }
        let modifier = if cfg!(target_os = "macos") {
            e.keystroke.modifiers.platform
        } else {
            e.keystroke.modifiers.control
        };
        match e.keystroke.key.as_str() {
            "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "0" | "b" | "e" if !modifier => {
                let tool = match e.keystroke.key.as_str() {
                    "1" => Tool::Select,
                    "2" => Tool::Rectangle,
                    "3" => Tool::Ellipse,
                    "4" => Tool::Line,
                    "5" => Tool::Arrow,
                    "6" => Tool::Pen,
                    "7" => Tool::Highlight,
                    "8" => Tool::Text,
                    "9" => Tool::Number,
                    "0" => Tool::Mosaic,
                    "b" => Tool::Blur,
                    _ => Tool::Eraser,
                };
                let tool = if tool == Tool::Line {
                    self.preferences.line
                } else {
                    tool
                };
                self.choose_tool(tool, w, cx);
            }
            "o" if !modifier => self.request_recognition(w, cx),
            "w" if !modifier => self.choose_tool(Tool::Watermark, w, cx),
            "p" if !modifier => self.export(2, cx),
            "enter" if self.tool == Tool::Polyline => self.finish_path(cx),
            "l" | "g" if self.capture_context.is_some() => {
                let (display, rect) = self.capture_context.clone().unwrap();
                app::send(
                    cx,
                    Event::Selection(
                        display,
                        rect,
                        if e.keystroke.key == "l" {
                            crate::overlay::CaptureMode::Long
                        } else {
                            crate::overlay::CaptureMode::Gif
                        },
                    ),
                );
            }
            "escape" => self.cancel(cx),
            "space" if matches!(self.host, EditorHost::Pin(_)) => self.export(3, cx),
            "z" if modifier => {
                self.selected = None;
                self.clear_ocr();
                if e.keystroke.modifiers.shift {
                    self.doc.redo();
                } else {
                    self.doc.undo();
                }
                self.refresh(cx);
            }
            "c" if modifier && self.ocr.is_none() && !self.ocr_scanning => self.export(0, cx),
            "s" if modifier => self.export(1, cx),
            "backspace" | "delete" => {
                if let Some(i) = self.selected.take().filter(|i| *i < self.doc.objects.len()) {
                    self.doc.checkpoint();
                    self.doc.objects.remove(i);
                    self.refresh(cx);
                }
            }
            _ => {}
        }
    }
    pub fn set_capture_context(&mut self, display: CapturedDisplay, rect: Rect) {
        self.capture_context = Some((display, rect));
    }
    fn display_size(&self) -> f32 {
        if self.option_tool().is_typographic() {
            self.width * 6. + 12.
        } else {
            self.width
        }
    }
    fn set_size(&mut self, size: f32, cx: &mut Context<Self>) {
        if !size.is_finite() || size <= 0. || size > 512. {
            return;
        }
        let width = if self.option_tool().is_typographic() {
            (size.max(13.) - 12.) / 6.
        } else {
            size.clamp(0.5, 128.)
        };
        if (width - self.width).abs() < 0.001 {
            return;
        }
        self.width = width;
        self.remember_fields(cx, 1);
        if let Some(i) = self.selected.filter(|i| *i < self.doc.objects.len()) {
            self.doc.checkpoint();
            self.set_object_size(i, width);
            self.refresh(cx);
        }
        cx.notify();
    }
    fn sync_size(&self, w: &mut Window, cx: &mut Context<Self>) {
        self.size_input.update(cx, |input, cx| {
            input.set_value(format!("{:.1}", self.display_size()), w, cx)
        });
    }
    fn finish_path(&mut self, cx: &mut Context<Self>) {
        if let Some(mut draft) = self.draft.take() {
            if draft.tool == Tool::Polyline && draft.points.len() > 1 {
                draft.points.dedup();
            }
            if draft.points.len() > 1 {
                self.add_selected(draft, cx);
            }
        }
    }
    fn add_selected(&mut self, annotation: Annotation, cx: &mut Context<Self>) {
        self.pending_annotations
            .push((annotation.clone(), self.generation + 1));
        self.doc.add(annotation);
        self.selected = Some(self.doc.objects.len() - 1);
        self.last_wheel = None;
        self.refresh(cx);
    }
    fn geometry_handle_at(&self, mouse: Point<Pixels>) -> Option<GeometryHandle> {
        let object = self.doc.objects.get(self.selected?)?;
        geometry_handles(object)
            .into_iter()
            .find_map(|(handle, p)| {
                let p = self.transform.forward(p);
                let position = self.origin + point(px(p.x * self.scale), px(p.y * self.scale));
                ((position.x - mouse.x).abs() <= px(5.) && (position.y - mouse.y).abs() <= px(5.))
                    .then_some(handle)
            })
    }
    fn resize_geometry(&mut self, p: ImagePoint, cx: &mut Context<Self>) {
        let Some(drag) = self.geometry_drag.as_mut() else {
            return;
        };
        let Some(index) = self.selected.filter(|&i| i < self.doc.objects.len()) else {
            return;
        };
        let limit = Rect::new(
            0.,
            0.,
            self.doc.original.width() as f32,
            self.doc.original.height() as f32,
        );
        let dx = p.x - drag.start.x;
        let dy = p.y - drag.start.y;
        if !drag.checkpointed && dx == 0. && dy == 0. {
            return;
        }
        let points = match drag.handle {
            GeometryHandle::Endpoint(i) => {
                let mut points = drag.points.clone();
                points[i].x = (points[i].x + dx).clamp(0., limit.width);
                points[i].y = (points[i].y + dy).clamp(0., limit.height);
                points
            }
            GeometryHandle::Edge(handle) => {
                use SelectionHandle::*;
                let old = drag.bounds;
                let x = if matches!(handle, NorthWest | West | SouthWest) {
                    old.x
                } else {
                    old.right()
                };
                let y = if matches!(handle, NorthWest | North | NorthEast) {
                    old.y
                } else {
                    old.bottom()
                };
                let new = resize_selection(old, handle, ImagePoint::new(x + dx, y + dy), limit);
                drag.points
                    .iter()
                    .map(|p| {
                        ImagePoint::new(
                            new.x + (p.x - old.x) * (new.width / old.width),
                            new.y + (p.y - old.y) * (new.height / old.height),
                        )
                    })
                    .collect()
            }
        };
        if points == self.doc.objects[index].points {
            return;
        }
        if !drag.checkpointed {
            self.doc.checkpoint();
            self.pending_annotations.clear();
            drag.checkpointed = true;
        }
        self.doc.objects[index].points = points;
        self.refresh(cx);
    }
    fn paint_filter(&mut self, p: ImagePoint, checkpoint: bool, cx: &mut Context<Self>) {
        let radius = (self.width * 3.).clamp(3., 256.);
        let a = Annotation {
            tool: self.tool,
            points: vec![
                ImagePoint::new(p.x - radius, p.y - radius),
                ImagePoint::new(p.x + radius, p.y + radius),
            ],
            color: self.color,
            width: self.width,
            text: String::new(),
            arrow_style: self.arrow_style,
            watermark: Default::default(),
        };
        if checkpoint {
            self.doc.add(a);
        } else {
            self.doc.objects.push(a);
        }
        self.last = Some(p);
        self.refresh(cx);
    }
    pub fn focus_canvas(&self, w: &mut Window, cx: &mut Context<Self>) {
        if self.text_anchor.is_some() {
            self.text.update(cx, |v, cx| v.focus(w, cx));
        } else {
            self.focus.focus(w, cx);
        }
    }
    pub fn canvas_focused(&self, w: &Window) -> bool {
        self.focus.is_focused(w) && self.text_anchor.is_none()
    }
    pub fn reframe_capture(
        &mut self,
        image: Arc<RgbaImage>,
        dx: f32,
        dy: f32,
        bounds: Bounds<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.commit_text(cx);
        self.clear_ocr();
        self.pending_annotations.clear();
        self.doc.reframe(image.clone(), dx, dy);
        self.transform = identity(&image);
        self.rendered = image.clone();
        let old = std::mem::replace(&mut self.texture, app::texture(&image));
        app::retire_texture(self.texture_window, old, cx);
        self.origin = bounds.origin;
        self.view_size = bounds.size;
        self.scale = f32::from(bounds.size.width) / image.width() as f32;
        self.draft = None;
        self.last = None;
        self.selected = None;
        self.geometry_drag = None;
        self.pointer = None;
        self.refresh(cx);
        let editor = cx.entity().downgrade();
        // The resize preview temporarily unmounts the editor.
        w.on_next_frame(move |w, cx| {
            let _ = editor.update(cx, |v, cx| v.focus_canvas(w, cx));
        });
    }
    fn image_point(&self, p: Point<Pixels>) -> ImagePoint {
        self.transform.inverse(ImagePoint::new(
            f32::from(p.x - self.origin.x) / self.scale,
            f32::from(p.y - self.origin.y) / self.scale,
        ))
    }
    fn begin_text(
        &mut self,
        p: ImagePoint,
        index: Option<usize>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.commit_text(cx);
        let existing = index.and_then(|i| self.doc.objects.get(i)).cloned();
        self.text_anchor = Some(existing.as_ref().map_or(p, |a| a.points[0]));
        self.text_index = index;
        self.text_tool = existing.as_ref().map_or(Tool::Text, |a| a.tool);
        let value = existing.map_or_else(String::new, |a| {
            self.width = a.width;
            self.color = a.color;
            if a.tool == Tool::Watermark {
                self.watermark = a.watermark;
            }
            a.text
        });
        self.text.update(cx, |input, cx| {
            input.set_value(value, w, cx);
        });
        // The field is mounted by the next render. Focusing it during this
        // mouse event leaves the native text-input handler on the canvas.
        let editor = cx.entity().downgrade();
        w.on_next_frame(move |w, cx| {
            let _ = editor.update(cx, |v, cx| {
                if v.text_anchor.is_some() {
                    v.text.update(cx, |input, cx| input.focus(w, cx));
                }
            });
        });
        self.message.clear();
        if index.is_some() {
            self.refresh(cx);
        }
        cx.notify();
    }
    #[cfg(debug_assertions)]
    pub(crate) fn fixture_inline_text(
        &mut self,
        commit: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.choose_tool(Tool::Text, w, cx);
        self.width = 8.;
        self.begin_text(ImagePoint::new(300., 96.), None, w, cx);
        self.text
            .update(cx, |field, cx| field.set_value("国Wii", w, cx));
        if commit {
            self.commit_text(cx);
        }
    }

    #[cfg(debug_assertions)]
    pub(crate) fn fixture_annotation(&mut self, cx: &mut Context<Self>) {
        for (tool, start, end, color) in [
            (
                Tool::Rectangle,
                (32., 127.),
                (405., 176.),
                [42, 112, 255, 255],
            ),
            (Tool::Arrow, (581., 254.), (415., 162.), [42, 112, 255, 255]),
            (
                Tool::Rectangle,
                (34., 261.),
                (394., 310.),
                [247, 94, 146, 255],
            ),
        ] {
            let annotation = Annotation {
                tool,
                points: vec![
                    ImagePoint::new(start.0, start.1),
                    ImagePoint::new(end.0, end.1),
                ],
                color,
                width: 4.,
                text: String::new(),
                watermark: Default::default(),
                arrow_style: Default::default(),
            };
            self.pending_annotations
                .push((annotation.clone(), self.generation + 1));
            self.doc.add(annotation);
        }
        self.refresh(cx);
    }

    #[cfg(debug_assertions)]
    pub(crate) fn fixture_watermark(
        &mut self,
        bitmap: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.choose_tool(Tool::Watermark, w, cx);
        if bitmap {
            self.set_watermark_image(
                Arc::new(
                    image::load_from_memory(include_bytes!("../assets/icons/app.png"))
                        .expect("embedded application icon")
                        .into_rgba8(),
                ),
                cx,
            );
            self.sync_size(w, cx);
            return;
        }
        self.width = 4.;
        self.watermark_input
            .update(cx, |t, cx| t.set_value("DeskFacet", w, cx));
        self.place_watermark(ImagePoint::new(290., 310.), cx);
    }

    fn select_watermark(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        let annotation = &self.doc.objects[index];
        self.selected = Some(index);
        self.watermark = annotation.watermark.clone();
        self.rotating_watermark = false;
        self.width = annotation.width;
        self.color = annotation.color;
        let text = annotation.text.clone();
        self.watermark_input
            .update(cx, |field, cx| field.set_value(text, w, cx));
        self.watermark_angle.update(cx, |slider, cx| {
            slider.set_value(f32::from(self.watermark.angle), w, cx)
        });
        self.color_picker.update(cx, |picker, cx| {
            picker.set_value(rgba(u32::from_be_bytes(self.color)), w, cx)
        });
        self.sync_size(w, cx);
        cx.notify();
    }

    fn place_watermark(&mut self, anchor: ImagePoint, cx: &mut Context<Self>) {
        if self.watermark.image.is_some() {
            self.place_watermark_image(anchor, None, cx);
            return;
        }
        let text = self.watermark_input.read(cx).value().to_string();
        if text.trim().is_empty() {
            self.toast_last.clear();
            self.message = "请先在工具栏输入水印内容".into();
            cx.notify();
            return;
        }
        let point = self.transform.inverse(self.text_top_left(anchor));
        self.commit_text_at(point, None, Tool::Watermark, text, cx);
    }

    fn choose_watermark_image(&mut self, w: &Window, cx: &mut Context<Self>) {
        if self.choosing_watermark_image {
            return;
        }
        self.choosing_watermark_image = true;
        let window = w.window_handle();
        let answer = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("选择水印图片".into()),
        });
        cx.spawn(async move |editor, cx| {
            let result = match answer.await {
                Ok(Ok(Some(paths))) => match paths.into_iter().next() {
                    Some(path) => smol::unblock(move || load_watermark_image(&path))
                        .await
                        .map(Some),
                    None => Ok(None),
                },
                Ok(Ok(None)) => Ok(None),
                Ok(Err(error)) => Err(error),
                Err(_) => Err(anyhow::anyhow!("文件选择器已关闭")),
            };
            let _ = window.update(cx, |_, w, cx| {
                let _ = editor.update(cx, |v, cx| {
                    v.choosing_watermark_image = false;
                    if v.option_tool() == Tool::Watermark {
                        match result {
                            Ok(Some(image)) => {
                                v.set_watermark_image(image, cx);
                                v.watermark_input
                                    .update(cx, |input, cx| input.set_value("", w, cx));
                                v.sync_size(w, cx);
                            }
                            Ok(None) => {}
                            Err(error) => {
                                v.toast_last.clear();
                                v.message = format!("无法导入水印图片：{error}");
                            }
                        }
                    }
                    cx.notify();
                });
            });
        })
        .detach();
        cx.notify();
    }

    fn set_watermark_image(&mut self, image: Arc<RgbaImage>, cx: &mut Context<Self>) {
        let index = self.selected_watermark();
        let center = index.map_or_else(
            || {
                ImagePoint::new(
                    self.doc.original.width() as f32 / 2.,
                    self.doc.original.height() as f32 / 2.,
                )
            },
            |i| {
                let bounds = self.doc.objects[i].bounds();
                ImagePoint::new(bounds.x + bounds.width / 2., bounds.y + bounds.height / 2.)
            },
        );
        if self.watermark.image.is_none() {
            let edge = image.width().max(image.height()) as f32;
            let canvas_edge = self.doc.original.width().min(self.doc.original.height()) as f32;
            self.width = (edge.min(canvas_edge / 3.).clamp(13., 512.) - 12.) / 6.;
        }
        self.watermark.image = Some(image);
        self.place_watermark_image(center, index, cx);
    }

    fn place_watermark_image(
        &mut self,
        center: ImagePoint,
        index: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        let Some((width, height)) = self.watermark.image_size(self.width) else {
            return;
        };
        let anchor = ImagePoint::new(center.x - width as f32 / 2., center.y - height as f32 / 2.);
        let annotation = Annotation {
            tool: Tool::Watermark,
            points: vec![anchor],
            color: self.color,
            width: self.width,
            text: String::new(),
            arrow_style: ArrowStyle::default(),
            watermark: self.watermark.clone(),
        };
        if let Some(index) = index {
            self.doc.checkpoint();
            self.doc.objects[index] = annotation;
            self.refresh(cx);
        } else {
            self.add_selected(annotation, cx);
        }
    }
    fn selected_watermark(&self) -> Option<usize> {
        self.selected.filter(|&i| {
            self.doc
                .objects
                .get(i)
                .is_some_and(|a| a.tool == Tool::Watermark)
        })
    }

    fn submit_watermark(&mut self, text: String, cx: &mut Context<Self>) {
        if text.trim().is_empty() || self.option_tool() != Tool::Watermark {
            return;
        }
        self.watermark.image = None;
        if let Some(index) = self.selected_watermark() {
            let a = &self.doc.objects[index];
            if a.text != text {
                self.commit_text_at(a.points[0], Some(index), Tool::Watermark, text, cx);
            }
        } else {
            let font = self.width * 6. + 12.;
            let point = ImagePoint::new(
                ((self.doc.original.width() as f32 - text_width(&text, font)) / 2.).max(0.),
                ((self.doc.original.height() as f32 - font * 1.3) / 2.).max(0.),
            );
            self.commit_text_at(point, None, Tool::Watermark, text, cx);
        }
    }

    fn rotate_watermark(&mut self, angle: i16, cx: &mut Context<Self>) {
        if self.watermark.angle == angle {
            return;
        }
        self.watermark.angle = angle;
        cx.global_mut::<PreferencesStore>()
            .modify(|p| p.watermark_angle = angle);
        if let Some(index) = self.selected_watermark() {
            if !self.rotating_watermark {
                self.doc.checkpoint();
                self.rotating_watermark = true;
            }
            self.doc.objects[index].watermark.angle = angle;
            self.refresh(cx);
        }
        cx.notify();
    }
    fn text_top_left(&self, anchor: ImagePoint) -> ImagePoint {
        let mut point = self.transform.forward(anchor);
        if self.text_index.is_none() {
            // For new text, keep the first line's center at the pointer even
            // if the font size changes while typing.
            point.y -= (self.width * 6. + 12.) * TEXT_LINE_HEIGHT / 2.;
        }
        point
    }

    fn shaped_text_width(&self, text: &str, font_size: Pixels) -> Pixels {
        text.split('\n')
            .filter(|line| !line.is_empty())
            .map(|line| self.shaped_line_width(line, font_size))
            .fold(px(0.), Pixels::max)
    }

    fn shaped_line_width(&self, text: &str, font_size: Pixels) -> Pixels {
        self.text_system
            .layout_line(
                text,
                font_size,
                &[TextRun {
                    len: text.len(),
                    font: gpui_kit::font(annotation_font_family()),
                    ..Default::default()
                }],
                None,
            )
            .width
    }

    fn inline_text_size(&self, text: &str, width: f32) -> gpui_kit::Size<Pixels> {
        let font = width * 6. + 12.;
        size(
            self.shaped_text_width(text, px(font)).max(px(1.)) + px(2.),
            px(font * TEXT_LINE_HEIGHT * text.split('\n').count() as f32),
        )
    }

    fn set_object_size(&mut self, index: usize, width: f32) {
        let annotation = &self.doc.objects[index];
        if annotation.tool == Tool::Text && annotation.points.len() >= 2 {
            let size = self.inline_text_size(&annotation.text, width);
            let from = annotation.points[0];
            self.doc.objects[index].points[1] = ImagePoint::new(
                from.x + f32::from(size.width),
                from.y + f32::from(size.height),
            );
        }
        self.doc.objects[index].width = width;
    }

    fn inline_text_position(&self, anchor: ImagePoint, size: gpui_kit::Size<Pixels>) -> ImagePoint {
        let mut p = self.text_top_left(anchor);
        if self.text_index.is_none() {
            p.x = p.x.clamp(
                0.,
                (self.rendered.width() as f32 - f32::from(size.width)).max(0.),
            );
            p.y = p.y.clamp(
                0.,
                (self.rendered.height() as f32 - f32::from(size.height)).max(0.),
            );
        }
        p
    }

    fn apply_watermark_style(&mut self, cx: &mut Context<Self>) {
        if let Some(index) = self.selected_watermark() {
            self.doc.checkpoint();
            self.doc.objects[index].watermark = self.watermark.clone();
            self.refresh(cx);
        }
        cx.notify();
    }

    fn commit_text(&mut self, cx: &mut Context<Self>) {
        let Some(anchor) = self.text_anchor.take() else {
            return;
        };
        let text = self.text.read(cx).value().to_string();
        let p = if self.text_index.is_some() {
            anchor
        } else {
            self.transform.inverse(
                self.inline_text_position(anchor, self.inline_text_size(&text, self.width)),
            )
        };
        let index = self.text_index.take();
        self.commit_text_at(p, index, self.text_tool, text, cx);
    }

    fn commit_text_at(
        &mut self,
        p: ImagePoint,
        index: Option<usize>,
        tool: Tool,
        text: String,
        cx: &mut Context<Self>,
    ) {
        if !text.trim().is_empty() {
            let font = self.width * 6. + 12.;
            let size = if tool == Tool::Text {
                self.inline_text_size(&text, self.width)
            } else {
                size(px(text_width(&text, font)), px(font * 1.3))
            };
            let a = Annotation {
                tool,
                points: vec![
                    p,
                    ImagePoint::new(p.x + f32::from(size.width), p.y + f32::from(size.height)),
                ],
                color: self.color,
                width: self.width,
                text,
                arrow_style: ArrowStyle::default(),
                watermark: if tool == Tool::Watermark {
                    self.watermark.clone()
                } else {
                    Default::default()
                },
            };
            self.pending_annotations
                .push((a.clone(), self.generation + 1));
            if let Some(i) = index.filter(|i| *i < self.doc.objects.len()) {
                self.doc.checkpoint();
                self.doc.objects[i] = a;
                self.selected = Some(i);
            } else {
                self.doc.add(a);
                self.selected = Some(self.doc.objects.len() - 1);
            }
            self.refresh(cx);
        } else if let Some(i) = index.filter(|i| *i < self.doc.objects.len()) {
            self.doc.checkpoint();
            self.doc.objects.remove(i);
            self.selected = None;
            self.refresh(cx);
        }
        cx.notify();
    }
    fn resize_selected(&mut self, delta: f32, cx: &mut Context<Self>) {
        if !delta.is_finite() || delta.abs() < 0.01 {
            return;
        }
        if let Some(i) = self.selected.filter(|i| *i < self.doc.objects.len()) {
            let now = std::time::Instant::now();
            if self
                .last_wheel
                .is_none_or(|last| now.duration_since(last).as_millis() > 250)
            {
                self.doc.checkpoint();
            }
            self.last_wheel = Some(now);
            let width = (self.doc.objects[i].width
                + delta.signum()
                    * if self.doc.objects[i].tool.is_typographic() {
                        1. / 6.
                    } else {
                        1.
                    })
            .clamp(
                if self.doc.objects[i].tool.is_typographic() {
                    1. / 6.
                } else {
                    0.5
                },
                if self.doc.objects[i].tool.is_typographic() {
                    (512. - 12.) / 6.
                } else {
                    128.
                },
            );
            self.set_object_size(i, width);
            self.width = width;
            self.pending_annotations.clear();
            self.refresh(cx);
        } else if self.tool != Tool::Select {
            self.width = (self.width
                + delta.signum()
                    * if self.tool.is_typographic() {
                        1. / 6.
                    } else {
                        1.
                    })
            .clamp(
                if self.tool.is_typographic() {
                    1. / 6.
                } else {
                    0.5
                },
                if self.tool.is_typographic() {
                    (512. - 12.) / 6.
                } else {
                    128.
                },
            );
            cx.notify();
        }
        self.remember_fields(cx, 1);
    }
    fn over_geometry_handle(&self) -> bool {
        self.geometry_drag.is_some()
            || self
                .pointer
                .is_some_and(|p| self.geometry_handle_at(p + self.origin).is_some())
    }
    fn cursor_indicator(&self) -> Option<AnyElement> {
        let p = self.pointer?;
        if self.text_anchor.is_some()
            || (self.tool == Tool::Select || self.tool.is_text())
            || self.ocr.is_some()
            || self.over_geometry_handle()
        {
            return None;
        }
        let radius = (self.width * 2. + 4.) * self.scale;
        let base = div().absolute().text_color(rgb(0x1688ff));
        Some(
            if matches!(self.tool, Tool::Mosaic | Tool::Blur | Tool::Eraser) {
                let radius = radius.max(4.);
                base.left(p.x - px(radius))
                    .top(p.y - px(radius))
                    .size(px(radius * 2.))
                    .border_1()
                    .border_color(rgb(0xffffff))
                    .bg(rgba(0x1688ff15))
                    .rounded_full()
                    .child(
                        div()
                            .size_full()
                            .rounded_full()
                            .border_1()
                            .border_color(rgb(0x15212d))
                            .when(self.tool == Tool::Mosaic, |d| {
                                d.child(tool_icon(Tool::Mosaic).size(px(14.)))
                            })
                            .when(self.tool == Tool::Eraser, |d| {
                                d.child(tool_icon(Tool::Eraser).size(px(14.)))
                            }),
                    )
                    .into_any_element()
            } else {
                base.left(p.x + px(5.))
                    .top(p.y + px(5.))
                    .size(px(20.))
                    .bg(rgba(0xffffffb0))
                    .rounded_sm()
                    .child(tool_icon(self.tool).size(px(18.)))
                    .into_any_element()
            },
        )
    }
    fn option_tool(&self) -> Tool {
        self.selected
            .and_then(|i| self.doc.objects.get(i))
            .map_or(self.tool, |a| a.tool)
    }
    fn clear_ocr(&mut self) {
        self.cancel.cancel();
        self.ocr = None;
        self.ocr_scanning = false;
        self.ocr_text = SharedString::default();
        self.ocr_loaded = None;
        self.ocr_copied = None;
        self.ocr_resize = None;
        self.ocr_request = self.ocr_request.wrapping_add(1);
    }
    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.generation += 1;
        if self.rendering {
            self.dirty = true;
            return;
        }
        self.rendering = true;
        let generation = self.generation;
        let source = self.doc.original.clone();
        let mut doc = self.doc.render_snapshot();
        if let Some(i) = self.text_index.filter(|i| *i < doc.objects.len()) {
            doc.objects.remove(i);
        }
        let transform = self.transform;
        let render = cx.background_executor().spawn(async move {
            render_document(doc, transform).map(|(doc, image)| {
                let texture = app::texture(&image);
                (doc, image, texture)
            })
        });
        cx.spawn(async move |this, cx| {
            let result = render.await;
            let _ = this.update(cx, |v, cx| {
                v.rendering = false;
                if Arc::ptr_eq(&v.doc.original, &source) && generation == v.generation {
                    match result {
                        Ok((doc, image, texture)) => {
                            v.doc.font = doc.font;
                            let old = std::mem::replace(&mut v.texture, texture);
                            app::retire_texture(v.texture_window, old, cx);
                            v.pending_annotations
                                .retain(|(_, revision)| *revision > generation);
                            v.rendered = image;
                        }
                        Err(e) => v.message = e.to_string(),
                    }
                }
                if v.dirty {
                    v.dirty = false;
                    v.refresh(cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    fn export_action(&self, action: u8) -> u8 {
        if action == 2 && matches!(self.host, EditorHost::Pin(_)) {
            4
        } else {
            action
        }
    }
    pub fn export(&mut self, action: u8, cx: &mut Context<Self>) {
        let action = self.export_action(action);
        self.commit_text(cx);
        self.finish_path(cx);
        let doc = if action == 3 || action == 4 {
            self.doc.clone()
        } else {
            self.doc.render_snapshot()
        };
        let transform = self.transform;
        let host = self.host;
        let placement = self.pin_placement();
        let cancel = self.session_cancel.clone();
        let tx = cx.global::<Runtime>().tx.clone();
        self.message = "正在合成…".into();
        let render = cx
            .background_executor()
            .spawn(async move { render_document(doc, transform) });
        cx.spawn(async move |this, cx| {
            let result = render.await;
            if cancel.cancelled() {
                return;
            }
            let (doc, image) = match result {
                Ok(value) => value,
                Err(e) => {
                    let _ = this.update(cx, |v, cx| {
                        v.message = e.to_string();
                        cx.notify();
                    });
                    return;
                }
            };
            match action {
                0 => {
                    let result =
                        smol::unblock(move || snip_platform::NativeClipboard.write_image(&image))
                            .await;
                    if cancel.cancelled() {
                        return;
                    }
                    let _ = this.update(cx, |v, cx| {
                        v.copied(result.map_err(|e| format!("复制失败: {e}")), cx);
                    });
                }
                1 => cx.update(|cx| app::save_image(image, cx)),
                2 => {
                    let prepared = cx
                        .background_executor()
                        .spawn(async move { app::PreparedImage::new(image) })
                        .await;
                    if cancel.cancelled() {
                        return;
                    }
                    if matches!(host, EditorHost::Capture) {
                        cx.update(app::close_overlays);
                    }
                    let _ = tx.send(Event::Pin(prepared, placement)).await;
                }
                _ => match host {
                    EditorHost::Pin(id) => {
                        let _ = tx.send(Event::ApplyPin(id, doc, image, cancel)).await;
                        if action == 4 {
                            let _ = tx.send(Event::RevealPin(id)).await;
                        }
                    }
                    EditorHost::Capture => {}
                },
            }
        })
        .detach();
        cx.notify();
    }
    fn copied(&mut self, result: Result<(), String>, cx: &mut Context<Self>) {
        if result.is_ok() && matches!(self.host, EditorHost::Capture) {
            app::close_overlays(cx);
        } else {
            self.toast_last.clear();
            self.message = result
                .err()
                .unwrap_or_else(|| "已复制图片，可按 F3 贴图".into());
            cx.notify();
        }
    }
    fn pin_placement(&self) -> Option<Bounds<Pixels>> {
        matches!(self.host, EditorHost::Capture)
            .then(|| Bounds::new(self.desktop_origin + self.origin, self.view_size))
    }
    fn cancel(&self, cx: &mut App) {
        self.cancel.cancel();
        self.session_cancel.cancel();
        match self.host {
            EditorHost::Capture => app::close_overlays(cx),
            EditorHost::Pin(id) => app::send(cx, Event::ClosePinEditor(id)),
        }
    }
    pub(crate) fn recognize(&mut self, cx: &mut Context<Self>) {
        self.commit_text(cx);
        let Some((request, cancel)) = self.begin_recognition() else {
            return;
        };
        let document = self.doc.render_snapshot();
        let transform = self.transform;
        let generation = self.generation;
        let modes = &cx.global::<Runtime>().config.ocr;
        let profile = &modes.profiles[effective_ocr_mode(modes, cx)];
        #[cfg(target_os = "windows")]
        let options = profile.rapid.clone();
        #[cfg(target_os = "macos")]
        let options = {
            let mut options = profile.vision.clone();
            if !matches!(
                self.ocr_language,
                OcrLanguage::Auto | OcrLanguage::PlainText
            ) {
                options.correction = false;
                options.auto_language = false;
            }
            options
        };
        self.message.clear();
        cx.spawn(async move |this, cx| {
            let result =
                smol::unblock(move || -> anyhow::Result<crate::ocr_worker::Recognition> {
                    if cancel.cancelled() {
                        anyhow::bail!("识别已取消");
                    }
                    let image = if document.objects.is_empty()
                        && transform.quarter_turns.is_multiple_of(4)
                        && !transform.flip_x
                        && !transform.flip_y
                    {
                        document.original.clone()
                    } else {
                        render_document(document, transform)?.1
                    };
                    crate::ocr_worker::recognize(
                        &std::env::current_exe()?,
                        &image,
                        &options,
                        &cancel,
                    )
                })
                .await;
            let _ = this.update(cx, |v, cx| {
                v.finish_recognition(request, generation, result, cx)
            });
        })
        .detach();
        cx.notify();
    }
    pub(crate) fn begin_recognition(&mut self) -> Option<(u64, Cancellation)> {
        if self.ocr_scanning {
            return None;
        }
        self.clear_ocr();
        self.ocr_scanning = true;
        self.cancel = Cancellation::default();
        Some((self.ocr_request, self.cancel.clone()))
    }

    fn finish_recognition(
        &mut self,
        request: u64,
        generation: u64,
        result: anyhow::Result<crate::ocr_worker::Recognition>,
        cx: &mut Context<Self>,
    ) {
        if self.ocr_request != request {
            return;
        }
        self.ocr_scanning = false;
        if self.generation == generation {
            match result {
                Ok(crate::ocr_worker::Recognition { result, notice }) => {
                    tracing::debug!(lines = result.lines.len(), "OCR finished");
                    self.ocr_text = result.text().into();
                    self.ocr = Some(Arc::new(result));
                    self.tool = Tool::Select;
                    self.selected = None;
                    if let Some(notice) = notice {
                        self.toast_last.clear();
                        self.message = notice.into();
                    }
                }
                Err(error) => self.message = format!("识别失败：{error}"),
            }
        }
        cx.notify();
    }
    #[cfg(debug_assertions)]
    pub(crate) fn fixture_ocr_result(&mut self, cx: &mut Context<Self>) {
        self.fixture_ocr_text("Capture ideas. Keep your flow.\n本周待办\n完善截图与贴图交互\n自由框选 / 独立贴图 / 原位标注\n本地处理，专注当下。", cx);
    }
    #[cfg(debug_assertions)]
    pub(crate) fn fixture_ocr_text(&mut self, text: &'static str, cx: &mut Context<Self>) {
        self.clear_ocr();
        self.ocr = Some(Arc::new(OcrResult::default()));
        self.ocr_text = text.into();
        self.tool = Tool::Select;
        self.selected = None;
        cx.notify();
    }
    fn ocr_focused(&self, w: &Window, cx: &App) -> bool {
        self.ocr.is_some() && self.ocr_field.read(cx).focus_handle(cx).is_focused(w)
    }
    fn current_ocr_text(&self, cx: &App) -> SharedString {
        if self.ocr_loaded == Some(self.ocr_request) {
            self.ocr_field.read(cx).value()
        } else {
            self.ocr_text.clone()
        }
    }
    fn ocr_has_uncopied_edits(&self, cx: &App) -> bool {
        let edited = self.current_ocr_text(cx);
        self.ocr.is_some() && edited != self.ocr_text && self.ocr_copied.as_ref() != Some(&edited)
    }
    fn request_recognition(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.ocr_scanning {
            self.clear_ocr();
            self.toast_last.clear();
            self.message = "已取消识别，可再次点击识别".into();
            cx.notify();
            return;
        }
        if self.ocr_confirming {
            return;
        }
        if !self.ocr_has_uncopied_edits(cx) {
            self.recognize(cx);
            return;
        }
        self.ocr_confirming = true;
        let request = self.ocr_request;
        let answer = w.prompt(
            PromptLevel::Warning,
            "重新识别并替换文字？",
            Some("当前结果有未复制的修改。重新识别会替换这个文本框。"),
            &[
                PromptButton::ok("重新识别"),
                PromptButton::cancel("继续编辑"),
            ],
            cx,
        );
        cx.spawn(async move |editor, cx| {
            let confirmed = answer.await.ok() == Some(0);
            let _ = editor.update(cx, |view, cx| {
                view.ocr_confirming = false;
                if confirmed && view.ocr_request == request {
                    view.recognize(cx);
                }
            });
        })
        .detach();
    }
    fn copy_ocr(&mut self, table: bool, cx: &mut Context<Self>) {
        let Some(result) = &self.ocr else {
            return;
        };
        let text = if table {
            result.tsv().into()
        } else {
            self.current_ocr_text(cx)
        };
        if !text.trim().is_empty() {
            self.toast_last.clear();
            cx.write_to_clipboard(ClipboardItem::new_string(text.to_string()));
            if !table {
                self.ocr_copied = Some(text);
            }
            self.message = "文字已复制".into();
            cx.notify();
        }
    }
    fn set_ocr_language(&mut self, language: OcrLanguage, cx: &mut Context<Self>) {
        self.ocr_language = language;
        cx.global_mut::<PreferencesStore>()
            .modify(|p| p.ocr_language = language);
        let syntax = ocr_text::syntax(language, &self.current_ocr_text(cx));
        self.ocr_field
            .update(cx, |field, cx| field.set_highlighter(syntax, cx));
        cx.notify();
    }
    fn toggle_ocr_line_numbers(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let enabled = !self.ocr_line_numbers;
        self.ocr_line_numbers = enabled;
        cx.global_mut::<PreferencesStore>()
            .modify(|p| p.ocr_line_numbers = enabled);
        self.ocr_field
            .update(cx, |field, cx| field.set_line_number(enabled, w, cx));
        cx.notify();
    }
    fn toggle_ocr_wrap(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.ocr_wrap = !self.ocr_wrap;
        cx.global_mut::<PreferencesStore>()
            .modify(|p| p.ocr_wrap = self.ocr_wrap);
        self.ocr_field
            .update(cx, |field, cx| field.set_soft_wrap(self.ocr_wrap, w, cx));
        cx.notify();
    }

    fn format_ocr(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let text = self.current_ocr_text(cx);
        let syntax = ocr_text::syntax(self.ocr_language, &text);
        if self.ocr.is_none() || syntax == "plaintext" || text.trim().is_empty() {
            return;
        }
        if syntax == "json" {
            self.apply_ocr_format(ocr_text::format_json(&text), &text, w, cx);
            return;
        }
        let window = w.window_handle();
        let request = self.ocr_request;
        let language = self.ocr_language;
        let input = text.clone();
        let task = cx
            .background_executor()
            .spawn(async move { ocr_text::format(&input, syntax) });
        cx.spawn(async move |editor, cx| {
            let result = task.await;
            let _ = window.update(cx, |_, w, cx| {
                let _ = editor.update(cx, |v, cx| {
                    if v.ocr_request == request
                        && v.ocr_language == language
                        && v.current_ocr_text(cx) == text
                    {
                        v.apply_ocr_format(result, &text, w, cx);
                    }
                });
            });
        })
        .detach();
    }

    fn apply_ocr_format(
        &mut self,
        result: Result<String, ocr_text::FormatError>,
        text: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match result {
            Ok(formatted) if formatted != text => {
                self.ocr_field
                    .update(cx, |field, cx| field.replace_all(formatted, w, cx));
                self.message.clear();
            }
            Ok(_) => self.message = "已按所选语言排版".into(),
            Err(error) => self.message = error.to_string(),
        }
        self.toast_last.clear();
        cx.notify();
    }

    fn down(&mut self, e: &MouseDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(w, cx);
        let p = self.image_point(e.position);
        if !Rect::new(
            0.,
            0.,
            self.doc.original.width() as f32,
            self.doc.original.height() as f32,
        )
        .contains(p)
        {
            return;
        }
        if self.ocr.is_some() || self.ocr_scanning {
            return;
        }
        if self.text_anchor.is_some() {
            self.commit_text(cx);
        }
        self.last_wheel = None;
        self.geometry_drag = None;
        self.last = None;
        self.moving_annotation = false;
        if let Some(handle) = self.geometry_handle_at(e.position)
            && let Some(object) = self.selected.and_then(|index| self.doc.objects.get(index))
        {
            self.geometry_drag = Some(GeometryDrag {
                handle,
                start: p,
                bounds: object.bounds(),
                points: object.points.clone(),
                checkpointed: false,
            });
            return;
        }
        match self.tool {
            Tool::Select => {
                self.selected = self.doc.hit(p);
                if let Some(i) = self.selected {
                    self.width = self.doc.objects[i].width;
                    self.color = self.doc.objects[i].color;
                    self.arrow_style = self.doc.objects[i].arrow_style;
                    self.color_picker.update(cx, |picker, cx| {
                        picker.set_value(rgba(u32::from_be_bytes(self.color)), w, cx)
                    });
                    if self.doc.objects[i].tool == Tool::Watermark {
                        self.select_watermark(i, w, cx);
                    } else if e.click_count == 2 && self.doc.objects[i].tool.is_text() {
                        self.begin_text(p, Some(i), w, cx);
                        return;
                    }
                }
                self.sync_size(w, cx);
                if self.selected.is_some() {
                    self.last = Some(p);
                }
            }
            Tool::Eraser => {
                self.selected = None;
                self.doc.remove_at_radius(p, self.width * 2. + 4.);
                self.refresh(cx);
            }
            Tool::Text => {
                let index = self
                    .doc
                    .hit(p)
                    .filter(|i| self.doc.objects[*i].tool == self.tool);
                self.begin_text(p, index, w, cx);
            }
            Tool::Watermark => {
                if let Some(index) = self
                    .doc
                    .hit(p)
                    .filter(|&i| self.doc.objects[i].tool == Tool::Watermark)
                {
                    self.select_watermark(index, w, cx);
                } else {
                    self.place_watermark(p, cx);
                }
            }
            Tool::Mosaic | Tool::Blur => {
                self.paint_filter(p, true, cx);
            }
            Tool::Polyline => {
                if e.click_count == 2 {
                    self.finish_path(cx);
                } else if let Some(draft) = &mut self.draft {
                    if draft.points.len() < 8192
                        && draft
                            .points
                            .last()
                            .is_none_or(|last| (p.x - last.x).hypot(p.y - last.y) >= 1.)
                    {
                        draft.points.push(p);
                    }
                } else {
                    self.selected = None;
                    self.draft = Some(Annotation {
                        tool: self.tool,
                        points: vec![p, p],
                        color: self.color,
                        width: self.width,
                        text: String::new(),
                        arrow_style: self.arrow_style,
                        watermark: Default::default(),
                    });
                }
            }
            Tool::Number => {
                let number = self.next_number;
                self.next_number = number.saturating_add(1);
                self.remember(cx);
                self.add_selected(
                    Annotation {
                        tool: Tool::Number,
                        points: vec![p],
                        color: self.color,
                        width: self.width,
                        text: number.to_string(),
                        arrow_style: ArrowStyle::default(),
                        watermark: Default::default(),
                    },
                    cx,
                );
            }
            _ => {
                self.selected = None;
                self.draft = Some(Annotation {
                    tool: self.tool,
                    points: vec![p, p],
                    color: self.color,
                    width: self.width,
                    text: String::new(),
                    arrow_style: self.arrow_style,
                    watermark: Default::default(),
                })
            }
        }
        cx.notify();
    }
    fn moving(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) {
        let local = e.position - self.origin;
        self.pointer = if local.x >= px(0.)
            && local.y >= px(0.)
            && local.x < self.view_size.width
            && local.y < self.view_size.height
        {
            Some(local)
        } else {
            None
        };
        let p = self.image_point(e.position);
        if self.ocr.is_some() || self.ocr_scanning {
            return;
        }
        cx.notify();
        if self.geometry_drag.is_some() {
            if e.dragging() {
                self.resize_geometry(p, cx);
            } else {
                self.geometry_drag = None;
            }
            return;
        }
        if let Some(draft) = &mut self.draft
            && draft.tool == Tool::Polyline
        {
            if let Some(last) = draft.points.last_mut() {
                *last = p;
            }
            cx.notify();
            return;
        }
        if e.dragging() && matches!(self.tool, Tool::Mosaic | Tool::Blur) {
            if self
                .last
                .is_none_or(|last| (p.x - last.x).hypot(p.y - last.y) >= (self.width * 1.5).max(2.))
            {
                self.paint_filter(p, false, cx);
            }
            return;
        }
        if !e.dragging() {
            self.last = None;
            return;
        }
        if let Some(draft) = &mut self.draft {
            if matches!(draft.tool, Tool::Pen | Tool::Highlight | Tool::Curve) {
                draft.points.push(p);
            } else {
                draft.points[1] = p;
            }
            cx.notify();
        }
        if let (Some(i), Some(last)) = (self.selected, self.last)
            && i < self.doc.objects.len()
            && p != last
        {
            if !self.moving_annotation {
                self.doc.checkpoint();
                self.moving_annotation = true;
            }
            self.doc.objects[i].translate(p.x - last.x, p.y - last.y);
            self.last = Some(p);
            self.refresh(cx);
        }
    }
    fn pointer_up(&mut self, e: &MouseUpEvent, cx: &mut Context<Self>) {
        if self.ocr_resize.take().is_some() {
            return;
        }
        self.last = None;
        self.moving_annotation = false;
        if self.geometry_drag.is_some() {
            self.resize_geometry(self.image_point(e.position), cx);
            self.geometry_drag = None;
            cx.notify();
        }
        if self
            .draft
            .as_ref()
            .is_some_and(|a| a.tool == Tool::Polyline)
        {
            return;
        }
        if let Some(draft) = self.draft.take() {
            self.add_selected(draft, cx);
            cx.notify();
        }
    }
    fn tools_width(&self) -> f32 {
        let base = if self.toolbar_rows[0] > 0. {
            self.toolbar_rows[0]
        } else {
            650.
        };
        let options = if self.tool != Tool::Select || self.selected.is_some() {
            self.toolbar_rows[1]
        } else {
            0.
        };
        base.max(options) + 10.
    }
    fn ocr_width(&self) -> Pixels {
        if self.ocr_size.width > px(0.) {
            self.ocr_size.width
        } else {
            px(self.tools_width())
        }
    }
    pub fn has_ocr_result(&self) -> bool {
        self.ocr.is_some()
    }
    pub fn keeps_toolbar_on_blur(&self) -> bool {
        self.has_ocr_result() || self.ocr_scanning || self.choosing_watermark_image
    }
    fn toolbar_width(&self) -> f32 {
        if self.ocr.is_some() {
            self.tools_width().max(f32::from(self.ocr_width()))
        } else {
            self.tools_width()
        }
    }
    fn host_height(&self, cx: &App) -> f32 {
        self.toolbar_height()
            + if self.toast_visible { 34. } else { 0. }
            + if self.popup_open || self.color_picker.read(cx).is_open() {
                420.
            } else {
                0.
            }
    }
    fn toolbar_panel_height(&self) -> f32 {
        let has_options =
            self.ocr.is_none() && (self.tool != Tool::Select || self.selected.is_some());
        let measured = self.toolbar_panel_heights[usize::from(has_options)];
        if measured > 0. {
            measured
        } else if has_options {
            74.
        } else {
            36.
        }
    }
    fn toolbar_height(&self) -> f32 {
        self.toolbar_panel_height()
            + self
                .ocr
                .as_ref()
                .map_or(0., |_| 4. + f32::from(self.ocr_size.height))
    }
    fn place_tools(&self, image: Rect, screen: Rect) -> Rect {
        let mut bounds = snip_core::geometry::place_toolbar(
            image,
            screen,
            self.toolbar_width(),
            self.toolbar_height(),
        );
        if let Some(origin) = self.toolbar_origin {
            bounds.x = origin.x.clamp(
                screen.x + 8.,
                (screen.right() - bounds.width - 8.).max(screen.x + 8.),
            );
            bounds.y = origin.y.clamp(
                screen.y + 6.,
                (screen.bottom() - bounds.height - 6.).max(screen.y + 6.),
            );
        }
        bounds
    }

    fn toolbar_cursor(&self, position: Point<Pixels>, window: &Window) -> Point<Pixels> {
        if matches!(self.host, EditorHost::Pin(_)) {
            position + window.bounds().origin
        } else {
            position
        }
    }

    fn toolbar(
        &mut self,
        floating: Option<Rect>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let ox = f32::from(self.origin.x);
        let oy = f32::from(self.origin.y);
        let placement = floating.unwrap_or_else(|| {
            self.place_tools(
                Rect::new(
                    ox,
                    oy,
                    self.view_size.width.into(),
                    self.view_size.height.into(),
                ),
                Rect::new(
                    0.,
                    0.,
                    w.viewport_size().width.into(),
                    w.viewport_size().height.into(),
                ),
            )
        });
        let grip_origin = ImagePoint::new(placement.x, placement.y);
        let row_measure = |index: usize| {
            let weak = cx.entity().downgrade();
            move |bounds: Vec<Bounds<Pixels>>, _: &mut Window, cx: &mut App| {
                let left = bounds
                    .iter()
                    .map(|b| f32::from(b.origin.x))
                    .fold(f32::INFINITY, f32::min);
                let right = bounds
                    .iter()
                    .map(|b| f32::from(b.origin.x + b.size.width))
                    .fold(f32::NEG_INFINITY, f32::max);
                let width = (right - left).ceil();
                if width.is_finite()
                    && width > 0.
                    && weak
                        .upgrade()
                        .is_some_and(|v| (v.read(cx).toolbar_rows[index] - width).abs() > 1.)
                {
                    let weak = weak.clone();
                    cx.defer(move |cx| {
                        let _ = weak.update(cx, |v, cx| {
                            if (v.toolbar_rows[index] - width).abs() > 1. {
                                v.toolbar_rows[index] = width;
                                cx.notify();
                            }
                        });
                    });
                }
            }
        };
        let tools = [
            ("选择 / 移动标注", Tool::Select),
            ("矩形", Tool::Rectangle),
            ("椭圆", Tool::Ellipse),
            ("直线", Tool::Line),
            ("箭头", Tool::Arrow),
            ("自由画笔", Tool::Pen),
            ("荧光笔", Tool::Highlight),
            ("文字", Tool::Text),
            ("标号", Tool::Number),
            (
                "模糊 / 马赛克",
                if self.tool == Tool::Mosaic {
                    Tool::Mosaic
                } else {
                    Tool::Blur
                },
            ),
            ("橡皮擦", Tool::Eraser),
            ("图片水印", Tool::Watermark),
        ];
        let mut strip = div()
            .on_children_prepainted(row_measure(0))
            .id("annotation-tools-strip")
            .h_flex()
            .gap(px(1.))
            .w_full()
            .justify_start()
            .flex_nowrap()
            .overflow_x_scroll()
            .child(
                div()
                    .id("annotation-toolbar-grip")
                    .debug_selector(|| "annotation-toolbar-grip".to_string())
                    .flex_shrink_0()
                    .cursor(if self.toolbar_drag.is_some() {
                        CursorStyle::ClosedHand
                    } else {
                        CursorStyle::OpenHand
                    })
                    .capture_any_mouse_down(cx.listener(move |v, e: &MouseDownEvent, w, cx| {
                        if e.button == MouseButton::Left {
                            v.toolbar_drag = Some((v.toolbar_cursor(e.position, w), grip_origin));
                            cx.notify();
                        }
                    }))
                    .on_key_down(cx.listener(move |v, e: &KeyDownEvent, _, cx| {
                        let (dx, dy) = match e.keystroke.key.as_str() {
                            "left" => (-12., 0.),
                            "right" => (12., 0.),
                            "up" => (0., -12.),
                            "down" => (0., 12.),
                            _ => return,
                        };
                        v.toolbar_origin =
                            Some(ImagePoint::new(grip_origin.x + dx, grip_origin.y + dy));
                        cx.stop_propagation();
                        cx.notify();
                    }))
                    .child(
                        Button::new("move-annotation-toolbar")
                            .small()
                            .compact()
                            .w(px(24.))
                            .ghost()
                            .tab_stop(true)
                            .accessibility_label("移动标注工具栏")
                            .tooltip("拖动工具栏，或用方向键移动")
                            .icon(Icon::default().path("icons/grip-vertical.svg")),
                    ),
            );
        if let Some((display, rect)) = self.capture_context.clone() {
            strip = strip.child(capture_mode_button(display, rect));
            strip = strip.child(design::divider(cx));
        }
        let modes = cx
            .try_global::<Runtime>()
            .map(|runtime| runtime.config.ocr.clone())
            .unwrap_or_default();
        let mode = effective_ocr_mode(&modes, cx);
        let follows_default = remembered_ocr_mode(cx).is_none_or(|i| i >= modes.profiles.len());
        let shortcuts = ["1", "2", "3", "4", "5", "6", "7", "8", "9", "B", "E", "W"];
        for (i, (label, tool)) in tools.into_iter().enumerate() {
            let shortcut = shortcuts[i];
            if matches!(
                tool,
                Tool::Rectangle | Tool::Pen | Tool::Blur | Tool::Mosaic
            ) {
                strip = strip.child(design::divider(cx));
            }
            strip = strip.child(
                Button::new(("tool", i))
                    .small()
                    .compact()
                    .w(px(28.))
                    .flex_shrink_0()
                    .ghost()
                    .child(
                        div()
                            .relative()
                            .size(px(23.))
                            .flex()
                            .justify_center()
                            .items_center()
                            .child(tool_icon(tool).size(px(14.)))
                            .child(
                                div()
                                    .absolute()
                                    .bottom_0()
                                    .right_0()
                                    .text_size(px(8.))
                                    .line_height(px(8.))
                                    .text_color(cx.theme().muted_foreground)
                                    .child(shortcut),
                            ),
                    )
                    .accessibility_label(label)
                    .tooltip(if tool == Tool::Number {
                        format!("{label} [{shortcut}] · 下一个 {}", self.next_number)
                    } else if tool == Tool::Text {
                        let submit = if cfg!(target_os = "macos") {
                            "⌘"
                        } else {
                            "Ctrl"
                        };
                        format!("{label} [{shortcut}] · 回车换行，{submit}+Enter 完成")
                    } else if tool == Tool::Watermark {
                        format!("{label} [{shortcut}] · 回车居中放置，或点击图片定位")
                    } else {
                        format!("{label} [{shortcut}]")
                    })
                    .selected(
                        (self.tool == tool
                            || tool == Tool::Rectangle
                                && matches!(
                                    self.tool,
                                    Tool::RoundedRectangle | Tool::Diamond | Tool::Triangle
                                )
                            || tool == Tool::Line && self.tool.is_line())
                            && self.ocr.is_none()
                            && !self.ocr_scanning,
                    )
                    .on_click(cx.listener(move |v, _, w, cx| {
                        let tool = if tool == Tool::Line {
                            v.preferences.line
                        } else {
                            tool
                        };
                        v.choose_tool(tool, w, cx);
                        if let EditorHost::Pin(id) = v.host {
                            app::send(cx, Event::FocusPinCanvas(id));
                        }
                        cx.notify();
                    })),
            );
        }
        let actions = [
            ("撤销", "undo"),
            ("重做", "redo"),
            ("识别文字", "ocr"),
            ("保存图片", "save"),
            ("复制图片", "copy"),
            ("贴到桌面", "pin"),
            ("完成编辑", "done"),
            ("取消编辑", "close"),
        ];
        strip = strip.child(design::divider(cx));
        for (i, (label, name)) in actions.into_iter().enumerate() {
            if name == "done" && matches!(self.host, EditorHost::Capture) {
                continue;
            }
            if name == "ocr" || name == "save" {
                strip = strip.child(design::divider(cx));
            }
            if name == "ocr" {
                let observer = cx.entity().downgrade();
                let profiles = modes.profiles.clone();
                strip = strip.child(
                    Button::new("ocr-mode")
                        .xsmall()
                        .ghost()
                        .flex_shrink_0()
                        .label(profiles[mode].name.clone())
                        .accessibility_label("选择 OCR 模式")
                        .dropdown_menu(move |mut menu, _, _| {
                            for (index, profile) in profiles.iter().enumerate() {
                                menu = menu.item(
                                    PopupMenuItem::new(profile.name.clone())
                                        .checked(index == mode)
                                        .on_click(move |_, _, cx| {
                                            remember_ocr_mode(index, cx);
                                        }),
                                );
                            }
                            menu.separator()
                                .item(
                                    PopupMenuItem::new("跟随设置默认")
                                        .checked(follows_default)
                                        .on_click(|_, _, cx| use_default_ocr_mode(cx)),
                                )
                                .max_h(px(320.))
                                .scrollable(true)
                        })
                        .on_open_change(move |open, _, cx| {
                            let editor = observer.clone();
                            let open = *open;
                            cx.defer(move |cx| {
                                let _ = editor.update(cx, |v, cx| {
                                    v.popup_open = open;
                                    cx.notify();
                                });
                            });
                        }),
                );
            }
            strip = strip.child(
                Button::new(("action", i))
                    .small()
                    .flex_shrink_0()
                    .ghost()
                    .when(
                        name == "copy" && matches!(self.host, EditorHost::Capture),
                        |b| b.primary(),
                    )
                    .icon(action_icon(name))
                    .selected(name == "ocr" && (self.ocr_scanning || self.ocr.is_some()))
                    .accessibility_label(if name == "ocr" && self.ocr_scanning {
                        "取消识别"
                    } else {
                        label
                    })
                    .tooltip(format!(
                        "{} ({})",
                        if name == "ocr" && self.ocr_scanning {
                            "取消识别"
                        } else {
                            label
                        },
                        match name {
                            "undo" => design::shortcut("Z", "⌘Z"),
                            "redo" => design::shortcut("Shift+Z", "⇧⌘Z"),
                            "save" => design::shortcut("S", "⌘S"),
                            "copy" => design::shortcut("C", "⌘C"),
                            "close" => "Esc".into(),
                            "done" => "Space".into(),
                            "ocr" => "O".into(),
                            _ => "P".into(),
                        }
                    ))
                    .on_click(cx.listener(move |v, _, w, cx| {
                        match name {
                            "undo" => {
                                v.selected = None;
                                v.clear_ocr();
                                v.doc.undo();
                                v.refresh(cx);
                            }
                            "redo" => {
                                v.selected = None;
                                v.clear_ocr();
                                v.doc.redo();
                                v.refresh(cx);
                            }
                            "ocr" => v.request_recognition(w, cx),
                            "save" => v.export(1, cx),
                            "copy" => v.export(0, cx),
                            "pin" => v.export(2, cx),
                            "done" => v.export(3, cx),
                            _ => v.cancel(cx),
                        }
                        cx.notify();
                    })),
            );
        }
        let width = placement.width;
        let has_options =
            self.ocr.is_none() && (self.tool != Tool::Select || self.selected.is_some());
        let height = self
            .toolbar_height()
            .min((f32::from(w.viewport_size().height) - 16.).max(1.));
        let global_x = placement.x;
        let global_y = placement.y;
        let mut panel = design::panel(cx)
            .id("floating-annotation-toolbar")
            .debug_selector(|| "annotation-tools-panel".to_string())
            .w(px(self.tools_width()))
            .max_w_full()
            .v_flex()
            .items_start()
            .gap_1()
            .p_1()
            .shadow_sm()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(strip);
        if has_options {
            let mut options = div()
                .on_children_prepainted(row_measure(1))
                .id("annotation-options")
                .h_flex()
                .gap_1()
                .items_center()
                .justify_start()
                .flex_nowrap()
                .when(
                    !self.color_picker.read(cx).is_open() && !self.popup_open,
                    |d| d.overflow_x_scroll(),
                );
            if matches!(self.tool, Tool::Blur | Tool::Mosaic) {
                for (tool, label) in [(Tool::Blur, "高斯模糊"), (Tool::Mosaic, "马赛克")] {
                    options = options.child(
                        Button::new(label)
                            .xsmall()
                            .label(label)
                            .selected(self.tool == tool)
                            .flex_shrink_0()
                            .on_click(cx.listener(move |v, _, w, cx| v.choose_tool(tool, w, cx))),
                    );
                }
            }
            if self.option_tool() == Tool::Watermark {
                use snip_core::annotation::WatermarkDensity;
                for (label, density) in [
                    ("单个", WatermarkDensity::Single),
                    ("疏", WatermarkDensity::Sparse),
                    ("中", WatermarkDensity::Medium),
                    ("密", WatermarkDensity::Dense),
                ] {
                    options = options.child(
                        Button::new(("watermark-density", density as usize))
                            .xsmall()
                            .label(label)
                            .selected(self.watermark.density == density)
                            .tooltip(format!("水印密度 · {label}"))
                            .on_click(cx.listener(move |v, _, _, cx| {
                                v.watermark.density = density;
                                v.apply_watermark_style(cx);
                            })),
                    );
                }
                options = options.when(self.watermark.image.is_none(), |options| {
                    options.child(
                        Button::new("watermark-bold")
                            .xsmall()
                            .label("加粗")
                            .selected(self.watermark.bold)
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.watermark.bold = !v.watermark.bold;
                                v.apply_watermark_style(cx);
                            })),
                    )
                });
            }
            if self.tool == Tool::Number {
                options = options
                    .child(
                        Button::new("number-minus")
                            .xsmall()
                            .flex_shrink_0()
                            .label("−")
                            .accessibility_label("减小下一个序号")
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.next_number = v.next_number.saturating_sub(1).max(1);
                                v.remember(cx);
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .text_xs()
                            .child(format!("下一个 {}", self.next_number)),
                    )
                    .child(
                        Button::new("number-plus")
                            .xsmall()
                            .flex_shrink_0()
                            .label("+")
                            .accessibility_label("增大下一个序号")
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.next_number = v.next_number.saturating_add(1);
                                v.remember(cx);
                                cx.notify();
                            })),
                    );
            }
            options = options.when(
                self.option_tool() != Tool::Watermark || self.watermark.image.is_none(),
                |options| {
                    options.child(
                        ColorPicker::new(&self.color_picker)
                            .small()
                            .accessibility_label("标注颜色"),
                    )
                },
            );
            options = options
                .child(
                    Button::new("size-minus")
                        .xsmall()
                        .flex_shrink_0()
                        .label("−")
                        .on_click(cx.listener(|v, _, w, cx| {
                            v.set_size(v.display_size() - 1., cx);
                            v.sync_size(w, cx);
                        })),
                )
                .child(
                    div().w(px(64.)).child(
                        Input::new(&self.size_input)
                            .xsmall()
                            .flex_shrink_0()
                            .aria_label("字体大小 / 线宽像素"),
                    ),
                )
                .child(
                    Button::new("size-plus")
                        .xsmall()
                        .flex_shrink_0()
                        .label("+")
                        .on_click(cx.listener(|v, _, w, cx| {
                            v.set_size(v.display_size() + 1., cx);
                            v.sync_size(w, cx);
                        })),
                )
                .on_scroll_wheel(cx.listener(|v, e: &ScrollWheelEvent, w, cx| {
                    v.set_size(
                        v.display_size() + f32::from(e.delta.pixel_delta(px(20.)).y).signum(),
                        cx,
                    );
                    v.sync_size(w, cx);
                    cx.stop_propagation();
                }));
            if self.option_tool() == Tool::Watermark {
                options = options
                    .child(
                        Button::new("watermark-image")
                            .xsmall()
                            .flex_shrink_0()
                            .icon(Icon::default().path("icons/image.svg"))
                            .tooltip("导入或替换水印图片")
                            .accessibility_label("导入或替换水印图片")
                            .selected(self.watermark.image.is_some())
                            .disabled(self.choosing_watermark_image)
                            .on_click(cx.listener(|v, _, w, cx| v.choose_watermark_image(w, cx))),
                    )
                    .child(
                        div().w(px(165.)).flex_shrink_0().child(
                            Input::new(&self.watermark_input)
                                .xsmall()
                                .aria_label("水印内容"),
                        ),
                    )
                    .child(
                        div()
                            .h_flex()
                            .items_center()
                            .gap_1()
                            .flex_shrink_0()
                            .child(
                                Slider::new(&self.watermark_angle)
                                    .w(px(90.))
                                    .accessibility_label("水印角度"),
                            )
                            .child(
                                div()
                                    .w(px(37.))
                                    .text_xs()
                                    .text_right()
                                    .child(format!("{}°", self.watermark.angle)),
                            ),
                    );
            }
            if self.tool.is_shape() || self.tool.is_line() {
                let variants = if self.tool.is_shape() {
                    vec![
                        ("矩形", Tool::Rectangle),
                        ("圆角", Tool::RoundedRectangle),
                        ("椭圆", Tool::Ellipse),
                        ("菱形", Tool::Diamond),
                        ("三角", Tool::Triangle),
                    ]
                } else {
                    vec![
                        ("直线", Tool::Line),
                        ("折线", Tool::Polyline),
                        ("曲线", Tool::Curve),
                    ]
                };
                for (i, (label, tool)) in variants.into_iter().enumerate() {
                    options = options.child(
                        Button::new(("variant", i))
                            .xsmall()
                            .flex_shrink_0()
                            .icon(tool_icon(tool))
                            .tooltip(label)
                            .accessibility_label(label)
                            .selected(self.tool == tool)
                            .on_click(cx.listener(move |v, _, w, cx| v.choose_tool(tool, w, cx))),
                    );
                }
            }
            if self.option_tool() == Tool::Arrow {
                options = options.child(arrow_style_button(
                    self.arrow_style,
                    cx.entity().downgrade(),
                    cx,
                ));
            }
            panel = panel.child(options);
        }
        let result_height = if matches!(self.host, EditorHost::Capture) {
            self.ocr_size
                .height
                .min(px((height - self.toolbar_panel_height() - 4.).max(32.)))
        } else {
            self.ocr_size.height
        };
        let toast = self.toast_visible.then(|| {
            design::panel(cx)
                .absolute()
                .right_0()
                .top(px(
                    if matches!(self.host, EditorHost::Capture)
                        && global_y + height + 36. > f32::from(w.viewport_size().height)
                    {
                        -33.
                    } else {
                        self.toolbar_height().min(height) + 4.
                    },
                ))
                .max_w_full()
                .px_2()
                .py_1()
                .shadow_sm()
                .child(design::detail(cx).child(self.message.clone()))
        });
        let editor = cx.entity().downgrade();
        div()
            .on_children_prepainted(move |children, _, cx| {
                let Some(panel) = children.first() else {
                    return;
                };
                let height = f32::from(panel.size.height).ceil();
                let index = usize::from(has_options);
                if height > 0.
                    && editor
                        .upgrade()
                        .is_some_and(|v| v.read(cx).toolbar_panel_heights[index] != height)
                {
                    let editor = editor.clone();
                    cx.defer(move |cx| {
                        let _ = editor.update(cx, |v, cx| {
                            if v.toolbar_panel_heights[index] != height {
                                v.toolbar_panel_heights[index] = height;
                                cx.notify();
                            }
                        });
                    });
                }
            })
            .id("annotation-anchor")
            .when(matches!(self.host, EditorHost::Capture), |d| {
                d.absolute()
                    .left(px(global_x - ox))
                    .top(px(global_y - oy))
                    .w(px(width))
            })
            .when(matches!(self.host, EditorHost::Pin(_)), |d| {
                d.w_full().relative()
            })
            .v_flex()
            .gap_1()
            .items_end()
            .child(panel)
            .when(self.ocr.is_some(), |d| {
                d.child(self.ocr_panel(result_height, w, cx))
            })
            .when(
                self.ocr_resize.is_some() || self.toolbar_drag.is_some(),
                |d| {
                    let moving = cx.entity().downgrade();
                    let ending = moving.clone();
                    d.child(
                        canvas(
                            |_, _, _| (),
                            move |_, _, window, _| {
                                let moving = moving.clone();
                                window.on_mouse_event(move |e: &MouseMoveEvent, phase, w, cx| {
                                    if phase == DispatchPhase::Capture {
                                        let _ = moving.update(cx, |v, cx| {
                                            if let Some((start, origin)) = v.toolbar_drag {
                                                if e.dragging() {
                                                    let delta =
                                                        v.toolbar_cursor(e.position, w) - start;
                                                    v.toolbar_origin = Some(ImagePoint::new(
                                                        origin.x + f32::from(delta.x),
                                                        origin.y + f32::from(delta.y),
                                                    ));
                                                    cx.stop_propagation();
                                                } else {
                                                    v.toolbar_drag = None;
                                                }
                                                cx.notify();
                                            } else {
                                                v.resize_ocr(e, w, cx);
                                            }
                                        });
                                    }
                                });
                                let ending = ending.clone();
                                window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                                    if phase == DispatchPhase::Capture {
                                        let _ = ending.update(cx, |v, cx| {
                                            if v.toolbar_drag.take().is_some() {
                                                cx.stop_propagation();
                                            }
                                            v.ocr_resize = None;
                                            cx.notify();
                                        });
                                    }
                                });
                            },
                        )
                        .absolute()
                        .size_0(),
                    )
                },
            )
            .children(toast)
    }
    fn ocr_panel(
        &mut self,
        height: Pixels,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        if self.ocr_loaded != Some(self.ocr_request) {
            self.ocr_loaded = Some(self.ocr_request);
            self.ocr_field.update(cx, |field, cx| {
                field.set_value(self.ocr_text.clone(), w, cx)
            });
        }
        let text = self.current_ocr_text(cx);
        let empty = text.trim().is_empty();
        let syntax = ocr_text::syntax(self.ocr_language, &text);
        if self.ocr_field.read(cx).language_name().as_ref() != syntax {
            self.ocr_field
                .update(cx, |field, cx| field.set_highlighter(syntax, cx));
        }
        let language = self.ocr_language;
        let editor = cx.entity().downgrade();
        let observer = editor.clone();
        design::panel(cx)
            .id("ocr-result")
            .debug_selector(|| "annotation-ocr-panel".to_string())
            .relative()
            .w(self.ocr_width())
            .max_w_full()
            .h(height)
            .v_flex()
            .overflow_hidden()
            .shadow_sm()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .capture_action(
                cx.listener(|v, _: &gpui_kit::component::input::Copy, w, cx| {
                    if v.ocr_focused(w, cx) {
                        let field = v.ocr_field.read(cx);
                        let selected = field.selected_range();
                        if !selected.is_empty() && selected == (0..field.text().len()) {
                            v.ocr_copied = Some(field.value());
                        }
                    }
                }),
            )
            .child(
                div()
                    .h_flex()
                    .h(px(30.))
                    .flex_shrink_0()
                    .px_2()
                    .items_center()
                    .justify_between()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(
                        div()
                            .h_flex()
                            .gap_2()
                            .items_center()
                            .child(action_icon("ocr").size(px(13.)))
                            .child(div().min_w_0().text_ellipsis().child("识别结果")),
                    )
                    .child(
                        div()
                            .h_flex()
                            .gap_1()
                            .flex_shrink_0()
                            .child(
                                Button::new("ocr-language")
                                    .xsmall()
                                    .ghost()
                                    .label(if language == OcrLanguage::Auto && syntax == "json" {
                                        "自动 · JSON"
                                    } else {
                                        ocr_text::label(language)
                                    })
                                    .accessibility_label("代码高亮语言")
                                    .tooltip("切换代码高亮语言")
                                    .dropdown_menu(move |mut menu, _, _| {
                                        for &(mode, label) in ocr_text::LANGUAGES {
                                            let editor = editor.clone();
                                            menu = menu.item(
                                                PopupMenuItem::new(label)
                                                    .checked(language == mode)
                                                    .on_click(move |_, _, cx| {
                                                        let _ = editor.update(cx, |v, cx| {
                                                            v.set_ocr_language(mode, cx)
                                                        });
                                                    }),
                                            );
                                        }
                                        menu
                                    })
                                    .on_open_change(move |open, _, cx| {
                                        let editor = observer.clone();
                                        let open = *open;
                                        cx.defer(move |cx| {
                                            let _ = editor.update(cx, |v, cx| {
                                                v.popup_open = open;
                                                cx.notify();
                                            });
                                        });
                                    }),
                            )
                            .child(
                                Button::new("ocr-line-numbers")
                                    .xsmall()
                                    .ghost()
                                    .icon(Icon::new(gpui_kit::assets::IconName::ListOrdered))
                                    .selected(self.ocr_line_numbers)
                                    .accessibility_label("显示行号")
                                    .tooltip("显示或隐藏行号")
                                    .on_click(
                                        cx.listener(|v, _, w, cx| v.toggle_ocr_line_numbers(w, cx)),
                                    ),
                            )
                            .child(
                                Button::new("ocr-wrap")
                                    .xsmall()
                                    .ghost()
                                    .icon(Icon::new(gpui_kit::assets::IconName::TextWrap))
                                    .selected(self.ocr_wrap)
                                    .accessibility_label("自动换行")
                                    .tooltip("开启或关闭自动换行")
                                    .on_click(cx.listener(|v, _, w, cx| v.toggle_ocr_wrap(w, cx))),
                            )
                            .child(
                                Button::new("ocr-format")
                                    .xsmall()
                                    .ghost()
                                    .icon(Icon::new(gpui_kit::assets::IconName::Braces))
                                    .disabled(empty || syntax == "plaintext")
                                    .accessibility_label("格式化代码")
                                    .tooltip("按所选语言格式化")
                                    .on_click(cx.listener(|v, _, w, cx| v.format_ocr(w, cx))),
                            )
                            .child(
                                Button::new("ocr-tsv")
                                    .xsmall()
                                    .ghost()
                                    .disabled(self.ocr_text.trim().is_empty())
                                    .icon(Icon::new(gpui_kit::assets::IconName::Grid2x2))
                                    .accessibility_label("复制表格 TSV")
                                    .tooltip("从原始识别结果复制表格 TSV")
                                    .on_click(cx.listener(|v, _, _, cx| v.copy_ocr(true, cx))),
                            )
                            .child(
                                Button::new("ocr-copy")
                                    .xsmall()
                                    .ghost()
                                    .disabled(empty)
                                    .icon(action_icon("copy"))
                                    .accessibility_label("复制识别结果")
                                    .tooltip("复制识别结果")
                                    .on_click(cx.listener(|v, _, _, cx| v.copy_ocr(false, cx))),
                            ),
                    ),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .px_1()
                    .child(
                        Editor::new(&self.ocr_field)
                            .h((height - px(46.)).max(px(16.)))
                            .bordered(false)
                            .appearance(false)
                            .aria_label("识别结果，可编辑")
                            .text_size(px(12.))
                            .line_height(px(18.)),
                    )
                    .when(
                        empty && self.ocr_text.trim().is_empty() && !self.ocr_focused(w, cx),
                        |d| {
                            d.child(
                                design::detail(cx)
                                    .absolute()
                                    .top(px(4.))
                                    .left(px(47.))
                                    .child("未识别到文字"),
                            )
                        },
                    ),
            )
            .child(div().h(px(14.)).flex_shrink_0())
            .child(
                div()
                    .id("ocr-resize")
                    .debug_selector(|| "ocr-resize-grip".to_string())
                    .absolute()
                    .left_0()
                    .bottom_0()
                    .size(px(14.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor(CursorStyle::ResizeUpRightDownLeft)
                    .text_color(cx.theme().muted_foreground)
                    .child(Icon::new(gpui_kit::assets::IconName::MoveDiagonal2).size(px(10.)))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|v, e: &MouseDownEvent, w, cx| {
                            v.ocr_resize = Some((
                                e.position + w.bounds().origin,
                                size(v.ocr_width(), v.ocr_size.height),
                            ));
                            cx.notify();
                            cx.stop_propagation();
                        }),
                    ),
            )
    }
    fn resize_ocr(&mut self, e: &MouseMoveEvent, w: &Window, cx: &mut Context<Self>) -> bool {
        if let Some((start, original)) = self.ocr_resize {
            if !e.dragging() {
                self.ocr_resize = None;
                return false;
            }
            let delta = e.position + w.bounds().origin - start;
            let next = size(
                (original.width - delta.x).clamp(px(250.), px(1200.)),
                (original.height + delta.y).clamp(px(124.), px(440.)),
            );
            if self.ocr_size != next {
                self.ocr_size = next;
                cx.notify();
            }
            return true;
        }
        false
    }
}

impl Render for EditorView {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !toast_preferences(cx).0 {
            self.toast_visible = false;
        }
        if self.message != self.toast_last {
            self.toast_last = self.message.clone();
            self.toast_generation += 1;
            let (enabled, _) = toast_preferences(cx);
            self.toast_visible = !self.message.is_empty() && enabled;
            let generation = self.toast_generation;
            let (_, delay) = toast_preferences(cx);
            if self.toast_visible {
                let timer = cx
                    .background_executor()
                    .timer(std::time::Duration::from_millis(delay as u64));
                cx.spawn(async move |this, cx| {
                    timer.await;
                    let _ = this.update(cx, |v, cx| {
                        if v.toast_generation == generation && v.message == v.toast_last {
                            v.toast_visible = false;
                            v.message.clear();
                            v.toast_last.clear();
                            cx.notify();
                        }
                    });
                })
                .detach();
            }
        }
        let weak = cx.entity().downgrade();
        let scale = self.scale;
        let transform = self.transform;
        let drafts: Vec<_> = self
            .draft
            .iter()
            .cloned()
            .chain(
                self.pending_annotations
                    .iter()
                    .filter(|(a, _)| !a.tool.is_typographic())
                    .map(|(a, _)| a.clone()),
            )
            .collect();
        let selected = self
            .selected
            .filter(|_| self.text_anchor.is_none())
            .and_then(|i| self.doc.objects.get(i));
        let selected_handles = selected.map_or_else(Vec::new, geometry_handles);
        let selected_text = selected
            .filter(|a| a.tool == Tool::Text)
            .map(Annotation::bounds);
        let canvas = canvas(
            move |bounds, _, cx| {
                cx.defer(move |cx| {
                    let _ = weak.update(cx, |v, cx| {
                        let changed = v.origin != bounds.origin || v.view_size != bounds.size;
                        v.origin = bounds.origin;
                        v.view_size = bounds.size;
                        v.scale = f32::from(bounds.size.width) / v.rendered.width() as f32;
                        if changed {
                            cx.notify();
                        }
                    });
                });
            },
            move |bounds, _, window, _| {
                let map = |p: ImagePoint| {
                    let p = transform.forward(p);
                    bounds.origin + point(px(p.x * scale), px(p.y * scale))
                };
                for a in &drafts {
                    let mut points = a.path_points();
                    let r = a.bounds();
                    if a.tool == Tool::Rectangle {
                        points = vec![
                            ImagePoint::new(r.x, r.y),
                            ImagePoint::new(r.right(), r.y),
                            ImagePoint::new(r.right(), r.bottom()),
                            ImagePoint::new(r.x, r.bottom()),
                            ImagePoint::new(r.x, r.y),
                        ];
                    } else if a.tool == Tool::Ellipse {
                        points = (0..=40)
                            .map(|i| {
                                let t = i as f32 / 40. * std::f32::consts::TAU;
                                ImagePoint::new(
                                    r.x + r.width / 2. + r.width / 2. * t.cos(),
                                    r.y + r.height / 2. + r.height / 2. * t.sin(),
                                )
                            })
                            .collect();
                    }
                    if a.tool == Tool::Arrow {
                        let (shaft, head, filled) = a.arrow_parts();
                        for (points, fill) in [(shaft, true), (head, filled)] {
                            let mut path = if fill {
                                PathBuilder::fill()
                            } else {
                                PathBuilder::stroke(px(if a.tool == Tool::Highlight {
                                    a.width * 5.
                                } else {
                                    a.width
                                } * scale))
                            };
                            if let Some(first) = points.first() {
                                path.move_to(map(*first));
                                for p in points.iter().skip(1) {
                                    path.line_to(map(*p));
                                }
                                path.line_to(map(*first));
                                if let Ok(path) = path.build() {
                                    window.paint_path(path, rgba(u32::from_be_bytes(a.ink())));
                                }
                            }
                        }
                        points.clear();
                    }
                    let mut path = if a.tool == Tool::Arrow {
                        PathBuilder::fill()
                    } else {
                        PathBuilder::stroke(px(if a.tool == Tool::Highlight {
                            a.width * 5.
                        } else {
                            a.width
                        } * scale))
                    };
                    if let Some(p) = points.first() {
                        path.move_to(map(*p));
                        for p in points.iter().skip(1) {
                            path.line_to(map(*p));
                        }
                        if a.tool == Tool::Arrow {
                            path.line_to(map(*p));
                        }
                        if let Ok(path) = path.build() {
                            window.paint_path(
                                path,
                                rgba(
                                    ((a.color[0] as u32) << 24)
                                        | ((a.color[1] as u32) << 16)
                                        | ((a.color[2] as u32) << 8)
                                        | if a.tool == Tool::Highlight {
                                            70
                                        } else {
                                            a.color[3] as u32
                                        },
                                ),
                            );
                        }
                    }
                }
                if let Some(rect) = selected_text {
                    let a = map(ImagePoint::new(rect.x, rect.y));
                    let b = map(ImagePoint::new(rect.right(), rect.bottom()));
                    let frame = Bounds::new(
                        point(a.x.min(b.x), a.y.min(b.y)),
                        size((a.x - b.x).abs(), (a.y - b.y).abs()),
                    );
                    window.paint_quad(
                        outline(frame, rgb(design::IMAGE_FOCUS), BorderStyle::Solid)
                            .border_widths(px(1.)),
                    );
                }
                if !selected_handles.is_empty() {
                    for &(_, p) in &selected_handles {
                        let p = map(p);
                        window.paint_quad(
                            fill(
                                Bounds::new(p - point(px(2.5), px(2.5)), size(px(5.), px(5.))),
                                rgb(design::IMAGE_HANDLE),
                            )
                            .border_widths(px(1.))
                            .border_color(rgb(design::IMAGE_FOCUS)),
                        );
                    }
                }
            },
        )
        .absolute()
        .inset_0()
        .size_full();
        let toolbar = if matches!(self.host, EditorHost::Capture) {
            Some(self.toolbar(None, w, cx))
        } else {
            None
        };
        div()
            .id("inline-image-editor")
            .key_context("ImageAnnotation")
            .on_action(cx.listener(|v, _: &app::FocusAnnotationTools, _, cx| {
                if let EditorHost::Pin(id) = v.host {
                    app::send(cx, Event::FocusPinToolbar(id));
                }
            }))
            .track_focus(&self.focus)
            .relative()
            .cursor(if self.over_geometry_handle() {
                CursorStyle::PointingHand
            } else {
                match self.tool {
                    Tool::Select => CursorStyle::Arrow,
                    Tool::Text => CursorStyle::IBeam,
                    _ => CursorStyle::Crosshair,
                }
            })
            .on_hover(cx.listener(|v, inside: &bool, _, cx| {
                if !inside {
                    v.pointer = None;
                    cx.notify();
                }
            }))
            .size_full()
            .child(
                div().absolute().inset_0().overflow_hidden().child(
                    img(self.texture.clone())
                        .size_full()
                        .object_fit(ObjectFit::Fill),
                ),
            )
            .child(canvas)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|v, e, w, cx| v.down(e, w, cx)),
            )
            .on_mouse_move(cx.listener(|v, e, _, cx| v.moving(e, cx)))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|v, e, _, cx| v.pointer_up(e, cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|v, e, _, cx| v.pointer_up(e, cx)),
            )
            .children(
                self.pending_annotations
                    .iter()
                    .filter(|(a, _)| a.tool.is_text())
                    .map(|(a, _)| {
                        let p = self.transform.forward(a.points[0]);
                        let font = (a.width * 6. + 12.) * self.scale;
                        div()
                            .absolute()
                            .left(px(p.x * self.scale))
                            .top(px(p.y * self.scale))
                            .font_family(annotation_font_family())
                            .text_size(px(font))
                            .line_height(px(font * TEXT_LINE_HEIGHT))
                            .whitespace_nowrap()
                            .text_color(rgba(u32::from_be_bytes(a.color)))
                            .child(a.text.clone())
                    }),
            )
            .children(self.cursor_indicator())
            .children(self.text_anchor.map(|p| {
                let value = self.text.read(cx).value();
                let measured = self.inline_text_size(value.as_str(), self.width);
                let p = self.inline_text_position(p, measured);
                let font_size = px((self.width * 6. + 12.) * self.scale);
                let line_height = font_size * TEXT_LINE_HEIGHT;
                let frame_height = measured.height * self.scale;
                let outline_width = if value.is_empty() {
                    px(16.)
                } else {
                    measured.width * self.scale
                };
                // GPUI reserves 10 logical pixels after the caret. That
                // allowance belongs to the viewport, outside the selection box.
                let viewport_width =
                    outline_width.max(self.shaped_text_width(value.as_str(), font_size) + px(12.));
                div()
                    .id("image-text-input")
                    .absolute()
                    .left(px(p.x * self.scale))
                    .top(px(p.y * self.scale))
                    .w(viewport_width)
                    .h(frame_height)
                    .bg(transparent_black())
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .id("annotation-text-frame")
                            .debug_selector(|| "annotation-text-frame".into())
                            .absolute()
                            .top_0()
                            .left_0()
                            .w(outline_width)
                            .h(frame_height)
                            .border_1()
                            .border_color(rgb(design::IMAGE_FOCUS)),
                    )
                    .capture_action(cx.listener(
                        |v, action: &gpui_kit::component::input::Enter, w, cx| {
                            if action.secondary {
                                v.commit_text(cx);
                                v.focus.focus(w, cx);
                                cx.stop_propagation();
                            }
                        },
                    ))
                    // Use the unstyled textarea so default form padding never
                    // shifts the first glyph away from the image anchor.
                    .child(
                        div()
                            .id("annotation-text-field")
                            .aria_label("图片文字")
                            .size_full()
                            .flex()
                            .font_family(annotation_font_family())
                            .text_size(font_size)
                            .line_height(line_height)
                            .text_color(rgba(u32::from_be_bytes(
                                self.text_tool.text_ink(self.color),
                            )))
                            .child(gpui_kit::base::Textarea::new(&self.text)),
                    )
            }))
            .when(self.ocr_scanning, |d| {
                let h = f32::from(self.view_size.height).max(1.);
                d.child(
                    div()
                        .absolute()
                        .inset_0()
                        .overflow_hidden()
                        .bg(rgba(0x11192375))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            div()
                                .absolute()
                                .h(px(2.))
                                .w_full()
                                .bg(rgb(design::IMAGE_FOCUS))
                                .with_animation(
                                    ("ocr-scan", self.ocr_request as usize),
                                    Animation::new(std::time::Duration::from_millis(1350))
                                        .repeat()
                                        .with_max_fps(30.),
                                    move |line, t| {
                                        line.top(px(h * t))
                                            .opacity(0.45 + 0.45 * (std::f32::consts::PI * t).sin())
                                    },
                                ),
                        )
                        .child(design::image_label().px_3().py_1().child("正在识别文字…")),
                )
            })
            .children(toolbar)
            .on_scroll_wheel(cx.listener(|v, e: &ScrollWheelEvent, w, cx| {
                if v.ocr.is_some() {
                    return;
                }
                v.resize_selected(f32::from(e.delta.pixel_delta(px(20.)).y), cx);
                v.sync_size(w, cx);
                cx.stop_propagation();
            }))
            .capture_key_down(cx.listener(|v, e: &KeyDownEvent, w, cx| {
                if e.keystroke.key == "escape" && v.ocr_focused(w, cx) {
                    v.focus.focus(w, cx);
                    cx.stop_propagation();
                } else if e.keystroke.key == "escape" {
                    v.cancel(cx);
                    cx.stop_propagation();
                }
            }))
            .on_key_down(cx.listener(|v, e: &KeyDownEvent, w, cx| v.key_down(e, w, cx, true)))
    }
}
fn annotation_font_family() -> &'static str {
    if cfg!(target_os = "windows") {
        "Microsoft YaHei"
    } else {
        "Arial Unicode MS"
    }
}
fn text_width(text: &str, font: f32) -> f32 {
    text.chars()
        .map(|c| if c.is_ascii() { 0.7 } else { 1. })
        .sum::<f32>()
        * font
}

#[inline(never)]
fn capture_mode_button(display: CapturedDisplay, rect: Rect) -> AnyElement {
    Button::new("capture-mode")
        .small()
        .flex_shrink_0()
        .icon(Icon::default().path("icons/frame.svg"))
        .accessibility_label("切换截图模式")
        .tooltip("切换截图模式")
        .dropdown_menu(move |menu, _, _| {
            let long_display = display.clone();
            let gif_display = display.clone();
            menu.item(PopupMenuItem::new("长截图 [L]").on_click(move |_, _, cx| {
                app::send(
                    cx,
                    Event::Selection(
                        long_display.clone(),
                        rect,
                        crate::overlay::CaptureMode::Long,
                    ),
                )
            }))
            .item(
                PopupMenuItem::new("录制 GIF [G]").on_click(move |_, _, cx| {
                    app::send(
                        cx,
                        Event::Selection(
                            gif_display.clone(),
                            rect,
                            crate::overlay::CaptureMode::Gif,
                        ),
                    )
                }),
            )
        })
        .into_any_element()
}

#[inline(never)]
fn arrow_style_button(current: ArrowStyle, editor: WeakEntity<EditorView>, cx: &App) -> AnyElement {
    let observer = editor.clone();
    Button::new("arrow-style-menu")
        .xsmall()
        .child(arrow_preview(current, cx.theme().foreground))
        .accessibility_label("选择箭头样式")
        .tooltip("选择箭头样式")
        .dropdown_menu(move |menu, _, _| {
            let mut menu = menu;
            for (label, style) in [
                ("燕尾", ArrowStyle::Swallow),
                ("实心三角", ArrowStyle::TriangleFilled),
                ("空心三角", ArrowStyle::TriangleHollow),
                ("实心圆点", ArrowStyle::CircleFilled),
                ("空心圆点", ArrowStyle::CircleHollow),
                ("实心菱形", ArrowStyle::DiamondFilled),
                ("空心菱形", ArrowStyle::DiamondHollow),
                ("头尾等宽", ArrowStyle::Uniform),
                ("头宽尾细", ArrowStyle::HeadWide),
                ("头细尾宽", ArrowStyle::TailWide),
            ] {
                let editor = editor.clone();
                menu = menu.item(
                    PopupMenuItem::element(move |_, cx| {
                        let active = style == current;
                        div()
                            .id(label)
                            .h_flex()
                            .items_center()
                            .justify_center()
                            .w(px(86.))
                            .h(px(22.))
                            .tooltip(move |w, cx| {
                                gpui_kit::component::tooltip::Tooltip::new(label).build(w, cx)
                            })
                            .child(arrow_preview(
                                style,
                                if active {
                                    cx.theme().primary
                                } else {
                                    cx.theme().foreground
                                },
                            ))
                    })
                    .checked(style == current)
                    .on_click(move |_, _, cx| {
                        let _ = editor.update(cx, |v, cx| {
                            v.arrow_style = style;
                            v.remember_fields(cx, 4);
                            if let Some(i) = v.selected.filter(|i| {
                                *i < v.doc.objects.len() && v.doc.objects[*i].tool == Tool::Arrow
                            }) {
                                v.doc.checkpoint();
                                v.doc.objects[i].arrow_style = style;
                                v.refresh(cx);
                            }
                            cx.notify();
                        });
                    }),
                );
            }
            menu
        })
        .on_open_change(move |open, _, cx| {
            let editor = observer.clone();
            let open = *open;
            cx.defer(move |cx| {
                let _ = editor.update(cx, |v, cx| {
                    v.popup_open = open;
                    cx.notify();
                });
            });
        })
        .into_any_element()
}

fn arrow_preview(style: ArrowStyle, ink: Hsla) -> impl IntoElement {
    let sample = Annotation {
        tool: Tool::Arrow,
        points: vec![ImagePoint::new(3., 9.), ImagePoint::new(47., 9.)],
        color: [0; 4],
        width: 2.6,
        text: String::new(),
        arrow_style: style,
        watermark: Default::default(),
    };
    let (shaft, head, filled) = sample.arrow_parts();
    canvas(
        |_, _, _| (),
        move |bounds, _, w, _| {
            for (points, fill) in [(&shaft, true), (&head, filled)] {
                let Some(first) = points.first() else {
                    continue;
                };
                let map = |p: &ImagePoint| bounds.origin + point(px(p.x), px(p.y));
                let mut path = if fill {
                    PathBuilder::fill()
                } else {
                    PathBuilder::stroke(px(1.2))
                };
                path.move_to(map(first));
                for p in points.iter().skip(1) {
                    path.line_to(map(p));
                }
                path.close();
                if let Ok(path) = path.build() {
                    w.paint_path(path, ink);
                }
            }
        },
    )
    .w(px(50.))
    .h(px(18.))
}

fn tool_icon(tool: Tool) -> Icon {
    use gpui_kit::assets::IconName as Glyph;
    Icon::new(match tool {
        Tool::Select => Glyph::MousePointer2,
        Tool::Rectangle => Glyph::Square,
        Tool::RoundedRectangle => Glyph::RectangleHorizontal,
        Tool::Diamond => Glyph::Diamond,
        Tool::Triangle => Glyph::Triangle,
        Tool::Ellipse => Glyph::Circle,
        Tool::Line => Glyph::Slash,
        Tool::Polyline => Glyph::MoveDiagonal2,
        Tool::Curve => Glyph::Spline,
        Tool::Arrow => Glyph::ArrowUpRight,
        Tool::Pen => Glyph::Pencil,
        Tool::Highlight => Glyph::Highlighter,
        Tool::Number => Glyph::ListOrdered,
        Tool::Text => Glyph::Type,
        Tool::Watermark => Glyph::Stamp,
        Tool::Mosaic => Glyph::Grid2x2,
        Tool::Blur => Glyph::Droplet,
        Tool::Eraser => Glyph::Eraser,
    })
}
fn action_icon(name: &str) -> Icon {
    use gpui_kit::assets::IconName as Glyph;
    match name {
        "undo" => Icon::new(Glyph::Undo2),
        "redo" => Icon::new(Glyph::Redo2),
        "ocr" => Icon::new(Glyph::ScanText),
        "save" => Icon::new(Glyph::Save),
        "copy" => Icon::new(Glyph::Copy),
        "pin" => Icon::new(Glyph::Pin),
        "done" => Icon::new(Glyph::Check),
        _ => Icon::default().path("icons/close.svg"),
    }
}

pub fn identity(image: &RgbaImage) -> ImageTransform {
    ImageTransform {
        width: image.width() as f32,
        height: image.height() as f32,
        scale: 1.,
        quarter_turns: 0,
        flip_x: false,
        flip_y: false,
    }
}
pub fn render_document(
    mut doc: Document,
    transform: ImageTransform,
) -> anyhow::Result<(Document, Arc<RgbaImage>)> {
    static FONT: std::sync::OnceLock<Result<Arc<snip_core::fontdue::Font>, String>> =
        std::sync::OnceLock::new();
    if doc.font.is_none()
        && doc
            .objects
            .iter()
            .any(|a| a.tool.is_typographic() && a.watermark.image.is_none())
    {
        let font = FONT.get_or_init(|| {
            snip_platform::annotation_font()
                .map_err(|e| e.to_string())
                .and_then(|bytes| {
                    snip_core::fontdue::Font::from_bytes(bytes, Default::default())
                        .map(Arc::new)
                        .map_err(|e| e.to_string())
                })
        });
        doc.font = Some(
            font.clone()
                .map_err(|e| anyhow::anyhow!("标注字体不可用: {e}"))?,
        );
    }
    let mut image = doc.flatten();
    if transform.flip_x {
        image::imageops::flip_horizontal_in_place(&mut image);
    }
    if transform.flip_y {
        image::imageops::flip_vertical_in_place(&mut image);
    }
    let image = match transform.quarter_turns % 4 {
        1 => image::imageops::rotate90(&image),
        2 => image::imageops::rotate180(&image),
        3 => image::imageops::rotate270(&image),
        _ => image,
    };
    Ok((doc, Arc::new(image)))
}
pub fn open_recording(display: CapturedDisplay, rect: Rect, cx: &mut App) {
    if let Err(e) = crate::task_toolbar::open(display, rect, true, cx) {
        app::status(cx, e.to_string());
    }
}
pub fn open_long_capture(display: CapturedDisplay, rect: Rect, cx: &mut App) {
    if let Err(e) = crate::task_toolbar::open(display, rect, false, cx) {
        app::status(cx, e.to_string());
    }
}
pub struct FloatingToolbar {
    focus: FocusHandle,
    editor: Option<Entity<EditorView>>,
    anchor: Rect,
    screen: Rect,
    last: Rect,
    subscription: Option<Subscription>,
}
impl FloatingToolbar {
    pub fn editor(&self) -> Option<Entity<EditorView>> {
        self.editor.clone()
    }
    pub fn focus_tools(&self, w: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(w, cx);
        w.activate_window();
    }
}
impl Render for FloatingToolbar {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(editor) = self.editor.clone() else {
            return div().size_full();
        };
        let height = editor.read(cx).host_height(cx);
        let panel_bounds = editor.read(cx).place_tools(self.anchor, self.screen);
        // Grow the transparent host around the controls without moving the
        // controls themselves. The popover can then flip above its trigger.
        let mut bounds = panel_bounds;
        bounds.height = height.min((self.screen.height - 12.).max(1.));
        bounds.y = panel_bounds
            .y
            .min(self.screen.bottom() - bounds.height - 6.);
        if bounds != self.last {
            self.last = bounds;
            #[cfg(target_os = "windows")]
            {
                // GPUI retains its original Win32 non-client insets when resizing.
                // Keep the native popup sized to the measured contents instead.
                let handle = w.window_handle();
                let toolbar = cx.entity().downgrade();
                cx.defer(move |cx| {
                    if toolbar.upgrade().is_some_and(|v| {
                        let view = v.read(cx);
                        view.editor.is_some() && view.last == bounds
                    }) {
                        crate::window_pool::present(
                            handle,
                            Some(annotation_window_bounds(bounds)),
                            false,
                            false,
                            cx,
                        );
                    }
                });
            }
            #[cfg(target_os = "macos")]
            {
                w.resize(size(px(bounds.width), px(bounds.height)));
                if let Ok(raw) = app::raw(w) {
                    let _ = snip_platform::move_window(raw, bounds.x, bounds.y, w.scale_factor());
                }
            }
        }
        let tools = editor.update(cx, |editor, cx| editor.toolbar(Some(panel_bounds), w, cx));
        div()
            .size_full()
            .relative()
            .track_focus(&self.focus)
            .key_context("AnnotationTools")
            .on_key_down(cx.listener(|v, e: &KeyDownEvent, w, cx| {
                if let Some(editor) = &v.editor {
                    let editing_input = {
                        let view = editor.read(cx);
                        view.size_input.read(cx).focus_handle(cx).is_focused(w)
                            || view.text.read(cx).focus_handle(cx).is_focused(w)
                            || view.color_picker.read(cx).is_open()
                    };
                    if !editing_input {
                        editor.update(cx, |v, cx| v.key_down(e, w, cx, false));
                    }
                }
            }))
            .capture_key_down(cx.listener(|v, e: &KeyDownEvent, w, cx| {
                if e.keystroke.key == "escape" {
                    if let Some(editor) = &v.editor {
                        if editor.read(cx).ocr_focused(w, cx) {
                            v.focus.focus(w, cx);
                        } else {
                            editor.update(cx, |v, cx| v.cancel(cx));
                        }
                    }
                    cx.stop_propagation();
                }
            }))
            .child(
                div()
                    .absolute()
                    .left_0()
                    .top(px(panel_bounds.y - bounds.y))
                    .w_full()
                    .child(tools),
            )
            .on_action(cx.listener(|v, _: &app::CancelAnnotation, _, cx| {
                if let Some(editor) = &v.editor {
                    editor.update(cx, |editor, cx| editor.cancel(cx));
                }
            }))
            .on_action(cx.listener(|v, _: &app::CloseSelectedPin, _, cx| {
                if let Some(editor) = &v.editor
                    && let EditorHost::Pin(id) = editor.read(cx).host
                {
                    app::send(cx, Event::ClosePin(id));
                    cx.stop_propagation();
                }
            }))
    }
}
fn annotation_window_bounds(bounds: Rect) -> WindowBounds {
    WindowBounds::Windowed(Bounds::new(
        point(px(bounds.x), px(bounds.y)),
        size(px(bounds.width), px(bounds.height)),
    ))
}

pub fn open_toolbar(
    editor: Entity<EditorView>,
    pin_window: &Window,
    cx: &mut App,
) -> anyhow::Result<AnyWindowHandle> {
    let b = pin_window.bounds();
    let view = editor.read(cx);
    let anchor = Rect::new(
        f32::from(b.origin.x + view.origin.x),
        f32::from(b.origin.y + view.origin.y),
        f32::from(view.view_size.width),
        f32::from(view.view_size.height),
    );
    let screen = pin_window.display(cx).map(|d| d.bounds()).unwrap_or(b);
    let screen = Rect::new(
        f32::from(screen.origin.x),
        f32::from(screen.origin.y),
        f32::from(screen.size.width),
        f32::from(screen.size.height),
    );
    let bounds = view.place_tools(anchor, screen);
    if let Some((handle, view)) = cx.global::<app::Runtime>().annotation_toolbar.clone() {
        if let Some(previous) = view.read(cx).editor.as_ref()
            && let EditorHost::Pin(id) = previous.read(cx).host
            && previous != &editor
        {
            app::send(cx, Event::ClosePinEditor(id));
        }
        view.update(cx, |v, cx| {
            v.subscription = Some(cx.observe(&editor, |_, _, cx| cx.notify()));
            v.editor = Some(editor);
            v.anchor = anchor;
            v.screen = screen;
            // Force a move even if a same-sized editor was opened on another display.
            v.last = Rect::new(0., 0., 0., 0.);
            cx.notify();
        });
        #[cfg(target_os = "windows")]
        crate::window_pool::present(
            handle,
            Some(annotation_window_bounds(bounds)),
            false,
            true,
            cx,
        );
        #[cfg(target_os = "macos")]
        let _ = handle.update(cx, |_, w, _| {
            if let Ok(raw) = app::raw(w) {
                let _ = snip_platform::show_window(raw, true);
            }
        });
        return Ok(handle);
    }
    let (handle, view) = gpui_kit::open_window(
        WindowOptions {
            window_bounds: Some(annotation_window_bounds(bounds)),
            titlebar: None,
            kind: WindowKind::PopUp,
            focus: false,
            is_resizable: false,
            is_movable: false,
            is_minimizable: false,
            window_background: WindowBackgroundAppearance::Transparent,
            display_id: pin_window.display(cx).map(|d| d.id()),
            ..Default::default()
        },
        cx,
        |w, cx| {
            #[cfg(target_os = "windows")]
            if let Ok(raw) = app::raw(w) {
                let _ = snip_platform::show_window(raw, false);
            }
            app::apply_style(w, snip_platform::WindowStyle::default());
            cx.new(|cx| {
                let subscription = cx.observe(&editor, |_, _, cx| cx.notify());
                cx.observe_window_activation(w, |v: &mut FloatingToolbar, w, cx| {
                    if !w.is_window_active()
                        && let Some(editor) = &v.editor
                        && let EditorHost::Pin(id) = editor.read(cx).host
                    {
                        crate::pin::schedule_blur(id, cx);
                    }
                    cx.refresh_windows();
                })
                .detach();
                FloatingToolbar {
                    focus: cx.focus_handle(),
                    editor: Some(editor),
                    anchor,
                    screen,
                    last: bounds,
                    subscription: Some(subscription),
                }
            })
        },
    )?;
    let _ = handle.update(cx, |_, w, cx| crate::window_pool::transparent_root(w, cx));
    #[cfg(target_os = "windows")]
    crate::window_pool::present(
        handle,
        Some(annotation_window_bounds(bounds)),
        false,
        true,
        cx,
    );
    cx.global_mut::<app::Runtime>().annotation_toolbar = Some((handle, view));
    Ok(handle)
}

/// Keep one empty native toolbar window for reuse. Dropping the editor and its
/// subscription releases pixels, OCR jobs and document history while avoiding
/// AppKit's Touch Bar observer race when destroying a focused popup.
pub fn hide_toolbar(pin_id: u64, cx: &mut App) -> bool {
    let Some((handle, view)) = cx.global::<app::Runtime>().annotation_toolbar.clone() else {
        return false;
    };
    let owns = view
        .read(cx)
        .editor
        .as_ref()
        .is_some_and(|e| matches!(e.read(cx).host, EditorHost::Pin(id) if id == pin_id));
    if !owns {
        return false;
    }
    view.update(cx, |v, cx| {
        v.subscription = None;
        v.editor = None;
        cx.notify();
    });
    let _ = handle.update(cx, |_, w, _| {
        if let Ok(raw) = app::raw(w) {
            let _ = snip_platform::show_window(raw, false);
        }
    });
    true
}

#[cfg(test)]
mod tests {
    use super::{Arc, Document, EditorHost, EditorView, ImagePoint, RgbaImage, identity};
    use gpui_kit::{
        AnyWindowHandle, AppContext, Bounds, Context, Entity, IntoElement, ParentElement, Render,
        Styled, TestAppContext, Window, WindowBounds, WindowOptions, div, point, px, size,
    };

    struct Surface(Entity<EditorView>);
    impl Render for Surface {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full().relative().child(
                div()
                    .absolute()
                    .left(px(450.))
                    .top(px(650.))
                    .w(px(620.))
                    .h(px(215.))
                    .child(self.0.clone()),
            )
        }
    }
    fn editor(cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<EditorView>) {
        cx.update(gpui_kit::init);
        cx.update(|cx| {
            let mut built = None;
            let (window, _) = gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                        point(px(0.), px(0.)),
                        size(px(1440.), px(900.)),
                    ))),
                    ..Default::default()
                },
                cx,
                |w, cx| {
                    let image = Arc::new(RgbaImage::new(1240, 430));
                    let editor = cx.new(|cx| {
                        EditorView::new(
                            Document::new(image.clone()),
                            identity(&image),
                            EditorHost::Pin(1),
                            image,
                            Bounds::new(point(px(450.), px(650.)), size(px(620.), px(215.))),
                            w,
                            cx,
                        )
                    });
                    built = Some(editor.clone());
                    cx.new(|_| Surface(editor))
                },
            )
            .expect("test editor window");
            (window, built.unwrap())
        })
    }

    #[gpui_kit::test]
    fn rectangle_shortcut_returns_to_rectangle_after_ellipse(cx: &mut TestAppContext) {
        let (window, editor) = editor(cx);
        window_focus_for_test(window, &editor, cx);
        for (key, tool) in [
            ("2", super::Tool::Rectangle),
            ("3", super::Tool::Ellipse),
            ("2", super::Tool::Rectangle),
        ] {
            cx.simulate_keystrokes(window, key);
            cx.update(|cx| assert_eq!(editor.read(cx).tool, tool));
        }
    }

    fn window_focus_for_test(
        window: AnyWindowHandle,
        editor: &Entity<EditorView>,
        cx: &mut TestAppContext,
    ) {
        cx.update(|cx| {
            window
                .update(cx, |_, w, cx| {
                    editor.update(cx, |v, cx| v.focus_canvas(w, cx));
                    let _ = w.draw(cx);
                })
                .unwrap();
        });
        cx.run_until_parked();
    }

    #[gpui_kit::test]
    fn drawn_rectangle_is_selected_and_wheel_changes_that_object(cx: &mut TestAppContext) {
        use gpui_kit::{MouseButton, ScrollDelta, ScrollWheelEvent, VisualTestContext};
        let (window, editor) = editor(cx);
        window_focus_for_test(window, &editor, cx);
        cx.simulate_keystrokes(window, "2");
        let mut visual = VisualTestContext::from_window(window, cx);
        visual.update(|w, cx| {
            let _ = w.draw(cx);
        });
        let start = point(px(470.), px(670.));
        let end = point(px(530.), px(740.));
        visual.simulate_mouse_down(start, MouseButton::Left, Default::default());
        visual.simulate_mouse_move(end, Some(MouseButton::Left), Default::default());
        visual.simulate_mouse_up(end, MouseButton::Left, Default::default());
        cx.update(|cx| {
            let v = editor.read(cx);
            assert_eq!(v.doc.objects.len(), 1);
            assert_eq!(v.selected, Some(0));
            assert_eq!(v.doc.objects[0].width, 3.);
        });
        visual.update(|w, cx| {
            let _ = w.draw(cx);
        });
        visual.simulate_event(ScrollWheelEvent {
            position: point(px(500.), px(700.)),
            delta: ScrollDelta::Lines(point(0., 1.)),
            ..Default::default()
        });
        cx.update(|cx| assert_eq!(editor.read(cx).doc.objects[0].width, 4.));

        // The default selection allows resizing immediately while the rectangle
        // tool remains active. Select mode can then reopen the same handles.
        for (from, to, expected) in [
            (
                end,
                point(px(550.), px(750.)),
                super::Rect::new(40., 40., 160., 160.),
            ),
            (
                point(px(550.), px(750.)),
                point(px(570.), px(760.)),
                super::Rect::new(40., 40., 200., 180.),
            ),
        ] {
            visual.update(|w, cx| {
                let _ = w.draw(cx);
            });
            visual.simulate_mouse_down(from, MouseButton::Left, Default::default());
            visual.simulate_mouse_move(to, Some(MouseButton::Left), Default::default());
            visual.simulate_mouse_up(to, MouseButton::Left, Default::default());
            cx.update(|cx| {
                let v = editor.read(cx);
                assert_eq!(v.doc.objects.len(), 1, "the handle must win over drawing");
                assert_eq!(v.doc.objects[0].bounds(), expected);
                assert_eq!(v.doc.objects[0].width, 4.);
            });
            cx.simulate_keystrokes(window, "1");
            visual.update(|w, cx| {
                let _ = w.draw(cx);
            });
            let center = point(px(500.), px(700.));
            visual.simulate_mouse_down(center, MouseButton::Left, Default::default());
            visual.simulate_mouse_up(center, MouseButton::Left, Default::default());
            cx.update(|cx| assert_eq!(editor.read(cx).selected, Some(0)));
        }
        cx.update(|cx| {
            editor.update(cx, |v, _| {
                v.doc.undo();
                assert_eq!(
                    v.doc.objects[0].bounds(),
                    super::Rect::new(40., 40., 160., 160.)
                );
                v.doc.undo();
                assert_eq!(
                    v.doc.objects[0].bounds(),
                    super::Rect::new(40., 40., 120., 140.)
                );
                assert_eq!(v.doc.objects[0].width, 4.);
            })
        });
    }

    #[gpui_kit::test]
    fn new_editor_restores_tool_shape_and_independent_sizes(cx: &mut TestAppContext) {
        let (window, first) = editor(cx);
        cx.update(|cx| {
            window
                .update(cx, |_, w, cx| {
                    first.update(cx, |v, cx| {
                        v.choose_tool(super::Tool::Diamond, w, cx);
                        v.set_size(7., cx);
                        v.choose_tool(super::Tool::Text, w, cx);
                        v.set_size(42., cx);
                        v.next_number = 9;
                    })
                })
                .unwrap()
        });
        let (window, next) = editor(cx);
        cx.update(|cx| {
            window
                .update(cx, |_, w, cx| {
                    next.update(cx, |v, cx| {
                        assert_eq!(v.tool, super::Tool::Select);
                        assert_eq!(v.next_number, 1);
                        v.choose_tool(super::Tool::Text, w, cx);
                        assert_eq!(v.display_size(), 42.);
                        assert_eq!(v.preferences.shape, super::Tool::Diamond);
                        v.choose_tool(v.preferences.shape, w, cx);
                        assert_eq!(v.width, 7.);
                    })
                })
                .unwrap()
        });
    }

    #[gpui_kit::test]
    fn selecting_old_arrow_does_not_overwrite_saved_arrow_width(cx: &mut TestAppContext) {
        let (window, editor) = editor(cx);
        cx.update(|cx| {
            window
                .update(cx, |_, w, cx| {
                    editor.update(cx, |v, cx| {
                        v.choose_tool(super::Tool::Arrow, w, cx);
                        v.set_size(11., cx);
                        v.arrow_style = super::ArrowStyle::DiamondHollow;
                        v.remember(cx);
                        // Merely selecting an existing thin arrow changes the inspector, not defaults.
                        v.width = 3.;
                        v.choose_tool(super::Tool::Arrow, w, cx);
                        assert_eq!(v.width, 11.);
                        assert_eq!(v.arrow_style, super::ArrowStyle::DiamondHollow);
                    })
                })
                .unwrap()
        });
    }

    #[gpui_kit::test]
    fn f3_exports_edited_capture_instead_of_reading_clipboard(cx: &mut TestAppContext) {
        let (window, editor) = editor(cx);
        let (tx, rx) = async_channel::bounded(8);
        cx.set_global(crate::app::Runtime {
            recordings: vec![],
            config: snip_core::config::Config::default(),
            status: String::new(),
            tx,
            pins: Default::default(),
            next_pin: 1,
            overlays: vec![window],
            capture_busy: false,
            permission_prompt: false,
            settings: None,
            hotkeys: None,
            tray: None,
            trails: vec![],
            annotation_toolbar: None,
            capture_task: None,
        });
        cx.update(|cx| {
            crate::window_pool::init(cx);
            editor.update(cx, |v, _| {
                v.host = EditorHost::Capture;
            });
            cx.set_global(super::ActiveCaptureEditor(editor.downgrade()));
            editor.update(cx, |v, _| {
                v.doc.objects.push(snip_core::annotation::Annotation {
                    tool: super::Tool::Line,
                    points: vec![ImagePoint::new(10., 30.), ImagePoint::new(100., 30.)],
                    color: [255, 0, 0, 255],
                    width: 6.,
                    text: String::new(),
                    arrow_style: Default::default(),
                    watermark: Default::default(),
                })
            });
            crate::app::read_clipboard_command(crate::app::Command::Paste, cx, || {
                panic!("visible toolbar owns F3")
            });
        });
        let crate::app::Event::Pin(image, _) = crate::app::clipboard_test_event(&rx, cx) else {
            panic!("expected current capture pin");
        };
        assert_eq!(image.pixels.dimensions(), (1240, 430));
        assert!(image.pixels.get_pixel(30, 30)[0] > 200);
        assert!(image.pixels.get_pixel(30, 30)[1] < 30);
    }

    #[gpui_kit::test]
    fn toast_timeout_and_disable_leave_toolbar_size_unchanged(cx: &mut TestAppContext) {
        let (window, editor) = editor(cx);
        cx.update(|cx| {
            window
                .update(cx, |_, w, cx| {
                    editor.update(cx, |v, cx| {
                        v.message = "已复制".into();
                        v.preferences.toast_delay_ms = 50;
                        cx.global_mut::<super::PreferencesStore>()
                            .value
                            .toast_delay_ms = 50;
                    });
                    let _ = w.draw(cx);
                })
                .unwrap()
        });
        cx.update(|cx| assert!(editor.read(cx).toast_visible));
        cx.run_until_parked();
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(100));
        cx.run_until_parked();
        cx.update(|cx| {
            window
                .update(cx, |_, w, cx| {
                    editor.update(cx, |v, cx| {
                        assert!(!v.toast_visible);
                        v.message = "已识别".into();
                        v.preferences.toast_enabled = false;
                        cx.global_mut::<super::PreferencesStore>()
                            .value
                            .toast_enabled = false;
                    });
                    let _ = w.draw(cx);
                    assert!(!editor.read(cx).toast_visible);
                })
                .unwrap()
        });
    }

    #[gpui_kit::test]
    fn color_picker_changes_persist_and_update_selected_annotation(cx: &mut TestAppContext) {
        let (window, editor) = editor(cx);
        cx.update(|cx| {
            window
                .update(cx, |_, w, cx| {
                    editor.update(cx, |v, cx| {
                        v.choose_tool(super::Tool::Arrow, w, cx);
                        v.doc.add(super::Annotation {
                            tool: super::Tool::Arrow,
                            points: vec![ImagePoint::new(10., 10.), ImagePoint::new(100., 70.)],
                            color: v.color,
                            width: 9.,
                            text: String::new(),
                            arrow_style: v.arrow_style,
                            watermark: Default::default(),
                        });
                        v.selected = Some(0);
                        v.color_picker.update(cx, |picker, cx| {
                            picker.select_color(gpui_kit::rgb(0x123456).into(), w, cx)
                        });
                    })
                })
                .unwrap()
        });
        cx.update(|cx| {
            let v = editor.read(cx);
            assert_eq!(v.color, [0x12, 0x34, 0x56, 255]);
            assert_eq!(v.doc.objects[0].color, v.color);
            assert_eq!(v.preferences.style(super::Tool::Arrow).color, v.color);
        });
    }

    #[gpui_kit::test]
    fn picker_has_popup_space_arrow_options_share_row_and_text_preview_survives_commit(
        cx: &mut TestAppContext,
    ) {
        let (window, editor) = editor(cx);
        cx.update(|cx| {
            window
                .update(cx, |_, w, cx| {
                    editor.update(cx, |v, cx| {
                        v.choose_tool(super::Tool::Arrow, w, cx);
                        assert_eq!(v.toolbar_height(), 74.);
                        v.color_picker.update(cx, |p, cx| p.set_open(true, cx));
                        assert!(v.host_height(cx) >= 492.);
                        v.color_picker.update(cx, |p, cx| p.set_open(false, cx));
                        assert_eq!(v.host_height(cx), 74.);
                        assert_eq!(v.export_action(2), 4);
                        v.choose_tool(super::Tool::Text, w, cx);
                        v.begin_text(ImagePoint::new(20., 20.), None, w, cx);
                        v.text
                            .update(cx, |t, cx| t.set_value("continuous text", w, cx));
                        v.commit_text(cx);
                        assert_eq!(v.pending_annotations.len(), 1);
                        assert_eq!(v.pending_annotations[0].0.text, "continuous text");
                        v.choose_tool(super::Tool::Arrow, w, cx);
                        assert_eq!(
                            v.pending_annotations.len(),
                            1,
                            "text must stay visible until raster result is ready"
                        );
                    })
                })
                .unwrap()
        });
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn exported_watermark_preserves_transparency_and_undo() {
        let source = Arc::new(image::RgbaImage::new(320, 250));
        let mut doc = snip_core::annotation::Document::new(source.clone());
        doc.add(snip_core::annotation::Annotation {
            tool: super::Tool::Watermark,
            points: vec![ImagePoint::new(60., 106.), ImagePoint::new(250., 154.)],
            color: [170, 40, 21, 255],
            width: 4.,
            text: "DeskFacet".into(),
            arrow_style: Default::default(),
            watermark: Default::default(),
        });
        let (mut doc, output) = super::render_document(doc, super::identity(&source)).unwrap();
        assert!(output.pixels().any(|p| p[3] > 80));
        assert!(output.pixels().all(|p| p[3] <= 107));
        assert_eq!(doc.original.as_ref(), source.as_ref());
        doc.checkpoint();
        doc.objects[0].watermark.angle = 90;
        let rotated = doc.flatten();
        let ink = rotated.enumerate_pixels().filter(|(_, _, p)| p[3] != 0);
        let horizontal = ink.clone().map(|(x, _, _)| x).max().unwrap()
            - ink.clone().map(|(x, _, _)| x).min().unwrap();
        let vertical =
            ink.clone().map(|(_, y, _)| y).max().unwrap() - ink.map(|(_, y, _)| y).min().unwrap();
        assert!(vertical > horizontal * 3, "watermark must render rotated");
        doc.undo();
        assert_eq!(doc.flatten(), *output);
        doc.undo();
        assert_eq!(doc.flatten(), *source);
    }

    #[gpui_kit::test]
    fn png_watermark_preserves_alpha_and_can_switch_back_to_text(cx: &mut TestAppContext) {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("logo.png");
        let logo = RgbaImage::from_fn(80, 40, |x, _| {
            image::Rgba([42, 117, 219, if x < 20 { 0 } else { 192 }])
        });
        logo.save(&path).unwrap();
        let image = super::load_watermark_image(&path).unwrap();
        let (window, editor) = editor(cx);
        cx.update(|cx| {
            window
                .update(cx, |_, w, cx| {
                    editor.update(cx, |v, cx| {
                        v.choose_tool(super::Tool::Watermark, w, cx);
                        v.watermark.density = snip_core::annotation::WatermarkDensity::Single;
                        v.set_watermark_image(image, cx);
                        let (rendered, first) =
                            super::render_document(v.doc.render_snapshot(), v.transform).unwrap();
                        assert!(rendered.font.is_none());
                        assert_eq!(first.get_pixel(583, 215).0[3], 0);
                        assert_eq!(first.get_pixel(620, 215).0, [42, 117, 219, 192]);
                        v.rotate_watermark(90, cx);
                        assert_ne!(v.doc.flatten(), *first);
                        v.watermark.density = snip_core::annotation::WatermarkDensity::Dense;
                        v.apply_watermark_style(cx);
                        assert!(
                            v.doc
                                .flatten()
                                .pixels()
                                .filter(|pixel| pixel[3] > 0)
                                .count()
                                > first.pixels().filter(|pixel| pixel[3] > 0).count() * 2
                        );
                        v.submit_watermark("审批稿".into(), cx);
                        assert!(v.doc.objects[0].watermark.image.is_none());
                        assert_eq!(v.doc.objects[0].text, "审批稿");
                        v.doc.undo();
                        assert!(v.doc.objects[0].watermark.image.is_some());
                        assert!(v.doc.original.pixels().all(|p| p.0 == [0; 4]));
                    });
                })
                .unwrap();
        });
    }

    #[gpui_kit::test]
    fn capture_watermark_enter_places_a_new_stamp(cx: &mut TestAppContext) {
        let (window, editor) = editor(cx);
        cx.update(|cx| {
            window
                .update(cx, |_, w, cx| {
                    editor.update(cx, |v, cx| {
                        v.host = EditorHost::Capture;
                        v.choose_tool(super::Tool::Watermark, w, cx);
                        v.watermark_input
                            .update(cx, |field, cx| field.set_value("审批稿", w, cx));
                    });
                    let _ = w.draw(cx);
                    let field = editor.read(cx).watermark_input.clone();
                    field.update(cx, |field, cx| field.focus(w, cx));
                    let _ = w.draw(cx);
                })
                .unwrap();
        });
        cx.simulate_keystrokes(window, "enter");
        cx.update(|cx| {
            let view = editor.read(cx);
            assert_eq!(
                view.doc.objects.len(),
                1,
                "Enter should place the watermark immediately"
            );
            assert_eq!(view.doc.objects[0].text, "审批稿");
        });
    }

    #[gpui_kit::test]
    fn watermark_angle_is_undoable_and_new_editor_keeps_angle_without_text(
        cx: &mut TestAppContext,
    ) {
        let (window, editor) = editor(cx);
        cx.update(|cx| {
            window
                .update(cx, |_, w, cx| {
                    editor.update(cx, |v, cx| {
                        v.choose_tool(super::Tool::Watermark, w, cx);
                        v.watermark_input
                            .update(cx, |field, cx| field.set_value("内部稿", w, cx));
                        v.place_watermark(ImagePoint::new(40., 50.), cx);
                        v.watermark_angle.update(cx, |_, cx| {
                            for degrees in [20., 45.] {
                                cx.emit(super::SliderEvent::Change(degrees.into()));
                            }
                            cx.emit(super::SliderEvent::Release(45_f32.into()));
                        });
                    });
                })
                .unwrap();
        });
        cx.update(|cx| {
            window
                .update(cx, |_, w, cx| {
                    editor.update(cx, |v, _| {
                        assert_eq!(v.doc.objects[0].watermark.angle, 45);
                        v.doc.undo();
                        assert_eq!(v.doc.objects[0].watermark.angle, 0);
                    });
                    let image = Arc::new(RgbaImage::new(120, 80));
                    let new = cx.new(|cx| {
                        EditorView::new(
                            Document::new(image.clone()),
                            identity(&image),
                            EditorHost::Capture,
                            image,
                            Bounds::new(point(px(0.), px(0.)), size(px(120.), px(80.))),
                            w,
                            cx,
                        )
                    });
                    assert_eq!(new.read(cx).watermark.angle, 45);
                    assert!(new.read(cx).watermark_input.read(cx).value().is_empty());
                })
                .unwrap();
        });
    }

    #[gpui_kit::test]
    fn watermark_uses_toolbar_text_for_placement_and_updates_selected_mark(
        cx: &mut TestAppContext,
    ) {
        let (window, editor) = editor(cx);
        cx.update(|cx| {
            window
                .update(cx, |_, w, cx| {
                    editor.update(cx, |v, cx| {
                        v.choose_tool(super::Tool::Watermark, w, cx);
                        v.watermark_input
                            .update(cx, |field, cx| field.set_value("初稿", w, cx));
                        let mouse = gpui_kit::MouseDownEvent {
                            position: v.origin + point(px(45.), px(48.)),
                            button: gpui_kit::MouseButton::Left,
                            click_count: 1,
                            ..Default::default()
                        };
                        v.down(&mouse, w, cx);
                        assert!(v.text_anchor.is_none());
                        assert_eq!(v.doc.objects[0].text, "初稿");
                        v.watermark_input.update(cx, |field, cx| {
                            field.set_value("审批稿", w, cx);
                            cx.emit(super::InputEvent::PressEnter {
                                secondary: false,
                                shift: false,
                            });
                        });
                    });
                })
                .unwrap();
        });
        cx.update(|cx| {
            editor.update(cx, |v, _| {
                assert_eq!(v.doc.objects[0].text, "审批稿");
                v.doc.undo();
                assert_eq!(v.doc.objects[0].text, "初稿");
            });
        });
    }

    #[gpui_kit::test]
    fn ocr_panel_matches_the_toolbar_and_copies_selected_text_with_the_keyboard(
        cx: &mut TestAppContext,
    ) {
        use gpui_kit::VisualTestContext;
        let (window, editor) = editor(cx);
        let mut visual = VisualTestContext::from_window(window, cx);
        visual.update(|w, cx| {
            editor.update(cx, |v, cx| {
                v.host = EditorHost::Capture;
                v.fixture_ocr_text("first second\nthird", cx);
            });
            let _ = w.draw(cx);
            let field = editor.read(cx).ocr_field.clone();
            field.update(cx, |field, cx| field.focus(w, cx));
            let _ = w.draw(cx);
        });
        cx.run_until_parked();
        visual.update(|w, cx| {
            let _ = w.draw(cx);
        });
        let tools = visual.debug_bounds("annotation-tools-panel").unwrap();
        let result = visual.debug_bounds("annotation-ocr-panel").unwrap();
        assert_eq!(tools.size.width, result.size.width);
        cx.simulate_keystrokes(
            window,
            if cfg!(target_os = "macos") {
                "cmd-a left shift-right shift-right cmd-c"
            } else {
                "ctrl-a left shift-right shift-right ctrl-c"
            },
        );
        cx.update(|cx| {
            assert_eq!(
                cx.read_from_clipboard()
                    .and_then(|item| item.text())
                    .as_deref(),
                Some("fi")
            );
            assert!(editor.read(cx).has_ocr_result());
        });
    }

    #[gpui_kit::test]
    fn dragging_the_capture_toolbar_moves_the_panel_without_drawing(cx: &mut TestAppContext) {
        use gpui_kit::{MouseButton, VisualTestContext};
        let (window, editor) = editor(cx);
        let mut visual = VisualTestContext::from_window(window, cx);
        visual.update(|w, cx| {
            editor.update(cx, |v, cx| {
                v.host = EditorHost::Capture;
                v.tool = super::Tool::Rectangle;
                cx.notify();
            });
            let _ = w.draw(cx);
        });
        cx.run_until_parked();
        visual.update(|w, cx| {
            let _ = w.draw(cx);
        });
        let before = visual.debug_bounds("annotation-tools-panel").unwrap();
        let grip = visual
            .debug_bounds("annotation-toolbar-grip")
            .unwrap()
            .center();
        let end = grip - point(px(40.), px(48.));
        visual.simulate_mouse_down(grip, MouseButton::Left, Default::default());
        visual.update(|w, cx| {
            let _ = w.draw(cx);
        });
        visual.simulate_mouse_move(end, Some(MouseButton::Left), Default::default());
        visual.simulate_mouse_up(end, MouseButton::Left, Default::default());
        visual.update(|w, cx| {
            let _ = w.draw(cx);
        });
        let after = visual.debug_bounds("annotation-tools-panel").unwrap();
        assert_eq!(after.origin.y, before.origin.y - px(48.));
        cx.update(|cx| {
            let v = editor.read(cx);
            assert!(v.doc.objects.is_empty() && v.draft.is_none());
            assert!(v.toolbar_drag.is_none());
        });
    }

    #[gpui_kit::test]
    fn dragging_pin_toolbar_changes_its_placement_on_the_editors_display(cx: &mut TestAppContext) {
        use gpui_kit::{MouseButton, VisualTestContext};
        let (_, editor) = editor(cx);
        let screen = super::Rect::new(-1440., 0., 1440., 900.);
        let anchor = super::Rect::new(-1000., 380., 750., 180.);
        let (window, toolbar) = cx.update(|cx| {
            let placement = editor.read(cx).place_tools(anchor, screen);
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(super::annotation_window_bounds(placement)),
                    ..Default::default()
                },
                cx,
                |_, cx| {
                    cx.new(|cx| super::FloatingToolbar {
                        focus: cx.focus_handle(),
                        subscription: Some(cx.observe(&editor, |_, _, cx| cx.notify())),
                        editor: Some(editor.clone()),
                        anchor,
                        screen,
                        last: placement,
                    })
                },
            )
            .unwrap()
        });
        let mut visual = VisualTestContext::from_window(window, cx);
        visual.update(|w, cx| {
            let _ = w.draw(cx);
        });
        cx.run_until_parked();
        visual.update(|w, cx| {
            let _ = w.draw(cx);
        });
        let before = cx.update(|cx| toolbar.read(cx).last);
        let start = visual
            .debug_bounds("annotation-toolbar-grip")
            .unwrap()
            .center();
        let end = start + point(px(-45.), px(-35.));
        visual.simulate_mouse_down(start, MouseButton::Left, Default::default());
        visual.update(|w, cx| {
            let _ = w.draw(cx);
        });
        visual.simulate_mouse_move(end, Some(MouseButton::Left), Default::default());
        visual.simulate_mouse_up(end, MouseButton::Left, Default::default());
        visual.update(|w, cx| {
            let _ = w.draw(cx);
        });
        cx.update(|cx| {
            let after = toolbar.read(cx).last;
            assert_eq!((after.x, after.y), (before.x - 45., before.y - 35.));
            assert_eq!(after.intersect(screen), after);
            assert!(editor.read(cx).toolbar_drag.is_none());
        });
    }

    #[gpui_kit::test]
    fn result_grip_resizes_the_ocr_box_independently(cx: &mut TestAppContext) {
        use gpui_kit::{MouseButton, VisualTestContext};
        let (window, editor) = editor(cx);
        let mut visual = VisualTestContext::from_window(window, cx);
        visual.update(|w, cx| {
            editor.update(cx, |v, cx| {
                v.host = EditorHost::Capture;
                v.ocr = Some(Arc::new(super::OcrResult::default()));
                v.ocr_text = format!("{}\ntwo\nthree\nfour\nfive", "wide text ".repeat(15)).into();
                v.ocr_size.width = px(500.);
                cx.notify();
            });
            let _ = w.draw(cx);
            w.simulate_next_frame(cx);
            let _ = w.draw(cx);
        });
        cx.run_until_parked();
        visual.update(|w, cx| {
            let _ = w.draw(cx);
        });
        cx.update(|cx| {
            assert_eq!(editor.read(cx).ocr_width(), px(500.));
        });
        let tools = visual.debug_bounds("annotation-tools-panel").unwrap();
        let result = visual.debug_bounds("annotation-ocr-panel").unwrap();
        cx.update(|cx| {
            let actual = f32::from(result.bottom() - tools.top());
            assert!(
                (editor.read(cx).toolbar_height() - actual).abs() <= 1.,
                "predicted {}, measured {actual}; tools {tools:?}, OCR {result:?}",
                editor.read(cx).toolbar_height(),
            );
            assert!((f32::from(result.top() - tools.bottom()) - 4.).abs() <= 1.);
        });
        let grip = visual
            .debug_bounds("ocr-resize-grip")
            .expect("resize grip is visible");
        let start = grip.origin + point(px(6.), px(6.));
        let end = start + point(px(-80.), px(38.));
        visual.simulate_mouse_down(start, MouseButton::Left, Default::default());
        visual.update(|w, cx| {
            let _ = w.draw(cx);
        });
        visual.simulate_mouse_move(end, Some(MouseButton::Left), Default::default());
        visual.simulate_mouse_up(end, MouseButton::Left, Default::default());
        cx.update(|cx| {
            let v = editor.read(cx);
            assert_eq!(v.ocr_size, size(px(580.), px(162.)));
            assert!(v.ocr_resize.is_none());
        });
    }

    #[gpui_kit::test]
    fn pin_editor_can_retry_after_leaving_pending_recognition(cx: &mut TestAppContext) {
        let (window, editor) = editor(cx);
        cx.update(|cx| {
            window
                .update(cx, |_, w, cx| {
                    editor.update(cx, |v, cx| {
                        let (prior_request, pending) = v.begin_recognition().unwrap();
                        v.choose_tool(super::Tool::Text, w, cx);
                        assert!(pending.cancelled());
                        assert!(!v.ocr_scanning);
                        let (new_request, retry) = v.begin_recognition().expect("immediate retry");
                        let stale_result = || crate::ocr_worker::Recognition {
                            result: super::OcrResult::default(),
                            notice: None,
                        };
                        v.finish_recognition(prior_request, v.generation, Ok(stale_result()), cx);
                        assert!(v.ocr.is_none());
                        assert!(
                            v.ocr_scanning,
                            "a cancelled scan must allow immediate retry"
                        );
                        v.request_recognition(w, cx);
                        assert!(retry.cancelled());
                        assert!(
                            !v.ocr_scanning,
                            "the active OCR button must cancel the scan"
                        );
                        v.finish_recognition(new_request, v.generation, Ok(stale_result()), cx);
                        assert!(v.ocr.is_none());
                    });
                })
                .unwrap();
        });
    }

    #[gpui_kit::test]
    fn ocr_language_format_and_copy_keep_text_edits_separate_from_annotations(
        cx: &mut TestAppContext,
    ) {
        use snip_core::editor_preferences::OcrLanguage;
        let (window, editor) = editor(cx);
        let raw = r#"{"menu":"你好，{name}"}"#;
        let changed = r#"{"menu":"欢迎，{name}"}"#;
        let formatted = "{\n  \"menu\": \"欢迎，{name}\"\n}";
        cx.update(|cx| {
            window
                .update(cx, |_, w, cx| {
                    editor.update(cx, |v, cx| {
                        v.host = EditorHost::Capture;
                        v.ocr = Some(Arc::new(super::OcrResult::default()));
                        v.ocr_text = raw.into();
                        cx.notify();
                    });
                    let _ = w.draw(cx);
                    editor.update(cx, |v, cx| {
                        assert_eq!(v.ocr_field.read(cx).language_name().as_ref(), "json");
                        v.ocr_field
                            .update(cx, |field, cx| field.replace_all(changed, w, cx));
                        v.set_ocr_language(OcrLanguage::Python, cx);
                        let original_numbers = v.ocr_line_numbers;
                        v.toggle_ocr_line_numbers(w, cx);
                        assert_ne!(original_numbers, v.ocr_line_numbers);
                        assert_eq!(v.current_ocr_text(cx).as_ref(), changed);
                        assert_eq!(v.ocr_field.read(cx).language_name().as_ref(), "python");
                        v.set_ocr_language(OcrLanguage::Json, cx);
                        v.format_ocr(w, cx);
                        assert_eq!(v.current_ocr_text(cx).as_ref(), formatted);
                        assert!(v.ocr_has_uncopied_edits(cx));
                        v.request_recognition(w, cx);
                    });
                    let _ = w.draw(cx);
                })
                .unwrap();
        });
        assert_eq!(
            cx.pending_prompt().map(|(title, _)| title).as_deref(),
            Some("重新识别并替换文字？")
        );
        cx.simulate_prompt_answer("继续编辑");
        cx.run_until_parked();
        cx.update(|cx| {
            window
                .update(cx, |_, w, cx| {
                    let field = editor.read(cx).ocr_field.clone();
                    field.update(cx, |field, cx| field.focus(w, cx));
                    let _ = w.draw(cx);
                })
                .unwrap();
            assert!(!editor.read(cx).ocr_confirming);
            assert_eq!(editor.read(cx).current_ocr_text(cx).as_ref(), formatted);
        });
        cx.simulate_keystrokes(
            window,
            if cfg!(target_os = "macos") {
                "cmd-z"
            } else {
                "ctrl-z"
            },
        );
        cx.update(|cx| assert_eq!(editor.read(cx).current_ocr_text(cx).as_ref(), changed));
        cx.simulate_keystrokes(window, "w o");
        cx.update(|cx| {
            let view = editor.read(cx);
            assert!(view.doc.objects.is_empty());
            assert!(view.ocr.is_some() && !view.ocr_scanning);
            assert_eq!(view.tool, super::Tool::Select);
            assert_eq!(view.ocr_text.as_ref(), raw);
        });
        // Format again after the text edit's undo. Copy reads the buffer,
        // without taking the original recognized string from the OCR model.
        cx.update(|cx| {
            window
                .update(cx, |_, w, cx| {
                    editor.update(cx, |v, cx| {
                        v.ocr_field
                            .update(cx, |field, cx| field.replace_all(changed, w, cx));
                        v.format_ocr(w, cx);
                        v.copy_ocr(false, cx);
                        assert!(!v.ocr_has_uncopied_edits(cx));
                        assert_eq!(
                            cx.read_from_clipboard().and_then(|c| c.text()).as_deref(),
                            Some(formatted)
                        );
                    });
                })
                .unwrap();
        });
    }

    #[gpui_kit::test]
    fn a_new_pin_editor_uses_the_remembered_ocr_mode_or_settings_default(cx: &mut TestAppContext) {
        let (_, first) = editor(cx);
        let modes = snip_core::ocr_config::OcrConfig::default();
        cx.update(|cx| {
            assert_eq!(super::effective_ocr_mode(&modes, cx), modes.active);
            first.update(cx, |_, cx| super::remember_ocr_mode(2, cx));
        });
        drop(first);
        let (_, next) = editor(cx);
        cx.update(|cx| {
            assert!(matches!(next.read(cx).host, EditorHost::Pin(_)));
            assert_eq!(next.read(cx).preferences.last_ocr_mode, Some(2));
            assert_eq!(super::effective_ocr_mode(&modes, cx), 2);
            super::remember_ocr_mode(usize::MAX, cx);
            assert_eq!(super::effective_ocr_mode(&modes, cx), modes.active);
            super::remember_ocr_mode(0, cx);
            super::use_default_ocr_mode(cx);
            assert_eq!(super::remembered_ocr_mode(cx), None);
            assert_eq!(super::effective_ocr_mode(&modes, cx), modes.active);
        });
    }

    #[gpui_kit::test]
    fn ocr_keeps_clipboard_unchanged_until_explicit_copy(cx: &mut TestAppContext) {
        let (window, editor) = editor(cx);
        cx.update(|cx| {
            window
                .update(cx, |_, w, cx| {
                    editor.update(cx, |v, cx| {
                        v.host = EditorHost::Capture;
                        v.ocr = Some(Arc::new(super::OcrResult::default()));
                        v.ocr_text = "Hello world".into();
                        v.focus_canvas(w, cx);
                    });
                    cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string("before".into()));
                    let _ = w.draw(cx);
                })
                .unwrap();
        });
        cx.simulate_keystrokes(
            window,
            if cfg!(target_os = "macos") {
                "cmd-c"
            } else {
                "ctrl-c"
            },
        );
        cx.update(|cx| {
            assert_eq!(
                cx.read_from_clipboard().and_then(|c| c.text()),
                Some("before".into())
            );
            editor.update(cx, |v, cx| v.copy_ocr(false, cx));
            assert_eq!(
                cx.read_from_clipboard().and_then(|c| c.text()),
                Some("Hello world".into())
            );
        });
        cx.update(|cx| {
            window
                .update(cx, |_, w, cx| {
                    let field = editor.read(cx).ocr_field.clone();
                    field.update(cx, |v, cx| v.focus(w, cx));
                    let _ = w.draw(cx);
                    cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string("before".into()));
                })
                .unwrap();
        });
        cx.simulate_keystrokes(
            window,
            if cfg!(target_os = "macos") {
                "cmd-a cmd-c"
            } else {
                "ctrl-a ctrl-c"
            },
        );
        cx.update(|cx| {
            assert_eq!(
                cx.read_from_clipboard().and_then(|item| item.text()),
                Some("Hello world".into())
            );
            assert!(editor.read(cx).has_ocr_result());
        });
    }

    #[gpui_kit::test]
    fn submitted_shape_stays_in_preview_until_the_matching_raster_is_ready(
        cx: &mut TestAppContext,
    ) {
        let (window, editor) = editor(cx);
        cx.update(|cx| {
            window
                .update(cx, |_, _, cx| {
                    editor.update(cx, |v, cx| {
                        v.draft = Some(super::Annotation {
                            tool: super::Tool::Rectangle,
                            points: vec![ImagePoint::new(20., 20.), ImagePoint::new(120., 90.)],
                            width: 4.,
                            color: [255, 0, 0, 255],
                            text: String::new(),
                            arrow_style: Default::default(),
                            watermark: Default::default(),
                        });
                        v.finish_path(cx);
                        assert!(v.draft.is_none());
                        assert_eq!(v.doc.objects.len(), 1);
                        assert_eq!(v.pending_annotations.len(), 1);
                        assert_eq!(v.pending_annotations[0].0.tool, super::Tool::Rectangle);
                        // Queue a second change while the first render is in flight.
                        v.refresh(cx);
                        assert_eq!(v.pending_annotations.len(), 1);
                    })
                })
                .unwrap();
        });
        cx.run_until_parked();
        cx.update(|cx| {
            let v = editor.read(cx);
            assert!(v.pending_annotations.is_empty());
            assert_eq!(v.rendered.get_pixel(20, 40)[0], 255);
            assert_eq!(v.rendered.get_pixel(20, 40)[1], 0);
        });
    }

    #[gpui_kit::test]
    fn toolbar_width_follows_actual_button_content(cx: &mut TestAppContext) {
        let (window, editor) = editor(cx);
        cx.update(|cx| editor.update(cx, |v, _| v.host = EditorHost::Capture));
        for _ in 0..4 {
            cx.update(|cx| {
                window
                    .update(cx, |_, w, cx| {
                        let _ = w.draw(cx);
                        w.simulate_next_frame(cx);
                    })
                    .unwrap()
            });
            cx.run_until_parked();
        }
        cx.update(|cx| {
            let v = editor.read(cx);
            assert!(v.toolbar_rows[0] > 0.);
            assert!(v.toolbar_width() < 1000., "{}", v.toolbar_width());
            assert!((v.toolbar_width() - v.toolbar_rows[0] - 10.).abs() < 1.);
        });
    }

    #[gpui_kit::test]
    fn escape_cancels_editor_even_with_text_or_size_input_focus(cx: &mut TestAppContext) {
        let (window, editor) = editor(cx);
        let (tx, rx) = async_channel::bounded(8);
        cx.set_global(crate::app::Runtime {
            recordings: vec![],
            config: snip_core::config::Config::default(),
            status: String::new(),
            tx,
            pins: Default::default(),
            next_pin: 1,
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
        for text in [true, false] {
            let key_window = if text {
                window
            } else {
                cx.update(|cx| {
                    window
                        .update(cx, |_, w, cx| super::open_toolbar(editor.clone(), w, cx))
                        .unwrap()
                        .unwrap()
                })
            };
            cx.update(|cx| {
                key_window
                    .update(cx, |_, w, cx| {
                        editor.update(cx, |v, cx| {
                            if text {
                                v.tool = super::Tool::Text;
                                v.begin_text(ImagePoint::new(20., 20.), None, w, cx);
                            } else {
                                v.text_anchor = None;
                                v.size_input.update(cx, |i, cx| i.focus(w, cx));
                            }
                        });
                        let _ = w.draw(cx);
                        w.simulate_next_frame(cx);
                        let _ = w.draw(cx);
                    })
                    .unwrap()
            });
            cx.run_until_parked();
            cx.simulate_keystrokes(key_window, "escape");
            assert!(
                matches!(rx.try_recv(), Ok(crate::app::Event::ClosePinEditor(1))),
                "text focus: {text}"
            );
            cx.update(|cx| assert!(editor.read(cx).doc.objects.is_empty()));
        }
    }

    #[gpui_kit::test]
    fn filter_paints_on_down_and_whole_gesture_undoes_once(cx: &mut TestAppContext) {
        let (window, editor) = editor(cx);
        cx.update(|cx| {
            window
                .update(cx, |_, w, cx| {
                    editor.update(cx, |v, cx| {
                        v.tool = super::Tool::Mosaic;
                        let event = gpui_kit::MouseDownEvent {
                            button: gpui_kit::MouseButton::Left,
                            position: point(px(480.), px(680.)),
                            modifiers: Default::default(),
                            click_count: 1,
                            first_mouse: false,
                        };
                        v.down(&event, w, cx);
                        assert_eq!(v.doc.objects.len(), 1, "paint before releasing mouse");
                        v.paint_filter(ImagePoint::new(130., 100.), false, cx);
                        assert_eq!(v.doc.objects.len(), 2);
                        v.doc.undo();
                        assert!(v.doc.objects.is_empty(), "one undo per brush gesture");
                    })
                })
                .unwrap()
        });
    }

    #[gpui_kit::test]
    fn numeric_size_changes_selected_font_and_wheel_by_one_pixel(cx: &mut TestAppContext) {
        let (window, editor) = editor(cx);
        cx.update(|cx| {
            window
                .update(cx, |_, w, cx| {
                    editor.update(cx, |v, cx| {
                        v.tool = super::Tool::Text;
                        v.begin_text(ImagePoint::new(100., 80.), None, w, cx);
                        v.text.update(cx, |i, cx| i.set_value("字", w, cx));
                        v.commit_text(cx);
                        v.set_size(25., cx);
                        assert!((v.doc.objects[0].width * 6. + 12. - 25.).abs() < 0.001);
                        v.resize_selected(1., cx);
                        assert!((v.display_size() - 26.).abs() < 0.001);
                        v.set_size(f32::NAN, cx);
                        assert!((v.display_size() - 26.).abs() < 0.001);
                        v.sync_size(w, cx);
                        assert_eq!(v.size_input.read(cx).value().as_str(), "26.0");
                    })
                })
                .unwrap()
        });
    }

    #[gpui_kit::test]
    fn polyline_finishes_with_enter_without_losing_last_segment(cx: &mut TestAppContext) {
        let (window, editor) = editor(cx);
        cx.update(|cx| {
            window
                .update(cx, |_, w, cx| {
                    editor.update(cx, |v, cx| {
                        v.tool = super::Tool::Polyline;
                        v.draft = Some(super::Annotation {
                            tool: v.tool,
                            points: vec![
                                ImagePoint::new(10., 10.),
                                ImagePoint::new(50., 50.),
                                ImagePoint::new(80., 10.),
                                ImagePoint::new(80., 10.),
                            ],
                            color: v.color,
                            width: v.width,
                            text: String::new(),
                            arrow_style: v.arrow_style,
                            watermark: Default::default(),
                        });
                        v.focus.focus(w, cx);
                    })
                })
                .unwrap()
        });
        cx.simulate_keystrokes(window, "enter");
        cx.update(|cx| {
            let v = editor.read(cx);
            assert!(v.draft.is_none());
            assert_eq!(v.doc.objects[0].points.len(), 3);
            assert_eq!(v.doc.objects[0].points[2], ImagePoint::new(80., 10.));
        });
    }

    #[gpui_kit::test]
    fn number_tool_uses_adjusted_next_value_and_advances(cx: &mut TestAppContext) {
        let (window, editor) = editor(cx);
        cx.update(|cx| {
            window
                .update(cx, |_, w, cx| {
                    editor.update(cx, |v, cx| {
                        v.tool = super::Tool::Number;
                        v.next_number = 6;
                        let e = gpui_kit::MouseDownEvent {
                            button: gpui_kit::MouseButton::Left,
                            position: point(px(480.), px(680.)),
                            modifiers: Default::default(),
                            click_count: 1,
                            first_mouse: false,
                        };
                        v.down(&e, w, cx);
                        v.down(&e, w, cx);
                        v.next_number = 3;
                        v.down(&e, w, cx);
                        assert_eq!(
                            v.doc
                                .objects
                                .iter()
                                .map(|a| a.text.as_str())
                                .collect::<Vec<_>>(),
                            ["6", "7", "3"]
                        );
                        assert_eq!(v.next_number, 4);
                    })
                })
                .unwrap()
        });
    }

    #[gpui_kit::test]
    fn switching_from_ocr_to_annotation_keeps_export_session_alive(cx: &mut TestAppContext) {
        let (window, editor) = editor(cx);
        let session = cx.update(|cx| {
            editor.update(cx, |v, _| {
                let ocr = v.cancel.clone();
                let session = v.session_cancel.clone();
                v.ocr_text = "old recognition".into();
                v.clear_ocr();
                assert!(ocr.cancelled(), "switching tools must cancel stale OCR");
                assert!(
                    !session.cancelled(),
                    "drawing after OCR must still allow copy/save/done"
                );
                assert!(v.ocr_text.is_empty());
                session
            })
        });
        // Closing the editor must cancel pending export results as well.
        cx.update(|cx| window.update(cx, |_, w, _| w.remove_window()).unwrap());
        drop(editor);
        cx.update(|_| {});
        assert!(
            session.cancelled(),
            "closed editors must reject late results"
        );
    }

    #[gpui_kit::test]
    fn capture_pin_retains_latest_selection_on_negative_origin_display(cx: &mut TestAppContext) {
        let (window, editor) = editor(cx);
        cx.update(|cx| {
            window
                .update(cx, |_, w, cx| {
                    editor.update(cx, |v, cx| {
                        assert!(
                            v.pin_placement().is_none(),
                            "clipboard pins keep automatic placement"
                        );
                        v.host = EditorHost::Capture;
                        v.desktop_origin = point(px(-1440.), px(-900.));
                        assert_eq!(
                            v.pin_placement(),
                            Some(Bounds::new(
                                point(px(-990.), px(-250.)),
                                size(px(620.), px(215.))
                            ))
                        );
                        v.reframe_capture(
                            Arc::new(RgbaImage::new(1600, 600)),
                            0.,
                            0.,
                            Bounds::new(point(px(300.), px(200.)), size(px(800.), px(300.))),
                            w,
                            cx,
                        );
                        assert_eq!(
                            v.pin_placement(),
                            Some(Bounds::new(
                                point(px(-1140.), px(-700.)),
                                size(px(800.), px(300.))
                            )),
                            "pinning must use the resized selection and Retina logical size"
                        );
                    });
                })
                .unwrap();
        });
    }

    #[gpui_kit::test]
    fn capture_editor_maps_nonzero_window_origin_to_source_pixels(cx: &mut TestAppContext) {
        let (_, editor) = editor(cx);
        cx.update(|cx| {
            editor.update(cx, |v, _| {
                assert_eq!(
                    v.image_point(point(px(450.), px(650.))),
                    ImagePoint::new(0., 0.)
                );
                assert_eq!(
                    v.image_point(point(px(500.), px(700.))),
                    ImagePoint::new(100., 100.)
                );
                assert_eq!(
                    v.image_point(point(px(1070.), px(865.))),
                    ImagePoint::new(1240., 430.)
                );
            })
        });
    }
    #[gpui_kit::test]
    fn capture_cancel_from_its_own_listener_replaces_window_root(cx: &mut TestAppContext) {
        let (window, editor) = editor(cx);
        let (tx, _) = async_channel::bounded(4);
        cx.set_global(crate::app::Runtime {
            recordings: vec![],
            config: snip_core::config::Config::default(),
            status: String::new(),
            tx,
            pins: Default::default(),
            next_pin: 1,
            overlays: vec![window],
            capture_busy: false,
            permission_prompt: false,
            settings: None,
            hotkeys: None,
            tray: None,
            trails: vec![],
            annotation_toolbar: None,
            capture_task: None,
        });
        cx.update(crate::window_pool::init);
        let before = cx.update(|cx| {
            window
                .update(cx, |_, w, _| {
                    w.root::<gpui_kit::base::Root>()
                        .flatten()
                        .unwrap()
                        .entity_id()
                })
                .unwrap()
        });
        cx.update(|cx| {
            window
                .update(cx, |_, _, cx| {
                    editor.update(cx, |view, cx| {
                        view.host = EditorHost::Capture;
                        view.cancel(cx);
                    });
                })
                .unwrap();
        });
        cx.update(|cx| {
            assert!(cx.global::<crate::app::Runtime>().overlays.is_empty());
            window
                .update(cx, |_, w, _| {
                    assert_ne!(
                        w.root::<gpui_kit::base::Root>()
                            .flatten()
                            .unwrap()
                            .entity_id(),
                        before
                    )
                })
                .unwrap();
        });
    }
    #[gpui_kit::test]
    fn image_copy_closes_capture_only_on_success_and_keeps_pin(cx: &mut TestAppContext) {
        let (window, editor) = editor(cx);
        let (tx, _) = async_channel::bounded(4);
        cx.set_global(crate::app::Runtime {
            recordings: vec![],
            config: snip_core::config::Config::default(),
            status: String::new(),
            tx,
            pins: Default::default(),
            next_pin: 1,
            overlays: vec![window],
            capture_busy: false,
            permission_prompt: false,
            settings: None,
            hotkeys: None,
            tray: None,
            trails: vec![],
            annotation_toolbar: None,
            capture_task: None,
        });
        cx.update(crate::window_pool::init);
        cx.update(|cx| {
            editor.update(cx, |v, cx| {
                v.copied(Ok(()), cx);
                assert!(
                    !cx.global::<crate::app::Runtime>().overlays.is_empty(),
                    "copying from a pin must keep it open"
                );
                v.host = EditorHost::Capture;
                v.copied(Err("clipboard busy".into()), cx);
                assert_eq!(v.message, "clipboard busy");
                assert!(
                    !cx.global::<crate::app::Runtime>().overlays.is_empty(),
                    "failed writes must keep the selection"
                );
                v.copied(Ok(()), cx);
                assert!(cx.global::<crate::app::Runtime>().overlays.is_empty());
            });
        });
    }

    #[gpui_kit::test]
    fn ocr_keeps_original_pixels_and_messages_do_not_change_toolbar_height(
        cx: &mut TestAppContext,
    ) {
        let (_, editor) = editor(cx);
        cx.update(|cx| {
            editor.update(cx, |v, _| {
                let original = v.doc.original.clone();
                v.ocr = Some(Arc::new(super::OcrResult::default()));
                let height = v.toolbar_height();
                v.message = "已复制".into();
                assert_eq!(v.toolbar_height(), height);
                assert!(Arc::ptr_eq(&original, &v.doc.original));
            })
        });
    }

    #[gpui_kit::test]
    fn text_caret_and_frame_center_align_to_canvas_click(cx: &mut TestAppContext) {
        use gpui_kit::{MouseButton, VisualTestContext};
        let (window, editor) = editor(cx);
        window_focus_for_test(window, &editor, cx);
        cx.simulate_keystrokes(window, "8");
        let mut visual = VisualTestContext::from_window(window, cx);
        visual.update(|w, cx| {
            let _ = w.draw(cx);
        });
        let click = point(px(520.), px(705.));
        visual.simulate_mouse_down(click, MouseButton::Left, Default::default());
        visual.simulate_mouse_up(click, MouseButton::Left, Default::default());
        visual.update(|w, cx| {
            let _ = w.draw(cx);
            w.simulate_next_frame(cx);
            let _ = w.draw(cx);
        });
        let frame = visual.debug_bounds("annotation-text-frame").unwrap();
        cx.update(|cx| {
            let view = editor.read(cx);
            let input = view.text.read(cx);
            let caret = input.cursor_layout().unwrap().0;
            assert!(
                (frame.left() - click.x).abs() <= px(1.),
                "frame {frame:?}, click {click:?}"
            );
            assert!(
                (caret.left() - click.x).abs() <= px(1.),
                "caret {caret:?}, click {click:?}"
            );
            assert!(
                (frame.center().y - click.y).abs() <= px(1.),
                "frame {frame:?}, click {click:?}"
            );
        });
    }

    #[gpui_kit::test]
    fn new_inline_text_field_receives_keyboard_input_after_mount(cx: &mut TestAppContext) {
        let (window, editor) = editor(cx);
        cx.update(|cx| {
            window
                .update(cx, |_, w, cx| {
                    editor.update(cx, |v, cx| {
                        v.tool = super::Tool::Text;
                        v.width = 8.;
                        v.begin_text(ImagePoint::new(100., 80.), None, w, cx);
                    });
                })
                .unwrap();
        });
        cx.update(|cx| {
            window
                .update(cx, |_, w, cx| {
                    let _ = w.draw(cx);
                    w.simulate_next_frame(cx);
                    let _ = w.draw(cx);
                })
                .unwrap();
        });
        cx.run_until_parked();
        cx.update(|cx| {
            let v = editor.read(cx);
            let expected = (v.width * 6. + 12.) * v.scale * 1.3;
            assert!(
                (f32::from(v.text.read(cx).line_height().unwrap()) - expected).abs() < 0.1,
                "caret line height {:?} must follow scaled image font {expected}",
                v.text.read(cx).line_height()
            );
        });
        cx.simulate_input(window, "hello");
        let caret = cx.update(|cx| {
            window
                .update(cx, |_, w, cx| {
                    let _ = w.draw(cx);
                })
                .unwrap();
            assert_eq!(editor.read(cx).text.read(cx).value().as_str(), "hello");
            let v = editor.read(cx);
            v.text.read(cx).cursor_layout().unwrap().0
        });
        let bounds = gpui_kit::VisualTestContext::from_window(window, cx)
            .debug_bounds("annotation-text-frame")
            .unwrap();
        assert!(
            caret.right() <= bounds.right() + px(1.),
            "caret {caret:?} outside frame {bounds:?}"
        );
        assert!(caret.top() >= bounds.top() - px(1.) && caret.bottom() <= bounds.bottom() + px(1.));
        cx.simulate_keystrokes(window, "enter");
        cx.update(|cx| {
            let view = editor.read(cx);
            assert!(view.text_anchor.is_some());
            assert!(view.doc.objects.is_empty());
            assert_eq!(view.text.read(cx).value().as_str(), "hello\n");
            let first = view.inline_text_size("hello", view.width);
            let next = view.inline_text_size("hello\n", view.width);
            assert_eq!(next.width, first.width);
            assert_eq!(next.height, first.height * 2.);
        });
        cx.simulate_input(window, "第二行");
        cx.simulate_keystrokes(window, "secondary-enter");
        cx.update(|cx| {
            let view = editor.read(cx);
            assert!(view.text_anchor.is_none());
            let mark = &view.doc.objects[0];
            assert_eq!(mark.text, "hello\n第二行");
            let line = view.inline_text_size("hello", view.width);
            let other = view.inline_text_size("第二行", view.width);
            assert_eq!(mark.bounds().height, f32::from(line.height) * 2.);
            assert!((mark.bounds().width - f32::from(line.width.max(other.width))).abs() < 0.01);
        });
    }
    #[gpui_kit::test]
    fn inline_text_keeps_its_first_glyph_and_committed_frame(cx: &mut TestAppContext) {
        let (window, editor) = editor(cx);
        cx.update(|cx| {
            window
                .update(cx, |_, w, cx| {
                    editor.update(cx, |v, cx| {
                        v.width = 8.;
                        v.begin_text(ImagePoint::new(120., 100.), None, w, cx);
                    });
                    let _ = w.draw(cx);
                    w.simulate_next_frame(cx);
                    let _ = w.draw(cx);
                })
                .unwrap();
        });
        cx.simulate_input(window, "国");
        let (input_offset, scale) = cx.update(|cx| {
            window
                .update(cx, |_, w, cx| {
                    let _ = w.draw(cx);
                })
                .unwrap();
            let view = editor.read(cx);
            let input = view.text.read(cx);
            (
                input.prepaint_caret_geometry().unwrap().scroll_offset().x,
                view.scale,
            )
        });
        let frame = gpui_kit::VisualTestContext::from_window(window, cx)
            .debug_bounds("annotation-text-frame")
            .unwrap();
        cx.simulate_input(window, "Wii");
        cx.update(|cx| {
            window
                .update(cx, |_, w, cx| {
                    let _ = w.draw(cx);
                })
                .unwrap();
        });
        let edited = gpui_kit::VisualTestContext::from_window(window, cx)
            .debug_bounds("annotation-text-frame")
            .unwrap();
        cx.simulate_keystrokes(window, "secondary-enter");
        cx.update(|cx| {
            let view = editor.read(cx);
            let text = &view.doc.objects[0];
            assert_eq!(text.text, "国Wii");
            let bounds = text.bounds();
            let committed_origin = view.origin + point(px(bounds.x * scale), px(bounds.y * scale));
            assert!(
                input_offset >= px(-0.5)
                    && (edited.origin.x - committed_origin.x).abs() <= px(1.)
                    && (edited.origin.y - committed_origin.y).abs() <= px(1.)
                    && (f32::from(edited.size.width) - bounds.width * scale).abs() <= 1.
                    && (f32::from(edited.size.height) - bounds.height * scale).abs() <= 1.,
                "first-glyph scroll {input_offset:?}, draft {frame:?} → {edited:?}, committed {bounds:?} at {scale}×",
            );
        });
    }

    #[gpui_kit::test]
    fn inline_text_input_submits_at_image_point_and_edits_existing_text(cx: &mut TestAppContext) {
        let (window, editor) = editor(cx);
        cx.update(|cx| {
            window
                .update(cx, |_, w, cx| {
                    editor.update(cx, |v, cx| {
                        v.tool = super::Tool::Text;
                        v.begin_text(ImagePoint::new(100., 80.), None, w, cx);
                        assert!(v.text_anchor.is_some());
                        v.text.update(cx, |input, cx| {
                            input.set_value("图片内输入", w, cx);
                        });
                        v.commit_text(cx);
                    })
                })
                .unwrap()
        });
        cx.update(|cx| {
            editor.update(cx, |v, _| {
                assert!(v.text_anchor.is_none());
                assert_eq!(v.doc.objects.len(), 1);
                assert_eq!(v.doc.objects[0].text, "图片内输入");
                let origin = v.doc.objects[0].points[0];
                assert_eq!(origin.x, 100.);
                assert!((origin.y + (v.width * 6. + 12.) * 1.3 / 2. - 80.).abs() < 0.001);
            })
        });
        cx.update(|cx| {
            window
                .update(cx, |_, w, cx| {
                    editor.update(cx, |v, cx| {
                        v.begin_text(ImagePoint::new(100., 80.), Some(0), w, cx);
                        v.text
                            .update(cx, |input, cx| input.set_value("改字\n再改一行", w, cx));
                        v.commit_text(cx);
                        assert_eq!(v.doc.objects.len(), 1);
                        assert_eq!(v.doc.objects[0].text, "改字\n再改一行");
                        v.doc.undo();
                        assert_eq!(v.doc.objects[0].text, "图片内输入");
                    })
                })
                .unwrap()
        });
    }
    #[gpui_kit::test]
    fn selected_element_scroll_preserves_style_and_can_be_undone(cx: &mut TestAppContext) {
        let (_, editor) = editor(cx);
        cx.update(|cx| {
            editor.update(cx, |v, cx| {
                v.doc.add(super::Annotation {
                    tool: super::Tool::Arrow,
                    points: vec![ImagePoint::new(20., 20.), ImagePoint::new(90., 80.)],
                    color: [200, 0, 0, 255],
                    width: 3.,
                    text: String::new(),
                    arrow_style: super::ArrowStyle::HeadWide,
                    watermark: Default::default(),
                });
                v.selected = Some(0);
                v.resize_selected(1., cx);
                v.resize_selected(1., cx);
                assert_eq!(v.doc.objects[0].width, 5.);
                assert_eq!(v.doc.objects[0].arrow_style, super::ArrowStyle::HeadWide);
                v.doc.undo();
                assert_eq!(v.doc.objects[0].width, 3.);
            })
        });
    }
    #[gpui_kit::test]
    fn trail_root_overrides_the_kit_background_with_transparency(cx: &mut TestAppContext) {
        let (window, _) = editor(cx);
        cx.update(|cx| {
            window
                .update(cx, |_, w, cx| {
                    crate::window_pool::transparent_root(w, cx);
                    w.root::<gpui_kit::base::Root>()
                        .flatten()
                        .unwrap()
                        .update(cx, |root, _| {
                            assert_eq!(
                                root.style().background,
                                Some(gpui_kit::transparent_black().into())
                            );
                        });
                })
                .unwrap()
        });
    }
}
