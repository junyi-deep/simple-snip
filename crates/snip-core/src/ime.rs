use crate::geometry::{Point, Rect};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Deserializer, Serialize};
use std::time::Duration;

pub const MIN_REFRESH_HZ: u16 = 30;
pub const MAX_REFRESH_HZ: u16 = 240;
pub const MAX_OFFSET: i16 = 48;
const DEFAULT_COLORS: [&str; 2] = ["#36A9EF", "#FFC83D"];

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IndicatorPosition {
    #[default]
    CaretOrPointer,
    CaretOnly,
    Pointer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IndicatorShape {
    Circle,
    HollowCircle,
    Square,
    HollowSquare,
    TriangleUp,
    HollowTriangleUp,
    TriangleDown,
    HollowTriangleDown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct IndicatorConfig {
    pub enabled: bool,
    pub position: IndicatorPosition,
    pub diameter: u8,
    pub lowercase_shape: IndicatorShape,
    pub uppercase_shape: IndicatorShape,
    pub offset_x: i16,
    pub offset_y: i16,
    pub refresh_hz: Option<u16>,
    #[serde(deserialize_with = "read_colors")]
    pub colors: [String; 2],
}

impl Default for IndicatorConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            position: IndicatorPosition::default(),
            diameter: 5,
            lowercase_shape: IndicatorShape::Circle,
            uppercase_shape: IndicatorShape::TriangleUp,
            offset_x: 0,
            offset_y: 0,
            refresh_hz: None,
            colors: DEFAULT_COLORS.map(str::to_owned),
        }
    }
}

fn read_colors<'de, D: Deserializer<'de>>(deserializer: D) -> Result<[String; 2], D::Error> {
    let saved = Vec::<String>::deserialize(deserializer)?;
    let mut colors = DEFAULT_COLORS.map(str::to_owned);
    for (index, color) in saved.iter().take(2).enumerate() {
        // Older releases serialized their default green even when it was never edited.
        if index != 1 || saved.len() <= 2 || parse_color(color).ok() != Some(0x34bd84ff) {
            colors[index].clone_from(color);
        }
    }
    Ok(colors)
}

impl IndicatorConfig {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            (5..=16).contains(&self.diameter),
            "输入法指示点直径须为 5–16"
        );
        ensure!(
            (-MAX_OFFSET..=MAX_OFFSET).contains(&self.offset_x)
                && (-MAX_OFFSET..=MAX_OFFSET).contains(&self.offset_y),
            "输入法指示点偏移超出范围"
        );
        ensure!(
            self.refresh_hz
                .is_none_or(|hz| (MIN_REFRESH_HZ..=MAX_REFRESH_HZ).contains(&hz)),
            "输入法指示器刷新率须为 30–240 Hz"
        );
        for color in &self.colors {
            parse_color(color)?;
        }
        Ok(())
    }

    pub fn color(&self, language: &str) -> Option<u32> {
        let index = match language {
            "en" => 0,
            "zh" => 1,
            _ => return None,
        };
        parse_color(&self.colors[index]).ok()
    }

    pub fn shape(&self, caps_lock: bool) -> IndicatorShape {
        if caps_lock {
            self.uppercase_shape
        } else {
            self.lowercase_shape
        }
    }

    pub fn anchor(&self, caret: Option<Point>, pointer: Option<Point>) -> Option<(Point, bool)> {
        let caret = caret.map(|point| (point, true));
        let pointer = pointer.map(|point| (point, false));
        match self.position {
            IndicatorPosition::CaretOrPointer => caret.or(pointer),
            IndicatorPosition::CaretOnly => caret,
            IndicatorPosition::Pointer => pointer,
        }
    }

    pub fn refresh_interval(&self, display: Option<Duration>) -> Duration {
        self.refresh_hz.map_or_else(
            || {
                display
                    .filter(|duration| !duration.is_zero())
                    .unwrap_or(Duration::from_nanos(16_666_667))
            },
            |hz| Duration::from_secs_f64(1. / f64::from(hz.clamp(MIN_REFRESH_HZ, MAX_REFRESH_HZ))),
        )
    }

    /// The origin is for the visible badge inside a larger transparent host.
    pub fn origin(&self, anchor: Point, screen: Rect, units: f32, caret: bool) -> Point {
        let diameter = f32::from(self.diameter) * units;
        let dx = f32::from(self.offset_x) * units;
        let dy = f32::from(self.offset_y) * units;
        let place = |anchor: f32, gap: f32, offset: f32, start: f32, end: f32, extent: f32| {
            let origin = if anchor + gap + extent > end {
                anchor - extent - gap
            } else {
                anchor + gap
            };
            (origin + offset).clamp(start, (end - extent).max(start))
        };
        let x = if caret {
            (anchor.x + dx - diameter / 2.)
                .clamp(screen.x, (screen.right() - diameter).max(screen.x))
        } else {
            place(
                anchor.x,
                13. * units,
                dx,
                screen.x,
                screen.right(),
                diameter,
            )
        };
        let gap = if caret { 4. } else { 13. } * units;
        Point::new(
            x,
            place(anchor.y, gap, dy, screen.y, screen.bottom(), diameter),
        )
    }

    /// Use the full insertion line when the platform exposes its top and bottom.
    pub fn origin_for_caret(&self, bottom: Point, top: f32, screen: Rect, units: f32) -> Point {
        let diameter = f32::from(self.diameter) * units;
        let max_x = (screen.right() - diameter).max(screen.x);
        let max_y = (screen.bottom() - diameter).max(screen.y);
        let x =
            (bottom.x + f32::from(self.offset_x) * units - diameter / 2.).clamp(screen.x, max_x);
        let offset = f32::from(self.offset_y) * units;
        let min_below = (bottom.y + units).max(screen.y);
        if min_below <= max_y {
            return Point::new(x, (bottom.y + 4. * units + offset).clamp(min_below, max_y));
        }
        let max_above = (top - units - diameter).min(max_y);
        if max_above >= screen.y {
            return Point::new(
                x,
                (top - 4. * units - diameter + offset).clamp(screen.y, max_above),
            );
        }
        let right = bottom.x + 4. * units;
        let side = if right <= max_x {
            right
        } else {
            bottom.x - 4. * units - diameter
        };
        Point::new(side.clamp(screen.x, max_x), bottom.y.clamp(screen.y, max_y))
    }
}

pub fn parse_color(value: &str) -> Result<u32> {
    let digits = value
        .strip_prefix('#')
        .context("指示器颜色须为 #RRGGBB 或 #RRGGBBAA")?;
    ensure!(
        [6, 8].contains(&digits.len()),
        "指示器颜色须为 #RRGGBB 或 #RRGGBBAA"
    );
    let value = u32::from_str_radix(digits, 16).context("指示器颜色无效")?;
    Ok(if digits.len() == 6 {
        (value << 8) | 255
    } else {
        value
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indicator_uses_bilingual_colors_and_pointer_fallback() {
        let mut cfg = IndicatorConfig::default();
        assert_eq!(cfg.color("zh"), Some(0xffc83dff));
        assert_eq!(cfg.color("en"), Some(0x36a9efff));
        assert_eq!(cfg.color("ja"), None);
        let cursor = Point::new(8., 33.);
        assert_eq!(cfg.anchor(None, Some(cursor)), Some((cursor, false)));
        let caret = Point::new(48., 80.);
        assert_eq!(cfg.anchor(Some(caret), Some(cursor)), Some((caret, true)));
        cfg.position = IndicatorPosition::CaretOnly;
        assert_eq!(cfg.anchor(None, Some(cursor)), None);
    }

    #[test]
    fn popup_stays_on_display_with_negative_origin() {
        let screen = Rect::new(-1000., -500., 1000., 700.);
        let cfg = IndicatorConfig::default();
        assert_eq!(
            cfg.origin(Point::new(-5., 195.), screen, 1., false),
            Point::new(-23., 177.)
        );
        assert_eq!(
            cfg.origin(Point::new(-999., -499.), screen, 1., false),
            Point::new(-986., -486.)
        );
    }

    #[test]
    fn caret_indicator_centers_the_dot_and_keeps_the_badge_on_screen() {
        let screen = Rect::new(-1000., 0., 1000., 500.);
        let cfg = IndicatorConfig {
            offset_x: -4,
            offset_y: 12,
            ..Default::default()
        };
        assert_eq!(
            cfg.origin(Point::new(-400., 120.), screen, 2., true),
            Point::new(-413., 152.)
        );
        assert_eq!(
            cfg.origin(Point::new(-2., 499.), screen, 1., true),
            Point::new(-8.5, 495.),
        );
    }

    #[test]
    fn full_caret_line_stays_clear_with_offsets_and_at_the_display_edge() {
        let screen = Rect::new(0., 0., 1440., 900.);
        let mut cfg = IndicatorConfig::default();
        assert_eq!(
            cfg.origin_for_caret(Point::new(195., 328.), 272., screen, 1.),
            Point::new(192.5, 332.)
        );
        cfg.offset_y = -20;
        assert_eq!(
            cfg.origin_for_caret(Point::new(195., 328.), 272., screen, 1.)
                .y,
            329.
        );
        cfg.offset_y = 20;
        let above = cfg.origin_for_caret(Point::new(195., 898.), 842., screen, 1.);
        assert!(above.y + f32::from(cfg.diameter) < 842.);
    }

    #[test]
    fn existing_config_keeps_size_and_defaults_new_settings() {
        let saved: IndicatorConfig = toml::from_str("diameter = 9\nshow_label = true").unwrap();
        assert!(!toml::to_string(&saved).unwrap().contains("show_label"));
        assert_eq!(
            (
                saved.diameter,
                saved.offset_x,
                saved.offset_y,
                saved.refresh_hz
            ),
            (9, 0, 0, None)
        );
        let fresh = IndicatorConfig::default();
        assert_eq!(fresh.diameter, 5);
        let display = Duration::from_nanos(6_944_444);
        assert_eq!(fresh.refresh_interval(Some(display)), display);
        assert_eq!(
            fresh.refresh_interval(None),
            Duration::from_nanos(16_666_667)
        );
        let changed = IndicatorConfig {
            offset_x: 24,
            offset_y: -8,
            refresh_hz: Some(240),
            ..fresh
        };
        changed.validate().unwrap();
        let restored: IndicatorConfig =
            toml::from_str(&toml::to_string(&changed).unwrap()).unwrap();
        assert_eq!(restored, changed);
    }

    #[test]
    fn indicator_shapes_default_and_round_trip_independently() {
        use IndicatorShape::*;

        let legacy: IndicatorConfig =
            toml::from_str("diameter = 9\ncolors = ['#123456', '#AABBCC']").unwrap();
        assert_eq!(legacy.shape(false), Circle);
        assert_eq!(legacy.shape(true), TriangleUp);
        assert_eq!(legacy.color("en"), Some(0x123456ff));
        assert_eq!(legacy.color("zh"), Some(0xaabbccff));

        for (lowercase_shape, uppercase_shape) in [
            (Circle, HollowCircle),
            (Square, HollowSquare),
            (TriangleUp, HollowTriangleUp),
            (TriangleDown, HollowTriangleDown),
        ] {
            let changed = IndicatorConfig {
                lowercase_shape,
                uppercase_shape,
                ..legacy.clone()
            };
            let restored: IndicatorConfig =
                toml::from_str(&toml::to_string(&changed).unwrap()).unwrap();
            assert_eq!(restored, changed);
            assert_eq!(restored.shape(false), lowercase_shape);
            assert_eq!(restored.shape(true), uppercase_shape);
        }

        let partial: IndicatorConfig = toml::from_str("uppercase_shape = 'hollow_square'").unwrap();
        assert_eq!(partial.shape(false), Circle);
        assert_eq!(partial.shape(true), HollowSquare);
    }

    #[test]
    fn previous_palette_migrates_the_old_default_green_and_keeps_custom_colors() {
        let legacy = |chinese: &str| {
            toml::from_str::<IndicatorConfig>(&format!(
                r##"colors = ["#003399", "{chinese}", "#222222", "#444444", "#555555", "#666666"]"##
            ))
            .unwrap()
        };
        assert_eq!(legacy("#34BD84FF").colors, ["#003399", "#FFC83D"]);
        assert_eq!(legacy("#008800").colors, ["#003399", "#008800"]);
    }
}
