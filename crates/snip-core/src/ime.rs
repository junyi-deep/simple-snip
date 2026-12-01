use crate::geometry::{Point, Rect};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IndicatorPosition {
    #[default]
    CaretOrPointer,
    CaretOnly,
    Pointer,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct IndicatorConfig {
    pub enabled: bool,
    pub position: IndicatorPosition,
    pub diameter: u8,
    pub show_label: bool,
    pub show_caps_lock: bool,
    pub colors: [String; 6],
}

impl Default for IndicatorConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            position: IndicatorPosition::default(),
            diameter: 9,
            show_label: false,
            show_caps_lock: true,
            colors: [
                "#36A9EF", "#34BD84", "#D286ED", "#FFA04F", "#9BA8BE", "#F05263",
            ]
            .map(str::to_owned),
        }
    }
}

impl IndicatorConfig {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            (5..=16).contains(&self.diameter),
            "输入法指示点直径须为 5–16"
        );
        for color in &self.colors {
            parse_color(color)?;
        }
        Ok(())
    }

    pub fn appearance(&self, language: &str, caps_lock: bool) -> (u32, String) {
        let (index, label) = if caps_lock && self.show_caps_lock {
            (5, "⇪".to_owned())
        } else {
            match language {
                "en" => (0, "EN".to_owned()),
                "zh" => (1, "中".to_owned()),
                "ja" => (2, "日".to_owned()),
                "ko" => (3, "한".to_owned()),
                _ => (4, language.to_uppercase()),
            }
        };
        (
            parse_color(&self.colors[index]).unwrap_or(0x9ba8beff),
            label,
        )
    }

    pub fn anchor(&self, caret: Option<Point>, pointer: Option<Point>) -> Option<Point> {
        match self.position {
            IndicatorPosition::CaretOrPointer => caret.or(pointer),
            IndicatorPosition::CaretOnly => caret,
            IndicatorPosition::Pointer => pointer,
        }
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

/// Use one stable corner of the host when possible and keep it on the same display.
pub fn indicator_origin(
    anchor: Point,
    screen: Rect,
    width: f32,
    height: f32,
    offset: f32,
) -> Point {
    let place = |point: f32, start: f32, end: f32, extent: f32| {
        let forward = point + offset;
        let origin = if forward + extent > end {
            point - extent - offset
        } else {
            forward
        };
        origin.clamp(start, (end - extent).max(start))
    };
    Point::new(
        place(anchor.x, screen.x, screen.right(), width),
        place(anchor.y, screen.y, screen.bottom(), height),
    )
}

pub fn caret_indicator_origin(
    anchor: Point,
    screen: Rect,
    width: f32,
    height: f32,
    gap: f32,
    dot_center: f32,
) -> Point {
    let mut origin = indicator_origin(anchor, screen, width, height, gap);
    origin.x = (anchor.x - dot_center).clamp(screen.x, (screen.right() - width).max(screen.x));
    origin
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indicator_uses_caps_priority_and_pointer_fallback() {
        let mut cfg = IndicatorConfig::default();
        assert_eq!(cfg.appearance("zh", true).1, "⇪");
        cfg.show_caps_lock = false;
        assert_eq!(cfg.appearance("zh", true).1, "中");
        let cursor = Point::new(8., 33.);
        assert_eq!(cfg.anchor(None, Some(cursor)), Some(cursor));
        cfg.position = IndicatorPosition::CaretOnly;
        assert_eq!(cfg.anchor(None, Some(cursor)), None);
    }

    #[test]
    fn popup_stays_on_display_with_negative_origin() {
        let screen = Rect::new(-1000., -500., 1000., 700.);
        assert_eq!(
            indicator_origin(Point::new(-5., 195.), screen, 52., 34., 10.),
            Point::new(-67., 151.)
        );
        assert_eq!(
            indicator_origin(Point::new(-999., -499.), screen, 52., 34., 10.),
            Point::new(-989., -489.)
        );
    }

    #[test]
    fn caret_indicator_centers_the_dot_and_keeps_the_badge_on_screen() {
        let screen = Rect::new(-1000., 0., 1000., 500.);
        assert_eq!(
            caret_indicator_origin(Point::new(-400., 120.), screen, 58., 32., 4., 8.5),
            Point::new(-408.5, 124.),
        );
        assert_eq!(
            caret_indicator_origin(Point::new(-2., 499.), screen, 58., 32., 4., 8.5),
            Point::new(-58., 463.),
        );
    }
}
