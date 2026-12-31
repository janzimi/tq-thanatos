#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod bot;
mod config;
mod firewall;
mod routes;
mod win_api;

use bot::{format_hms, BotController, BotSnapshot, BotState, CaptureTarget, RecordEvent};
use config::{
    BotConfig, CoordinatesConfig, ExtraClicksOrder, OptionalClick, PixelMode, Point2i, Waypoint,
    BASE_HEIGHT, BASE_WIDTH,
};
use eframe::egui;
use firewall::{FirewallSource, InstallReport, SaveStatus};
use routes::{RouteEntry, RouteMetaDraft, ACT_OPTIONS, SPEED_OPTIONS};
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

struct ThanatosApp {
    config: BotConfig,
    bot: BotController,
    tab: Tab,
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
        let bot = BotController::new(config.clone());
        let fw_source = firewall::detect_source();
        let save_dir = firewall::resolved_save_main_dir(&config);
        let save_status = firewall::inspect_save_dir(&save_dir);
        let route_entries = routes::load_all_routes();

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
            .map(|e| RouteMetaDraft::from_preset(&e.preset))
            .unwrap_or_default();

        Self {
            config,
            bot,
            tab: Tab::Dashboard,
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

    fn refresh_save_status(&mut self) {
        self.fw_source = firewall::detect_source();
        let save_dir = firewall::resolved_save_main_dir(&self.config);
        self.save_status = firewall::inspect_save_dir(&save_dir);
    }

    fn refresh_routes(&mut self, select_by_name: Option<&str>) {
        self.route_entries = routes::load_all_routes();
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
        self.bot.stop_route_recording();
        routes::apply_preset_to_config(&entry.preset, &mut self.config);
        self.selected_route_idx = Some(idx);
        self.route_draft = RouteMetaDraft::from_preset(&entry.preset);
        self.sync_config();
        let _ = self.config.save();
        self.notice = Some((
            format!(
                "Выбран маршрут «{}» ({} шагов)",
                entry.preset.name,
                entry.preset.waypoints.len()
            ),
            false,
        ));
    }

    fn save_current_route_file(&mut self) {
        let preset = routes::build_preset_from_config(&self.config, &self.route_draft);
        match routes::save_route_preset(&preset) {
            Ok(path) => {
                self.config.active_route_name = preset.name.clone();
                self.route_draft.name = preset.name.clone();
                self.sync_config();
                let _ = self.config.save();
                self.refresh_routes(Some(&preset.name));
                self.notice = Some((
                    format!(
                        "Маршрут сохранён в {}",
                        path.file_name()
                            .map(|f| f.to_string_lossy().to_string())
                            .unwrap_or_else(|| path.display().to_string())
                    ),
                    false,
                ));
            }
            Err(err) => {
                self.notice = Some((err, true));
            }
        }
    }

    fn import_route_from_clipboard(&mut self) {
        let Some(raw) = win_api::get_clipboard_text() else {
            self.notice = Some(("Буфер обмена пуст или не содержит текст".to_string(), true));
            return;
        };
        match routes::import_preset_json(&raw) {
            Ok(preset) => match routes::save_route_preset(&preset) {
                Ok(_) => {
                    routes::apply_preset_to_config(&preset, &mut self.config);
                    self.route_draft = RouteMetaDraft::from_preset(&preset);
                    self.sync_config();
                    let _ = self.config.save();
                    self.refresh_routes(Some(&preset.name));
                    self.notice = Some((
                        format!(
                            "Импортирован маршрут «{}» ({} шагов) и сохранён в routes\\",
                            preset.name,
                            preset.waypoints.len()
                        ),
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
        let save_dir = firewall::resolved_save_main_dir(&self.config);
        match firewall::install_firewall(&self.fw_source, &save_dir, self.backup_before_install) {
            Ok(report) => {
                let msg = format!(
                    "_Firewall установлен ({} файлов, {}) — перезапусти Titan Quest, если он был открыт",
                    report.files_written,
                    firewall::format_bytes(report.bytes_written)
                );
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
        self.sync_config();
        match self.config.save() {
            Ok(()) => {
                self.notice = Some(("Настройки сохранены в tq-thanatos.json".to_string(), false));
            }
            Err(e) => {
                self.notice = Some((format!("Ошибка сохранения: {}", e), true));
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
            self.sync_config();
            self.notice = Some((
                format!(
                    "Захвачено ({}, {}) для «{}» — нажми «Сохранить»",
                    pt.x,
                    pt.y,
                    target.label()
                ),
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
            let total = self.config.coords.waypoints.len();
            if finished {
                self.expand_save_route = true;
                self.notice = Some((
                    format!(
                        "Запись завершена ({} шагов с ритмом) — заполни описание и сохрани маршрут",
                        total
                    ),
                    false,
                ));
            } else {
                self.notice = Some((
                    format!("Записано шагов маршрута: {} (F10 — завершить)", total),
                    false,
                ));
            }
        }

        let snap = self.bot.snapshot();

        egui::TopBottomPanel::top("top_nav").show(ctx, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.heading(format!("Bot of Thanatos v{}", APP_VERSION));
                ui.separator();
                ui.selectable_value(&mut self.tab, Tab::Dashboard, "Запуск");
                ui.selectable_value(&mut self.tab, Tab::Route, "Маршрут");
                ui.selectable_value(&mut self.tab, Tab::Settings, "Настройки");
                ui.selectable_value(&mut self.tab, Tab::Guide, "Инструкция");
            });
            ui.add_space(4.0);
        });

        egui::TopBottomPanel::bottom("bottom_bar").show(ctx, |ui| {
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("F6 — Старт | F8 — Пауза | F10 — Стоп")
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
    }
}

impl ThanatosApp {
    fn render_dashboard(&mut self, ui: &mut egui::Ui, snap: &BotSnapshot) {
        if snap.input_blocked_warning {
            warn_banner(
                ui,
                &format!(
                    "Windows заблокировала ввод в игру! Закрой программу и запусти tq-thanatos-v{}.exe от имени администратора.",
                    APP_VERSION
                ),
            );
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
                            egui::RichText::new(
                                "Персонаж _Firewall ещё не установлен в сохранения Titan Quest.",
                            )
                            .strong()
                            .color(egui::Color32::from_rgb(175, 220, 255)),
                        );
                        if self.fw_source.is_available()
                            && ui.button("Установить _Firewall").clicked()
                        {
                            self.run_install_firewall();
                        }
                        if ui.button("Настроить папку").clicked() {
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
                        ui.label(
                            egui::RichText::new(format!(
                                "Экран {}x{} (эталон: 1920x1080). Включи авто-масштабирование координат.",
                                sw, sh
                            ))
                            .color(egui::Color32::from_rgb(255, 215, 130)),
                        );
                        if ui.button("Включить").clicked() {
                            self.config.scale_to_screen = true;
                            self.sync_config();
                        }
                    });
                });
            ui.add_space(6.0);
        }

        // Карточка состояния и управления
        let (badge_text, badge_color) = match snap.state {
            BotState::Idle => ("Остановлен", egui::Color32::from_rgb(170, 175, 185)),
            BotState::Countdown(_) => ("Отсчёт до старта", egui::Color32::from_rgb(245, 195, 75)),
            BotState::WaitingForGame => {
                ("Ожидание окна игры", egui::Color32::from_rgb(245, 165, 65))
            }
            BotState::Paused => ("На паузе (F8)", egui::Color32::from_rgb(245, 195, 75)),
            BotState::Running => ("Работает", egui::Color32::from_rgb(90, 220, 130)),
        };

        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label("Статус:");
                ui.label(egui::RichText::new(badge_text).strong().color(badge_color));
                ui.separator();
                let route_tag = if !self.config.active_route_name.trim().is_empty() {
                    format!(
                        "{} ({} ш.)",
                        self.config.active_route_name,
                        self.config.coords.waypoints.len()
                    )
                } else if self.config.is_custom_route() {
                    format!("Свой маршрут ({} ш.)", self.config.coords.waypoints.len())
                } else {
                    format!("Стандарт ({} ш.)", self.config.coords.waypoints.len())
                };
                ui.label(egui::RichText::new(route_tag).small());
                let mod_clicks = self.config.enabled_mod_clicks_count();
                if mod_clicks > 0 {
                    ui.separator();
                    ui.label(
                        egui::RichText::new(format!("Моды: +{} клик(а)", mod_clicks))
                            .small()
                            .color(egui::Color32::from_rgb(160, 210, 255)),
                    );
                }
                ui.separator();
                if self.save_status.firewall_installed {
                    ui.label(
                        egui::RichText::new("_Firewall: готов")
                            .small()
                            .color(egui::Color32::from_rgb(95, 215, 130)),
                    );
                } else {
                    ui.label(
                        egui::RichText::new("_Firewall: нет")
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
                ui.label(format!("Время: {}", format_hms(snap.elapsed_secs)));
                ui.separator();
                ui.label(format!("Забег: #{}", snap.current_run));
                ui.separator();
                ui.label(format!("Завершено: {}", snap.completed_runs));
                if snap.failed_runs > 0 {
                    ui.separator();
                    let fail_text = if snap.consecutive_fails > 0 {
                        format!(
                            "Ошибок: {} (подряд: {})",
                            snap.failed_runs, snap.consecutive_fails
                        )
                    } else {
                        format!("Ошибок: {}", snap.failed_runs)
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
            ui.label(
                egui::RichText::new(format!("Активное окно: {} | Экран: {}x{}", win_text, sw, sh))
                    .small()
                    .color(egui::Color32::from_rgb(145, 150, 160)),
            );

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let is_idle = snap.state == BotState::Idle;
                if is_idle {
                    let start_btn = egui::Button::new(
                        egui::RichText::new("Запустить фарм (F6)")
                            .strong()
                            .color(egui::Color32::WHITE),
                    )
                    .fill(egui::Color32::from_rgb(40, 132, 72));
                    if ui.add_sized([185.0, 36.0], start_btn).clicked() {
                        self.sync_config();
                        self.bot.start(false);
                    }

                    let test_btn = egui::Button::new(
                        egui::RichText::new("Тест от фонтана")
                            .strong()
                            .color(egui::Color32::WHITE),
                    )
                    .fill(egui::Color32::from_rgb(48, 102, 152));
                    if ui
                        .add_sized([150.0, 36.0], test_btn)
                        .on_hover_text(
                            "Один тестовый пробег без меню: встань героем у фонтана, бот нажмёт баффы и пробежит маршрут.",
                        )
                        .clicked()
                    {
                        self.sync_config();
                        self.bot.start_test_route();
                    }

                    if ui
                        .add_sized([155.0, 36.0], egui::Button::new("Выбрать / записать"))
                        .clicked()
                    {
                        self.tab = Tab::Route;
                    }
                } else {
                    let pause_label = if snap.state == BotState::Paused {
                        "Продолжить (F8)"
                    } else {
                        "Пауза (F8)"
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
                        egui::RichText::new("Остановить (F10)")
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
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.label(egui::RichText::new("Главные параметры:").strong());
            ui.add_space(4.0);

            ui.horizontal_wrapped(|ui| {
                ui.label("На точке:");
                if ui
                    .add(
                        egui::DragValue::new(&mut self.config.tomb_minutes)
                            .range(0..=60)
                            .suffix(" мин"),
                    )
                    .on_hover_text(
                        "Сколько стоять на точке фарма после маршрута. 0 мин = сразу выйти в меню и повторить забег (удобно для плотных локаций без бесконечного спавна).",
                    )
                    .changed()
                {
                    changed = true;
                }
                ui.separator();

                ui.label("Загрузка мира:");
                if ui
                    .add(
                        egui::DragValue::new(&mut self.config.load_wait_secs)
                            .range(1..=45)
                            .suffix(" сек"),
                    )
                    .on_hover_text("Сколько ждать после нажатия «Начать» (на SSD обычно хватает 3–6 сек).")
                    .changed()
                {
                    changed = true;
                }
                ui.separator();

                ui.label("Автостоп:");
                if ui
                    .add(
                        egui::DragValue::new(&mut self.config.auto_stop_minutes)
                            .range(0..=1440)
                            .suffix(" мин"),
                    )
                    .on_hover_text("0 = работать без лимита времени (всю ночь).")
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
                        "Только при активном Titan Quest",
                    )
                    .changed()
                {
                    changed = true;
                }
                if ui
                    .checkbox(&mut self.config.keep_pc_awake, "Не давать ПК засыпать")
                    .changed()
                {
                    changed = true;
                }
                ui.separator();
                if ui.button("Сохранить").clicked() {
                    self.save_config();
                }
            });
        });

        if changed {
            self.sync_config();
        }

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("Журнал работы:").strong());
            if ui.small_button("Скопировать лог").clicked() {
                let text = self.bot.full_log_text();
                if text.trim().is_empty() {
                    self.notice = Some(("Журнал пока пуст".to_string(), true));
                } else {
                    ui.ctx().copy_text(text);
                    self.notice = Some(("Лог скопирован в буфер обмена".to_string(), false));
                }
            }
            if ui.small_button("Открыть файл лога").clicked() {
                if let Err(e) = firewall::open_file_or_folder_in_explorer(&BotConfig::log_path()) {
                    self.notice = Some((e, true));
                }
            }
            if ui.small_button("Очистить").clicked() {
                self.bot.clear_logs();
            }
        });

        egui::Frame::group(ui.style()).show(ui, |ui| {
            egui::ScrollArea::vertical()
                .max_height(210.0)
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    if snap.logs.is_empty() {
                        ui.label(
                            "Открой Titan Quest на экране выбора персонажа, нажми «Запустить фарм» или F6 прямо в игре.",
                        );
                    } else {
                        for line in &snap.logs {
                            ui.label(egui::RichText::new(line).monospace().size(12.0));
                        }
                    }
                });
        });
    }

    fn render_route(&mut self, ui: &mut egui::Ui, snap: &BotSnapshot) {
        let armed = self.bot.armed_capture();
        let is_recording = self.bot.is_route_recording();
        let mut changed = false;
        let mut select_idx_action: Option<usize> = None;
        let mut delete_file_action: Option<PathBuf> = None;

        egui::ScrollArea::vertical().show(ui, |ui| {
            // 1. Библиотека маршрутов и обмен
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.label(egui::RichText::new("Библиотека маршрутов (можно делиться)").strong());
                ui.add_space(4.0);

                let current_label = self
                    .selected_route_idx
                    .and_then(|i| self.route_entries.get(i))
                    .map(RouteEntry::display_label)
                    .unwrap_or_else(|| {
                        format!("Текущий ({} шагов)", self.config.coords.waypoints.len())
                    });

                ui.horizontal_wrapped(|ui| {
                    ui.label("Маршрут:");
                    egui::ComboBox::from_id_salt("route_preset_combo")
                        .width(260.0)
                        .selected_text(current_label)
                        .show_ui(ui, |ui| {
                            for (idx, entry) in self.route_entries.iter().enumerate() {
                                let selected = self.selected_route_idx == Some(idx);
                                if ui
                                    .selectable_label(selected, entry.display_label())
                                    .clicked()
                                {
                                    select_idx_action = Some(idx);
                                }
                            }
                        });

                    if ui
                        .button("Поделиться")
                        .on_hover_text(
                            "Скопировать текущий маршрут и его описание в буфер обмена (JSON)",
                        )
                        .clicked()
                    {
                        let preset =
                            routes::build_preset_from_config(&self.config, &self.route_draft);
                        match routes::export_preset_json(&preset) {
                            Ok(json) => {
                                ui.ctx().copy_text(json);
                                self.notice = Some((
                                    format!(
                                        "Маршрут «{}» скопирован в буфер — можно отправить в чат",
                                        preset.name
                                    ),
                                    false,
                                ));
                            }
                            Err(err) => {
                                self.notice = Some((err, true));
                            }
                        }
                    }

                    if ui
                        .button("Импорт")
                        .on_hover_text(
                            "Вставить JSON маршрута из буфера обмена и сохранить в routes\\",
                        )
                        .clicked()
                    {
                        self.import_route_from_clipboard();
                    }

                    if ui.small_button("Папка routes").clicked() {
                        let dir = routes::routes_dir();
                        let _ = std::fs::create_dir_all(&dir);
                        if let Err(e) = firewall::open_folder_in_explorer(&dir) {
                            self.notice = Some((e, true));
                        }
                    }

                    if ui.small_button("Обновить").clicked() {
                        self.refresh_routes(None);
                    }
                });

                // Компактный паспорт выбранного маршрута
                let rhythm_label =
                    if self.config.use_recorded_step_delays && self.config.has_recorded_delays() {
                        "ритм из записи F9".to_string()
                    } else {
                        format!("пауза {} мс", self.config.move_post_delay_ms)
                    };
                let fountain_text = if self.route_draft.fountain.trim().is_empty() {
                    "фонтан не указан"
                } else {
                    self.route_draft.fountain.trim()
                };
                let loc_text = if self.route_draft.location.trim().is_empty() {
                    "локация не указана"
                } else {
                    self.route_draft.location.trim()
                };
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(format!(
                        "{} • {} -> {} • Скорость: {} • {} ш. ({})",
                        self.route_draft.act,
                        fountain_text,
                        loc_text,
                        self.route_draft.game_speed,
                        self.config.coords.waypoints.len(),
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
                        ui.label(
                            egui::RichText::new(format!(
                                "Идёт запись маршрута (шагов: {}). Встань у фонтана в игре, наводи мышь и жми F9 в своём темпе — паузы между шагами запоминаются автоматически. F10 — завершить.",
                                self.config.coords.waypoints.len()
                            ))
                            .strong()
                            .color(egui::Color32::from_rgb(160, 220, 255)),
                        );
                    });
                ui.add_space(6.0);
            }

            // 2. Запись маршрута и темп шагов
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.label(egui::RichText::new("Запись маршрута по F9").strong());
                ui.add_space(4.0);

                ui.horizontal_wrapped(|ui| {
                    if !is_recording {
                        let rec_btn = egui::Button::new(
                            egui::RichText::new("Записать новый (F9)")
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
                                "Запись начата: перейди в игру и жми F9 шаг за шагом (F10 — стоп)"
                                    .to_string(),
                                false,
                            ));
                        }
                    } else {
                        let stop_rec = egui::Button::new(
                            egui::RichText::new("Завершить запись (F10)")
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
                                    "Точки не записаны — возвращён стандартный маршрут".to_string(),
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
                            egui::Button::new("Удалить последний шаг"),
                        )
                        .clicked()
                    {
                        self.config.coords.waypoints.pop();
                        self.sync_config();
                    }

                    if ui.button("Сохранить в конфиг").clicked() {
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
                        "При нажатии F9 сразу двигать героя клавишей Force Move (удобно идти пошагово)",
                    )
                    .changed()
                {
                    self.bot.set_route_record_move(self.route_record_move);
                }

                if ui
                    .checkbox(
                        &mut self.config.use_recorded_step_delays,
                        "Повторять реальные паузы между шагами из записи F9 (рекомендуется)",
                    )
                    .changed()
                {
                    changed = true;
                }

                ui.horizontal_wrapped(|ui| {
                    ui.label("Общая пауза (если без ритма):");
                    if ui
                        .add(
                            egui::DragValue::new(&mut self.config.move_post_delay_ms)
                                .range(200..=5000)
                                .speed(50)
                                .suffix(" мс"),
                        )
                        .changed()
                    {
                        changed = true;
                    }
                    if ui
                        .small_button("Быстро (1000 мс)")
                        .on_hover_text("Задать единую паузу 1000 мс для всех шагов")
                        .clicked()
                    {
                        self.config.move_post_delay_ms = 1000;
                        self.config.move_pre_delay_ms = 250;
                        self.config.use_recorded_step_delays = false;
                        changed = true;
                    }
                    if ui
                        .small_button("Стандарт (2000 мс)")
                        .on_hover_text("Задать единую паузу 2000 мс для всех шагов")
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
            let save_header = egui::CollapsingHeader::new(
                "Сохранить маршрут с описанием (локация, фонтан, пещера) в routes\\",
            )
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
                        ui.label("Название маршрута:");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.route_draft.name)
                                .desired_width(320.0),
                        );
                        ui.end_row();

                        ui.label("Акт / DLC:");
                        egui::ComboBox::from_id_salt("route_act_combo")
                            .width(220.0)
                            .selected_text(&self.route_draft.act)
                            .show_ui(ui, |ui| {
                                for &act in ACT_OPTIONS {
                                    ui.selectable_value(
                                        &mut self.route_draft.act,
                                        act.to_string(),
                                        act,
                                    );
                                }
                            });
                        ui.end_row();

                        ui.label("Фонтан возрождения:");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.route_draft.fountain)
                                .hint_text("Например: Мемфис — северный фонтан")
                                .desired_width(320.0),
                        );
                        ui.end_row();

                        ui.label("Локация / пещера:");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.route_draft.location)
                                .hint_text("Например: Гробница царя / Пещера горгон")
                                .desired_width(320.0),
                        );
                        ui.end_row();

                        ui.label("Скорость игры:");
                        egui::ComboBox::from_id_salt("route_speed_combo")
                            .width(180.0)
                            .selected_text(&self.route_draft.game_speed)
                            .show_ui(ui, |ui| {
                                for &spd in SPEED_OPTIONS {
                                    ui.selectable_value(
                                        &mut self.route_draft.game_speed,
                                        spd.to_string(),
                                        spd,
                                    );
                                }
                            });
                        ui.end_row();

                        ui.label("Заметка (билд / условия):");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.route_draft.notes)
                                .hint_text("Например: _Firewall, баффы 1-2-3, 0 мин на точке")
                                .desired_width(320.0),
                        );
                        ui.end_row();
                    });

                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    let save_btn = egui::Button::new(
                        egui::RichText::new("Сохранить в routes\\")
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
                        if ui.button("Удалить выбранный файл").clicked() {
                            delete_file_action = Some(sel_path);
                        }
                    }
                });
            });

            if let Some(path) = delete_file_action {
                match routes::delete_route_file(&path) {
                    Ok(()) => {
                        self.config.active_route_name.clear();
                        self.refresh_routes(None);
                        self.notice = Some(("Файл маршрута удалён".to_string(), false));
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
                            ui.label(
                                egui::RichText::new(format!(
                                    "Наведи мышь на «{}» в игре и нажми F9!",
                                    target.label()
                                ))
                                .strong()
                                .color(egui::Color32::from_rgb(160, 220, 255)),
                            );
                            if ui.button("Отмена").clicked() {
                                self.bot.arm_capture(None);
                            }
                        });
                    });
                ui.add_space(6.0);
            }

            // 4. Калибровка кнопок меню и 2 доп. точки для модов (под спойлером)
            egui::CollapsingHeader::new(
                "Калибровка кнопок меню и запуск через моды (+2 доп. клика)",
            )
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
                        .unwrap_or_else(|| "н/д".to_string());
                    ui.label(format!("Курсор: {}", cur_text));
                    if let Some((r, g, b)) = snap.cursor_rgb {
                        color_swatch(ui, r, g, b);
                        ui.label(format!("RGB=({},{},{})", r, g, b));
                    }
                });

                ui.horizontal_wrapped(|ui| {
                    ui.label(format!("Пиксель миникарты ({}, {}):", mx, my));
                    match snap.minimap_rgb {
                        Some((r, g, b)) => {
                            color_swatch(ui, r, g, b);
                            ui.label(format!("RGB=({},{},{})", r, g, b));
                        }
                        None => {
                            ui.label("не читается");
                        }
                    }
                });

                ui.add_space(6.0);
                egui::Grid::new("coords_grid")
                    .num_columns(5)
                    .spacing([8.0, 6.0])
                    .show(ui, |ui| {
                        changed |= coord_row(
                            ui,
                            "Выбор персонажа:",
                            &mut self.config.coords.char_select,
                            CaptureTarget::CharSelect,
                            armed,
                            &self.bot,
                        );
                        changed |= coord_row(
                            ui,
                            "Кнопка «Начать игру»:",
                            &mut self.config.coords.start_game,
                            CaptureTarget::StartGame,
                            armed,
                            &self.bot,
                        );
                        changed |= optional_coord_row(
                            ui,
                            "Мод / доп. клик 1:",
                            &mut self.config.coords.mod_click_1,
                            CaptureTarget::ModClick1,
                            armed,
                            &self.bot,
                        );
                        changed |= optional_coord_row(
                            ui,
                            "Мод / доп. клик 2:",
                            &mut self.config.coords.mod_click_2,
                            CaptureTarget::ModClick2,
                            armed,
                            &self.bot,
                        );
                        changed |= coord_row(
                            ui,
                            "Выход: иконка меню (1/3):",
                            &mut self.config.coords.exit_menu,
                            CaptureTarget::ExitMenu,
                            armed,
                            &self.bot,
                        );
                        changed |= coord_row(
                            ui,
                            "Выход: в гл. меню (2/3):",
                            &mut self.config.coords.exit_confirm_1,
                            CaptureTarget::ExitConfirm1,
                            armed,
                            &self.bot,
                        );
                        changed |= coord_row(
                            ui,
                            "Выход: подтвердить (3/3):",
                            &mut self.config.coords.exit_confirm_2,
                            CaptureTarget::ExitConfirm2,
                            armed,
                            &self.bot,
                        );
                        changed |= coord_row(
                            ui,
                            "Пиксель миникарты (опц.):",
                            &mut self.config.coords.minimap_pixel,
                            CaptureTarget::MinimapPixel,
                            armed,
                            &self.bot,
                        );
                    });

                if self.config.enabled_mod_clicks_count() > 0 {
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Порядок доп. кликов:");
                        egui::ComboBox::from_id_salt("mod_clicks_order_combo")
                            .width(340.0)
                            .selected_text(self.config.coords.mod_clicks_order.label())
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
                                            order.label(),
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
                    if ui.button("Сохранить координаты").clicked() {
                        self.save_config();
                    }
                    if ui.button("Сбросить кнопки на эталон 1920x1080").clicked() {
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
                            "Кнопки интерфейса сброшены на эталон 1920x1080 (маршрут сохранён)"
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
        let mut changed = false;

        egui::ScrollArea::vertical().show(ui, |ui| {
            // Карточка персонажа _Firewall
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.label(egui::RichText::new("Персонаж _Firewall").strong());
                ui.add_space(4.0);

                ui.horizontal_wrapped(|ui| {
                    ui.label("В игре:");
                    if self.save_status.firewall_installed {
                        ui.label(
                            egui::RichText::new(format!(
                                "Установлен ({} файлов)",
                                self.save_status.installed_file_count
                            ))
                            .strong()
                            .color(egui::Color32::from_rgb(95, 215, 130)),
                        );
                    } else {
                        ui.label(
                            egui::RichText::new("Не установлен")
                                .strong()
                                .color(egui::Color32::from_rgb(245, 185, 85)),
                        );
                    }

                    let can_install = self.fw_source.is_available();
                    let btn_label = if self.save_status.firewall_installed {
                        "Переустановить _Firewall"
                    } else {
                        "Установить _Firewall в игру"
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
                    egui::RichText::new(self.fw_source.summary())
                        .small()
                        .color(egui::Color32::from_rgb(155, 165, 175)),
                );

                if let Some(report) = &self.last_install {
                    ui.label(
                        egui::RichText::new(format!(
                            "Установлено в {} ({} файлов)",
                            report.target_dir.display(),
                            report.files_written
                        ))
                        .small()
                        .color(egui::Color32::from_rgb(115, 210, 140)),
                    );
                    if let Some(bk) = &report.backup_dir {
                        ui.label(
                            egui::RichText::new(format!("Резервная копия: {}", bk.display()))
                                .small()
                                .color(egui::Color32::from_rgb(165, 170, 180)),
                        );
                    }
                }

                ui.add_space(4.0);
                egui::CollapsingHeader::new("Папка сохранений и другие персонажи").show(ui, |ui| {
                    let auto_path = firewall::default_save_main_dir();
                    ui.horizontal(|ui| {
                        ui.label("Путь (пусто = авто):");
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
                        "найдена"
                    } else {
                        "будет создана при установке"
                    };
                    ui.label(
                        egui::RichText::new(format!(
                            "Текущая папка ({}): {}",
                            dir_state,
                            self.save_status.save_dir.display()
                        ))
                        .small()
                        .color(egui::Color32::from_rgb(155, 160, 170)),
                    );

                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Авто").clicked() {
                            self.config.save_main_dir.clear();
                            self.sync_config();
                            self.refresh_save_status();
                        }
                        if let Some(alt) = firewall::alt_save_main_dir() {
                            if alt != self.save_status.save_dir
                                && ui.button("Titan Quest (без IT)").clicked()
                            {
                                self.config.save_main_dir = alt.to_string_lossy().to_string();
                                self.sync_config();
                                self.refresh_save_status();
                            }
                        }
                        if ui.button("Открыть папку").clicked() {
                            if let Err(e) =
                                firewall::open_folder_in_explorer(&self.save_status.save_dir)
                            {
                                self.notice = Some((e, true));
                            }
                        }
                        if ui.button("Обновить").clicked() {
                            self.refresh_save_status();
                        }
                    });

                    ui.checkbox(
                        &mut self.backup_before_install,
                        "Делать резервную копию старого _Firewall в SaveData\\_Backups",
                    );

                    if !self.save_status.other_characters.is_empty() {
                        ui.label(
                            egui::RichText::new(format!(
                                "Другие герои в папке ({}): {}. Если клик выбора персонажа попадает не туда — перезахвати его в «Маршрут -> Калибровка кнопок».",
                                self.save_status.other_characters.len(),
                                self.save_status.other_characters.join(", ")
                            ))
                            .small()
                            .color(egui::Color32::from_rgb(245, 195, 100)),
                        );
                    }
                });
            });

            ui.add_space(8.0);

            // Основные настройки
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.label(egui::RichText::new("Основные настройки").strong());
                ui.add_space(4.0);

                egui::Grid::new("basic_settings_grid")
                    .num_columns(2)
                    .spacing([14.0, 6.0])
                    .show(ui, |ui| {
                        ui.label("Клавиша Force Move в игре:");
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

                        ui.label("Баффы после входа (через запятую):");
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

                        ui.label("Ожидание загрузки мира:");
                        if ui
                            .add(
                                egui::DragValue::new(&mut self.config.load_wait_secs)
                                    .range(1..=45)
                                    .suffix(" сек"),
                            )
                            .changed()
                        {
                            changed = true;
                        }
                        ui.end_row();

                        ui.label("Ожидание выхода в меню:");
                        if ui
                            .add(
                                egui::DragValue::new(&mut self.config.exit_wait_secs)
                                    .range(1..=30)
                                    .suffix(" сек"),
                            )
                            .on_hover_text(
                                "Пауза после подтверждения выхода в главное меню (защищает от подвисаний игры ночью).",
                            )
                            .changed()
                        {
                            changed = true;
                        }
                        ui.end_row();

                        ui.label("Время фарма на точке (0 = сразу повтор):");
                        if ui
                            .add(
                                egui::DragValue::new(&mut self.config.tomb_minutes)
                                    .range(0..=60)
                                    .suffix(" мин"),
                            )
                            .changed()
                        {
                            changed = true;
                        }
                        ui.end_row();

                        ui.label("Автостоп по времени (0 = всю ночь):");
                        if ui
                            .add(
                                egui::DragValue::new(&mut self.config.auto_stop_minutes)
                                    .range(0..=1440)
                                    .suffix(" мин"),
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
                        "Пауза, если окно Titan Quest не активно (защита рабочего стола)",
                    )
                    .changed()
                {
                    changed = true;
                }
                if ui
                    .checkbox(
                        &mut self.config.keep_pc_awake,
                        "Не давать компьютеру засыпать ночью",
                    )
                    .changed()
                {
                    changed = true;
                }
            });

            ui.add_space(8.0);

            // Редкие настройки скрыты под спойлером
            egui::CollapsingHeader::new(
                "Расширенные настройки (тайминги меню, проверка гробницы, лимиты)",
            )
            .show(ui, |ui| {
                ui.add_space(4.0);
                egui::Grid::new("adv_timings_grid")
                    .num_columns(2)
                    .spacing([14.0, 6.0])
                    .show(ui, |ui| {
                        ui.label("Задержка перед стартом (кнопка):");
                        if ui
                            .add(
                                egui::DragValue::new(&mut self.config.start_delay_secs)
                                    .range(0..=60)
                                    .suffix(" сек"),
                            )
                            .changed()
                        {
                            changed = true;
                        }
                        ui.end_row();

                        ui.label("Пауза после клика в меню:");
                        if ui
                            .add(
                                egui::DragValue::new(&mut self.config.click_delay_ms)
                                    .range(200..=5000)
                                    .speed(50)
                                    .suffix(" мс"),
                            )
                            .changed()
                        {
                            changed = true;
                        }
                        ui.end_row();

                        ui.label("Пауза до / после шага маршрута:");
                        ui.horizontal(|ui| {
                            if ui
                                .add(
                                    egui::DragValue::new(&mut self.config.move_pre_delay_ms)
                                        .range(50..=3000)
                                        .speed(50)
                                        .suffix(" мс"),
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
                                        .suffix(" мс"),
                                )
                                .changed()
                            {
                                changed = true;
                            }
                        });
                        ui.end_row();

                        ui.label("Пауза между баффами:");
                        if ui
                            .add(
                                egui::DragValue::new(&mut self.config.buff_delay_ms)
                                    .range(100..=3000)
                                    .speed(50)
                                    .suffix(" мс"),
                            )
                            .changed()
                        {
                            changed = true;
                        }
                        ui.end_row();

                        ui.label("Лимит забегов (0 = без лимита):");
                        if ui
                            .add(egui::DragValue::new(&mut self.config.max_runs).range(0..=10000))
                            .changed()
                        {
                            changed = true;
                        }
                        ui.end_row();

                        ui.label("Фильтр заголовка окна:");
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
                    egui::RichText::new(
                        "Проверка гробницы по миникарте (нужна только для стандартной гробницы с чёрным углом):",
                    )
                    .small(),
                );
                ui.horizontal(|ui| {
                    ui.label("Режим:");
                    egui::ComboBox::from_id_salt("pixel_mode_combo")
                        .width(270.0)
                        .selected_text(self.config.pixel_mode.label())
                        .show_ui(ui, |ui| {
                            for mode in [
                                PixelMode::Disabled,
                                PixelMode::AnyNonZero,
                                PixelMode::AllNonZero,
                            ] {
                                if ui
                                    .selectable_value(&mut self.config.pixel_mode, mode, mode.label())
                                    .changed()
                                {
                                    changed = true;
                                }
                            }
                        });
                });

                if self.config.pixel_mode != PixelMode::Disabled {
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Интервал проверки:");
                        if ui
                            .add(
                                egui::DragValue::new(&mut self.config.pixel_check_interval_secs)
                                    .range(5..=60)
                                    .suffix(" сек"),
                            )
                            .changed()
                        {
                            changed = true;
                        }
                        ui.separator();
                        ui.label("Допуск чёрного:");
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
                        ui.label("Стоп после ошибок подряд:");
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
                        "Авто-масштабирование координат под текущее разрешение экрана (рекомендуется)",
                    )
                    .changed()
                {
                    changed = true;
                }
                if ui
                    .checkbox(
                        &mut self.config.write_log_file,
                        "Писать журнал в tq-thanatos.log рядом с программой",
                    )
                    .changed()
                {
                    changed = true;
                }
            });

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("Сохранить настройки").clicked() {
                    self.save_config();
                }
                if ui.button("Сбросить по умолчанию").clicked() {
                    self.config = BotConfig::default();
                    self.sync_config();
                    self.notice = Some(("Настройки сброшены на стандартные".to_string(), false));
                }
            });
        });

        if changed {
            self.sync_config();
        }
    }

    fn render_guide(&self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.heading("Краткая инструкция: Avatar of Thanatos (500 000 убийств)");
            ui.label(
                egui::RichText::new(
                    "Счётчик убийств хранится в Steam суммарно по всем персонажам (правки сейва через Mutator не работают).",
                )
                .small()
                .color(egui::Color32::from_rgb(170, 175, 185)),
            );
            ui.add_space(8.0);

            ui.label(egui::RichText::new("1. Подготовь игру").strong());
            ui.label("- Режим экрана: «В окне без рамки» (Borderless) — работает стабильно на FullHD, 2K и 4K.");
            ui.label("- Размер интерфейса (HUD): Обычный (Normal).");
            ui.label("- В управлении назначь «Принудительное движение» (Force Move) на английскую O.");
            ui.label("- Если хочешь использовать готового героя _Firewall — закрой игру и нажми «Установить _Firewall» на вкладке «Запуск» или «Настройки».");
            ui.add_space(8.0);

            ui.label(egui::RichText::new("2. Выбери готовый или запиши свой маршрут (1 минута)").strong());
            ui.label("- На вкладке «Маршрут» можно выбрать встроенный маршрут, импортировать чужой из буфера обмена или записать свой по F9.");
            ui.label("- При записи по F9 программа запоминает реальные паузы между шагами — просто проведи героя от фонтана в обычном темпе, затем нажми F10.");
            ui.label("- Заполни Акт, Фонтан и Локацию и нажми «Сохранить в routes\\» — маршрутом можно делиться кнопкой «Поделиться» (копирует JSON) или файлом из папки routes\\.");
            ui.label("- Нажми «Тест от фонтана» на вкладке «Запуск», чтобы за один проход проверить маршрут.");
            ui.add_space(8.0);

            ui.label(egui::RichText::new("3. Запуск через моды / Свою игру (опционально)").strong());
            ui.label("- Если нужно запускаться через мод (например, xmax) и в меню требуются 1–2 лишних клика — открой «Маршрут -> Калибровка кнопок меню и запуск через моды».");
            ui.label("- Включи «Мод / доп. клик 1» (и при необходимости 2), захвати точки кнопкой F9, задай паузу «Ждать: 2–5 сек» перед каждой кнопкой мода и выбери порядок кликов.");
            ui.add_space(8.0);

            ui.label(egui::RichText::new("4. Настрой время и запускай").strong());
            ui.label("- Бесконечный спавнер — «На точке: 5–10 мин»; быстрые забеги по плотной локации — «На точке: 0 мин».");
            ui.label("- «Загрузка мира» на SSD обычно хватает 3–6 сек.");
            ui.label("- F6 — старт / продолжить | F8 — пауза | F9 — запись шага / захват кнопки | F10 — стоп.");
            ui.add_space(8.0);

            egui::CollapsingHeader::new("Если что-то не работает (FAQ)").show(ui, |ui| {
                ui.label(format!(
                    "- Игра игнорирует клики: закрой бота и запусти tq-thanatos-v{}.exe от имени администратора.",
                    APP_VERSION
                ));
                ui.label("- Кликает мимо кнопок меню: открой «Маршрут -> Калибровка кнопок меню», нажми «Захват F9» и укажи кнопку в игре клавишей F9.");
                ui.label("- Бот ждёт окно игры: проверь строку «Активное окно» на вкладке «Запуск» — заголовок должен содержать фильтр из расширенных настроек (по умолчанию Titan Quest).");
                ui.label("- Нужно отправить диагностику: нажми «Скопировать лог» или «Открыть файл лога» прямо на вкладке «Запуск».");
            });
        });
    }
}

fn coord_row(
    ui: &mut egui::Ui,
    label: &str,
    pt: &mut Point2i,
    target: CaptureTarget,
    armed: Option<CaptureTarget>,
    bot: &BotController,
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
    let is_armed = armed == Some(target);
    let btn_text = if is_armed {
        "Жду F9..."
    } else {
        "Захват F9"
    };
    if ui.button(btn_text).clicked() {
        if is_armed {
            bot.arm_capture(None);
        } else {
            bot.arm_capture(Some(target));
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
    armed: Option<CaptureTarget>,
    bot: &BotController,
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
    let is_armed = armed == Some(target);
    let btn_text = if is_armed {
        "Жду F9..."
    } else {
        "Захват F9"
    };
    if ui.button(btn_text).clicked() {
        if is_armed {
            bot.arm_capture(None);
        } else {
            bot.arm_capture(Some(target));
        }
    }
    if ui
        .add(
            egui::DragValue::new(&mut opt.delay_before_secs)
                .range(0..=30)
                .prefix("Ждать: ")
                .suffix(" сек"),
        )
        .on_hover_text("Пауза перед нажатием этой кнопки (обычно 2–5 сек для загрузки экрана мода)")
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

fn main() -> eframe::Result {
    win_api::init_dpi_awareness();

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([710.0, 650.0])
            .with_min_inner_size([660.0, 540.0]),
        ..Default::default()
    };

    let title = format!("Titan Quest — Bot of Thanatos v{}", APP_VERSION);
    eframe::run_native(
        &title,
        options,
        Box::new(|cc| Ok(Box::new(ThanatosApp::new(cc)))),
    )
}
