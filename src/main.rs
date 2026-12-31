#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod bot;
mod config;
mod firewall;
mod i18n;
mod routes;
mod win_api;

use bot::{format_hms, BotController, BotSnapshot, BotState, CaptureTarget, RecordEvent};
use config::{
    BotConfig, CoordinatesConfig, ExtraClicksOrder, OptionalClick, PixelMode, Point2i, UiLanguage,
    Waypoint, BASE_HEIGHT, BASE_WIDTH,
};
use eframe::egui;
use firewall::{FirewallSource, InstallReport, SaveStatus};
use i18n::Lang;
use routes::{RouteEntry, RouteMetaDraft, ACT_PAIRS, SPEED_PAIRS};
use std::path::PathBuf;
use std::time::Duration;

const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Dashboard,
    Route,
    Settings,
    Guide,
}

struct CaptureUi<'a> {
    armed: Option<CaptureTarget>,
    bot: &'a BotController,
    lang: Lang,
}

struct ThanatosApp {
    config: BotConfig,
    bot: BotController,
    tab: Tab,
    show_about: bool,
    notice: Option<(String, bool)>,
    fw_source: FirewallSource,
    save_status: SaveStatus,
    backup_before_install: bool,
    last_install: Option<InstallReport>,
    route_record_move: bool,
    route_entries: Vec<RouteEntry>,
    selected_route_idx: Option<usize>,
    route_draft: RouteMetaDraft,
    expand_save_route: bool,
}

impl ThanatosApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        configure_fonts(&cc.egui_ctx);
        cc.egui_ctx.set_visuals(egui::Visuals::dark());
        let config = BotConfig::load();
        let lang = config.effective_lang();
        let bot = BotController::new(config.clone());
        let fw_source = firewall::detect_source();
        let save_dir = firewall::resolved_save_main_dir(&config);
        let save_status = firewall::inspect_save_dir(&save_dir);
        let route_entries = routes::load_all_routes(lang);

        let selected_route_idx = if !config.active_route_name.trim().is_empty() {
            route_entries
                .iter()
                .position(|e| e.preset.name == config.active_route_name)
        } else if !config.is_custom_route() {
            Some(0)
        } else {
            None
        };

        let route_draft = selected_route_idx
            .and_then(|idx| route_entries.get(idx))
            .map(|e| RouteMetaDraft::from_preset(&e.preset, lang))
            .unwrap_or_else(|| RouteMetaDraft::default_for(lang));

        Self {
            config,
            bot,
            tab: Tab::Dashboard,
            show_about: false,
            notice: None,
            fw_source,
            save_status,
            backup_before_install: true,
            last_install: None,
            route_record_move: true,
            route_entries,
            selected_route_idx,
            route_draft,
            expand_save_route: false,
        }
    }

    fn lang(&self) -> Lang {
        self.config.effective_lang()
    }

    fn on_language_changed(&mut self, show_notice: bool) {
        let lang = self.lang();
        self.sync_config();
        let _ = self.config.save();
        self.refresh_routes(None);
        if let Some(entry) = self
            .selected_route_idx
            .and_then(|idx| self.route_entries.get(idx))
            .cloned()
        {
            self.route_draft = RouteMetaDraft::from_preset(&entry.preset, lang);
        } else {
            self.route_draft.act = routes::display_act(&self.route_draft.act, lang);
            self.route_draft.game_speed = routes::display_speed(&self.route_draft.game_speed, lang);
        }
        if show_notice {
            self.notice = Some((
                lang.tr("Язык интерфейса: Русский", "Interface language: English")
                    .to_string(),
                false,
            ));
        }
    }

    fn refresh_save_status(&mut self) {
        self.fw_source = firewall::detect_source();
        let save_dir = firewall::resolved_save_main_dir(&self.config);
        self.save_status = firewall::inspect_save_dir(&save_dir);
    }

    fn refresh_routes(&mut self, select_by_name: Option<&str>) {
        let lang = self.lang();
        self.route_entries = routes::load_all_routes(lang);
        let target_name = select_by_name.map(str::to_string).or_else(|| {
            if self.config.active_route_name.trim().is_empty() {
                None
            } else {
                Some(self.config.active_route_name.clone())
            }
        });
        self.selected_route_idx = target_name.and_then(|name| {
            self.route_entries
                .iter()
                .position(|e| e.preset.name == name)
        });
    }

    fn select_route(&mut self, idx: usize) {
        let Some(entry) = self.route_entries.get(idx).cloned() else {
            return;
        };
        let lang = self.lang();
        self.bot.stop_route_recording();
        routes::apply_preset_to_config(&entry.preset, &mut self.config);
        self.selected_route_idx = Some(idx);
        self.route_draft = RouteMetaDraft::from_preset(&entry.preset, lang);
        self.sync_config();
        let _ = self.config.save();
        let route_name = routes::display_route_name(&entry.preset.name, lang);
        let steps = entry.preset.waypoints.len();
        self.notice = Some((
            match lang {
                Lang::Ru => format!("Выбран маршрут «{}» ({} шагов)", route_name, steps),
                Lang::En => format!("Selected route \"{}\" ({} steps)", route_name, steps),
            },
            false,
        ));
    }

    fn save_current_route_file(&mut self) {
        let lang = self.lang();
        let preset = routes::build_preset_from_config(&self.config, &self.route_draft, lang);
        match routes::save_route_preset(&preset, lang) {
            Ok(path) => {
                self.config.active_route_name = preset.name.clone();
                self.route_draft.name = preset.name.clone();
                self.sync_config();
                let _ = self.config.save();
                self.refresh_routes(Some(&preset.name));
                let file_name = path
                    .file_name()
                    .map(|f| f.to_string_lossy().to_string())
                    .unwrap_or_else(|| path.display().to_string());
                self.notice = Some((
                    match lang {
                        Lang::Ru => format!("Маршрут сохранён в {}", file_name),
                        Lang::En => format!("Route saved to {}", file_name),
                    },
                    false,
                ));
            }
            Err(err) => {
                self.notice = Some((err, true));
            }
        }
    }

    fn import_route_from_clipboard(&mut self) {
        let lang = self.lang();
        let Some(raw) = win_api::get_clipboard_text() else {
            self.notice = Some((
                lang.tr(
                    "Буфер обмена пуст или не содержит текст",
                    "Clipboard is empty or does not contain text",
                )
                .to_string(),
                true,
            ));
            return;
        };
        match routes::import_preset_json(&raw, lang) {
            Ok(preset) => match routes::save_route_preset(&preset, lang) {
                Ok(_) => {
                    routes::apply_preset_to_config(&preset, &mut self.config);
                    self.route_draft = RouteMetaDraft::from_preset(&preset, lang);
                    self.sync_config();
                    let _ = self.config.save();
                    self.refresh_routes(Some(&preset.name));
                    self.notice = Some((
                        match lang {
                            Lang::Ru => format!(
                                "Импортирован маршрут «{}» ({} шагов) и сохранён в routes\\",
                                preset.name,
                                preset.waypoints.len()
                            ),
                            Lang::En => format!(
                                "Imported route \"{}\" ({} steps) and saved to routes\\",
                                preset.name,
                                preset.waypoints.len()
                            ),
                        },
                        false,
                    ));
                }
                Err(err) => {
                    self.notice = Some((err, true));
                }
            },
            Err(err) => {
                self.notice = Some((err, true));
            }
        }
    }

    fn run_install_firewall(&mut self) {
        let lang = self.lang();
        let save_dir = firewall::resolved_save_main_dir(&self.config);
        match firewall::install_firewall(
            &self.fw_source,
            &save_dir,
            self.backup_before_install,
            lang,
        ) {
            Ok(report) => {
                let size = firewall::format_bytes(report.bytes_written, lang);
                let msg = match lang {
                    Lang::Ru => format!(
                        "_Firewall установлен ({} файлов, {}) — перезапусти Titan Quest, если он был открыт",
                        report.files_written, size
                    ),
                    Lang::En => format!(
                        "_Firewall installed ({} files, {}) — restart Titan Quest if it was running",
                        report.files_written, size
                    ),
                };
                self.last_install = Some(report);
                self.refresh_save_status();
                self.notice = Some((msg, false));
            }
            Err(err) => {
                self.notice = Some((err, true));
            }
        }
    }

    fn sync_config(&mut self) {
        self.bot.update_config(self.config.clone());
    }

    fn save_config(&mut self) {
        let lang = self.lang();
        self.sync_config();
        match self.config.save() {
            Ok(()) => {
                self.notice = Some((
                    lang.tr(
                        "Настройки сохранены в tq-thanatos.json",
                        "Settings saved to tq-thanatos.json",
                    )
                    .to_string(),
                    false,
                ));
            }
            Err(e) => {
                self.notice = Some((
                    match lang {
                        Lang::Ru => format!("Ошибка сохранения: {}", e),
                        Lang::En => format!("Save error: {}", e),
                    },
                    true,
                ));
            }
        }
    }
}

impl Drop for ThanatosApp {
    fn drop(&mut self) {
        self.bot.shutdown();
    }
}

fn configure_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\segoeui.ttf") {
        fonts
            .font_data
            .insert("segoe_ui".to_owned(), egui::FontData::from_owned(bytes));
        if let Some(family) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
            family.insert(0, "segoe_ui".to_owned());
        }
    }
    ctx.set_fonts(fonts);
}

impl eframe::App for ThanatosApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        ctx.request_repaint_after(Duration::from_millis(120));

        // Применяем координаты, если нажата F9 в режиме калибровки кнопки
        if let Some((target, pt)) = self.bot.take_captured() {
            match target {
                CaptureTarget::ModClick1 => {
                    self.config.coords.mod_click_1.point = pt;
                    self.config.coords.mod_click_1.enabled = true;
                }
                CaptureTarget::ModClick2 => {
                    self.config.coords.mod_click_2.point = pt;
                    self.config.coords.mod_click_2.enabled = true;
                }
                CaptureTarget::CharSelect => self.config.coords.char_select = pt,
                CaptureTarget::StartGame => self.config.coords.start_game = pt,
                CaptureTarget::MinimapPixel => self.config.coords.minimap_pixel = pt,
                CaptureTarget::ExitMenu => self.config.coords.exit_menu = pt,
                CaptureTarget::ExitConfirm1 => self.config.coords.exit_confirm_1 = pt,
                CaptureTarget::ExitConfirm2 => self.config.coords.exit_confirm_2 = pt,
            }
            let lang = self.lang();
            self.sync_config();
            self.notice = Some((
                match lang {
                    Lang::Ru => format!(
                        "Захвачено ({}, {}) для «{}» — нажми «Сохранить»",
                        pt.x,
                        pt.y,
                        target.label(lang)
                    ),
                    Lang::En => format!(
                        "Captured ({}, {}) for \"{}\" — click Save",
                        pt.x,
                        pt.y,
                        target.label(lang)
                    ),
                },
                false,
            ));
        }

        // Применяем события записи маршрута (точки + реальные паузы между нажатиями F9)
        let rec_events = self.bot.take_record_events();
        if !rec_events.is_empty() {
            let mut finished = false;
            for ev in rec_events {
                match ev {
                    RecordEvent::Push {
                        x,
                        y,
                        prev_delay_ms,
                    } => {
                        if let Some(ms) = prev_delay_ms {
                            if let Some(last) = self.config.coords.waypoints.last_mut() {
                                last.delay_ms = Some(ms);
                            }
                        }
                        self.config.coords.waypoints.push(Waypoint::new(x, y));
                    }
                    RecordEvent::FinishLast { last_delay_ms } => {
                        if let Some(last) = self.config.coords.waypoints.last_mut() {
                            last.delay_ms = Some(last_delay_ms);
                        }
                        finished = true;
                    }
                }
            }
            if self.config.pixel_mode != PixelMode::Disabled {
                self.config.pixel_mode = PixelMode::Disabled;
            }
            self.config.use_recorded_step_delays = true;
            self.selected_route_idx = None;
            self.sync_config();
            let lang = self.lang();
            let total = self.config.coords.waypoints.len();
            if finished {
                self.expand_save_route = true;
                self.notice = Some((
                    match lang {
                        Lang::Ru => format!(
                            "Запись завершена ({} шагов с ритмом) — заполни описание и сохрани маршрут",
                            total
                        ),
                        Lang::En => format!(
                            "Recording finished ({} steps with timing) — fill in details and save the route",
                            total
                        ),
                    },
                    false,
                ));
            } else {
                self.notice = Some((
                    match lang {
                        Lang::Ru => format!("Записано шагов маршрута: {} (F10 — завершить)", total),
                        Lang::En => format!("Recorded route steps: {} (F10 to finish)", total),
                    },
                    false,
                ));
            }
        }

        let snap = self.bot.snapshot();
        let lang = self.lang();
        let mut toggle_lang_clicked = false;

        egui::TopBottomPanel::top("top_nav").show(ctx, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.heading(format!("Bot of Thanatos v{}", APP_VERSION));
                ui.separator();
                ui.selectable_value(&mut self.tab, Tab::Dashboard, lang.tr("Запуск", "Start"));
                ui.selectable_value(&mut self.tab, Tab::Route, lang.tr("Маршрут", "Route"));
                ui.selectable_value(
                    &mut self.tab,
                    Tab::Settings,
                    lang.tr("Настройки", "Settings"),
                );
                ui.selectable_value(&mut self.tab, Tab::Guide, lang.tr("Инструкция", "Guide"));

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .selectable_label(self.show_about, lang.tr("О программе", "About"))
                        .clicked()
                    {
                        self.show_about = !self.show_about;
                    }

                    let lang_btn_text = lang.tr("RU", "EN");
                    let lang_tooltip = lang.tr(
                        "Язык: Русский — нажми, чтобы переключить на English",
                        "Language: English — click to switch to Русский",
                    );
                    if ui
                        .button(egui::RichText::new(lang_btn_text).strong())
                        .on_hover_text(lang_tooltip)
                        .clicked()
                    {
                        toggle_lang_clicked = true;
                    }
                });
            });
            ui.add_space(4.0);
        });

        if toggle_lang_clicked {
            self.config.language = match lang {
                Lang::Ru => UiLanguage::En,
                Lang::En => UiLanguage::Ru,
            };
            self.on_language_changed(true);
        }

        let lang = self.lang();

        egui::TopBottomPanel::bottom("bottom_bar").show(ctx, |ui| {
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(lang.tr(
                        "F6 — Старт | F8 — Пауза | F10 — Стоп",
                        "F6 — Start | F8 — Pause | F10 — Stop",
                    ))
                    .small()
                    .color(egui::Color32::from_rgb(160, 165, 175)),
                );
                if let Some((msg, is_err)) = &self.notice {
                    ui.separator();
                    let color = if *is_err {
                        egui::Color32::from_rgb(235, 100, 100)
                    } else {
                        egui::Color32::from_rgb(115, 210, 140)
                    };
                    ui.label(egui::RichText::new(msg).small().color(color));
                }
            });
            ui.add_space(2.0);
        });

        egui::CentralPanel::default().show(ctx, |ui| match self.tab {
            Tab::Dashboard => self.render_dashboard(ui, &snap),
            Tab::Route => self.render_route(ui, &snap),
            Tab::Settings => self.render_settings(ui),
            Tab::Guide => self.render_guide(ui),
        });

        self.render_about_window(ctx, lang);
    }
}

impl ThanatosApp {
    fn render_about_window(&mut self, ctx: &egui::Context, lang: Lang) {
        if !self.show_about {
            return;
        }
        let mut open = self.show_about;
        let mut close_clicked = false;
        egui::Window::new(lang.tr("О программе", "About"))
            .id(egui::Id::new("about_window"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(480.0)
            .show(ctx, |ui| {
                ui.heading(format!("Titan Quest — Bot of Thanatos v{}", APP_VERSION));
                ui.label(
                    egui::RichText::new(lang.tr(
                        "Портативная Windows-утилита на Rust для автоматического фарма достижения Avatar of Thanatos (500 000 убийств).",
                        "Portable Rust Windows utility for automatically farming the Avatar of Thanatos achievement (500,000 kills).",
                    ))
                    .small()
                    .color(egui::Color32::from_rgb(175, 180, 190)),
                );
                ui.label(
                    egui::RichText::new(lang.tr("Лицензия: MIT", "License: MIT"))
                        .small()
                        .color(egui::Color32::from_rgb(145, 150, 160)),
                );

                ui.add_space(8.0);
                ui.separator();
                ui.add_space(4.0);

                ui.label(egui::RichText::new(lang.tr(
                    "Автор и исходный код",
                    "Author & Source Code",
                )).strong());
                ui.horizontal_wrapped(|ui| {
                    ui.label("GitHub:");
                    ui.hyperlink_to(i18n::URL_GITHUB, i18n::URL_GITHUB);
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label(lang.tr("GitVerse (зеркало):", "GitVerse (mirror):"));
                    ui.hyperlink_to(i18n::URL_GITVERSE, i18n::URL_GITVERSE);
                });

                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(lang.tr(
                        "Тестирование и проверенные маршруты",
                        "Testing & Verified Routes",
                    ))
                    .strong(),
                );
                ui.horizontal_wrapped(|ui| {
                    ui.label(lang.tr(
                        "Спасибо за длительные тесты, идеи и проверенные маршруты:",
                        "Special thanks for long-run testing, feedback, and verified routes:",
                    ));
                    ui.hyperlink_to(
                        format!("{} (Steam)", i18n::TESTER_NAME),
                        i18n::URL_TESTER_STEAM,
                    );
                });

                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(lang.tr("Первоисточник идеи", "Original Inspiration"))
                        .strong(),
                );
                ui.label(lang.tr(
                    "Идея проекта и персонаж _Firewall вдохновлены оригинальным скриптом Carnisthor:",
                    "Project concept and _Firewall save are inspired by Carnisthor's original script:",
                ));
                ui.horizontal_wrapped(|ui| {
                    ui.label("GitHub:");
                    ui.hyperlink_to("Carnisthor/Bot-of-Thanatos", i18n::URL_ORIGINAL_REPO);
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label(lang.tr("Steam-гайд (100% достижений):", "Steam Guide (100% achievements):"));
                    ui.hyperlink_to(
                        lang.tr("Открыть гайд в Steam", "Open Steam Guide"),
                        i18n::URL_ORIGINAL_GUIDE,
                    );
                });

                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(lang.tr("Полезные материалы", "Useful Resources")).strong(),
                );
                ui.horizontal_wrapped(|ui| {
                    ui.label(lang.tr("Статья про мод в Steam:", "Steam guide about the mod:"));
                    ui.hyperlink_to(
                        lang.tr("Открыть статью про мод", "Open Mod Guide"),
                        i18n::URL_MOD_GUIDE,
                    );
                });

                ui.add_space(10.0);
                ui.separator();
                ui.add_space(4.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(lang.tr("Закрыть", "Close")).clicked() {
                        close_clicked = true;
                    }
                });
            });
        self.show_about = open && !close_clicked;
    }

    fn render_dashboard(&mut self, ui: &mut egui::Ui, snap: &BotSnapshot) {
        let lang = self.lang();

        if snap.input_blocked_warning {
            let msg = match lang {
                Lang::Ru => format!(
                    "Windows заблокировала ввод в игру! Закрой программу и запусти tq-thanatos-v{}.exe от имени администратора.",
                    APP_VERSION
                ),
                Lang::En => format!(
                    "Windows blocked game input! Close the app and run tq-thanatos-v{}.exe as Administrator.",
                    APP_VERSION
                ),
            };
            warn_banner(ui, &msg);
            ui.add_space(6.0);
        }

        if let Some(err) = &snap.last_error {
            warn_banner(ui, err);
            ui.add_space(6.0);
        }

        if !self.save_status.firewall_installed {
            egui::Frame::group(ui.style())
                .fill(egui::Color32::from_rgb(35, 55, 82))
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            egui::RichText::new(lang.tr(
                                "Персонаж _Firewall ещё не установлен в сохранения Titan Quest.",
                                "Character _Firewall is not installed in Titan Quest saves yet.",
                            ))
                            .strong()
                            .color(egui::Color32::from_rgb(175, 220, 255)),
                        );
                        if self.fw_source.is_available()
                            && ui
                                .button(lang.tr("Установить _Firewall", "Install _Firewall"))
                                .clicked()
                        {
                            self.run_install_firewall();
                        }
                        if ui
                            .button(lang.tr("Настроить папку", "Configure folder"))
                            .clicked()
                        {
                            self.tab = Tab::Settings;
                        }
                    });
                });
            ui.add_space(6.0);
        }

        let (sw, sh) = snap.screen_size;
        let is_1080p = sw == BASE_WIDTH && sh == BASE_HEIGHT;
        if !is_1080p && !self.config.scale_to_screen {
            egui::Frame::group(ui.style())
                .fill(egui::Color32::from_rgb(65, 48, 22))
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        let res_msg = match lang {
                            Lang::Ru => format!(
                                "Экран {}x{} (эталон: 1920x1080). Включи авто-масштабирование координат.",
                                sw, sh
                            ),
                            Lang::En => format!(
                                "Screen {}x{} (reference: 1920x1080). Enable coordinate auto-scaling.",
                                sw, sh
                            ),
                        };
                        ui.label(
                            egui::RichText::new(res_msg)
                                .color(egui::Color32::from_rgb(255, 215, 130)),
                        );
                        if ui.button(lang.tr("Включить", "Enable")).clicked() {
                            self.config.scale_to_screen = true;
                            self.sync_config();
                        }
                    });
                });
            ui.add_space(6.0);
        }

        // Карточка состояния и управления
        let (badge_text, badge_color) = match snap.state {
            BotState::Idle => (
                lang.tr("Остановлен", "Stopped"),
                egui::Color32::from_rgb(170, 175, 185),
            ),
            BotState::Countdown(_) => (
                lang.tr("Отсчёт до старта", "Countdown"),
                egui::Color32::from_rgb(245, 195, 75),
            ),
            BotState::WaitingForGame => (
                lang.tr("Ожидание окна игры", "Waiting for game window"),
                egui::Color32::from_rgb(245, 165, 65),
            ),
            BotState::Paused => (
                lang.tr("На паузе (F8)", "Paused (F8)"),
                egui::Color32::from_rgb(245, 195, 75),
            ),
            BotState::Running => (
                lang.tr("Работает", "Running"),
                egui::Color32::from_rgb(90, 220, 130),
            ),
        };

        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(lang.tr("Статус:", "Status:"));
                ui.label(egui::RichText::new(badge_text).strong().color(badge_color));
                ui.separator();
                let wp_count = self.config.coords.waypoints.len();
                let steps_unit = lang.tr("ш.", "steps");
                let route_tag = if !self.config.active_route_name.trim().is_empty() {
                    format!(
                        "{} ({} {})",
                        routes::display_route_name(&self.config.active_route_name, lang),
                        wp_count,
                        steps_unit
                    )
                } else if self.config.is_custom_route() {
                    format!(
                        "{} ({} {})",
                        lang.tr("Свой маршрут", "Custom route"),
                        wp_count,
                        steps_unit
                    )
                } else {
                    format!(
                        "{} ({} {})",
                        lang.tr("Стандарт", "Default"),
                        wp_count,
                        steps_unit
                    )
                };
                ui.label(egui::RichText::new(route_tag).small());
                let mod_clicks = self.config.enabled_mod_clicks_count();
                if mod_clicks > 0 {
                    ui.separator();
                    let mod_tag = match lang {
                        Lang::Ru => format!("Моды: +{} клик(а)", mod_clicks),
                        Lang::En => format!("Mods: +{} click(s)", mod_clicks),
                    };
                    ui.label(
                        egui::RichText::new(mod_tag)
                            .small()
                            .color(egui::Color32::from_rgb(160, 210, 255)),
                    );
                }
                ui.separator();
                if self.save_status.firewall_installed {
                    ui.label(
                        egui::RichText::new(lang.tr("_Firewall: готов", "_Firewall: ready"))
                            .small()
                            .color(egui::Color32::from_rgb(95, 215, 130)),
                    );
                } else {
                    ui.label(
                        egui::RichText::new(lang.tr("_Firewall: нет", "_Firewall: missing"))
                            .small()
                            .color(egui::Color32::from_rgb(245, 185, 90)),
                    );
                }
            });

            ui.add_space(4.0);
            ui.label(egui::RichText::new(&snap.phase_text).strong());
            ui.add(
                egui::ProgressBar::new(snap.progress)
                    .desired_height(14.0)
                    .animate(snap.state == BotState::Running),
            );

            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(format!(
                    "{}: {}",
                    lang.tr("Время", "Time"),
                    format_hms(snap.elapsed_secs)
                ));
                ui.separator();
                ui.label(format!("{}: #{}", lang.tr("Забег", "Run"), snap.current_run));
                ui.separator();
                ui.label(format!(
                    "{}: {}",
                    lang.tr("Завершено", "Completed"),
                    snap.completed_runs
                ));
                if snap.failed_runs > 0 {
                    ui.separator();
                    let fail_text = if snap.consecutive_fails > 0 {
                        match lang {
                            Lang::Ru => format!(
                                "Ошибок: {} (подряд: {})",
                                snap.failed_runs, snap.consecutive_fails
                            ),
                            Lang::En => format!(
                                "Failed: {} (streak: {})",
                                snap.failed_runs, snap.consecutive_fails
                            ),
                        }
                    } else {
                        match lang {
                            Lang::Ru => format!("Ошибок: {}", snap.failed_runs),
                            Lang::En => format!("Failed: {}", snap.failed_runs),
                        }
                    };
                    ui.label(
                        egui::RichText::new(fail_text)
                            .color(egui::Color32::from_rgb(245, 130, 110)),
                    );
                }
            });

            let win_text = if snap.active_window.is_empty() {
                "—"
            } else {
                snap.active_window.as_str()
            };
            let diag_line = match lang {
                Lang::Ru => format!("Активное окно: {} | Экран: {}x{}", win_text, sw, sh),
                Lang::En => format!("Active window: {} | Screen: {}x{}", win_text, sw, sh),
            };
            ui.label(
                egui::RichText::new(diag_line)
                    .small()
                    .color(egui::Color32::from_rgb(145, 150, 160)),
            );

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let is_idle = snap.state == BotState::Idle;
                if is_idle {
                    let start_btn = egui::Button::new(
                        egui::RichText::new(lang.tr("Запустить фарм (F6)", "Start Farm (F6)"))
                            .strong()
                            .color(egui::Color32::WHITE),
                    )
                    .fill(egui::Color32::from_rgb(40, 132, 72));
                    if ui.add_sized([185.0, 36.0], start_btn).clicked() {
                        self.sync_config();
                        self.bot.start(false);
                    }

                    let test_btn = egui::Button::new(
                        egui::RichText::new(lang.tr("Тест от фонтана", "Test from Fountain"))
                            .strong()
                            .color(egui::Color32::WHITE),
                    )
                    .fill(egui::Color32::from_rgb(48, 102, 152));
                    if ui
                        .add_sized([155.0, 36.0], test_btn)
                        .on_hover_text(lang.tr(
                            "Один тестовый пробег без меню: встань героем у фонтана, бот нажмёт баффы и пробежит маршрут.",
                            "Single test run without menus: stand at the fountain, the bot will cast buffs and run the route.",
                        ))
                        .clicked()
                    {
                        self.sync_config();
                        self.bot.start_test_route();
                    }

                    if ui
                        .add_sized(
                            [155.0, 36.0],
                            egui::Button::new(lang.tr("Выбрать / записать", "Select / Record")),
                        )
                        .clicked()
                    {
                        self.tab = Tab::Route;
                    }
                } else {
                    let pause_label = if snap.state == BotState::Paused {
                        lang.tr("Продолжить (F8)", "Resume (F8)")
                    } else {
                        lang.tr("Пауза (F8)", "Pause (F8)")
                    };
                    let pause_btn = egui::Button::new(
                        egui::RichText::new(pause_label)
                            .strong()
                            .color(egui::Color32::WHITE),
                    )
                    .fill(egui::Color32::from_rgb(175, 125, 38));
                    if ui.add_sized([160.0, 36.0], pause_btn).clicked() {
                        self.bot.toggle_pause();
                    }

                    let stop_btn = egui::Button::new(
                        egui::RichText::new(lang.tr("Остановить (F10)", "Stop (F10)"))
                            .strong()
                            .color(egui::Color32::WHITE),
                    )
                    .fill(egui::Color32::from_rgb(175, 52, 52));
                    if ui.add_sized([160.0, 36.0], stop_btn).clicked() {
                        self.bot.stop();
                    }
                }
            });
        });

        ui.add_space(8.0);

        // Только главные параметры на каждый день
        let mut changed = false;
        let min_suffix = lang.tr(" мин", " min");
        let sec_suffix = lang.tr(" сек", " s");
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.label(
                egui::RichText::new(lang.tr("Главные параметры:", "Quick settings:")).strong(),
            );
            ui.add_space(4.0);

            ui.horizontal_wrapped(|ui| {
                ui.label(lang.tr("На точке:", "On spot:"));
                if ui
                    .add(
                        egui::DragValue::new(&mut self.config.tomb_minutes)
                            .range(0..=60)
                            .suffix(min_suffix),
                    )
                    .on_hover_text(lang.tr(
                        "Сколько стоять на точке фарма после маршрута. 0 мин = сразу выйти в меню и повторить забег (удобно для плотных локаций без бесконечного спавна).",
                        "How long to wait at the farm spot after running the route. 0 min = immediately exit to menu and repeat (ideal for dense areas without infinite spawners).",
                    ))
                    .changed()
                {
                    changed = true;
                }
                ui.separator();

                ui.label(lang.tr("Загрузка мира:", "World load:"));
                if ui
                    .add(
                        egui::DragValue::new(&mut self.config.load_wait_secs)
                            .range(1..=45)
                            .suffix(sec_suffix),
                    )
                    .on_hover_text(lang.tr(
                        "Сколько ждать после нажатия «Начать» (на SSD обычно хватает 3–6 сек).",
                        "Wait time after clicking Start (3–6s is usually enough on an SSD).",
                    ))
                    .changed()
                {
                    changed = true;
                }
                ui.separator();

                ui.label(lang.tr("Автостоп:", "Auto-stop:"));
                if ui
                    .add(
                        egui::DragValue::new(&mut self.config.auto_stop_minutes)
                            .range(0..=1440)
                            .suffix(min_suffix),
                    )
                    .on_hover_text(lang.tr(
                        "0 = работать без лимита времени (всю ночь).",
                        "0 = run with no time limit (all night).",
                    ))
                    .changed()
                {
                    changed = true;
                }
            });

            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                if ui
                    .checkbox(
                        &mut self.config.only_when_game_active,
                        lang.tr(
                            "Только при активном Titan Quest",
                            "Only while Titan Quest is active",
                        ),
                    )
                    .changed()
                {
                    changed = true;
                }
                if ui
                    .checkbox(
                        &mut self.config.keep_pc_awake,
                        lang.tr("Не давать ПК засыпать", "Keep PC awake"),
                    )
                    .changed()
                {
                    changed = true;
                }
                ui.separator();
                if ui.button(lang.tr("Сохранить", "Save")).clicked() {
                    self.save_config();
                }
            });
        });

        if changed {
            self.sync_config();
        }

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(lang.tr("Журнал работы:", "Activity log:")).strong());
            if ui
                .small_button(lang.tr("Скопировать лог", "Copy log"))
                .clicked()
            {
                let text = self.bot.full_log_text();
                if text.trim().is_empty() {
                    self.notice = Some((
                        lang.tr("Журнал пока пуст", "Log is empty").to_string(),
                        true,
                    ));
                } else {
                    ui.ctx().copy_text(text);
                    self.notice = Some((
                        lang.tr("Лог скопирован в буфер обмена", "Log copied to clipboard")
                            .to_string(),
                        false,
                    ));
                }
            }
            if ui
                .small_button(lang.tr("Открыть файл лога", "Open log file"))
                .clicked()
            {
                if let Err(e) =
                    firewall::open_file_or_folder_in_explorer(&BotConfig::log_path(), lang)
                {
                    self.notice = Some((e, true));
                }
            }
            if ui.small_button(lang.tr("Очистить", "Clear")).clicked() {
                self.bot.clear_logs();
            }
        });

        egui::Frame::group(ui.style()).show(ui, |ui| {
            egui::ScrollArea::vertical()
                .max_height(210.0)
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    if snap.logs.is_empty() {
                        ui.label(lang.tr(
                            "Открой Titan Quest на экране выбора персонажа, нажми «Запустить фарм» или F6 прямо в игре.",
                            "Open Titan Quest on the character select screen, then click \"Start Farm\" or press F6 in-game.",
                        ));
                    } else {
                        for line in &snap.logs {
                            ui.label(egui::RichText::new(line).monospace().size(12.0));
                        }
                    }
                });
        });
    }

    fn render_route(&mut self, ui: &mut egui::Ui, snap: &BotSnapshot) {
        let lang = self.lang();
        let armed = self.bot.armed_capture();
        let is_recording = self.bot.is_route_recording();
        let mut changed = false;
        let mut select_idx_action: Option<usize> = None;
        let mut delete_file_action: Option<PathBuf> = None;

        egui::ScrollArea::vertical().show(ui, |ui| {
            // 1. Библиотека маршрутов и обмен
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.label(
                    egui::RichText::new(lang.tr(
                        "Библиотека маршрутов (можно делиться)",
                        "Route Library (shareable)",
                    ))
                    .strong(),
                );
                ui.add_space(4.0);

                let current_label = self
                    .selected_route_idx
                    .and_then(|i| self.route_entries.get(i))
                    .map(|e| e.display_label(lang))
                    .unwrap_or_else(|| match lang {
                        Lang::Ru => {
                            format!("Текущий ({} шагов)", self.config.coords.waypoints.len())
                        }
                        Lang::En => {
                            format!("Current ({} steps)", self.config.coords.waypoints.len())
                        }
                    });

                ui.horizontal_wrapped(|ui| {
                    ui.label(lang.tr("Маршрут:", "Route:"));
                    egui::ComboBox::from_id_salt("route_preset_combo")
                        .width(260.0)
                        .selected_text(current_label)
                        .show_ui(ui, |ui| {
                            for (idx, entry) in self.route_entries.iter().enumerate() {
                                let selected = self.selected_route_idx == Some(idx);
                                if ui
                                    .selectable_label(selected, entry.display_label(lang))
                                    .clicked()
                                {
                                    select_idx_action = Some(idx);
                                }
                            }
                        });

                    if ui
                        .button(lang.tr("Поделиться", "Share"))
                        .on_hover_text(lang.tr(
                            "Скопировать текущий маршрут и его описание в буфер обмена (JSON)",
                            "Copy the current route and metadata to clipboard (JSON)",
                        ))
                        .clicked()
                    {
                        let preset =
                            routes::build_preset_from_config(&self.config, &self.route_draft, lang);
                        match routes::export_preset_json(&preset, lang) {
                            Ok(json) => {
                                ui.ctx().copy_text(json);
                                self.notice = Some((
                                    match lang {
                                        Lang::Ru => format!(
                                            "Маршрут «{}» скопирован в буфер — можно отправить в чат",
                                            preset.name
                                        ),
                                        Lang::En => format!(
                                            "Route \"{}\" copied to clipboard — ready to share",
                                            preset.name
                                        ),
                                    },
                                    false,
                                ));
                            }
                            Err(err) => {
                                self.notice = Some((err, true));
                            }
                        }
                    }

                    if ui
                        .button(lang.tr("Импорт", "Import"))
                        .on_hover_text(lang.tr(
                            "Вставить JSON маршрута из буфера обмена и сохранить в routes\\",
                            "Import route JSON from clipboard and save it to routes\\",
                        ))
                        .clicked()
                    {
                        self.import_route_from_clipboard();
                    }

                    if ui
                        .small_button(lang.tr("Папка routes", "routes folder"))
                        .clicked()
                    {
                        let dir = routes::routes_dir();
                        let _ = std::fs::create_dir_all(&dir);
                        if let Err(e) = firewall::open_folder_in_explorer(&dir, lang) {
                            self.notice = Some((e, true));
                        }
                    }

                    if ui.small_button(lang.tr("Обновить", "Refresh")).clicked() {
                        self.refresh_routes(None);
                    }
                });

                // Компактный паспорт выбранного маршрута
                let rhythm_label =
                    if self.config.use_recorded_step_delays && self.config.has_recorded_delays() {
                        lang.tr("ритм из записи F9", "F9 recorded timing")
                            .to_string()
                    } else {
                        match lang {
                            Lang::Ru => format!("пауза {} мс", self.config.move_post_delay_ms),
                            Lang::En => format!("delay {} ms", self.config.move_post_delay_ms),
                        }
                    };
                let fountain_text = if self.route_draft.fountain.trim().is_empty() {
                    lang.tr("фонтан не указан", "fountain not set")
                } else {
                    self.route_draft.fountain.trim()
                };
                let loc_text = if self.route_draft.location.trim().is_empty() {
                    lang.tr("локация не указана", "location not set")
                } else {
                    self.route_draft.location.trim()
                };
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(format!(
                        "{} • {} -> {} • {}: {} • {} {} ({})",
                        routes::display_act(&self.route_draft.act, lang),
                        fountain_text,
                        loc_text,
                        lang.tr("Скорость", "Speed"),
                        routes::display_speed(&self.route_draft.game_speed, lang),
                        self.config.coords.waypoints.len(),
                        lang.tr("ш.", "steps"),
                        rhythm_label
                    ))
                    .small()
                    .color(egui::Color32::from_rgb(165, 200, 225)),
                );
                if !self.route_draft.notes.trim().is_empty() {
                    ui.label(
                        egui::RichText::new(self.route_draft.notes.trim())
                            .small()
                            .color(egui::Color32::from_rgb(160, 165, 175)),
                    );
                }
            });

            if let Some(idx) = select_idx_action {
                self.select_route(idx);
            }

            ui.add_space(8.0);

            if is_recording {
                egui::Frame::group(ui.style())
                    .fill(egui::Color32::from_rgb(35, 58, 85))
                    .show(ui, |ui| {
                        let rec_msg = match lang {
                            Lang::Ru => format!(
                                "Идёт запись маршрута (шагов: {}). Встань у фонтана в игре, наводи мышь и жми F9 в своём темпе — паузы между шагами запоминаются автоматически. F10 — завершить.",
                                self.config.coords.waypoints.len()
                            ),
                            Lang::En => format!(
                                "Recording route (steps: {}). Stand at the fountain in-game, aim and press F9 at your natural pace — step delays are saved automatically. Press F10 to finish.",
                                self.config.coords.waypoints.len()
                            ),
                        };
                        ui.label(
                            egui::RichText::new(rec_msg)
                                .strong()
                                .color(egui::Color32::from_rgb(160, 220, 255)),
                        );
                    });
                ui.add_space(6.0);
            }

            // 2. Запись маршрута и темп шагов
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.label(
                    egui::RichText::new(lang.tr("Запись маршрута по F9", "Record Route with F9"))
                        .strong(),
                );
                ui.add_space(4.0);

                ui.horizontal_wrapped(|ui| {
                    if !is_recording {
                        let rec_btn = egui::Button::new(
                            egui::RichText::new(lang.tr("Записать новый (F9)", "Record New (F9)"))
                                .strong()
                                .color(egui::Color32::WHITE),
                        )
                        .fill(egui::Color32::from_rgb(48, 102, 152));
                        if ui.add_sized([175.0, 32.0], rec_btn).clicked() {
                            self.config.coords.waypoints.clear();
                            self.config.active_route_name.clear();
                            self.selected_route_idx = None;
                            self.sync_config();
                            self.bot.start_route_recording(self.route_record_move);
                            self.notice = Some((
                                lang.tr(
                                    "Запись начата: перейди в игру и жми F9 шаг за шагом (F10 — стоп)",
                                    "Recording started: switch to game and press F9 step by step (F10 to stop)",
                                )
                                .to_string(),
                                false,
                            ));
                        }
                    } else {
                        let stop_rec = egui::Button::new(
                            egui::RichText::new(lang.tr(
                                "Завершить запись (F10)",
                                "Finish Recording (F10)",
                            ))
                            .strong()
                            .color(egui::Color32::WHITE),
                        )
                        .fill(egui::Color32::from_rgb(175, 52, 52));
                        if ui.add_sized([175.0, 32.0], stop_rec).clicked() {
                            self.bot.stop_route_recording();
                            if self.config.coords.waypoints.is_empty() {
                                self.config.coords.waypoints = config::default_waypoints();
                                self.sync_config();
                                self.notice = Some((
                                    lang.tr(
                                        "Точки не записаны — возвращён стандартный маршрут",
                                        "No waypoints recorded — restored default route",
                                    )
                                    .to_string(),
                                    true,
                                ));
                            } else {
                                self.expand_save_route = true;
                            }
                        }
                    }

                    if ui
                        .add_enabled(
                            !self.config.coords.waypoints.is_empty(),
                            egui::Button::new(
                                lang.tr("Удалить последний шаг", "Delete last step"),
                            ),
                        )
                        .clicked()
                    {
                        self.config.coords.waypoints.pop();
                        self.sync_config();
                    }

                    if ui
                        .button(lang.tr("Сохранить в конфиг", "Save to config"))
                        .clicked()
                    {
                        if self.config.coords.waypoints.is_empty() {
                            self.config.coords.waypoints = config::default_waypoints();
                        }
                        self.save_config();
                    }
                });

                ui.add_space(4.0);
                if ui
                    .checkbox(
                        &mut self.route_record_move,
                        lang.tr(
                            "При нажатии F9 сразу двигать героя клавишей Force Move (удобно идти пошагово)",
                            "Move hero with Force Move on each F9 press (convenient step-by-step walk)",
                        ),
                    )
                    .changed()
                {
                    self.bot.set_route_record_move(self.route_record_move);
                }

                if ui
                    .checkbox(
                        &mut self.config.use_recorded_step_delays,
                        lang.tr(
                            "Повторять реальные паузы между шагами из записи F9 (рекомендуется)",
                            "Replay recorded step delays from F9 capture (recommended)",
                        ),
                    )
                    .changed()
                {
                    changed = true;
                }

                let ms_suffix = lang.tr(" мс", " ms");
                ui.horizontal_wrapped(|ui| {
                    ui.label(lang.tr(
                        "Общая пауза (если без ритма):",
                        "Fixed step delay (without rhythm):",
                    ));
                    if ui
                        .add(
                            egui::DragValue::new(&mut self.config.move_post_delay_ms)
                                .range(200..=5000)
                                .speed(50)
                                .suffix(ms_suffix),
                        )
                        .changed()
                    {
                        changed = true;
                    }
                    if ui
                        .small_button(lang.tr("Быстро (1000 мс)", "Fast (1000 ms)"))
                        .on_hover_text(lang.tr(
                            "Задать единую паузу 1000 мс для всех шагов",
                            "Set a uniform 1000 ms delay for all steps",
                        ))
                        .clicked()
                    {
                        self.config.move_post_delay_ms = 1000;
                        self.config.move_pre_delay_ms = 250;
                        self.config.use_recorded_step_delays = false;
                        changed = true;
                    }
                    if ui
                        .small_button(lang.tr("Стандарт (2000 мс)", "Standard (2000 ms)"))
                        .on_hover_text(lang.tr(
                            "Задать единую паузу 2000 мс для всех шагов",
                            "Set a uniform 2000 ms delay for all steps",
                        ))
                        .clicked()
                    {
                        self.config.move_post_delay_ms = 2000;
                        self.config.move_pre_delay_ms = 500;
                        self.config.use_recorded_step_delays = false;
                        changed = true;
                    }
                });
            });

            ui.add_space(8.0);

            // 3. Описание и сохранение маршрута в файл routes\*.json
            let save_header = egui::CollapsingHeader::new(lang.tr(
                "Сохранить маршрут с описанием (локация, фонтан, пещера) в routes\\",
                "Save route with metadata (location, fountain, cave) to routes\\",
            ))
            .id_salt("save_route_header")
            .open(if self.expand_save_route {
                self.expand_save_route = false;
                Some(true)
            } else {
                None
            });
            save_header.show(ui, |ui| {
                ui.add_space(4.0);
                egui::Grid::new("route_meta_grid")
                    .num_columns(2)
                    .spacing([12.0, 6.0])
                    .show(ui, |ui| {
                        ui.label(lang.tr("Название маршрута:", "Route name:"));
                        ui.add(
                            egui::TextEdit::singleline(&mut self.route_draft.name)
                                .desired_width(320.0),
                        );
                        ui.end_row();

                        ui.label(lang.tr("Акт / DLC:", "Act / DLC:"));
                        egui::ComboBox::from_id_salt("route_act_combo")
                            .width(220.0)
                            .selected_text(routes::display_act(&self.route_draft.act, lang))
                            .show_ui(ui, |ui| {
                                for &(ru, en) in ACT_PAIRS {
                                    let label = lang.tr(ru, en);
                                    ui.selectable_value(
                                        &mut self.route_draft.act,
                                        label.to_string(),
                                        label,
                                    );
                                }
                            });
                        ui.end_row();

                        ui.label(lang.tr("Фонтан возрождения:", "Rebirth fountain:"));
                        ui.add(
                            egui::TextEdit::singleline(&mut self.route_draft.fountain)
                                .hint_text(lang.tr(
                                    "Например: Мемфис — северный фонтан",
                                    "Example: Memphis — north fountain",
                                ))
                                .desired_width(320.0),
                        );
                        ui.end_row();

                        ui.label(lang.tr("Локация / пещера:", "Location / cave:"));
                        ui.add(
                            egui::TextEdit::singleline(&mut self.route_draft.location)
                                .hint_text(lang.tr(
                                    "Например: Гробница царя / Пещера горгон",
                                    "Example: Royal Tomb / Gorgon Cave",
                                ))
                                .desired_width(320.0),
                        );
                        ui.end_row();

                        ui.label(lang.tr("Скорость игры:", "Game speed:"));
                        egui::ComboBox::from_id_salt("route_speed_combo")
                            .width(180.0)
                            .selected_text(routes::display_speed(&self.route_draft.game_speed, lang))
                            .show_ui(ui, |ui| {
                                for &(ru, en) in SPEED_PAIRS {
                                    let label = lang.tr(ru, en);
                                    ui.selectable_value(
                                        &mut self.route_draft.game_speed,
                                        label.to_string(),
                                        label,
                                    );
                                }
                            });
                        ui.end_row();

                        ui.label(lang.tr("Заметка (билд / условия):", "Notes (build / setup):"));
                        ui.add(
                            egui::TextEdit::singleline(&mut self.route_draft.notes)
                                .hint_text(lang.tr(
                                    "Например: _Firewall, баффы 1-2-3, 0 мин на точке",
                                    "Example: _Firewall, buffs 1-2-3, 0 min on spot",
                                ))
                                .desired_width(320.0),
                        );
                        ui.end_row();
                    });

                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    let save_btn = egui::Button::new(
                        egui::RichText::new(lang.tr("Сохранить в routes\\", "Save to routes\\"))
                            .strong()
                            .color(egui::Color32::WHITE),
                    )
                    .fill(egui::Color32::from_rgb(40, 132, 72));
                    if ui.add(save_btn).clicked() {
                        self.save_current_route_file();
                    }

                    if let Some(sel_path) = self
                        .selected_route_idx
                        .and_then(|i| self.route_entries.get(i))
                        .and_then(|e| e.file_path.clone())
                    {
                        if ui
                            .button(lang.tr("Удалить выбранный файл", "Delete selected file"))
                            .clicked()
                        {
                            delete_file_action = Some(sel_path);
                        }
                    }
                });
            });

            if let Some(path) = delete_file_action {
                match routes::delete_route_file(&path, lang) {
                    Ok(()) => {
                        self.config.active_route_name.clear();
                        self.refresh_routes(None);
                        self.notice = Some((
                            lang.tr("Файл маршрута удалён", "Route file deleted")
                                .to_string(),
                            false,
                        ));
                    }
                    Err(e) => {
                        self.notice = Some((e, true));
                    }
                }
            }

            ui.add_space(8.0);

            if let Some(target) = armed {
                egui::Frame::group(ui.style())
                    .fill(egui::Color32::from_rgb(35, 58, 85))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let aim_msg = match lang {
                                Lang::Ru => format!(
                                    "Наведи мышь на «{}» в игре и нажми F9!",
                                    target.label(lang)
                                ),
                                Lang::En => format!(
                                    "Hover over \"{}\" in-game and press F9!",
                                    target.label(lang)
                                ),
                            };
                            ui.label(
                                egui::RichText::new(aim_msg)
                                    .strong()
                                    .color(egui::Color32::from_rgb(160, 220, 255)),
                            );
                            if ui.button(lang.tr("Отмена", "Cancel")).clicked() {
                                self.bot.arm_capture(None);
                            }
                        });
                    });
                ui.add_space(6.0);
            }

            // 4. Калибровка кнопок меню и 2 доп. точки для модов (под спойлером)
            egui::CollapsingHeader::new(lang.tr(
                "Калибровка кнопок меню и запуск через моды (+2 доп. клика)",
                "Menu button calibration & mod launch (+2 extra clicks)",
            ))
            .id_salt("calibration_header")
            .default_open(armed.is_some())
            .show(ui, |ui| {
                ui.add_space(4.0);
                let (sw, sh) = snap.screen_size;
                let (mx, my) = self
                    .config
                    .map_point(self.config.coords.minimap_pixel, (sw, sh));

                ui.horizontal_wrapped(|ui| {
                    let cur_text = snap
                        .cursor_pos
                        .map(|(x, y)| format!("({}, {})", x, y))
                        .unwrap_or_else(|| lang.tr("н/д", "n/a").to_string());
                    ui.label(format!("{}: {}", lang.tr("Курсор", "Cursor"), cur_text));
                    if let Some((r, g, b)) = snap.cursor_rgb {
                        color_swatch(ui, r, g, b);
                        ui.label(format!("RGB=({},{},{})", r, g, b));
                    }
                });

                ui.horizontal_wrapped(|ui| {
                    ui.label(format!(
                        "{} ({}, {}):",
                        lang.tr("Пиксель миникарты", "Minimap pixel"),
                        mx,
                        my
                    ));
                    match snap.minimap_rgb {
                        Some((r, g, b)) => {
                            color_swatch(ui, r, g, b);
                            ui.label(format!("RGB=({},{},{})", r, g, b));
                        }
                        None => {
                            ui.label(lang.tr("не читается", "unreadable"));
                        }
                    }
                });

                ui.add_space(6.0);
                let cap_ui = CaptureUi {
                    armed,
                    bot: &self.bot,
                    lang,
                };
                egui::Grid::new("coords_grid")
                    .num_columns(5)
                    .spacing([8.0, 6.0])
                    .show(ui, |ui| {
                        changed |= coord_row(
                            ui,
                            lang.tr("Выбор персонажа:", "Character select:"),
                            &mut self.config.coords.char_select,
                            CaptureTarget::CharSelect,
                            &cap_ui,
                        );
                        changed |= coord_row(
                            ui,
                            lang.tr("Кнопка «Начать игру»:", "Start Game button:"),
                            &mut self.config.coords.start_game,
                            CaptureTarget::StartGame,
                            &cap_ui,
                        );
                        changed |= optional_coord_row(
                            ui,
                            lang.tr("Мод / доп. клик 1:", "Mod / extra click 1:"),
                            &mut self.config.coords.mod_click_1,
                            CaptureTarget::ModClick1,
                            &cap_ui,
                        );
                        changed |= optional_coord_row(
                            ui,
                            lang.tr("Мод / доп. клик 2:", "Mod / extra click 2:"),
                            &mut self.config.coords.mod_click_2,
                            CaptureTarget::ModClick2,
                            &cap_ui,
                        );
                        changed |= coord_row(
                            ui,
                            lang.tr("Выход: иконка меню (1/3):", "Exit: menu icon (1/3):"),
                            &mut self.config.coords.exit_menu,
                            CaptureTarget::ExitMenu,
                            &cap_ui,
                        );
                        changed |= coord_row(
                            ui,
                            lang.tr("Выход: в гл. меню (2/3):", "Exit: main menu (2/3):"),
                            &mut self.config.coords.exit_confirm_1,
                            CaptureTarget::ExitConfirm1,
                            &cap_ui,
                        );
                        changed |= coord_row(
                            ui,
                            lang.tr("Выход: подтвердить (3/3):", "Exit: confirm (3/3):"),
                            &mut self.config.coords.exit_confirm_2,
                            CaptureTarget::ExitConfirm2,
                            &cap_ui,
                        );
                        changed |= coord_row(
                            ui,
                            lang.tr("Пиксель миникарты (опц.):", "Minimap pixel (opt.):"),
                            &mut self.config.coords.minimap_pixel,
                            CaptureTarget::MinimapPixel,
                            &cap_ui,
                        );
                    });

                if self.config.enabled_mod_clicks_count() > 0 {
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(lang.tr("Порядок доп. кликов:", "Extra click order:"));
                        egui::ComboBox::from_id_salt("mod_clicks_order_combo")
                            .width(340.0)
                            .selected_text(self.config.coords.mod_clicks_order.label(lang))
                            .show_ui(ui, |ui| {
                                for order in [
                                    ExtraClicksOrder::BeforeChar,
                                    ExtraClicksOrder::AfterStart,
                                    ExtraClicksOrder::Split,
                                ] {
                                    if ui
                                        .selectable_value(
                                            &mut self.config.coords.mod_clicks_order,
                                            order,
                                            order.label(lang),
                                        )
                                        .changed()
                                    {
                                        changed = true;
                                    }
                                }
                            });
                    });
                }

                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .button(lang.tr("Сохранить координаты", "Save coordinates"))
                        .clicked()
                    {
                        self.save_config();
                    }
                    if ui
                        .button(lang.tr(
                            "Сбросить кнопки на эталон 1920x1080",
                            "Reset buttons to 1920x1080 defaults",
                        ))
                        .clicked()
                    {
                        let def = CoordinatesConfig::default();
                        self.config.coords.mod_click_1 = def.mod_click_1;
                        self.config.coords.mod_click_2 = def.mod_click_2;
                        self.config.coords.mod_clicks_order = def.mod_clicks_order;
                        self.config.coords.char_select = def.char_select;
                        self.config.coords.start_game = def.start_game;
                        self.config.coords.minimap_pixel = def.minimap_pixel;
                        self.config.coords.exit_menu = def.exit_menu;
                        self.config.coords.exit_confirm_1 = def.exit_confirm_1;
                        self.config.coords.exit_confirm_2 = def.exit_confirm_2;
                        self.sync_config();
                        self.notice = Some((
                            lang.tr(
                                "Кнопки интерфейса сброшены на эталон 1920x1080 (маршрут сохранён)",
                                "Menu buttons reset to 1920x1080 defaults (route kept)",
                            )
                            .to_string(),
                            false,
                        ));
                    }
                });
            });
        });

        if changed {
            self.sync_config();
        }
    }

    fn render_settings(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang();
        let mut changed = false;
        let mut lang_changed = false;
        let min_suffix = lang.tr(" мин", " min");
        let sec_suffix = lang.tr(" сек", " s");
        let ms_suffix = lang.tr(" мс", " ms");

        egui::ScrollArea::vertical().show(ui, |ui| {
            // Карточка персонажа _Firewall
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.label(
                    egui::RichText::new(lang.tr("Персонаж _Firewall", "_Firewall Character"))
                        .strong(),
                );
                ui.add_space(4.0);

                ui.horizontal_wrapped(|ui| {
                    ui.label(lang.tr("В игре:", "In-game:"));
                    if self.save_status.firewall_installed {
                        let installed_text = match lang {
                            Lang::Ru => format!(
                                "Установлен ({} файлов)",
                                self.save_status.installed_file_count
                            ),
                            Lang::En => format!(
                                "Installed ({} files)",
                                self.save_status.installed_file_count
                            ),
                        };
                        ui.label(
                            egui::RichText::new(installed_text)
                                .strong()
                                .color(egui::Color32::from_rgb(95, 215, 130)),
                        );
                    } else {
                        ui.label(
                            egui::RichText::new(lang.tr("Не установлен", "Not installed"))
                                .strong()
                                .color(egui::Color32::from_rgb(245, 185, 85)),
                        );
                    }

                    let can_install = self.fw_source.is_available();
                    let btn_label = if self.save_status.firewall_installed {
                        lang.tr("Переустановить _Firewall", "Reinstall _Firewall")
                    } else {
                        lang.tr("Установить _Firewall в игру", "Install _Firewall")
                    };
                    let install_btn = egui::Button::new(
                        egui::RichText::new(btn_label)
                            .strong()
                            .color(egui::Color32::WHITE),
                    )
                    .fill(egui::Color32::from_rgb(40, 132, 72));
                    if ui.add_enabled(can_install, install_btn).clicked() {
                        self.run_install_firewall();
                    }
                });

                ui.label(
                    egui::RichText::new(self.fw_source.summary(lang))
                        .small()
                        .color(egui::Color32::from_rgb(155, 165, 175)),
                );

                if let Some(report) = &self.last_install {
                    let rep_text = match lang {
                        Lang::Ru => format!(
                            "Установлено в {} ({} файлов)",
                            report.target_dir.display(),
                            report.files_written
                        ),
                        Lang::En => format!(
                            "Installed to {} ({} files)",
                            report.target_dir.display(),
                            report.files_written
                        ),
                    };
                    ui.label(
                        egui::RichText::new(rep_text)
                            .small()
                            .color(egui::Color32::from_rgb(115, 210, 140)),
                    );
                    if let Some(bk) = &report.backup_dir {
                        ui.label(
                            egui::RichText::new(format!(
                                "{}: {}",
                                lang.tr("Резервная копия", "Backup"),
                                bk.display()
                            ))
                            .small()
                            .color(egui::Color32::from_rgb(165, 170, 180)),
                        );
                    }
                }

                ui.add_space(4.0);
                egui::CollapsingHeader::new(lang.tr(
                    "Папка сохранений и другие персонажи",
                    "Save folder & other characters",
                ))
                .id_salt("save_folder_header")
                .show(ui, |ui| {
                    let auto_path = firewall::default_save_main_dir();
                    ui.horizontal(|ui| {
                        ui.label(lang.tr("Путь (пусто = авто):", "Path (empty = auto):"));
                        if ui
                            .add(
                                egui::TextEdit::singleline(&mut self.config.save_main_dir)
                                    .hint_text(auto_path.to_string_lossy().as_ref())
                                    .desired_width(370.0),
                            )
                            .changed()
                        {
                            changed = true;
                        }
                    });

                    let dir_state = if self.save_status.save_dir_exists {
                        lang.tr("найдена", "found")
                    } else {
                        lang.tr("будет создана при установке", "will be created on install")
                    };
                    ui.label(
                        egui::RichText::new(format!(
                            "{} ({}): {}",
                            lang.tr("Текущая папка", "Current folder"),
                            dir_state,
                            self.save_status.save_dir.display()
                        ))
                        .small()
                        .color(egui::Color32::from_rgb(155, 160, 170)),
                    );

                    ui.horizontal_wrapped(|ui| {
                        if ui.button(lang.tr("Авто", "Auto")).clicked() {
                            self.config.save_main_dir.clear();
                            self.sync_config();
                            self.refresh_save_status();
                        }
                        if let Some(alt) = firewall::alt_save_main_dir() {
                            if alt != self.save_status.save_dir
                                && ui
                                    .button(lang.tr(
                                        "Titan Quest (без IT)",
                                        "Titan Quest (non-IT)",
                                    ))
                                    .clicked()
                            {
                                self.config.save_main_dir = alt.to_string_lossy().to_string();
                                self.sync_config();
                                self.refresh_save_status();
                            }
                        }
                        if ui
                            .button(lang.tr("Открыть папку", "Open folder"))
                            .clicked()
                        {
                            if let Err(e) =
                                firewall::open_folder_in_explorer(&self.save_status.save_dir, lang)
                            {
                                self.notice = Some((e, true));
                            }
                        }
                        if ui.button(lang.tr("Обновить", "Refresh")).clicked() {
                            self.refresh_save_status();
                        }
                    });

                    ui.checkbox(
                        &mut self.backup_before_install,
                        lang.tr(
                            "Делать резервную копию старого _Firewall в SaveData\\_Backups",
                            "Back up existing _Firewall into SaveData\\_Backups",
                        ),
                    );

                    if !self.save_status.other_characters.is_empty() {
                        let others_msg = match lang {
                            Lang::Ru => format!(
                                "Другие герои в папке ({}): {}. Если клик выбора персонажа попадает не туда — перезахвати его в «Маршрут -> Калибровка кнопок».",
                                self.save_status.other_characters.len(),
                                self.save_status.other_characters.join(", ")
                            ),
                            Lang::En => format!(
                                "Other characters in folder ({}): {}. If character select clicks the wrong slot, recapture it in Route -> Menu calibration.",
                                self.save_status.other_characters.len(),
                                self.save_status.other_characters.join(", ")
                            ),
                        };
                        ui.label(
                            egui::RichText::new(others_msg)
                                .small()
                                .color(egui::Color32::from_rgb(245, 195, 100)),
                        );
                    }
                });
            });

            ui.add_space(8.0);

            // Основные настройки
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.label(
                    egui::RichText::new(lang.tr("Основные настройки", "General Settings")).strong(),
                );
                ui.add_space(4.0);

                egui::Grid::new("basic_settings_grid")
                    .num_columns(2)
                    .spacing([14.0, 6.0])
                    .show(ui, |ui| {
                        ui.label(lang.tr("Язык интерфейса:", "Interface language:"));
                        egui::ComboBox::from_id_salt("ui_language_combo")
                            .width(210.0)
                            .selected_text(i18n::ui_language_label(self.config.language, lang))
                            .show_ui(ui, |ui| {
                                for opt in [UiLanguage::Auto, UiLanguage::Ru, UiLanguage::En] {
                                    if ui
                                        .selectable_value(
                                            &mut self.config.language,
                                            opt,
                                            i18n::ui_language_label(opt, lang),
                                        )
                                        .changed()
                                    {
                                        lang_changed = true;
                                    }
                                }
                            });
                        ui.end_row();

                        ui.label(lang.tr(
                            "Клавиша Force Move в игре:",
                            "In-game Force Move key:",
                        ));
                        if ui
                            .add(
                                egui::TextEdit::singleline(&mut self.config.force_move_key)
                                    .desired_width(48.0),
                            )
                            .changed()
                        {
                            changed = true;
                        }
                        ui.end_row();

                        ui.label(lang.tr(
                            "Баффы после входа (через запятую):",
                            "Buff keys after load (comma-separated):",
                        ));
                        if ui
                            .add(
                                egui::TextEdit::singleline(&mut self.config.buff_keys)
                                    .desired_width(120.0),
                            )
                            .changed()
                        {
                            changed = true;
                        }
                        ui.end_row();

                        ui.label(lang.tr("Ожидание загрузки мира:", "World load wait:"));
                        if ui
                            .add(
                                egui::DragValue::new(&mut self.config.load_wait_secs)
                                    .range(1..=45)
                                    .suffix(sec_suffix),
                            )
                            .changed()
                        {
                            changed = true;
                        }
                        ui.end_row();

                        ui.label(lang.tr("Ожидание выхода в меню:", "Exit-to-menu wait:"));
                        if ui
                            .add(
                                egui::DragValue::new(&mut self.config.exit_wait_secs)
                                    .range(1..=30)
                                    .suffix(sec_suffix),
                            )
                            .on_hover_text(lang.tr(
                                "Пауза после подтверждения выхода в главное меню (защищает от подвисаний игры ночью).",
                                "Pause after confirming exit to main menu (protects overnight runs from stutters).",
                            ))
                            .changed()
                        {
                            changed = true;
                        }
                        ui.end_row();

                        ui.label(lang.tr(
                            "Время фарма на точке (0 = сразу повтор):",
                            "Farm time on spot (0 = instant relog):",
                        ));
                        if ui
                            .add(
                                egui::DragValue::new(&mut self.config.tomb_minutes)
                                    .range(0..=60)
                                    .suffix(min_suffix),
                            )
                            .changed()
                        {
                            changed = true;
                        }
                        ui.end_row();

                        ui.label(lang.tr(
                            "Автостоп по времени (0 = всю ночь):",
                            "Auto-stop timer (0 = unlimited):",
                        ));
                        if ui
                            .add(
                                egui::DragValue::new(&mut self.config.auto_stop_minutes)
                                    .range(0..=1440)
                                    .suffix(min_suffix),
                            )
                            .changed()
                        {
                            changed = true;
                        }
                        ui.end_row();
                    });

                ui.add_space(4.0);
                if ui
                    .checkbox(
                        &mut self.config.only_when_game_active,
                        lang.tr(
                            "Пауза, если окно Titan Quest не активно (защита рабочего стола)",
                            "Pause if Titan Quest window is not focused (desktop safety)",
                        ),
                    )
                    .changed()
                {
                    changed = true;
                }
                if ui
                    .checkbox(
                        &mut self.config.keep_pc_awake,
                        lang.tr(
                            "Не давать компьютеру засыпать ночью",
                            "Prevent PC from sleeping during farm",
                        ),
                    )
                    .changed()
                {
                    changed = true;
                }
            });

            ui.add_space(8.0);

            // Редкие настройки скрыты под спойлером
            egui::CollapsingHeader::new(lang.tr(
                "Расширенные настройки (тайминги меню, проверка гробницы, лимиты)",
                "Advanced settings (menu timings, tomb check, limits)",
            ))
            .id_salt("advanced_settings_header")
            .show(ui, |ui| {
                ui.add_space(4.0);
                egui::Grid::new("adv_timings_grid")
                    .num_columns(2)
                    .spacing([14.0, 6.0])
                    .show(ui, |ui| {
                        ui.label(lang.tr(
                            "Задержка перед стартом (кнопка):",
                            "Start countdown (button):",
                        ));
                        if ui
                            .add(
                                egui::DragValue::new(&mut self.config.start_delay_secs)
                                    .range(0..=60)
                                    .suffix(sec_suffix),
                            )
                            .changed()
                        {
                            changed = true;
                        }
                        ui.end_row();

                        ui.label(lang.tr("Пауза после клика в меню:", "Delay after menu click:"));
                        if ui
                            .add(
                                egui::DragValue::new(&mut self.config.click_delay_ms)
                                    .range(200..=5000)
                                    .speed(50)
                                    .suffix(ms_suffix),
                            )
                            .changed()
                        {
                            changed = true;
                        }
                        ui.end_row();

                        ui.label(lang.tr(
                            "Пауза до / после шага маршрута:",
                            "Pre / post route step delay:",
                        ));
                        ui.horizontal(|ui| {
                            if ui
                                .add(
                                    egui::DragValue::new(&mut self.config.move_pre_delay_ms)
                                        .range(50..=3000)
                                        .speed(50)
                                        .suffix(ms_suffix),
                                )
                                .changed()
                            {
                                changed = true;
                            }
                            ui.label("/");
                            if ui
                                .add(
                                    egui::DragValue::new(&mut self.config.move_post_delay_ms)
                                        .range(200..=5000)
                                        .speed(50)
                                        .suffix(ms_suffix),
                                )
                                .changed()
                            {
                                changed = true;
                            }
                        });
                        ui.end_row();

                        ui.label(lang.tr("Пауза между баффами:", "Delay between buffs:"));
                        if ui
                            .add(
                                egui::DragValue::new(&mut self.config.buff_delay_ms)
                                    .range(100..=3000)
                                    .speed(50)
                                    .suffix(ms_suffix),
                            )
                            .changed()
                        {
                            changed = true;
                        }
                        ui.end_row();

                        ui.label(lang.tr(
                            "Лимит забегов (0 = без лимита):",
                            "Max runs (0 = unlimited):",
                        ));
                        if ui
                            .add(egui::DragValue::new(&mut self.config.max_runs).range(0..=10000))
                            .changed()
                        {
                            changed = true;
                        }
                        ui.end_row();

                        ui.label(lang.tr("Фильтр заголовка окна:", "Window title filter:"));
                        if ui
                            .add(
                                egui::TextEdit::singleline(&mut self.config.window_title_filter)
                                    .desired_width(180.0),
                            )
                            .changed()
                        {
                            changed = true;
                        }
                        ui.end_row();
                    });

                ui.add_space(6.0);
                ui.separator();
                ui.label(
                    egui::RichText::new(lang.tr(
                        "Проверка гробницы по миникарте (нужна только для стандартной гробницы с чёрным углом):",
                        "Minimap tomb pixel check (only needed for classic black-corner tombs):",
                    ))
                    .small(),
                );
                ui.horizontal(|ui| {
                    ui.label(lang.tr("Режим:", "Mode:"));
                    egui::ComboBox::from_id_salt("pixel_mode_combo")
                        .width(270.0)
                        .selected_text(self.config.pixel_mode.label(lang))
                        .show_ui(ui, |ui| {
                            for mode in [
                                PixelMode::Disabled,
                                PixelMode::AnyNonZero,
                                PixelMode::AllNonZero,
                            ] {
                                if ui
                                    .selectable_value(
                                        &mut self.config.pixel_mode,
                                        mode,
                                        mode.label(lang),
                                    )
                                    .changed()
                                {
                                    changed = true;
                                }
                            }
                        });
                });

                if self.config.pixel_mode != PixelMode::Disabled {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(lang.tr("Интервал проверки:", "Check interval:"));
                        if ui
                            .add(
                                egui::DragValue::new(&mut self.config.pixel_check_interval_secs)
                                    .range(5..=60)
                                    .suffix(sec_suffix),
                            )
                            .changed()
                        {
                            changed = true;
                        }
                        ui.separator();
                        ui.label(lang.tr("Допуск чёрного:", "Black threshold:"));
                        if ui
                            .add(
                                egui::DragValue::new(&mut self.config.pixel_black_threshold)
                                    .range(0..=40),
                            )
                            .changed()
                        {
                            changed = true;
                        }
                        ui.separator();
                        ui.label(lang.tr(
                            "Стоп после ошибок подряд:",
                            "Stop after consecutive fails:",
                        ));
                        if ui
                            .add(
                                egui::DragValue::new(&mut self.config.max_consecutive_fails)
                                    .range(0..=50),
                            )
                            .changed()
                        {
                            changed = true;
                        }
                    });
                }

                ui.add_space(6.0);
                if ui
                    .checkbox(
                        &mut self.config.scale_to_screen,
                        lang.tr(
                            "Авто-масштабирование координат под текущее разрешение экрана (рекомендуется)",
                            "Auto-scale coordinates to current screen resolution (recommended)",
                        ),
                    )
                    .changed()
                {
                    changed = true;
                }
                if ui
                    .checkbox(
                        &mut self.config.write_log_file,
                        lang.tr(
                            "Писать журнал в tq-thanatos.log рядом с программой",
                            "Write log to tq-thanatos.log next to the executable",
                        ),
                    )
                    .changed()
                {
                    changed = true;
                }
            });

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui
                    .button(lang.tr("Сохранить настройки", "Save settings"))
                    .clicked()
                {
                    self.save_config();
                }
                if ui
                    .button(lang.tr("Сбросить по умолчанию", "Reset to defaults"))
                    .clicked()
                {
                    let keep_lang = self.config.language;
                    self.config = BotConfig::default();
                    self.config.language = keep_lang;
                    self.on_language_changed(false);
                    self.notice = Some((
                        lang.tr("Настройки сброшены на стандартные", "Settings reset to defaults")
                            .to_string(),
                        false,
                    ));
                }
            });
        });

        if lang_changed {
            self.on_language_changed(true);
        } else if changed {
            self.sync_config();
        }
    }

    fn render_guide(&self, ui: &mut egui::Ui) {
        let lang = self.lang();
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.heading(lang.tr(
                "Краткая инструкция: Avatar of Thanatos (500 000 убийств)",
                "Quick Guide: Avatar of Thanatos (500,000 kills)",
            ));
            ui.label(
                egui::RichText::new(lang.tr(
                    "Счётчик убийств хранится в Steam суммарно по всем персонажам (правки сейва через Mutator не работают).",
                    "The kill counter is tracked by Steam across all characters (editing save files via Mutator does not work).",
                ))
                .small()
                .color(egui::Color32::from_rgb(170, 175, 185)),
            );
            ui.add_space(8.0);

            ui.label(
                egui::RichText::new(lang.tr("1. Подготовь игру", "1. Prepare the game")).strong(),
            );
            ui.label(lang.tr(
                "- Режим экрана: «В окне без рамки» (Borderless) — работает стабильно на FullHD, 2K и 4K.",
                "- Display mode: Borderless Windowed — works reliably on 1080p, 1440p, and 4K.",
            ));
            ui.label(lang.tr(
                "- Размер интерфейса (HUD): Обычный (Normal).",
                "- UI / HUD Size: Normal.",
            ));
            ui.label(lang.tr(
                "- В управлении назначь «Принудительное движение» (Force Move) на английскую O.",
                "- In Keybindings, bind Force Move to the letter O.",
            ));
            ui.label(lang.tr(
                "- Если хочешь использовать готового героя _Firewall — закрой игру и нажми «Установить _Firewall» на вкладке «Запуск» или «Настройки».",
                "- To use the ready-made _Firewall character, close the game and click \"Install _Firewall\" on the Start or Settings tab.",
            ));
            ui.add_space(8.0);

            ui.label(
                egui::RichText::new(lang.tr(
                    "2. Выбери готовый или запиши свой маршрут (1 минута)",
                    "2. Pick a built-in route or record your own (1 minute)",
                ))
                .strong(),
            );
            ui.label(lang.tr(
                "- На вкладке «Маршрут» можно выбрать встроенный маршрут, импортировать чужой из буфера обмена или записать свой по F9.",
                "- On the Route tab, choose a built-in route, import one from clipboard, or record your own with F9.",
            ));
            ui.label(lang.tr(
                "- При записи по F9 программа запоминает реальные паузы между шагами — просто проведи героя от фонтана в обычном темпе, затем нажми F10.",
                "- F9 recording captures real pauses between steps — walk your hero from the fountain at a normal pace, then press F10.",
            ));
            ui.label(lang.tr(
                "- Заполни Акт, Фонтан и Локацию и нажми «Сохранить в routes\\» — маршрутом можно делиться кнопкой «Поделиться» (копирует JSON) или файлом из папки routes\\.",
                "- Fill in Act, Fountain, and Location, then click \"Save to routes\\\" — share it via \"Share\" (copies JSON) or the file in routes\\.",
            ));
            ui.label(lang.tr(
                "- Нажми «Тест от фонтана» на вкладке «Запуск», чтобы за один проход проверить маршрут.",
                "- Click \"Test from Fountain\" on the Start tab to verify the route in one pass.",
            ));
            ui.add_space(8.0);

            ui.label(
                egui::RichText::new(lang.tr(
                    "3. Запуск через моды / Свою игру (опционально)",
                    "3. Launching via Mods / Custom Quest (optional)",
                ))
                .strong(),
            );
            ui.label(lang.tr(
                "- Если нужно запускаться через мод (например, xmax) и в меню требуются 1–2 лишних клика — открой «Маршрут -> Калибровка кнопок меню и запуск через моды».",
                "- If launching a mod (such as xmax) requires 1–2 extra menu clicks, open Route -> Menu button calibration & mod launch.",
            ));
            ui.label(lang.tr(
                "- Включи «Мод / доп. клик 1» (и при необходимости 2), захвати точки кнопкой F9, задай паузу «Ждать: 2–5 сек» перед каждой кнопкой мода и выбери порядок кликов.",
                "- Enable \"Mod / extra click 1\" (and 2 if needed), capture positions with F9, set \"Wait: 2–5 s\" before each click, and pick the click order.",
            ));
            ui.add_space(8.0);

            ui.label(
                egui::RichText::new(lang.tr("4. Настрой время и запускай", "4. Set timing and start"))
                    .strong(),
            );
            ui.label(lang.tr(
                "- Бесконечный спавнер — «На точке: 5–10 мин»; быстрые забеги по плотной локации — «На точке: 0 мин».",
                "- Infinite spawner — \"On spot: 5–15 min\"; fast loop runs in dense zones — \"On spot: 0 min\".",
            ));
            ui.label(lang.tr(
                "- «Загрузка мира» на SSD обычно хватает 3–6 сек.",
                "- \"World load\" is usually 3–6 s on an SSD.",
            ));
            ui.label(lang.tr(
                "- F6 — старт / продолжить | F8 — пауза | F9 — запись шага / захват кнопки | F10 — стоп.",
                "- F6 — start / resume | F8 — pause | F9 — record step / capture button | F10 — stop.",
            ));
            ui.add_space(8.0);

            egui::CollapsingHeader::new(lang.tr(
                "Если что-то не работает (FAQ)",
                "Troubleshooting (FAQ)",
            ))
            .id_salt("guide_faq_header")
            .show(ui, |ui| {
                ui.label(match lang {
                    Lang::Ru => format!(
                        "- Игра игнорирует клики: закрой бота и запусти tq-thanatos-v{}.exe от имени администратора.",
                        APP_VERSION
                    ),
                    Lang::En => format!(
                        "- Game ignores clicks: close the bot and run tq-thanatos-v{}.exe as Administrator.",
                        APP_VERSION
                    ),
                });
                ui.label(lang.tr(
                    "- Кликает мимо кнопок меню: открой «Маршрут -> Калибровка кнопок меню», нажми «Захват F9» и укажи кнопку в игре клавишей F9.",
                    "- Clicks miss menu buttons: open Route -> Menu button calibration, click \"Capture F9\", and press F9 over the button in-game.",
                ));
                ui.label(lang.tr(
                    "- Бот ждёт окно игры: проверь строку «Активное окно» на вкладке «Запуск» — заголовок должен содержать фильтр из расширенных настроек (по умолчанию Titan Quest).",
                    "- Bot keeps waiting for the game window: check \"Active window\" on the Start tab — the title must match the filter in Advanced settings (default: Titan Quest).",
                ));
                ui.label(lang.tr(
                    "- Нужно отправить диагностику: нажми «Скопировать лог» или «Открыть файл лога» прямо на вкладке «Запуск».",
                    "- Need to share diagnostics: click \"Copy log\" or \"Open log file\" on the Start tab.",
                ));
            });
        });
    }
}

fn coord_row(
    ui: &mut egui::Ui,
    label: &str,
    pt: &mut Point2i,
    target: CaptureTarget,
    cap: &CaptureUi<'_>,
) -> bool {
    let mut changed = false;
    ui.label(label);
    if ui
        .add(
            egui::DragValue::new(&mut pt.x)
                .range(0..=7680)
                .prefix("X: "),
        )
        .changed()
    {
        changed = true;
    }
    if ui
        .add(
            egui::DragValue::new(&mut pt.y)
                .range(0..=4320)
                .prefix("Y: "),
        )
        .changed()
    {
        changed = true;
    }
    let is_armed = cap.armed == Some(target);
    let btn_text = if is_armed {
        cap.lang.tr("Жду F9...", "Waiting F9...")
    } else {
        cap.lang.tr("Захват F9", "Capture F9")
    };
    if ui.button(btn_text).clicked() {
        if is_armed {
            cap.bot.arm_capture(None);
        } else {
            cap.bot.arm_capture(Some(target));
        }
    }
    ui.label("");
    ui.end_row();
    changed
}

fn optional_coord_row(
    ui: &mut egui::Ui,
    label: &str,
    opt: &mut OptionalClick,
    target: CaptureTarget,
    cap: &CaptureUi<'_>,
) -> bool {
    let mut changed = false;
    if ui.checkbox(&mut opt.enabled, label).changed() {
        changed = true;
    }
    if ui
        .add(
            egui::DragValue::new(&mut opt.point.x)
                .range(0..=7680)
                .prefix("X: "),
        )
        .changed()
    {
        changed = true;
    }
    if ui
        .add(
            egui::DragValue::new(&mut opt.point.y)
                .range(0..=4320)
                .prefix("Y: "),
        )
        .changed()
    {
        changed = true;
    }
    let is_armed = cap.armed == Some(target);
    let btn_text = if is_armed {
        cap.lang.tr("Жду F9...", "Waiting F9...")
    } else {
        cap.lang.tr("Захват F9", "Capture F9")
    };
    if ui.button(btn_text).clicked() {
        if is_armed {
            cap.bot.arm_capture(None);
        } else {
            cap.bot.arm_capture(Some(target));
        }
    }
    if ui
        .add(
            egui::DragValue::new(&mut opt.delay_before_secs)
                .range(0..=30)
                .prefix(cap.lang.tr("Ждать: ", "Wait: "))
                .suffix(cap.lang.tr(" сек", " s")),
        )
        .on_hover_text(cap.lang.tr(
            "Пауза перед нажатием этой кнопки (обычно 2–5 сек для загрузки экрана мода)",
            "Pause before clicking this button (usually 2–5 s while the mod screen loads)",
        ))
        .changed()
    {
        changed = true;
    }
    ui.end_row();
    changed
}

fn color_swatch(ui: &mut egui::Ui, r: u8, g: u8, b: u8) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
    ui.painter()
        .rect_filled(rect, 3.0, egui::Color32::from_rgb(r, g, b));
    ui.painter().rect_stroke(
        rect,
        3.0,
        egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(130, 135, 145)),
    );
}

fn warn_banner(ui: &mut egui::Ui, text: &str) {
    egui::Frame::group(ui.style())
        .fill(egui::Color32::from_rgb(95, 32, 32))
        .show(ui, |ui| {
            ui.label(
                egui::RichText::new(text)
                    .strong()
                    .color(egui::Color32::from_rgb(255, 210, 210)),
            );
        });
}

include!(concat!(env!("OUT_DIR"), "/icon_assets.rs"));

fn load_app_icon() -> Option<egui::IconData> {
    const ICON_DIM: u32 = 64;
    const EXPECTED_LEN: usize = (ICON_DIM * ICON_DIM * 4) as usize;
    if APP_ICON_RGBA.len() == EXPECTED_LEN {
        Some(egui::IconData {
            rgba: APP_ICON_RGBA.to_vec(),
            width: ICON_DIM,
            height: ICON_DIM,
        })
    } else {
        None
    }
}

fn main() -> eframe::Result {
    win_api::init_dpi_awareness();

    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([710.0, 650.0])
        .with_min_inner_size([660.0, 540.0]);
    if let Some(icon) = load_app_icon() {
        viewport = viewport.with_icon(icon);
    }

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    let title = format!("Titan Quest — Bot of Thanatos v{}", APP_VERSION);
    eframe::run_native(
        &title,
        options,
        Box::new(|cc| Ok(Box::new(ThanatosApp::new(cc)))),
    )
}
