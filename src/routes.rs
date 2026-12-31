use crate::config::{default_waypoints, BotConfig, PixelMode, Waypoint};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

pub const ACT_OPTIONS: &[&str] = &[
    "Акт I — Греция",
    "Акт II — Египет",
    "Акт III — Восток",
    "Акт IV — Аид",
    "Акт V — Рагнарёк",
    "Атлантида",
    "Акт VI — Вечные угли",
    "Мод / Своя карта",
    "Другое",
];

pub const SPEED_OPTIONS: &[&str] = &["Обычная", "Быстрая", "Очень быстрая"];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct RoutePreset {
    pub schema_version: u32,
    pub name: String,
    pub act: String,
    pub fountain: String,
    pub location: String,
    pub game_speed: String,
    pub notes: String,
    pub wait_minutes: u32,
    pub move_pre_delay_ms: u64,
    pub move_post_delay_ms: u64,
    pub use_recorded_delays: bool,
    pub buff_keys: String,
    pub pixel_mode: PixelMode,
    pub waypoints: Vec<Waypoint>,
}

impl Default for RoutePreset {
    fn default() -> Self {
        Self {
            schema_version: 1,
            name: "Новый маршрут".to_string(),
            act: ACT_OPTIONS[0].to_string(),
            fountain: String::new(),
            location: String::new(),
            game_speed: SPEED_OPTIONS[2].to_string(),
            notes: String::new(),
            wait_minutes: 10,
            move_pre_delay_ms: 350,
            move_post_delay_ms: 1600,
            use_recorded_delays: true,
            buff_keys: "1, 2, 3".to_string(),
            pixel_mode: PixelMode::Disabled,
            waypoints: Vec::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct RouteEntry {
    pub preset: RoutePreset,
    pub file_path: Option<PathBuf>,
    pub builtin: bool,
}

impl RouteEntry {
    pub fn display_label(&self) -> String {
        let prefix = if self.builtin {
            "[Базовый] "
        } else {
            ""
        };
        format!(
            "{}{} ({} ш.)",
            prefix,
            self.preset.name,
            self.preset.waypoints.len()
        )
    }
}

#[derive(Debug, Clone)]
pub struct RouteMetaDraft {
    pub name: String,
    pub act: String,
    pub fountain: String,
    pub location: String,
    pub game_speed: String,
    pub notes: String,
}

impl Default for RouteMetaDraft {
    fn default() -> Self {
        Self {
            name: "Мой маршрут".to_string(),
            act: ACT_OPTIONS[1].to_string(),
            fountain: String::new(),
            location: String::new(),
            game_speed: SPEED_OPTIONS[2].to_string(),
            notes: String::new(),
        }
    }
}

impl RouteMetaDraft {
    pub fn from_preset(p: &RoutePreset) -> Self {
        Self {
            name: p.name.clone(),
            act: if p.act.trim().is_empty() {
                ACT_OPTIONS[8].to_string()
            } else {
                p.act.clone()
            },
            fountain: p.fountain.clone(),
            location: p.location.clone(),
            game_speed: if p.game_speed.trim().is_empty() {
                SPEED_OPTIONS[0].to_string()
            } else {
                p.game_speed.clone()
            },
            notes: p.notes.clone(),
        }
    }
}

pub fn routes_dir() -> PathBuf {
    BotConfig::exe_dir().join("routes")
}

pub fn builtin_routes() -> Vec<RouteEntry> {
    let classic = RoutePreset {
        schema_version: 1,
        name: "Стандарт: Bot of Thanatos".to_string(),
        act: ACT_OPTIONS[1].to_string(),
        fountain: "Фонтан сохранения _Firewall".to_string(),
        location: "Гробница (оригинальный маршрут)".to_string(),
        game_speed: SPEED_OPTIONS[0].to_string(),
        notes: "Оригинальные 26 шагов под героя _Firewall на обычной скорости игры.".to_string(),
        wait_minutes: 10,
        move_pre_delay_ms: 500,
        move_post_delay_ms: 2000,
        use_recorded_delays: false,
        buff_keys: "1, 2, 3".to_string(),
        pixel_mode: PixelMode::Disabled,
        waypoints: default_waypoints(),
    };

    let tomb_fast = RoutePreset {
        schema_version: 1,
        name: "Гробница — быстрая скорость".to_string(),
        act: ACT_OPTIONS[1].to_string(),
        fountain: "Фонтан сохранения _Firewall".to_string(),
        location: "Гробница (21 шаг)".to_string(),
        game_speed: SPEED_OPTIONS[2].to_string(),
        notes: "Записан под «Очень быстрая» скорость игры и героя _Firewall.".to_string(),
        wait_minutes: 10,
        move_pre_delay_ms: 350,
        move_post_delay_ms: 1600,
        use_recorded_delays: false,
        buff_keys: "1, 2, 3".to_string(),
        pixel_mode: PixelMode::Disabled,
        waypoints: vec![
            Waypoint::new(477, 333),
            Waypoint::new(1624, 88),
            Waypoint::new(1615, 112),
            Waypoint::new(1564, 374),
            Waypoint::new(1368, 405),
            Waypoint::new(1471, 286),
            Waypoint::new(1352, 375),
            Waypoint::new(1599, 348),
            Waypoint::new(1719, 190),
            Waypoint::new(1773, 376),
            Waypoint::new(1624, 247),
            Waypoint::new(1381, 394),
            Waypoint::new(1488, 329),
            Waypoint::new(1552, 295),
            Waypoint::new(1889, 253),
            Waypoint::new(1527, 333),
            Waypoint::new(1263, 136),
            Waypoint::new(1267, 253),
            Waypoint::new(1738, 407),
            Waypoint::new(256, 943),
            Waypoint::new(1245, 932),
        ],
    };

    let dense_spot = RoutePreset {
        schema_version: 1,
        name: "Плотная локация — 29 шагов".to_string(),
        act: ACT_OPTIONS[8].to_string(),
        fountain: "Укажи фонтан в описании и сохрани".to_string(),
        location: "Пользовательская локация (29 шагов)".to_string(),
        game_speed: SPEED_OPTIONS[2].to_string(),
        notes: "Готовый 29-шаговый забег. Уточни Акт/Фонтан и сохрани в routes\\, чтобы делиться."
            .to_string(),
        wait_minutes: 0,
        move_pre_delay_ms: 350,
        move_post_delay_ms: 1600,
        use_recorded_delays: false,
        buff_keys: "1, 2, 3".to_string(),
        pixel_mode: PixelMode::Disabled,
        waypoints: vec![
            Waypoint::new(1843, 596),
            Waypoint::new(1833, 395),
            Waypoint::new(1815, 348),
            Waypoint::new(1761, 302),
            Waypoint::new(1694, 898),
            Waypoint::new(1023, 925),
            Waypoint::new(1076, 931),
            Waypoint::new(1240, 920),
            Waypoint::new(1354, 929),
            Waypoint::new(1143, 928),
            Waypoint::new(1117, 947),
            Waypoint::new(1060, 940),
            Waypoint::new(1044, 936),
            Waypoint::new(1134, 938),
            Waypoint::new(871, 950),
            Waypoint::new(744, 956),
            Waypoint::new(865, 952),
            Waypoint::new(846, 938),
            Waypoint::new(875, 934),
            Waypoint::new(981, 946),
            Waypoint::new(1055, 953),
            Waypoint::new(1242, 971),
            Waypoint::new(1305, 979),
            Waypoint::new(1161, 958),
            Waypoint::new(1876, 530),
            Waypoint::new(1254, 124),
            Waypoint::new(1866, 533),
            Waypoint::new(1528, 614),
            Waypoint::new(378, 639),
        ],
    };

    let giza_sphinx_towers = RoutePreset {
        schema_version: 1,
        name: "Гиза: Сфинкс — башни (12 шагов)".to_string(),
        act: ACT_OPTIONS[1].to_string(),
        fountain: "Гиза — первый фонтан внутри Сфинкса".to_string(),
        location: "Великий Сфинкс (зал с башнями)".to_string(),
        game_speed: SPEED_OPTIONS[2].to_string(),
        notes: "Проверенный ночной маршрут: 20 и 21 забег без ошибок (~20 000 убийств за 11 ч). Герой _Firewall, баффы 1-2-3, 15 мин на точке."
            .to_string(),
        wait_minutes: 15,
        move_pre_delay_ms: 500,
        move_post_delay_ms: 2000,
        use_recorded_delays: false,
        buff_keys: "1, 2, 3".to_string(),
        pixel_mode: PixelMode::Disabled,
        waypoints: vec![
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
        ],
    };

    vec![
        RouteEntry {
            preset: classic,
            file_path: None,
            builtin: true,
        },
        RouteEntry {
            preset: giza_sphinx_towers,
            file_path: None,
            builtin: true,
        },
        RouteEntry {
            preset: tomb_fast,
            file_path: None,
            builtin: true,
        },
        RouteEntry {
            preset: dense_spot,
            file_path: None,
            builtin: true,
        },
    ]
}

pub fn load_all_routes() -> Vec<RouteEntry> {
    let mut entries = builtin_routes();
    let dir = routes_dir();
    if let Ok(read_dir) = fs::read_dir(&dir) {
        let mut user_entries = Vec::new();
        for item in read_dir.flatten() {
            let path = item.path();
            if !path.is_file() {
                continue;
            }
            let is_json = path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("json"));
            if !is_json {
                continue;
            }
            let Ok(raw) = fs::read_to_string(&path) else {
                continue;
            };
            let Ok(mut preset) = serde_json::from_str::<RoutePreset>(&raw) else {
                continue;
            };
            if preset.waypoints.is_empty() {
                continue;
            }
            if preset.name.trim().is_empty() {
                preset.name = path
                    .file_stem()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| "Без названия".to_string());
            }
            user_entries.push(RouteEntry {
                preset,
                file_path: Some(path),
                builtin: false,
            });
        }
        user_entries.sort_by_key(|e| e.preset.name.to_lowercase());
        entries.extend(user_entries);
    }
    entries
}

pub fn build_preset_from_config(cfg: &BotConfig, meta: &RouteMetaDraft) -> RoutePreset {
    let clean_name = if meta.name.trim().is_empty() {
        "Мой маршрут".to_string()
    } else {
        meta.name.trim().to_string()
    };
    RoutePreset {
        schema_version: 1,
        name: clean_name,
        act: meta.act.trim().to_string(),
        fountain: meta.fountain.trim().to_string(),
        location: meta.location.trim().to_string(),
        game_speed: meta.game_speed.trim().to_string(),
        notes: meta.notes.trim().to_string(),
        wait_minutes: cfg.tomb_minutes,
        move_pre_delay_ms: cfg.move_pre_delay_ms,
        move_post_delay_ms: cfg.move_post_delay_ms,
        use_recorded_delays: cfg.use_recorded_step_delays,
        buff_keys: cfg.buff_keys.clone(),
        pixel_mode: cfg.pixel_mode,
        waypoints: cfg.coords.waypoints.clone(),
    }
}

pub fn apply_preset_to_config(preset: &RoutePreset, cfg: &mut BotConfig) {
    if !preset.waypoints.is_empty() {
        cfg.coords.waypoints = preset.waypoints.clone();
    }
    cfg.tomb_minutes = preset.wait_minutes;
    cfg.move_pre_delay_ms = preset.move_pre_delay_ms.clamp(50, 3000);
    cfg.move_post_delay_ms = preset.move_post_delay_ms.clamp(200, 5000);
    cfg.use_recorded_step_delays = preset.use_recorded_delays;
    if !preset.buff_keys.trim().is_empty() {
        cfg.buff_keys = preset.buff_keys.clone();
    }
    cfg.pixel_mode = preset.pixel_mode;
    cfg.active_route_name = preset.name.clone();
}

pub fn save_route_preset(preset: &RoutePreset) -> Result<PathBuf, String> {
    if preset.waypoints.is_empty() {
        return Err("Нельзя сохранить пустой маршрут (0 точек)".to_string());
    }
    let dir = routes_dir();
    fs::create_dir_all(&dir)
        .map_err(|e| format!("Не удалось создать папку {}: {}", dir.display(), e))?;
    let stem = sanitize_filename(&preset.name);
    let path = dir.join(format!("{}.json", stem));
    let pretty = serde_json::to_string_pretty(preset).map_err(|e| e.to_string())?;
    fs::write(&path, pretty)
        .map_err(|e| format!("Не удалось сохранить {}: {}", path.display(), e))?;
    Ok(path)
}

pub fn delete_route_file(path: &Path) -> Result<(), String> {
    fs::remove_file(path).map_err(|e| format!("Не удалось удалить {}: {}", path.display(), e))
}

pub fn export_preset_json(preset: &RoutePreset) -> Result<String, String> {
    if preset.waypoints.is_empty() {
        return Err("Маршрут пуст — нечего копировать".to_string());
    }
    serde_json::to_string_pretty(preset).map_err(|e| e.to_string())
}

pub fn import_preset_json(raw: &str) -> Result<RoutePreset, String> {
    let trimmed = raw.trim().trim_start_matches('\u{FEFF}');
    let start = trimmed
        .find('{')
        .ok_or_else(|| "В буфере обмена нет JSON маршрута (не найдена '{')".to_string())?;
    let end = trimmed
        .rfind('}')
        .ok_or_else(|| "В буфере обмена повреждён JSON маршрута (нет '}')".to_string())?;
    if end <= start {
        return Err("Некорректный JSON маршрута".to_string());
    }
    let json_slice = &trimmed[start..=end];
    let mut preset: RoutePreset = serde_json::from_str(json_slice)
        .map_err(|e| format!("Не удалось разобрать маршрут из JSON: {}", e))?;
    if preset.waypoints.is_empty() {
        return Err("Импортированный маршрут не содержит точек (waypoints пуст)".to_string());
    }
    if preset.name.trim().is_empty() {
        preset.name = "Импортированный маршрут".to_string();
    }
    Ok(preset)
}

fn sanitize_filename(name: &str) -> String {
    let mut out = String::new();
    for ch in name.trim().chars() {
        let forbidden = matches!(
            ch,
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' | '\0'..='\x1f'
        );
        if forbidden {
            out.push('_');
        } else {
            out.push(ch);
        }
    }
    let cleaned = out.trim().trim_matches('.').to_string();
    if cleaned.is_empty() {
        "route".to_string()
    } else if cleaned.chars().count() > 64 {
        cleaned.chars().take(64).collect()
    } else {
        cleaned
    }
}
