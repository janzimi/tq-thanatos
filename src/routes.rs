use crate::config::{default_waypoints, BotConfig, PixelMode, Waypoint};
use crate::i18n::Lang;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

pub const BUILTIN_GIZA_NAME: &str = "Гиза: Сфинкс — башни (12 шагов)";
pub const BUILTIN_PARNASSUS_NAME: &str = "Парнасс — под мод (21 шаг)";

pub const ACT_PAIRS: &[(&str, &str)] = &[
    ("Акт I — Греция", "Act I — Greece"),
    ("Акт II — Египет", "Act II — Egypt"),
    ("Акт III — Восток", "Act III — Orient"),
    ("Акт IV — Аид", "Act IV — Hades"),
    ("Акт V — Рагнарёк", "Act V — Ragnarok"),
    ("Атлантида", "Atlantis"),
    ("Акт VI — Вечные угли", "Act VI — Eternal Embers"),
    ("Мод / Своя карта", "Mod / Custom Map"),
    ("Другое", "Other"),
];

pub const SPEED_PAIRS: &[(&str, &str)] = &[
    ("Обычная", "Normal"),
    ("Быстрая", "Fast"),
    ("Очень быстрая", "Very Fast"),
];

pub fn display_act(raw: &str, lang: Lang) -> String {
    let trimmed = raw.trim();
    for &(ru, en) in ACT_PAIRS {
        if trimmed.eq_ignore_ascii_case(ru) || trimmed.eq_ignore_ascii_case(en) {
            return lang.tr(ru, en).to_string();
        }
    }
    trimmed.to_string()
}

pub fn display_speed(raw: &str, lang: Lang) -> String {
    let trimmed = raw.trim();
    for &(ru, en) in SPEED_PAIRS {
        if trimmed.eq_ignore_ascii_case(ru) || trimmed.eq_ignore_ascii_case(en) {
            return lang.tr(ru, en).to_string();
        }
    }
    trimmed.to_string()
}

pub fn display_route_name(name: &str, lang: Lang) -> String {
    if name == BUILTIN_GIZA_NAME {
        lang.tr(BUILTIN_GIZA_NAME, "Giza: Sphinx — Towers (12 steps)")
            .to_string()
    } else if name == BUILTIN_PARNASSUS_NAME {
        lang.tr(BUILTIN_PARNASSUS_NAME, "Parnassus — Mod Route (21 steps)")
            .to_string()
    } else {
        name.to_string()
    }
}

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
            act: ACT_PAIRS[0].0.to_string(),
            fountain: String::new(),
            location: String::new(),
            game_speed: SPEED_PAIRS[2].0.to_string(),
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
    pub fn display_label(&self, lang: Lang) -> String {
        let prefix = if self.builtin {
            lang.tr("[Базовый] ", "[Built-in] ")
        } else {
            ""
        };
        format!(
            "{}{} ({} {})",
            prefix,
            display_route_name(&self.preset.name, lang),
            self.preset.waypoints.len(),
            lang.tr("ш.", "steps")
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

impl RouteMetaDraft {
    pub fn default_for(lang: Lang) -> Self {
        Self {
            name: lang.tr("Мой маршрут", "My Route").to_string(),
            act: lang.tr(ACT_PAIRS[1].0, ACT_PAIRS[1].1).to_string(),
            fountain: String::new(),
            location: String::new(),
            game_speed: lang.tr(SPEED_PAIRS[2].0, SPEED_PAIRS[2].1).to_string(),
            notes: String::new(),
        }
    }

    pub fn from_preset(p: &RoutePreset, lang: Lang) -> Self {
        if lang == Lang::En && p.name == BUILTIN_GIZA_NAME {
            return Self {
                name: "Giza: Sphinx — Towers (12 steps)".to_string(),
                act: ACT_PAIRS[1].1.to_string(),
                fountain: "Giza — first fountain inside the Sphinx".to_string(),
                location: "Great Sphinx (tower hall)".to_string(),
                game_speed: SPEED_PAIRS[2].1.to_string(),
                notes: "Verified overnight vanilla route: 20 and 21 consecutive runs with 0 errors (~20,000 kills in 11h). Hero _Firewall, buffs 1-2-3, 15 min on spot."
                    .to_string(),
            };
        }
        if lang == Lang::En && p.name == BUILTIN_PARNASSUS_NAME {
            return Self {
                name: "Parnassus — Mod Route (21 steps)".to_string(),
                act: ACT_PAIRS[0].1.to_string(),
                fountain: "Parnassus Highlands".to_string(),
                location: "Parnassus".to_string(),
                game_speed: SPEED_PAIRS[2].1.to_string(),
                notes: "Verified fast mod route: 145 consecutive runs with 0 errors (3h 49m, ~94s/run). Enable 2 mod clicks in calibration (delays 4s and 2s), buffs 1-2-3, 0 min on spot."
                    .to_string(),
            };
        }
        let act = if p.act.trim().is_empty() {
            lang.tr(ACT_PAIRS[8].0, ACT_PAIRS[8].1).to_string()
        } else {
            display_act(&p.act, lang)
        };
        let game_speed = if p.game_speed.trim().is_empty() {
            lang.tr(SPEED_PAIRS[0].0, SPEED_PAIRS[0].1).to_string()
        } else {
            display_speed(&p.game_speed, lang)
        };
        Self {
            name: p.name.clone(),
            act,
            fountain: p.fountain.clone(),
            location: p.location.clone(),
            game_speed,
            notes: p.notes.clone(),
        }
    }
}

pub fn routes_dir() -> PathBuf {
    BotConfig::exe_dir().join("routes")
}

pub fn builtin_routes() -> Vec<RouteEntry> {
    let giza_sphinx_towers = RoutePreset {
        schema_version: 1,
        name: BUILTIN_GIZA_NAME.to_string(),
        act: ACT_PAIRS[1].0.to_string(),
        fountain: "Гиза — первый фонтан внутри Сфинкса".to_string(),
        location: "Великий Сфинкс (зал с башнями)".to_string(),
        game_speed: SPEED_PAIRS[2].0.to_string(),
        notes: "Проверенный ночной маршрут без модов: 20 и 21 забег без ошибок (~20 000 убийств за 11 ч). Герой _Firewall, баффы 1-2-3, 15 мин на точке."
            .to_string(),
        wait_minutes: 15,
        move_pre_delay_ms: 500,
        move_post_delay_ms: 2000,
        use_recorded_delays: false,
        buff_keys: "1, 2, 3".to_string(),
        pixel_mode: PixelMode::Disabled,
        waypoints: default_waypoints(),
    };

    let parnassus_mod = RoutePreset {
        schema_version: 1,
        name: BUILTIN_PARNASSUS_NAME.to_string(),
        act: ACT_PAIRS[0].0.to_string(),
        fountain: "Парнасское плато".to_string(),
        location: "Парнасс".to_string(),
        game_speed: SPEED_PAIRS[2].0.to_string(),
        notes: "Проверенный быстрый маршрут под мод: 145 забегов подряд без ошибок (3:49 ч, ~94 сек/забег). Включи 2 доп. клика мода в калибровке (паузы 4 и 2 сек), баффы 1-2-3, 0 мин на точке."
            .to_string(),
        wait_minutes: 0,
        move_pre_delay_ms: 500,
        move_post_delay_ms: 2000,
        use_recorded_delays: true,
        buff_keys: "1, 2, 3".to_string(),
        pixel_mode: PixelMode::Disabled,
        waypoints: vec![
            Waypoint::with_delay(1184, 817, 2052),
            Waypoint::with_delay(1715, 568, 2166),
            Waypoint::with_delay(1268, 163, 3529),
            Waypoint::with_delay(1670, 590, 2624),
            Waypoint::with_delay(1772, 668, 2053),
            Waypoint::with_delay(1695, 726, 2735),
            Waypoint::with_delay(1480, 822, 2919),
            Waypoint::with_delay(1668, 911, 2422),
            Waypoint::with_delay(1731, 528, 1853),
            Waypoint::with_delay(1212, 275, 2850),
            Waypoint::with_delay(1683, 830, 3094),
            Waypoint::with_delay(1359, 507, 2013),
            Waypoint::with_delay(1315, 998, 2379),
            Waypoint::with_delay(1227, 965, 1793),
            Waypoint::with_delay(958, 990, 1759),
            Waypoint::with_delay(1294, 899, 1479),
            Waypoint::with_delay(1619, 534, 1840),
            Waypoint::with_delay(1416, 332, 2531),
            Waypoint::with_delay(614, 72, 1859),
            Waypoint::with_delay(662, 227, 2397),
            Waypoint::with_delay(670, 243, 3906),
        ],
    };

    vec![
        RouteEntry {
            preset: giza_sphinx_towers,
            file_path: None,
            builtin: true,
        },
        RouteEntry {
            preset: parnassus_mod,
            file_path: None,
            builtin: true,
        },
    ]
}

pub fn load_all_routes(lang: Lang) -> Vec<RouteEntry> {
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
                    .unwrap_or_else(|| lang.tr("Без названия", "Untitled").to_string());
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

pub fn build_preset_from_config(cfg: &BotConfig, meta: &RouteMetaDraft, lang: Lang) -> RoutePreset {
    let clean_name = if meta.name.trim().is_empty() {
        lang.tr("Мой маршрут", "My Route").to_string()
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

pub fn save_route_preset(preset: &RoutePreset, lang: Lang) -> Result<PathBuf, String> {
    if preset.waypoints.is_empty() {
        let msg = lang.tr(
            "Нельзя сохранить пустой маршрут (0 точек)",
            "Cannot save an empty route (0 waypoints)",
        );
        return Err(msg.to_string());
    }
    let dir = routes_dir();
    fs::create_dir_all(&dir).map_err(|e| match lang {
        Lang::Ru => format!("Не удалось создать папку {}: {}", dir.display(), e),
        Lang::En => format!("Failed to create folder {}: {}", dir.display(), e),
    })?;
    let stem = sanitize_filename(&preset.name);
    let path = dir.join(format!("{}.json", stem));
    let pretty = serde_json::to_string_pretty(preset).map_err(|e| e.to_string())?;
    fs::write(&path, pretty).map_err(|e| match lang {
        Lang::Ru => format!("Не удалось сохранить {}: {}", path.display(), e),
        Lang::En => format!("Failed to save {}: {}", path.display(), e),
    })?;
    Ok(path)
}

pub fn delete_route_file(path: &Path, lang: Lang) -> Result<(), String> {
    fs::remove_file(path).map_err(|e| match lang {
        Lang::Ru => format!("Не удалось удалить {}: {}", path.display(), e),
        Lang::En => format!("Failed to delete {}: {}", path.display(), e),
    })
}

pub fn export_preset_json(preset: &RoutePreset, lang: Lang) -> Result<String, String> {
    if preset.waypoints.is_empty() {
        let msg = lang.tr(
            "Маршрут пуст — нечего копировать",
            "Route is empty — nothing to copy",
        );
        return Err(msg.to_string());
    }
    serde_json::to_string_pretty(preset).map_err(|e| e.to_string())
}

pub fn import_preset_json(raw: &str, lang: Lang) -> Result<RoutePreset, String> {
    let trimmed = raw.trim().trim_start_matches('\u{FEFF}');
    let start = trimmed.find('{').ok_or_else(|| {
        lang.tr(
            "В буфере обмена нет JSON маршрута (не найдена '{')",
            "Clipboard does not contain route JSON ('{' not found)",
        )
        .to_string()
    })?;
    let end = trimmed.rfind('}').ok_or_else(|| {
        lang.tr(
            "В буфере обмена повреждён JSON маршрута (нет '}')",
            "Route JSON in clipboard is incomplete ('}' not found)",
        )
        .to_string()
    })?;
    if end <= start {
        return Err(lang
            .tr("Некорректный JSON маршрута", "Invalid route JSON")
            .to_string());
    }
    let json_slice = &trimmed[start..=end];
    let mut preset: RoutePreset = serde_json::from_str(json_slice).map_err(|e| match lang {
        Lang::Ru => format!("Не удалось разобрать маршрут из JSON: {}", e),
        Lang::En => format!("Failed to parse route JSON: {}", e),
    })?;
    if preset.waypoints.is_empty() {
        let msg = lang.tr(
            "Импортированный маршрут не содержит точек (waypoints пуст)",
            "Imported route contains no waypoints",
        );
        return Err(msg.to_string());
    }
    if preset.name.trim().is_empty() {
        preset.name = lang
            .tr("Импортированный маршрут", "Imported Route")
            .to_string();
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
