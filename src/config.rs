use crate::i18n::Lang;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub const BASE_WIDTH: i32 = 1920;
pub const BASE_HEIGHT: i32 = 1080;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Point2i {
    pub x: i32,
    pub y: i32,
}

impl Point2i {
    pub const fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Waypoint {
    pub x: i32,
    pub y: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delay_ms: Option<u64>,
}

impl Waypoint {
    pub const fn new(x: i32, y: i32) -> Self {
        Self {
            x,
            y,
            delay_ms: None,
        }
    }

    pub const fn with_delay(x: i32, y: i32, delay_ms: u64) -> Self {
        Self {
            x,
            y,
            delay_ms: Some(delay_ms),
        }
    }

    pub const fn point(self) -> Point2i {
        Point2i::new(self.x, self.y)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct OptionalClick {
    pub enabled: bool,
    pub point: Point2i,
    pub delay_before_secs: u32,
}

impl Default for OptionalClick {
    fn default() -> Self {
        Self {
            enabled: false,
            point: Point2i::new(960, 540),
            delay_before_secs: 3,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum UiLanguage {
    #[default]
    Auto,
    Ru,
    En,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExtraClicksOrder {
    BeforeChar,
    AfterStart,
    Split,
}

impl ExtraClicksOrder {
    pub fn label(self, lang: Lang) -> &'static str {
        match self {
            ExtraClicksOrder::BeforeChar => lang.tr(
                "До входа (Мод 1 -> Мод 2 -> Персонаж -> Начать)",
                "Before start (Mod 1 -> Mod 2 -> Character -> Start)",
            ),
            ExtraClicksOrder::AfterStart => lang.tr(
                "После входа (Персонаж -> Начать -> Мод 1 -> Мод 2)",
                "After start (Character -> Start -> Mod 1 -> Mod 2)",
            ),
            ExtraClicksOrder::Split => lang.tr(
                "Раздельно (Мод 1 -> Персонаж -> Начать -> Мод 2)",
                "Split (Mod 1 -> Character -> Start -> Mod 2)",
            ),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PixelMode {
    AnyNonZero,
    AllNonZero,
    Disabled,
}

impl PixelMode {
    pub fn label(self, lang: Lang) -> &'static str {
        match self {
            PixelMode::AnyNonZero => lang.tr(
                "Точный (любой канал > порога)",
                "Strict (any RGB channel > threshold)",
            ),
            PixelMode::AllNonZero => lang.tr(
                "Как в run_bot.py (все 3 канала > порога)",
                "Legacy run_bot.py (all 3 channels > threshold)",
            ),
            PixelMode::Disabled => lang.tr(
                "Выключена (ждать полное время)",
                "Disabled (wait full duration)",
            ),
        }
    }

    pub fn is_not_in_tomb(self, r: u8, g: u8, b: u8, threshold: u8) -> bool {
        match self {
            PixelMode::AnyNonZero => r > threshold || g > threshold || b > threshold,
            PixelMode::AllNonZero => r > threshold && g > threshold && b > threshold,
            PixelMode::Disabled => false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct CoordinatesConfig {
    pub mod_click_1: OptionalClick,
    pub mod_click_2: OptionalClick,
    pub mod_clicks_order: ExtraClicksOrder,
    pub char_select: Point2i,
    pub start_game: Point2i,
    pub minimap_pixel: Point2i,
    pub exit_menu: Point2i,
    pub exit_confirm_1: Point2i,
    pub exit_confirm_2: Point2i,
    pub waypoints: Vec<Waypoint>,
}

impl Default for CoordinatesConfig {
    fn default() -> Self {
        Self {
            mod_click_1: OptionalClick::default(),
            mod_click_2: OptionalClick::default(),
            mod_clicks_order: ExtraClicksOrder::BeforeChar,
            char_select: Point2i::new(1737, 132),
            start_game: Point2i::new(1758, 1050),
            minimap_pixel: Point2i::new(1832, 26),
            exit_menu: Point2i::new(319, 20),
            exit_confirm_1: Point2i::new(963, 601),
            exit_confirm_2: Point2i::new(898, 599),
            waypoints: default_waypoints(),
        }
    }
}

pub fn default_waypoints() -> Vec<Waypoint> {
    vec![
        Waypoint::new(1463, 736),
        Waypoint::new(1557, 281),
        Waypoint::new(1054, 212),
        Waypoint::new(569, 211),
        Waypoint::new(243, 593),
        Waypoint::new(215, 883),
        Waypoint::new(298, 837),
        Waypoint::new(217, 798),
        Waypoint::new(338, 800),
        Waypoint::new(344, 804),
        Waypoint::new(467, 147),
        Waypoint::new(450, 358),
    ]
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct BotConfig {
    pub start_delay_secs: u32,
    pub load_wait_secs: u32,
    pub exit_wait_secs: u32,
    pub tomb_minutes: u32,
    pub pixel_check_interval_secs: u32,
    pub click_delay_ms: u64,
    pub move_pre_delay_ms: u64,
    pub move_post_delay_ms: u64,
    pub use_recorded_step_delays: bool,
    pub buff_delay_ms: u64,
    pub force_move_key: String,
    pub buff_keys: String,
    pub pixel_mode: PixelMode,
    pub pixel_black_threshold: u8,
    pub max_runs: u32,
    pub auto_stop_minutes: u32,
    pub max_consecutive_fails: u32,
    pub only_when_game_active: bool,
    pub window_title_filter: String,
    pub keep_pc_awake: bool,
    pub scale_to_screen: bool,
    pub write_log_file: bool,
    pub save_main_dir: String,
    pub active_route_name: String,
    pub language: UiLanguage,
    pub coords: CoordinatesConfig,
}

impl Default for BotConfig {
    fn default() -> Self {
        Self {
            start_delay_secs: 8,
            load_wait_secs: 7,
            exit_wait_secs: 5,
            tomb_minutes: 15,
            pixel_check_interval_secs: 15,
            click_delay_ms: 1500,
            move_pre_delay_ms: 500,
            move_post_delay_ms: 2000,
            use_recorded_step_delays: false,
            buff_delay_ms: 800,
            force_move_key: "o".to_string(),
            buff_keys: "1, 2, 3".to_string(),
            pixel_mode: PixelMode::Disabled,
            pixel_black_threshold: 0,
            max_runs: 0,
            auto_stop_minutes: 0,
            max_consecutive_fails: 5,
            only_when_game_active: true,
            window_title_filter: "Titan Quest".to_string(),
            keep_pc_awake: true,
            scale_to_screen: true,
            write_log_file: true,
            save_main_dir: String::new(),
            active_route_name: "Гиза: Сфинкс — башни (12 шагов)".to_string(),
            language: UiLanguage::Auto,
            coords: CoordinatesConfig::default(),
        }
    }
}

impl BotConfig {
    pub fn exe_dir() -> PathBuf {
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(PathBuf::from))
            .unwrap_or_else(|| PathBuf::from("."))
    }

    pub fn config_path() -> PathBuf {
        Self::exe_dir().join("tq-thanatos.json")
    }

    pub fn log_path() -> PathBuf {
        Self::exe_dir().join("tq-thanatos.log")
    }

    pub fn load() -> Self {
        let path = Self::config_path();
        if let Ok(raw) = std::fs::read_to_string(path) {
            if let Ok(mut cfg) = serde_json::from_str::<BotConfig>(&raw) {
                if cfg.coords.waypoints.is_empty() {
                    cfg.coords.waypoints = default_waypoints();
                }
                return cfg;
            }
        }
        Self::default()
    }

    pub fn save(&self) -> Result<(), String> {
        let path = Self::config_path();
        let pretty = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(path, pretty).map_err(|e| e.to_string())
    }

    pub fn map_point(&self, pt: Point2i, screen: (i32, i32)) -> (i32, i32) {
        if !self.scale_to_screen || screen.0 <= 0 || screen.1 <= 0 {
            return (pt.x, pt.y);
        }
        let x = ((pt.x as f64) * (screen.0 as f64) / (BASE_WIDTH as f64)).round() as i32;
        let y = ((pt.y as f64) * (screen.1 as f64) / (BASE_HEIGHT as f64)).round() as i32;
        (x, y)
    }

    pub fn unmap_point(&self, x: i32, y: i32, screen: (i32, i32)) -> Point2i {
        if !self.scale_to_screen || screen.0 <= 0 || screen.1 <= 0 {
            return Point2i::new(x, y);
        }
        let bx = ((x as f64) * (BASE_WIDTH as f64) / (screen.0 as f64)).round() as i32;
        let by = ((y as f64) * (BASE_HEIGHT as f64) / (screen.1 as f64)).round() as i32;
        Point2i::new(bx, by)
    }

    pub fn effective_lang(&self) -> Lang {
        match self.language {
            UiLanguage::Auto => Lang::system_default(),
            UiLanguage::Ru => Lang::Ru,
            UiLanguage::En => Lang::En,
        }
    }

    pub fn parsed_force_move_char(&self, lang: Lang) -> Result<char, String> {
        let trimmed = self.force_move_key.trim();
        let mut chars = trimmed.chars();
        let ch = chars.next().ok_or_else(|| {
            lang.tr(
                "Укажите клавишу Force Move (по умолчанию o)",
                "Specify the Force Move key (default: o)",
            )
            .to_string()
        })?;
        if chars.next().is_some() {
            let msg = lang.tr(
                "Клавиша Force Move должна быть одним символом (например: o)",
                "Force Move key must be a single character (for example: o)",
            );
            return Err(msg.to_string());
        }
        Ok(ch)
    }

    pub fn has_recorded_delays(&self) -> bool {
        self.coords.waypoints.iter().any(|w| w.delay_ms.is_some())
    }

    pub fn enabled_mod_clicks_count(&self) -> usize {
        usize::from(self.coords.mod_click_1.enabled) + usize::from(self.coords.mod_click_2.enabled)
    }

    pub fn is_custom_route(&self) -> bool {
        let def = default_waypoints();
        if self.coords.waypoints.len() != def.len() {
            return true;
        }
        self.coords
            .waypoints
            .iter()
            .zip(def.iter())
            .any(|(a, b)| a.x != b.x || a.y != b.y)
    }

    pub fn parsed_buff_chars(&self) -> Vec<char> {
        self.buff_keys
            .split(|c: char| c == ',' || c == ';' || c.is_whitespace())
            .filter_map(|part| {
                let mut chars = part.chars();
                let ch = chars.next()?;
                if chars.next().is_none() {
                    Some(ch)
                } else {
                    None
                }
            })
            .collect()
    }
}
