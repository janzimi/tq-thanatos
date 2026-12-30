#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod bot;
mod config;
mod firewall;
mod win_api;

use bot::{format_hms, BotController, BotSnapshot, BotState, CaptureTarget};
use config::{BotConfig, CoordinatesConfig, PixelMode, Point2i, BASE_HEIGHT, BASE_WIDTH};
use eframe::egui;
use firewall::{FirewallSource, InstallReport, SaveStatus};
use std::time::Duration;

const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Dashboard,
    Character,
    Settings,
    Calibration,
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
        }
    }

    fn refresh_save_status(&mut self) {
        self.fw_source = firewall::detect_source();
        let save_dir = firewall::resolved_save_main_dir(&self.config);
        self.save_status = firewall::inspect_save_dir(&save_dir);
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

        // Применяем координаты, если пользователь нажал F9 в режиме захвата
        if let Some((target, pt)) = self.bot.take_captured() {
            match target {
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
                    "Захвачено ({}, {}) для «{}» — не забудь сохранить",
                    pt.x,
                    pt.y,
                    target.label()
                ),
                false,
            ));
        }

        let rec_pts = self.bot.take_recorded_points();
        if !rec_pts.is_empty() {
            self.config.coords.waypoints.extend(rec_pts);
            self.sync_config();
            let total = self.config.coords.waypoints.len();
            self.notice = Some((
                format!("Записано шагов маршрута: {} (F10 — завершить)", total),
                false,
            ));
        }

        let snap = self.bot.snapshot();

        egui::TopBottomPanel::top("top_nav").show(ctx, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.heading(format!("Bot of Thanatos v{}", APP_VERSION));
                ui.separator();
                ui.selectable_value(&mut self.tab, Tab::Dashboard, "Запуск");
                ui.selectable_value(&mut self.tab, Tab::Character, "Персонаж");
                ui.selectable_value(&mut self.tab, Tab::Settings, "Настройки");
                ui.selectable_value(&mut self.tab, Tab::Calibration, "Калибровка");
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
            Tab::Character => self.render_character(ui, &snap),
            Tab::Settings => self.render_settings(ui),
            Tab::Calibration => self.render_calibration(ui, &snap),
            Tab::Guide => self.render_guide(ui),
        });
    }
}

impl ThanatosApp {
    fn render_dashboard(&mut self, ui: &mut egui::Ui, snap: &BotSnapshot) {
        // Предупреждения безопасности и разрешения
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
                            egui::RichText::new("Персонаж _Firewall ещё не установлен в сохранения Titan Quest.")
                                .strong()
                                .color(egui::Color32::from_rgb(175, 220, 255)),
                        );
                        if self.fw_source.is_available() && ui.button("Установить _Firewall").clicked() {
                            self.run_install_firewall();
                        }
                        if ui.button("Подробнее").clicked() {
                            self.tab = Tab::Character;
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
                                "Экран {}x{} (эталон маршрута: 1920x1080). Поставь 1920x1080 в игре или включи авто-масштабирование.",
                                sw, sh
                            ))
                            .color(egui::Color32::from_rgb(255, 215, 130)),
                        );
                        if ui.button("Включить масштабирование").clicked() {
                            self.config.scale_to_screen = true;
                            self.sync_config();
                        }
                    });
                });
            ui.add_space(6.0);
        }

        // Карточка состояния
        let (badge_text, badge_color) = match snap.state {
            BotState::Idle => ("Остановлен", egui::Color32::from_rgb(170, 175, 185)),
            BotState::Countdown(_) => ("Отсчёт до старта", egui::Color32::from_rgb(245, 195, 75)),
            BotState::WaitingForGame => (
                "Ожидание окна игры",
                egui::Color32::from_rgb(245, 165, 65),
            ),
            BotState::Paused => ("На паузе (F8)", egui::Color32::from_rgb(245, 195, 75)),
            BotState::Running => ("Работает", egui::Color32::from_rgb(90, 220, 130)),
        };

        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label("Статус:");
                ui.label(egui::RichText::new(badge_text).strong().color(badge_color));
                ui.separator();
                ui.label(format!("Экран: {}x{}", sw, sh));
                if is_1080p {
                    ui.label(
                        egui::RichText::new("(OK)")
                            .strong()
                            .color(egui::Color32::from_rgb(95, 215, 130)),
                    );
                } else if self.config.scale_to_screen {
                    ui.label(
                        egui::RichText::new("(масштаб авто)")
                            .small()
                            .color(egui::Color32::from_rgb(95, 215, 130)),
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
            ui.horizontal(|ui| {
                ui.label(format!("Время: {}", format_hms(snap.elapsed_secs)));
                ui.separator();
                ui.label(format!("Забег: #{}", snap.current_run));
                ui.separator();
                ui.label(format!("Завершено: {}", snap.completed_runs));
                ui.separator();
                let fail_color = if snap.failed_runs > 0 {
                    egui::Color32::from_rgb(245, 130, 110)
                } else {
                    egui::Color32::from_rgb(180, 185, 195)
                };
                let fail_text = if snap.consecutive_fails > 0 {
                    format!("Ошибок: {} (подряд: {})", snap.failed_runs, snap.consecutive_fails)
                } else {
                    format!("Ошибок: {}", snap.failed_runs)
                };
                ui.label(egui::RichText::new(fail_text).color(fail_color));
            });

            let win_text = if snap.active_window.is_empty() {
                "—"
            } else {
                snap.active_window.as_str()
            };
            ui.label(
                egui::RichText::new(format!("Активное окно: {}", win_text))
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
                    if ui.add_sized([185.0, 34.0], start_btn).clicked() {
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
                        .add_sized([155.0, 34.0], test_btn)
                        .on_hover_text(
                            "Один тестовый пробег без меню: встань героем у фонтана, бот нажмёт баффы, пробежит маршрут и проверит пиксель миникарты.",
                        )
                        .clicked()
                    {
                        self.sync_config();
                        self.bot.start_test_route();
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
                    if ui.add_sized([155.0, 34.0], pause_btn).clicked() {
                        self.bot.toggle_pause();
                    }

                    let stop_btn = egui::Button::new(
                        egui::RichText::new("Остановить (F10)")
                            .strong()
                            .color(egui::Color32::WHITE),
                    )
                    .fill(egui::Color32::from_rgb(175, 52, 52));
                    if ui.add_sized([155.0, 34.0], stop_btn).clicked() {
                        self.bot.stop();
                    }
                }
            });
        });

        ui.add_space(8.0);

        // Быстрые настройки ночного режима прямо на главном экране
        let mut changed = false;
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.label(egui::RichText::new("Быстрые параметры ночного фарма:").strong());
            ui.label(
                egui::RichText::new(
                    "В игре: 1920x1080 | Окно без рамок | HUD Normal | Скорость игры: Обычная | Force Move: O",
                )
                .small()
                .color(egui::Color32::from_rgb(160, 185, 215)),
            );
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label("Минут в гробнице:");
                if ui
                    .add(
                        egui::DragValue::new(&mut self.config.tomb_minutes)
                            .range(1..=60)
                            .suffix(" мин"),
                    )
                    .changed()
                {
                    changed = true;
                }
                ui.separator();
                ui.label("Клавиша Force Move:");
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut self.config.force_move_key)
                            .desired_width(36.0),
                    )
                    .changed()
                {
                    changed = true;
                }
                ui.separator();
                ui.label("Баффы:");
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut self.config.buff_keys).desired_width(75.0),
                    )
                    .changed()
                {
                    changed = true;
                }
            });

            ui.horizontal(|ui| {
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
            });

            ui.horizontal(|ui| {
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
                .max_height(190.0)
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    if snap.logs.is_empty() {
                        ui.label(
                            "Открой главное меню Titan Quest (герой на точке), нажми «Запустить фарм» или F6 прямо в игре.",
                        );
                    } else {
                        for line in &snap.logs {
                            ui.label(egui::RichText::new(line).monospace().size(12.0));
                        }
                    }
                });
        });
    }

    fn render_character(&mut self, ui: &mut egui::Ui, _snap: &BotSnapshot) {

        egui::ScrollArea::vertical().show(ui, |ui| {
            // Карточка источника
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.label(egui::RichText::new("Источник персонажа _Firewall").strong());
                ui.add_space(4.0);
                let src_color = match &self.fw_source {
                    FirewallSource::Embedded { .. } => egui::Color32::from_rgb(95, 215, 130),
                    FirewallSource::External { .. } => egui::Color32::from_rgb(155, 210, 255),
                    FirewallSource::Missing => egui::Color32::from_rgb(245, 120, 110),
                };
                ui.label(egui::RichText::new(self.fw_source.summary()).color(src_color));
                ui.label(
                    egui::RichText::new(
                        "Старые папки Backup / Backup-moved by TQVault и файлы .bak автоматически исключены.",
                    )
                    .small()
                    .color(egui::Color32::from_rgb(155, 160, 170)),
                );
            });

            ui.add_space(8.0);

            // Карточка установки в SaveData\Main
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.label(egui::RichText::new("Папка сохранений Titan Quest (SaveData\\Main)").strong());
                ui.add_space(4.0);

                ui.horizontal(|ui| {
                    ui.label("Статус в игре:");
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
                });

                let auto_path = firewall::default_save_main_dir();
                ui.horizontal(|ui| {
                    ui.label("Путь (пусто = авто):");
                    if ui
                        .add(
                            egui::TextEdit::singleline(&mut self.config.save_main_dir)
                                .hint_text(auto_path.to_string_lossy().as_ref())
                                .desired_width(390.0),
                        )
                        .changed()
                    {
                        self.sync_config();
                    }
                });

                ui.label(
                    egui::RichText::new(format!(
                        "Целевая папка: {}",
                        self.save_status.save_dir.display()
                    ))
                    .small()
                    .color(egui::Color32::from_rgb(155, 160, 170)),
                );

                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Автоопределение").clicked() {
                        self.config.save_main_dir.clear();
                        self.sync_config();
                        self.refresh_save_status();
                    }
                    if let Some(alt) = firewall::alt_save_main_dir() {
                        if alt != self.save_status.save_dir
                            && ui.button("Папка Titan Quest (без IT)").clicked()
                        {
                            self.config.save_main_dir = alt.to_string_lossy().to_string();
                            self.sync_config();
                            self.refresh_save_status();
                        }
                    }
                    if ui.button("Открыть папку").clicked() {
                        if let Err(e) = firewall::open_folder_in_explorer(&self.save_status.save_dir) {
                            self.notice = Some((e, true));
                        }
                    }
                    if ui.button("Обновить статус").clicked() {
                        self.refresh_save_status();
                    }
                    if ui.button("Сохранить путь").clicked() {
                        self.save_config();
                    }
                });

                ui.add_space(6.0);
                ui.checkbox(
                    &mut self.backup_before_install,
                    "Делать резервную копию, если _Firewall уже есть (в SaveData\\_Backups)",
                );

                ui.label(
                    egui::RichText::new(
                        "Закрой Titan Quest перед установкой или обновлением, чтобы игра подхватила персонажа.",
                    )
                    .small()
                    .color(egui::Color32::from_rgb(245, 195, 100)),
                );

                ui.add_space(6.0);
                let can_install = self.fw_source.is_available();
                let btn_label = if self.save_status.firewall_installed {
                    "Переустановить _Firewall в игру"
                } else {
                    "Установить _Firewall в игру"
                };
                let install_btn = egui::Button::new(
                    egui::RichText::new(btn_label)
                        .strong()
                        .color(egui::Color32::WHITE),
                )
                .fill(egui::Color32::from_rgb(40, 132, 72));
                if ui
                    .add_enabled(can_install, install_btn)
                    .clicked()
                {
                    self.run_install_firewall();
                }

                if let Some(report) = &self.last_install {
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new(format!(
                            "Установлено: {} ({} файлов, {})",
                            report.target_dir.display(),
                            report.files_written,
                            firewall::format_bytes(report.bytes_written)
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
            });

            ui.add_space(8.0);

            // Карточка существующих персонажей
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.label(egui::RichText::new("Другие персонажи в SaveData\\Main").strong());
                ui.add_space(4.0);
                if !self.save_status.save_dir_exists {
                    ui.label("Папка сохранений пока не создана — при установке программа создаст её автоматически.");
                } else if self.save_status.other_characters.is_empty() {
                    ui.label(
                        egui::RichText::new(
                            "Других персонажей не найдено — _Firewall окажется единственным и точно попадёт под клик (1737, 132).",
                        )
                        .color(egui::Color32::from_rgb(115, 210, 140)),
                    );
                } else {
                    ui.label(format!(
                        "Найдено других персонажей: {} ({})",
                        self.save_status.other_characters.len(),
                        self.save_status.other_characters.join(", ")
                    ));
                    ui.label(
                        egui::RichText::new(
                            "Проверь в главном меню игры, куда кликает «Выбор персонажа». Если выделяется не Firewall — открой «Калибровка», наведи мышь на Firewall и нажми F9.",
                        )
                        .small()
                        .color(egui::Color32::from_rgb(245, 195, 100)),
                    );
                }
            });
        });
    }

    fn render_settings(&mut self, ui: &mut egui::Ui) {
        let mut changed = false;

        egui::ScrollArea::vertical().show(ui, |ui| {
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.label(egui::RichText::new("Тайминги забега").strong());
                ui.add_space(4.0);
                egui::Grid::new("timings_grid")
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

                        ui.label("Ожидание загрузки мира:");
                        if ui
                            .add(
                                egui::DragValue::new(&mut self.config.load_wait_secs)
                                    .range(3..=45)
                                    .suffix(" сек"),
                            )
                            .changed()
                        {
                            changed = true;
                        }
                        ui.end_row();

                        ui.label("Время фарма в гробнице:");
                        if ui
                            .add(
                                egui::DragValue::new(&mut self.config.tomb_minutes)
                                    .range(1..=60)
                                    .suffix(" мин"),
                            )
                            .changed()
                        {
                            changed = true;
                        }
                        ui.end_row();

                        ui.label("Интервал проверки миникарты:");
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
                        ui.end_row();

                        ui.label("Пауза после клика в меню:");
                        if ui
                            .add(
                                egui::DragValue::new(&mut self.config.click_delay_ms)
                                    .range(300..=5000)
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
                                        .range(100..=3000)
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
                                        .range(500..=5000)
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
                                    .range(200..=3000)
                                    .speed(50)
                                    .suffix(" мс"),
                            )
                            .changed()
                        {
                            changed = true;
                        }
                        ui.end_row();
                    });
            });

            ui.add_space(8.0);

            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.label(egui::RichText::new("Проверка гробницы (пиксель миникарты)").strong());
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label("Режим проверки:");
                    egui::ComboBox::from_id_salt("pixel_mode_combo")
                        .width(280.0)
                        .selected_text(self.config.pixel_mode.label())
                        .show_ui(ui, |ui| {
                            for mode in [
                                PixelMode::AnyNonZero,
                                PixelMode::AllNonZero,
                                PixelMode::Disabled,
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
                ui.horizontal(|ui| {
                    ui.label("Допуск чёрного цвета (0 = строго 0,0,0):");
                    if ui
                        .add(
                            egui::DragValue::new(&mut self.config.pixel_black_threshold)
                                .range(0..=40),
                        )
                        .changed()
                    {
                        changed = true;
                    }
                });
            });

            ui.add_space(8.0);

            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.label(egui::RichText::new("Безопасность и лимиты").strong());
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

                ui.horizontal(|ui| {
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
                });

                ui.horizontal(|ui| {
                    ui.label("Лимит забегов (0 = без лимита):");
                    if ui
                        .add(egui::DragValue::new(&mut self.config.max_runs).range(0..=10000))
                        .changed()
                    {
                        changed = true;
                    }
                });

                ui.horizontal(|ui| {
                    ui.label("Остановка при ошибках подряд (0 = выкл):");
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

                if ui
                    .checkbox(
                        &mut self.config.scale_to_screen,
                        "Пропорционально масштабировать координаты с 1920x1080 под текущий экран",
                    )
                    .changed()
                {
                    changed = true;
                }

                if ui
                    .checkbox(
                        &mut self.config.write_log_file,
                        "Писать лог в файл tq-thanatos.log рядом с программой",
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
                if ui.button("Сбросить настройки по умолчанию").clicked() {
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

    fn render_calibration(&mut self, ui: &mut egui::Ui, snap: &BotSnapshot) {
        let armed = self.bot.armed_capture();
        let mut changed = false;

        egui::ScrollArea::vertical().show(ui, |ui| {
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.label(egui::RichText::new("Живой монитор экрана и пикселя").strong());
                ui.add_space(4.0);

                let (sw, sh) = snap.screen_size;
                let (mx, my) = self
                    .config
                    .map_point(self.config.coords.minimap_pixel, (sw, sh));

                ui.horizontal(|ui| {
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

                ui.horizontal(|ui| {
                    ui.label(format!("Пиксель миникарты ({}, {}):", mx, my));
                    match snap.minimap_rgb {
                        Some((r, g, b)) => {
                            color_swatch(ui, r, g, b);
                            let not_in_tomb = self
                                .config
                                .pixel_mode
                                .is_not_in_tomb(r, g, b, self.config.pixel_black_threshold);
                            let verdict = if not_in_tomb {
                                ("НЕ в гробнице", egui::Color32::from_rgb(245, 175, 75))
                            } else {
                                ("В гробнице (чёрный)", egui::Color32::from_rgb(90, 220, 130))
                            };
                            ui.label(format!("RGB=({},{},{}) ->", r, g, b));
                            ui.label(egui::RichText::new(verdict.0).strong().color(verdict.1));
                        }
                        None => {
                            ui.label("не удалось прочитать (GetPixel)");
                        }
                    }
                });

                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(
                        "Что это: точка в правом верхнем углу миникарты. На улице она цветная, а внутри гробницы — чёрная (0,0,0). По ней бот проверяет, дошёл ли герой.",
                    )
                    .small()
                    .color(egui::Color32::from_rgb(160, 165, 175)),
                );
            });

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
                ui.add_space(8.0);
            }

            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.label(
                    egui::RichText::new("Ключевые точки интерфейса (база 1920x1080)").strong(),
                );
                ui.label(
                    egui::RichText::new(
                        "Если персонаж стоит в другом слоте или кнопки смещены — нажми «Захват F9», наведи курсор в игре и нажми F9.",
                    )
                    .small()
                    .color(egui::Color32::from_rgb(165, 170, 180)),
                );
                ui.add_space(6.0);

                egui::Grid::new("coords_grid")
                    .num_columns(4)
                    .spacing([10.0, 6.0])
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
                        changed |= coord_row(
                            ui,
                            "Пиксель миникарты:",
                            &mut self.config.coords.minimap_pixel,
                            CaptureTarget::MinimapPixel,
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
                    });

                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Сохранить координаты").clicked() {
                        self.save_config();
                    }
                    if ui.button("Сбросить всё на эталон 1920x1080").clicked() {
                        self.config.coords = CoordinatesConfig::default();
                        self.sync_config();
                        self.notice = Some((
                            "Координаты и маршрут сброшены на эталонные 1920x1080".to_string(),
                            false,
                        ));
                    }
                });
            });

            ui.add_space(8.0);

            let is_recording = self.bot.is_route_recording();
            if is_recording {
                egui::Frame::group(ui.style())
                    .fill(egui::Color32::from_rgb(35, 58, 85))
                    .show(ui, |ui| {
                        ui.label(
                            egui::RichText::new(format!(
                                "Идёт запись маршрута (записано шагов: {}). Встань у фонтана в игре, наводи мышь по пути в гробницу и жми F9 раз в ~2 сек. F10 — завершить.",
                                self.config.coords.waypoints.len()
                            ))
                            .strong()
                            .color(egui::Color32::from_rgb(160, 220, 255)),
                        );
                    });
                ui.add_space(6.0);
            }

            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.label(egui::RichText::new("Маршрут в гробницу (запись по F9)").strong());
                let route_kind = if self.config.is_custom_route() {
                    "пользовательский маршрут"
                } else {
                    "стандартный Bot of Thanatos"
                };
                ui.label(format!(
                    "Точек маршрута: {} ({})",
                    self.config.coords.waypoints.len(),
                    route_kind
                ));
                ui.label(
                    egui::RichText::new(
                        "Если герой упирается в стену (например, другая скорость игры, другой билд или зум камеры) — можно за 1 минуту записать свой маршрут от фонтана в гробницу.",
                    )
                    .small()
                    .color(egui::Color32::from_rgb(165, 170, 180)),
                );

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

                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    if !is_recording {
                        let rec_btn = egui::Button::new(
                            egui::RichText::new("Записать новый маршрут (F9)")
                                .strong()
                                .color(egui::Color32::WHITE),
                        )
                        .fill(egui::Color32::from_rgb(48, 102, 152));
                        if ui.add(rec_btn).clicked() {
                            self.config.coords.waypoints.clear();
                            self.sync_config();
                            self.bot.start_route_recording(self.route_record_move);
                            self.notice = Some((
                                "Запись начата: перейди в игру и жми F9 на каждом шаге до гробницы"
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
                        if ui.add(stop_rec).clicked() {
                            self.bot.stop_route_recording();
                            if self.config.coords.waypoints.is_empty() {
                                self.config.coords.waypoints = config::default_waypoints();
                                self.sync_config();
                                self.notice = Some((
                                    "Точки не записаны — возвращён стандартный маршрут (26 точек)"
                                        .to_string(),
                                    true,
                                ));
                            } else {
                                self.notice = Some((
                                    format!(
                                        "Запись завершена ({} шагов) — нажми «Сохранить маршрут»",
                                        self.config.coords.waypoints.len()
                                    ),
                                    false,
                                ));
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

                    if ui.button("Сбросить на 26 стандартных").clicked() {
                        self.bot.stop_route_recording();
                        self.config.coords.waypoints = config::default_waypoints();
                        self.sync_config();
                        self.notice = Some((
                            "Возвращён стандартный маршрут (26 точек)".to_string(),
                            false,
                        ));
                    }

                    if ui.button("Сохранить маршрут").clicked() {
                        if self.config.coords.waypoints.is_empty() {
                            self.config.coords.waypoints = config::default_waypoints();
                        }
                        self.save_config();
                    }
                });
            });
        });

        if changed {
            self.sync_config();
        }
    }

    fn render_guide(&self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.heading("Полная инструкция: Avatar of Thanatos (500 000 убийств)");
            ui.label(
                egui::RichText::new(
                    "Счётчик 500 000 убийств хранится в Steam суммарно по всем персонажам (правки сейва через Mutator не работают).",
                )
                .small()
                .color(egui::Color32::from_rgb(170, 175, 185)),
            );
            ui.add_space(8.0);

            ui.label(egui::RichText::new("Шаг 1. Установка персонажа _Firewall").strong());
            ui.label("- Закрой Titan Quest.");
            ui.label("- Открой вкладку «Персонаж» и нажми «Установить _Firewall в игру» (кнопка также появляется баннером на вкладке «Запуск»).");
            ui.label("- Программа сама скопирует персонажа в Documents\\My Games\\Titan Quest - Immortal Throne\\SaveData\\Main\\_Firewall. Старые Backup-папки и .bak уже отфильтрованы, а твои существующие герои не затрагиваются.");
            ui.label("- Если _Firewall уже был, старая версия сохранится в SaveData\\_Backups (вне папки Main, чтобы не мешать списку героев).");
            ui.label("- Если OneDrive перенёс «Документы» или игра использует нестандартный путь — поправь путь во вкладке «Персонаж» и проверь, что в «Открыть папку» лежат твои сохранения.");
            ui.label("- Зачем нужен именно Firewall: 26 точек маршрута и тайминги подобраны под его скорость бега, сопротивления и сохранённый фонтан возрождения.");
            ui.add_space(8.0);

            ui.label(egui::RichText::new("Шаг 2. Обязательные настройки в Titan Quest").strong());
            ui.label("- Режим экрана: «В окне без рамки» (Borderless) — работает стабильнее всего, включая 2K/4K мониторы и масштабирование Windows.");
            ui.label("- Разрешение экрана: 1920x1080 (на 2K/4K в безрамочном режиме авто-масштабирование координат включено по умолчанию).");
            ui.label("- Скорость игры (Game Speed): ОБЯЗАТЕЛЬНО «Обычная» (Normal)! На «Быстрой» и «Очень быстрой» герой перелетает повороты и упирается в стены.");
            ui.label("- Размер интерфейса (HUD Size): Normal (Обычный). Миникарта в правом верхнем углу должна быть включена, зум камеры — стандартный.");
            ui.label("- Управление: назначь клавишу Force Move («Принудительное движение») на английскую O.");
            ui.add_space(8.0);

            ui.label(egui::RichText::new("Шаг 3. Подготовка персонажа перед стартом").strong());
            ui.label("- Запусти Titan Quest и убедись, что Firewall появился в списке персонажей.");
            ui.label("- Выбери Firewall, проверь, что баффы/ауры стоят на клавишах 1, 2, 3, затем нажми Esc и вернись в главное меню.");
            ui.label("- Если в списке есть другие персонажи и Firewall оказался НЕ на первом месте (точка 1737, 132), открой вкладку «Калибровка», нажми «Захват F9» напротив «Выбор персонажа», наведи мышь на Firewall в меню игры и нажми F9. После этого нажми «Сохранить координаты».");
            ui.add_space(8.0);

            ui.label(egui::RichText::new("Шаг 4. Первый тестовый забег (посмотри глазами)").strong());
            ui.label("- Оставь игру на экране выбора персонажа (главное меню со списком героев и кнопкой «Начать» / «Start» справа) и не трогай мышь во время работы бота.");
            ui.label("- Нажми «Запустить фарм» (даётся 10 сек на переключение в игру; меняется в «Настройки») либо перейди в окно игры и нажми F6.");
            ui.label("- Что должно произойти: выбор Firewall -> старт -> загрузка (~10 сек) -> баффы 1, 2, 3 -> путь по 26 точкам в гробницу -> ожидание 10 мин -> выход в меню -> повтор.");
            ui.label("- Быстрая проверка маршрута: встань персонажем у фонтана и нажми «Тест от фонтана» — бот за 1 минуту проверит баффы, маршрут и пиксель миникарты без входа/выхода в меню.");
            ui.label("- Что такое «Пиксель миникарты»: точка в правом верхнем углу миникарты. На улице она цветная, а внутри гробницы — чёрная (0, 0, 0). Каждые 15 секунд бот проверяет её и при промахе сразу перезапускает забег.");
            ui.add_space(8.0);

            ui.label(egui::RichText::new("Шаг 5. Ночной режим и горячие клавиши").strong());
            ui.label("- F6 — быстрый старт (или выход из паузы).");
            ui.label("- F8 — пауза / продолжить (таймер не сбрасывается).");
            ui.label("- F10 — безопасная остановка (зажатые клавиши отпускаются).");
            ui.label("- F9 — захват координат во вкладке «Калибровка».");
            ui.label("- На ночь оставь включёнными: «Только при активном Titan Quest», «Не давать ПК засыпать» и при желании «Автостоп» (например, 480 мин = 8 часов). По умолчанию бот сам остановится после 5 неудачных забегов подряд.");
            ui.label("- Во время работы бот двигает курсор и нажимает клавиши — не пользуйся этим ПК параллельно.");
            ui.add_space(8.0);

            ui.label(egui::RichText::new("Шаг 6. Частые проблемы и решения").strong());
            ui.label("- Бот не начинает кликать из главного меню: посмотри строку статуса («Ждём окно ...») и «Активное окно» — заголовок окна игры должен содержать текст фильтра (по умолчанию Titan Quest). Убедись, что открыт экран выбора персонажа, а не стартовая заставка.");
            ui.label(format!("- Игра игнорирует клики или вверху красный баннер: закрой бота и запусти tq-thanatos-v{}.exe правой кнопкой -> «Запуск от имени администратора».", APP_VERSION));
            ui.label("- В режиме Full screen пиксель миникарты всегда не чёрный или не читается: переключи игру в «В окне без рамки», либо увеличь «Допуск чёрного цвета», либо выключи проверку пикселя во вкладке «Настройки» (ожидание строго по таймеру).");
            ui.label("- Медленный HDD / игра не успевает загрузиться за 10 сек: увеличь «Ожидание загрузки мира» до 15–20 сек.");
            ui.label("- Персонаж бежит, но упирается в стену: проверь, что в настройках Titan Quest стоит «Скорость игры: Обычная» (не «Быстрая» / «Очень быстрая») и стандартный зум камеры. Если нужно фармить на своей скорости или своим героем — запиши собственный маршрут по F9 во вкладке «Калибровка».");
            ui.label("- Если Steam Cloud перезаписывает или не видит _Firewall: временно отключи Steam Cloud для Titan Quest или убедись, что копируешь в ту папку SaveData\\Main, откуда читает игра.");
            ui.label(format!("- Антивирус / Windows Defender: из-за SendInput свежий portable .exe может попасть в карантин — добавь папку dist или tq-thanatos-v{}.exe в исключения.", APP_VERSION));
            ui.label("- Логи диагностики: на вкладке «Запуск» есть кнопки «Скопировать лог» и «Открыть файл лога» (пишется в tq-thanatos.log рядом с программой).");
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
        .add(egui::DragValue::new(&mut pt.x).range(0..=7680).prefix("X: "))
        .changed()
    {
        changed = true;
    }
    if ui
        .add(egui::DragValue::new(&mut pt.y).range(0..=4320).prefix("Y: "))
        .changed()
    {
        changed = true;
    }
    let is_armed = armed == Some(target);
    let btn_text = if is_armed { "Жду F9..." } else { "Захват F9" };
    if ui.button(btn_text).clicked() {
        if is_armed {
            bot.arm_capture(None);
        } else {
            bot.arm_capture(Some(target));
        }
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
            .with_inner_size([700.0, 680.0])
            .with_min_inner_size([660.0, 560.0]),
        ..Default::default()
    };

    let title = format!("Titan Quest — Bot of Thanatos v{}", APP_VERSION);
    eframe::run_native(
        &title,
        options,
        Box::new(|cc| Ok(Box::new(ThanatosApp::new(cc)))),
    )
}
