use crate::config::{BotConfig, ExtraClicksOrder, PixelMode, Point2i, Waypoint};
use crate::i18n::Lang;
use crate::win_api;
use std::collections::VecDeque;
use std::fs::OpenOptions;
use std::io::Write;
use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

static HELD_VK: AtomicU16 = AtomicU16::new(0);
static HELD_SCAN: AtomicU16 = AtomicU16::new(0);
static LEFT_MOUSE_DOWN: AtomicBool = AtomicBool::new(false);

pub fn release_stuck_inputs() {
    let vk = HELD_VK.swap(0, Ordering::SeqCst);
    let scan = HELD_SCAN.swap(0, Ordering::SeqCst);
    if vk != 0 || scan != 0 {
        let _ = win_api::send_key_raw(vk, scan, true);
    }
    if LEFT_MOUSE_DOWN.swap(false, Ordering::SeqCst) {
        let _ = win_api::send_mouse_left(true);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BotState {
    Idle,
    Countdown(u32),
    WaitingForGame,
    Paused,
    Running,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureTarget {
    ModClick1,
    ModClick2,
    CharSelect,
    StartGame,
    MinimapPixel,
    ExitMenu,
    ExitConfirm1,
    ExitConfirm2,
}

impl CaptureTarget {
    pub fn label(self, lang: Lang) -> &'static str {
        match self {
            CaptureTarget::ModClick1 => lang.tr("Мод / доп. клик 1", "Mod / extra click 1"),
            CaptureTarget::ModClick2 => lang.tr("Мод / доп. клик 2", "Mod / extra click 2"),
            CaptureTarget::CharSelect => lang.tr("Выбор персонажа", "Character select"),
            CaptureTarget::StartGame => lang.tr("Кнопка «Начать игру»", "Start Game button"),
            CaptureTarget::MinimapPixel => lang.tr("Пиксель миникарты", "Minimap pixel"),
            CaptureTarget::ExitMenu => {
                lang.tr("Кнопка меню выхода (1/3)", "Exit menu button (1/3)")
            }
            CaptureTarget::ExitConfirm1 => {
                lang.tr("Выход в главное меню (2/3)", "Exit to main menu (2/3)")
            }
            CaptureTarget::ExitConfirm2 => {
                lang.tr("Подтверждение выхода (3/3)", "Confirm exit (3/3)")
            }
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub enum RecordEvent {
    Push {
        x: i32,
        y: i32,
        prev_delay_ms: Option<u64>,
    },
    FinishLast {
        last_delay_ms: u64,
    },
}

#[derive(Debug, Clone)]
pub struct BotSnapshot {
    pub state: BotState,
    pub phase_text: String,
    pub progress: f32,
    pub current_run: u32,
    pub completed_runs: u32,
    pub failed_runs: u32,
    pub consecutive_fails: u32,
    pub elapsed_secs: u64,
    pub input_blocked_warning: bool,
    pub last_error: Option<String>,
    pub active_window: String,
    pub screen_size: (i32, i32),
    pub cursor_pos: Option<(i32, i32)>,
    pub cursor_rgb: Option<(u8, u8, u8)>,
    pub minimap_rgb: Option<(u8, u8, u8)>,
    pub logs: VecDeque<String>,
}

const READY_RU: &str = "Готов к запуску";
const READY_EN: &str = "Ready to start";

impl BotSnapshot {
    pub fn default_for(lang: Lang) -> Self {
        Self {
            state: BotState::Idle,
            phase_text: lang.tr(READY_RU, READY_EN).to_string(),
            progress: 0.0,
            current_run: 0,
            completed_runs: 0,
            failed_runs: 0,
            consecutive_fails: 0,
            elapsed_secs: 0,
            input_blocked_warning: false,
            last_error: None,
            active_window: String::new(),
            screen_size: win_api::screen_resolution(),
            cursor_pos: None,
            cursor_rgb: None,
            minimap_rgb: None,
            logs: VecDeque::with_capacity(120),
        }
    }
}

impl Default for BotSnapshot {
    fn default() -> Self {
        Self::default_for(Lang::system_default())
    }
}

struct Shared {
    config: BotConfig,
    snapshot: BotSnapshot,
    capture_target: Option<CaptureTarget>,
    captured_result: Option<(CaptureTarget, Point2i)>,
    record_events: Vec<RecordEvent>,
    record_last_press: Option<Instant>,
}

#[derive(Clone)]
pub struct BotController {
    shared: Arc<Mutex<Shared>>,
    run_active: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    start_immediate: Arc<AtomicBool>,
    test_route_only: Arc<AtomicBool>,
    route_recording: Arc<AtomicBool>,
    route_record_move: Arc<AtomicBool>,
    shutdown: Arc<AtomicBool>,
}

struct SessionCleanup {
    keep_awake: bool,
}

impl Drop for SessionCleanup {
    fn drop(&mut self) {
        release_stuck_inputs();
        if self.keep_awake {
            win_api::set_keep_awake(false);
        }
    }
}

impl BotController {
    pub fn new(config: BotConfig) -> Self {
        let lang = config.effective_lang();
        let controller = Self {
            shared: Arc::new(Mutex::new(Shared {
                config,
                snapshot: BotSnapshot::default_for(lang),
                capture_target: None,
                captured_result: None,
                record_events: Vec::new(),
                record_last_press: None,
            })),
            run_active: Arc::new(AtomicBool::new(false)),
            paused: Arc::new(AtomicBool::new(false)),
            start_immediate: Arc::new(AtomicBool::new(false)),
            test_route_only: Arc::new(AtomicBool::new(false)),
            route_recording: Arc::new(AtomicBool::new(false)),
            route_record_move: Arc::new(AtomicBool::new(true)),
            shutdown: Arc::new(AtomicBool::new(false)),
        };
        controller.spawn_monitor_thread();
        controller.spawn_worker_thread();
        controller
    }

    fn lang(&self) -> Lang {
        self.shared
            .lock()
            .map(|g| g.config.effective_lang())
            .unwrap_or_else(|_| Lang::system_default())
    }

    pub fn update_config(&self, config: BotConfig) {
        let lang = config.effective_lang();
        if let Ok(mut g) = self.shared.lock() {
            g.config = config;
            if g.snapshot.state == BotState::Idle
                && (g.snapshot.phase_text == READY_RU || g.snapshot.phase_text == READY_EN)
            {
                g.snapshot.phase_text = lang.tr(READY_RU, READY_EN).to_string();
            }
        }
    }

    pub fn start(&self, immediate: bool) {
        self.route_recording.store(false, Ordering::SeqCst);
        if let Ok(mut g) = self.shared.lock() {
            g.snapshot.last_error = None;
            g.snapshot.input_blocked_warning = false;
        }
        self.test_route_only.store(false, Ordering::SeqCst);
        self.start_immediate.store(immediate, Ordering::SeqCst);
        self.paused.store(false, Ordering::SeqCst);
        self.run_active.store(true, Ordering::SeqCst);
    }

    pub fn start_test_route(&self) {
        self.route_recording.store(false, Ordering::SeqCst);
        if let Ok(mut g) = self.shared.lock() {
            g.snapshot.last_error = None;
            g.snapshot.input_blocked_warning = false;
        }
        self.test_route_only.store(true, Ordering::SeqCst);
        self.start_immediate.store(false, Ordering::SeqCst);
        self.paused.store(false, Ordering::SeqCst);
        self.run_active.store(true, Ordering::SeqCst);
    }

    pub fn toggle_pause(&self) {
        if !self.run_active.load(Ordering::SeqCst) {
            return;
        }
        let lang = self.lang();
        let was_paused = self.paused.fetch_xor(true, Ordering::SeqCst);
        if !was_paused {
            release_stuck_inputs();
            self.push_log(lang.tr(
                "Пауза (нажмите F8 или кнопку для продолжения)",
                "Paused (press F8 or the button to resume)",
            ));
        } else {
            self.push_log(lang.tr("Работа продолжена", "Resumed"));
        }
    }

    pub fn stop(&self) {
        self.run_active.store(false, Ordering::SeqCst);
        self.paused.store(false, Ordering::SeqCst);
        release_stuck_inputs();
    }

    pub fn shutdown(&self) {
        self.stop();
        self.shutdown.store(true, Ordering::SeqCst);
    }

    pub fn clear_logs(&self) {
        if let Ok(mut g) = self.shared.lock() {
            g.snapshot.logs.clear();
        }
    }

    pub fn arm_capture(&self, target: Option<CaptureTarget>) {
        if target.is_some() {
            self.route_recording.store(false, Ordering::SeqCst);
        }
        if let Ok(mut g) = self.shared.lock() {
            g.capture_target = target;
            g.captured_result = None;
        }
    }

    pub fn armed_capture(&self) -> Option<CaptureTarget> {
        self.shared.lock().ok().and_then(|g| g.capture_target)
    }

    pub fn take_captured(&self) -> Option<(CaptureTarget, Point2i)> {
        self.shared
            .lock()
            .ok()
            .and_then(|mut g| g.captured_result.take())
    }

    pub fn start_route_recording(&self, move_hero: bool) {
        self.stop();
        self.route_record_move.store(move_hero, Ordering::SeqCst);
        if let Ok(mut g) = self.shared.lock() {
            g.capture_target = None;
            g.record_events.clear();
            g.record_last_press = None;
        }
        let lang = self.lang();
        self.route_recording.store(true, Ordering::SeqCst);
        self.push_log(lang.tr(
            "Запись маршрута включена: наводи курсор в игре и жми F9 на каждом шаге (F10 — стоп)",
            "Route recording started: aim cursor in game and press F9 at each step (F10 to stop)",
        ));
    }

    pub fn set_route_record_move(&self, move_hero: bool) {
        self.route_record_move.store(move_hero, Ordering::SeqCst);
    }

    pub fn stop_route_recording(&self) {
        if self.route_recording.swap(false, Ordering::SeqCst) {
            if let Ok(mut g) = self.shared.lock() {
                if let Some(prev_t) = g.record_last_press.take() {
                    let dt_ms = prev_t.elapsed().as_millis() as u64;
                    let last_delay_ms = dt_ms.saturating_sub(190).clamp(400, 4000);
                    g.record_events
                        .push(RecordEvent::FinishLast { last_delay_ms });
                }
            }
            let lang = self.lang();
            self.push_log(lang.tr(
                "Запись маршрута завершена — сохрани маршрут и описание",
                "Route recording finished — save the route and its description",
            ));
        }
    }

    pub fn is_route_recording(&self) -> bool {
        self.route_recording.load(Ordering::SeqCst)
    }

    pub fn take_record_events(&self) -> Vec<RecordEvent> {
        if let Ok(mut g) = self.shared.lock() {
            std::mem::take(&mut g.record_events)
        } else {
            Vec::new()
        }
    }

    pub fn full_log_text(&self) -> String {
        let log_path = BotConfig::log_path();
        if let Ok(content) = std::fs::read_to_string(&log_path) {
            if !content.trim().is_empty() {
                return content;
            }
        }
        self.shared
            .lock()
            .map(|g| {
                g.snapshot
                    .logs
                    .iter()
                    .cloned()
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .unwrap_or_default()
    }

    pub fn snapshot(&self) -> BotSnapshot {
        self.shared
            .lock()
            .map(|g| g.snapshot.clone())
            .unwrap_or_default()
    }

    fn push_log(&self, msg: impl Into<String>) {
        let msg = msg.into();
        let write_file = if let Ok(mut g) = self.shared.lock() {
            let secs = g.snapshot.elapsed_secs;
            let line = format!("[{}] {}", format_hms(secs), msg);
            if g.snapshot.logs.len() >= 100 {
                g.snapshot.logs.pop_front();
            }
            g.snapshot.logs.push_back(line.clone());
            if g.config.write_log_file {
                Some(line)
            } else {
                None
            }
        } else {
            None
        };

        if let Some(line) = write_file {
            if let Ok(mut file) = OpenOptions::new()
                .create(true)
                .append(true)
                .open(BotConfig::log_path())
            {
                let _ = writeln!(file, "{}", line);
            }
        }
    }

    fn set_phase(&self, state: BotState, phase: impl Into<String>, progress: f32) {
        if let Ok(mut g) = self.shared.lock() {
            g.snapshot.state = state;
            g.snapshot.phase_text = phase.into();
            g.snapshot.progress = progress.clamp(0.0, 1.0);
        }
    }

    fn spawn_monitor_thread(&self) {
        let ctrl = self.clone();
        thread::spawn(move || {
            let mut prev_f6 = false;
            let mut prev_f8 = false;
            let mut prev_f9 = false;
            let mut prev_f10 = false;
            let mut tick: u32 = 0;

            while !ctrl.shutdown.load(Ordering::SeqCst) {
                let f6 = win_api::is_vk_down(win_api::VK_F6);
                let f8 = win_api::is_vk_down(win_api::VK_F8);
                let f9 = win_api::is_vk_down(win_api::VK_F9);
                let f10 = win_api::is_vk_down(win_api::VK_F10);

                if f6 && !prev_f6 {
                    if !ctrl.run_active.load(Ordering::SeqCst) {
                        let lang = ctrl.lang();
                        ctrl.push_log(lang.tr("Горячая клавиша F6: запуск", "Hotkey F6: start"));
                        ctrl.start(true);
                    } else if ctrl.paused.load(Ordering::SeqCst) {
                        ctrl.toggle_pause();
                    }
                }
                if f8 && !prev_f8 && ctrl.run_active.load(Ordering::SeqCst) {
                    ctrl.toggle_pause();
                }
                if f10 && !prev_f10 {
                    if ctrl.run_active.load(Ordering::SeqCst) {
                        let lang = ctrl.lang();
                        ctrl.push_log(lang.tr(
                            "Горячая клавиша F10: безопасная остановка",
                            "Hotkey F10: safe stop",
                        ));
                        ctrl.stop();
                    } else if ctrl.is_route_recording() {
                        ctrl.stop_route_recording();
                    }
                }
                if f9 && !prev_f9 {
                    if ctrl.is_route_recording() && !ctrl.run_active.load(Ordering::SeqCst) {
                        if let Some((cx, cy)) = win_api::get_cursor_pos() {
                            let screen = win_api::screen_resolution();
                            let now = Instant::now();
                            let (stored, prev_delay_ms, move_key) =
                                if let Ok(mut g) = ctrl.shared.lock() {
                                    let pt = g.config.unmap_point(cx, cy, screen);
                                    let lang = g.config.effective_lang();
                                    let prev_delay = g.record_last_press.map(|prev_t| {
                                        let dt = now.duration_since(prev_t).as_millis() as u64;
                                        dt.saturating_sub(190).clamp(250, 8000)
                                    });
                                    g.record_last_press = Some(now);
                                    g.record_events.push(RecordEvent::Push {
                                        x: pt.x,
                                        y: pt.y,
                                        prev_delay_ms: prev_delay,
                                    });
                                    (pt, prev_delay, g.config.parsed_force_move_char(lang).ok())
                                } else {
                                    (Point2i::new(cx, cy), None, None)
                                };
                            let lang = ctrl.lang();
                            let delay_note = match prev_delay_ms {
                                Some(ms) => match lang {
                                    Lang::Ru => format!(" | пауза пред. шага: {} мс", ms),
                                    Lang::En => format!(" | prev step delay: {} ms", ms),
                                },
                                None => String::new(),
                            };
                            ctrl.push_log(match lang {
                                Lang::Ru => format!(
                                    "F9 [маршрут]: ({}, {}) -> база ({}, {}){}",
                                    cx, cy, stored.x, stored.y, delay_note
                                ),
                                Lang::En => format!(
                                    "F9 [route]: ({}, {}) -> base ({}, {}){}",
                                    cx, cy, stored.x, stored.y, delay_note
                                ),
                            });
                            if ctrl.route_record_move.load(Ordering::SeqCst) {
                                if let Some(ch) = move_key {
                                    if let Some((vk, scan)) = win_api::char_to_vk_and_scan(ch) {
                                        let _ = win_api::send_key_raw(vk, scan, false);
                                        thread::sleep(Duration::from_millis(80));
                                        let _ = win_api::send_key_raw(vk, scan, true);
                                    }
                                }
                            }
                        }
                    } else if let Some(target) = ctrl.armed_capture() {
                        if let Some((cx, cy)) = win_api::get_cursor_pos() {
                            let screen = win_api::screen_resolution();
                            let stored = if let Ok(mut g) = ctrl.shared.lock() {
                                let pt = g.config.unmap_point(cx, cy, screen);
                                g.captured_result = Some((target, pt));
                                g.capture_target = None;
                                pt
                            } else {
                                Point2i::new(cx, cy)
                            };
                            let lang = ctrl.lang();
                            ctrl.push_log(match lang {
                                Lang::Ru => format!(
                                    "F9: захвачено ({}, {}) -> сохранено ({}, {}) для «{}»",
                                    cx,
                                    cy,
                                    stored.x,
                                    stored.y,
                                    target.label(lang)
                                ),
                                Lang::En => format!(
                                    "F9: captured ({}, {}) -> saved ({}, {}) for \"{}\"",
                                    cx,
                                    cy,
                                    stored.x,
                                    stored.y,
                                    target.label(lang)
                                ),
                            });
                        }
                    }
                }

                prev_f6 = f6;
                prev_f8 = f8;
                prev_f9 = f9;
                prev_f10 = f10;

                // Обновляем диагностику экрана, курсора и пикселя миникарты каждые ~200 мс
                if tick == 0 {
                    let screen = win_api::screen_resolution();
                    let active_win = win_api::active_window_title();
                    let cursor = win_api::get_cursor_pos();
                    let cursor_rgb = cursor.and_then(|(x, y)| win_api::get_pixel(x, y));

                    let minimap_pt = ctrl
                        .shared
                        .lock()
                        .ok()
                        .map(|g| g.config.map_point(g.config.coords.minimap_pixel, screen));
                    let minimap_rgb = minimap_pt.and_then(|(x, y)| win_api::get_pixel(x, y));

                    if let Ok(mut g) = ctrl.shared.lock() {
                        g.snapshot.screen_size = screen;
                        g.snapshot.active_window = active_win;
                        g.snapshot.cursor_pos = cursor;
                        g.snapshot.cursor_rgb = cursor_rgb;
                        g.snapshot.minimap_rgb = minimap_rgb;
                    }
                }

                tick = if tick >= 4 { 0 } else { tick + 1 };
                thread::sleep(Duration::from_millis(40));
            }
        });
    }

    fn spawn_worker_thread(&self) {
        let ctrl = self.clone();
        thread::spawn(move || {
            while !ctrl.shutdown.load(Ordering::SeqCst) {
                if !ctrl.run_active.load(Ordering::SeqCst) {
                    thread::sleep(Duration::from_millis(60));
                    continue;
                }
                ctrl.run_session();
            }
        });
    }

    fn is_active(&self) -> bool {
        self.run_active.load(Ordering::SeqCst) && !self.shutdown.load(Ordering::SeqCst)
    }

    fn current_config(&self) -> BotConfig {
        self.shared
            .lock()
            .map(|g| g.config.clone())
            .unwrap_or_default()
    }

    fn note_send_result(&self, ok: bool) {
        if !ok {
            let mut should_log = false;
            if let Ok(mut g) = self.shared.lock() {
                if !g.snapshot.input_blocked_warning {
                    g.snapshot.input_blocked_warning = true;
                    should_log = true;
                }
            }
            if should_log {
                let lang = self.lang();
                self.push_log(lang.tr(
                    "ВНИМАНИЕ: Windows заблокировала ввод (SendInput/SetCursorPos=0). Запусти программу от имени администратора!",
                    "WARNING: Windows blocked input (SendInput/SetCursorPos=0). Run the program as Administrator!",
                ));
            }
        }
    }

    fn window_matches(&self, cfg: &BotConfig) -> bool {
        if !cfg.only_when_game_active {
            return true;
        }
        let filter = cfg.window_title_filter.trim().to_lowercase();
        if filter.is_empty() {
            return true;
        }
        let title = win_api::active_window_title().to_lowercase();
        if title.contains("bot of thanatos") {
            return false;
        }
        title.contains(&filter)
    }

    fn wait_ready(&self, cfg: &BotConfig, session_start: Instant) -> bool {
        let mut logged_wait = false;
        let mut saved_phase: Option<String> = None;
        while self.is_active() {
            let lang = self.lang();
            if let Ok(mut g) = self.shared.lock() {
                g.snapshot.elapsed_secs = session_start.elapsed().as_secs();
            }

            if self.paused.load(Ordering::SeqCst) {
                release_stuck_inputs();
                if let Ok(mut g) = self.shared.lock() {
                    if saved_phase.is_none() {
                        saved_phase = Some(g.snapshot.phase_text.clone());
                    }
                    g.snapshot.state = BotState::Paused;
                    g.snapshot.phase_text = lang
                        .tr("Пауза (F8 — продолжить)", "Paused (F8 to resume)")
                        .to_string();
                }
                thread::sleep(Duration::from_millis(50));
                continue;
            }

            if !self.window_matches(cfg) {
                release_stuck_inputs();
                let current_title = win_api::active_window_title();
                let title_display = if current_title.trim().is_empty() {
                    lang.tr("нет / рабочий стол", "none / desktop")
                } else {
                    current_title.trim()
                };
                let filter_display = cfg.window_title_filter.trim();
                let wait_msg = match lang {
                    Lang::Ru => format!(
                        "Ждём окно «{}» (активно: «{}»)",
                        filter_display, title_display
                    ),
                    Lang::En => format!(
                        "Waiting for \"{}\" window (active: \"{}\")",
                        filter_display, title_display
                    ),
                };
                if !logged_wait {
                    self.push_log(&wait_msg);
                    logged_wait = true;
                }
                if let Ok(mut g) = self.shared.lock() {
                    if saved_phase.is_none() {
                        saved_phase = Some(g.snapshot.phase_text.clone());
                    }
                    g.snapshot.state = BotState::WaitingForGame;
                    g.snapshot.phase_text = wait_msg;
                }
                thread::sleep(Duration::from_millis(120));
                continue;
            }

            if logged_wait {
                self.push_log(lang.tr(
                    "Окно игры активно — продолжаем",
                    "Game window is active — resuming",
                ));
            }
            if let Ok(mut g) = self.shared.lock() {
                if let Some(prev) = saved_phase.take() {
                    g.snapshot.phase_text = prev;
                }
                g.snapshot.state = BotState::Running;
            }
            return true;
        }
        false
    }

    fn sleep_active_ms(&self, cfg: &BotConfig, session_start: Instant, total_ms: u64) -> bool {
        let mut remaining = total_ms;
        while remaining > 0 {
            if !self.wait_ready(cfg, session_start) {
                return false;
            }
            let step = remaining.min(50);
            thread::sleep(Duration::from_millis(step));
            remaining -= step;
        }
        self.is_active()
    }

    fn click_point(
        &self,
        cfg: &BotConfig,
        session_start: Instant,
        pt: Point2i,
        after_delay_ms: u64,
        label: &str,
    ) -> bool {
        if !self.wait_ready(cfg, session_start) {
            return false;
        }
        let screen = win_api::screen_resolution();
        let (x, y) = cfg.map_point(pt, screen);
        self.note_send_result(win_api::send_mouse_move_abs(x, y));
        self.note_send_result(win_api::set_cursor_pos(x, y));
        if !self.sleep_active_ms(cfg, session_start, 80) {
            return false;
        }

        let lang = cfg.effective_lang();
        self.push_log(format!(
            "{} ({}, {}) — {}",
            lang.tr("Клик", "Click"),
            x,
            y,
            label
        ));
        LEFT_MOUSE_DOWN.store(true, Ordering::SeqCst);
        self.note_send_result(win_api::send_mouse_left(false));
        let ok = self.sleep_active_ms(cfg, session_start, 110);
        LEFT_MOUSE_DOWN.store(false, Ordering::SeqCst);
        self.note_send_result(win_api::send_mouse_left(true));
        if !ok {
            return false;
        }
        self.sleep_active_ms(cfg, session_start, after_delay_ms)
    }

    fn press_key(
        &self,
        cfg: &BotConfig,
        session_start: Instant,
        vk: u16,
        scan: u16,
        after_delay_ms: u64,
    ) -> bool {
        if !self.wait_ready(cfg, session_start) {
            return false;
        }
        HELD_VK.store(vk, Ordering::SeqCst);
        HELD_SCAN.store(scan, Ordering::SeqCst);
        self.note_send_result(win_api::send_key_raw(vk, scan, false));
        let ok = self.sleep_active_ms(cfg, session_start, 100);
        HELD_VK.store(0, Ordering::SeqCst);
        HELD_SCAN.store(0, Ordering::SeqCst);
        self.note_send_result(win_api::send_key_raw(vk, scan, true));
        if !ok {
            return false;
        }
        self.sleep_active_ms(cfg, session_start, after_delay_ms)
    }

    fn move_step(
        &self,
        cfg: &BotConfig,
        session_start: Instant,
        wp: Waypoint,
        vk: u16,
        scan: u16,
    ) -> bool {
        let (pre_ms, post_ms) = if cfg.use_recorded_step_delays {
            if let Some(rec_ms) = wp.delay_ms {
                (50, rec_ms)
            } else {
                (cfg.move_pre_delay_ms, cfg.move_post_delay_ms)
            }
        } else {
            (cfg.move_pre_delay_ms, cfg.move_post_delay_ms)
        };

        if !self.sleep_active_ms(cfg, session_start, pre_ms) {
            return false;
        }
        if !self.wait_ready(cfg, session_start) {
            return false;
        }
        let screen = win_api::screen_resolution();
        let (x, y) = cfg.map_point(wp.point(), screen);
        self.note_send_result(win_api::send_mouse_move_abs(x, y));
        self.note_send_result(win_api::set_cursor_pos(x, y));
        if !self.sleep_active_ms(cfg, session_start, 40) {
            return false;
        }

        HELD_VK.store(vk, Ordering::SeqCst);
        HELD_SCAN.store(scan, Ordering::SeqCst);
        self.note_send_result(win_api::send_key_raw(vk, scan, false));
        let ok = self.sleep_active_ms(cfg, session_start, 100);
        HELD_VK.store(0, Ordering::SeqCst);
        HELD_SCAN.store(0, Ordering::SeqCst);
        self.note_send_result(win_api::send_key_raw(vk, scan, true));
        if !ok {
            return false;
        }
        self.sleep_active_ms(cfg, session_start, post_ms)
    }

    fn run_session(&self) {
        let cfg = self.current_config();
        let lang = cfg.effective_lang();

        let force_char = match cfg.parsed_force_move_char(lang) {
            Ok(c) => c,
            Err(e) => {
                if let Ok(mut g) = self.shared.lock() {
                    g.snapshot.last_error = Some(e.clone());
                    g.snapshot.state = BotState::Idle;
                }
                self.push_log(format!(
                    "{}: {}",
                    lang.tr("Ошибка настроек", "Settings error"),
                    e
                ));
                self.run_active.store(false, Ordering::SeqCst);
                return;
            }
        };

        let (move_vk, move_scan) = match win_api::char_to_vk_and_scan(force_char) {
            Some(pair) => pair,
            None => {
                let e = match lang {
                    Lang::Ru => format!(
                        "Не удалось определить код клавиши '{}' в текущей раскладке",
                        force_char
                    ),
                    Lang::En => format!(
                        "Could not determine key code for '{}' in current layout",
                        force_char
                    ),
                };
                if let Ok(mut g) = self.shared.lock() {
                    g.snapshot.last_error = Some(e.clone());
                    g.snapshot.state = BotState::Idle;
                }
                self.push_log(format!(
                    "{}: {}",
                    lang.tr("Ошибка клавиши Force Move", "Force Move key error"),
                    e
                ));
                self.run_active.store(false, Ordering::SeqCst);
                return;
            }
        };

        let mut buff_pairs = Vec::new();
        for ch in cfg.parsed_buff_chars() {
            match win_api::char_to_vk_and_scan(ch) {
                Some(pair) => buff_pairs.push((ch, pair.0, pair.1)),
                None => {
                    self.push_log(match lang {
                        Lang::Ru => format!(
                            "Пропущена клавиша баффа '{}': не найден код в текущей раскладке",
                            ch
                        ),
                        Lang::En => format!(
                            "Skipped buff key '{}': key code not found in current layout",
                            ch
                        ),
                    });
                }
            }
        }

        if cfg.keep_pc_awake {
            win_api::set_keep_awake(true);
        }
        let _cleanup = SessionCleanup {
            keep_awake: cfg.keep_pc_awake,
        };

        if let Ok(mut g) = self.shared.lock() {
            g.snapshot.current_run = 0;
            g.snapshot.completed_runs = 0;
            g.snapshot.failed_runs = 0;
            g.snapshot.consecutive_fails = 0;
            g.snapshot.elapsed_secs = 0;
        }

        let immediate = self.start_immediate.swap(false, Ordering::SeqCst);
        let test_only = self.test_route_only.swap(false, Ordering::SeqCst);
        let delay = if immediate {
            0
        } else if test_only {
            cfg.start_delay_secs.min(5)
        } else {
            cfg.start_delay_secs
        };

        if delay > 0 {
            let prompt = if test_only {
                match lang {
                    Lang::Ru => format!(
                        "Тест маршрута через {} сек — перейди в игру (персонаж у фонтана)!",
                        delay
                    ),
                    Lang::En => format!(
                        "Route test in {}s — switch to the game (hero at fountain)!",
                        delay
                    ),
                }
            } else {
                match lang {
                    Lang::Ru => format!(
                        "Отсчёт {} сек — переключись в главное меню Titan Quest!",
                        delay
                    ),
                    Lang::En => {
                        format!("Starting in {}s — switch to Titan Quest main menu!", delay)
                    }
                }
            };
            self.push_log(&prompt);
            for rem in (1..=delay).rev() {
                if !self.is_active() {
                    break;
                }
                let phase_lang = self.lang();
                self.set_phase(
                    BotState::Countdown(rem),
                    match phase_lang {
                        Lang::Ru => format!("Старт через {} сек — переключись в Titan Quest", rem),
                        Lang::En => format!("Starting in {}s — switch to Titan Quest", rem),
                    },
                    0.0,
                );
                let mut left = 1000u64;
                while left > 0 && self.is_active() {
                    let s = left.min(50);
                    thread::sleep(Duration::from_millis(s));
                    left -= s;
                }
            }
        }

        if !self.is_active() {
            let stopped_msg = self
                .lang()
                .tr("Остановлен до запуска", "Stopped before start");
            self.set_phase(BotState::Idle, stopped_msg, 0.0);
            self.push_log(stopped_msg);
            return;
        }

        let session_start = Instant::now();
        if test_only {
            self.push_log(match lang {
                Lang::Ru => format!(
                    "Тест маршрута от фонтана (v{}, {} точек)",
                    env!("CARGO_PKG_VERSION"),
                    cfg.coords.waypoints.len()
                ),
                Lang::En => format!(
                    "Testing route from fountain (v{}, {} waypoints)",
                    env!("CARGO_PKG_VERSION"),
                    cfg.coords.waypoints.len()
                ),
            });
            self.run_test_route_once(&cfg, session_start, move_vk, move_scan, &buff_pairs);
            return;
        }

        self.push_log(match lang {
            Lang::Ru => format!(
                "Сессия Bot of Thanatos v{} запущена",
                env!("CARGO_PKG_VERSION")
            ),
            Lang::En => format!(
                "Bot of Thanatos v{} session started",
                env!("CARGO_PKG_VERSION")
            ),
        });

        let mut run_no: u32 = 1;
        let mut completed: u32 = 0;
        let mut failed: u32 = 0;
        let mut consecutive_fails: u32 = 0;

        while self.is_active() {
            let cfg = self.current_config();
            let lang = cfg.effective_lang();

            if cfg.auto_stop_minutes > 0
                && session_start.elapsed().as_secs() >= (cfg.auto_stop_minutes as u64) * 60
            {
                self.push_log(match lang {
                    Lang::Ru => format!(
                        "Достигнут лимит времени ({} мин) — автоостановка",
                        cfg.auto_stop_minutes
                    ),
                    Lang::En => format!(
                        "Time limit reached ({} min) — auto-stop",
                        cfg.auto_stop_minutes
                    ),
                });
                break;
            }

            if let Ok(mut g) = self.shared.lock() {
                g.snapshot.current_run = run_no;
                g.snapshot.elapsed_secs = session_start.elapsed().as_secs();
            }

            // 1. Вход в игру (с учётом опциональных кликов для модов и их задержек)
            self.push_log(match lang {
                Lang::Ru => format!("Забег #{}: вход в игру", run_no),
                Lang::En => format!("Run #{}: entering game", run_no),
            });
            let lbl_mod1 = lang.tr("мод / доп. клик 1", "mod / extra click 1");
            let lbl_mod2 = lang.tr("мод / доп. клик 2", "mod / extra click 2");
            let lbl_char = lang.tr("выбор персонажа", "character select");
            let lbl_start = lang.tr("кнопка «Начать»", "Start button");
            let mut enter_steps: Vec<(Point2i, &str, u32)> = Vec::with_capacity(4);
            let m1 = cfg.coords.mod_click_1;
            let m2 = cfg.coords.mod_click_2;
            match cfg.coords.mod_clicks_order {
                ExtraClicksOrder::BeforeChar => {
                    if m1.enabled {
                        enter_steps.push((m1.point, lbl_mod1, m1.delay_before_secs));
                    }
                    if m2.enabled {
                        enter_steps.push((m2.point, lbl_mod2, m2.delay_before_secs));
                    }
                    enter_steps.push((cfg.coords.char_select, lbl_char, 0));
                    enter_steps.push((cfg.coords.start_game, lbl_start, 0));
                }
                ExtraClicksOrder::AfterStart => {
                    enter_steps.push((cfg.coords.char_select, lbl_char, 0));
                    enter_steps.push((cfg.coords.start_game, lbl_start, 0));
                    if m1.enabled {
                        enter_steps.push((m1.point, lbl_mod1, m1.delay_before_secs));
                    }
                    if m2.enabled {
                        enter_steps.push((m2.point, lbl_mod2, m2.delay_before_secs));
                    }
                }
                ExtraClicksOrder::Split => {
                    if m1.enabled {
                        enter_steps.push((m1.point, lbl_mod1, m1.delay_before_secs));
                    }
                    enter_steps.push((cfg.coords.char_select, lbl_char, 0));
                    enter_steps.push((cfg.coords.start_game, lbl_start, 0));
                    if m2.enabled {
                        enter_steps.push((m2.point, lbl_mod2, m2.delay_before_secs));
                    }
                }
            }

            let total_enter = enter_steps.len().max(1);
            let mut enter_ok = true;
            for idx in 0..enter_steps.len() {
                let (pt, label, delay_before_secs) = enter_steps[idx];
                let frac = (idx + 1) as f32 / total_enter as f32;
                if delay_before_secs > 0 {
                    let wait_msg = match lang {
                        Lang::Ru => format!("Ожидание {} сек перед «{}»", delay_before_secs, label),
                        Lang::En => format!("Waiting {}s before \"{}\"", delay_before_secs, label),
                    };
                    self.push_log(&wait_msg);
                    self.set_phase(BotState::Running, wait_msg, 0.02 + 0.06 * frac);
                    if !self.sleep_active_ms(&cfg, session_start, (delay_before_secs as u64) * 1000)
                    {
                        enter_ok = false;
                        break;
                    }
                }

                let next_has_custom_delay = enter_steps
                    .get(idx + 1)
                    .is_some_and(|&(_, _, next_delay)| next_delay > 0);
                let after_ms = if next_has_custom_delay {
                    200
                } else {
                    cfg.click_delay_ms
                };

                self.set_phase(
                    BotState::Running,
                    format!("{}: {}", lang.tr("Вход в игру", "Entering game"), label),
                    0.02 + 0.06 * frac,
                );
                if !self.click_point(&cfg, session_start, pt, after_ms, label) {
                    enter_ok = false;
                    break;
                }
            }
            if !enter_ok {
                break;
            }

            self.set_phase(
                BotState::Running,
                match lang {
                    Lang::Ru => format!("Ожидание загрузки мира ({} сек)", cfg.load_wait_secs),
                    Lang::En => format!("Waiting for world load ({}s)", cfg.load_wait_secs),
                },
                0.10,
            );
            if !self.sleep_active_ms(&cfg, session_start, (cfg.load_wait_secs as u64) * 1000) {
                break;
            }

            // 2. Активация баффов
            if !buff_pairs.is_empty() {
                self.push_log(match lang {
                    Lang::Ru => format!("Забег #{}: активация баффов ({})", run_no, cfg.buff_keys),
                    Lang::En => format!("Run #{}: activating buffs ({})", run_no, cfg.buff_keys),
                });
                for (idx, &(ch, vk, scan)) in buff_pairs.iter().enumerate() {
                    self.set_phase(
                        BotState::Running,
                        format!(
                            "{} '{}' ({}/{})",
                            lang.tr("Бафф", "Buff"),
                            ch,
                            idx + 1,
                            buff_pairs.len()
                        ),
                        0.12 + 0.03 * ((idx + 1) as f32 / buff_pairs.len() as f32),
                    );
                    if !self.press_key(&cfg, session_start, vk, scan, cfg.buff_delay_ms) {
                        break;
                    }
                }
                if !self.is_active() {
                    break;
                }
            }

            // 3. Пробег по маршруту
            let total_wp = cfg.coords.waypoints.len().max(1);
            self.push_log(match lang {
                Lang::Ru => format!(
                    "Забег #{}: пробег по маршруту ({} точек)",
                    run_no,
                    cfg.coords.waypoints.len()
                ),
                Lang::En => format!(
                    "Run #{}: running route ({} waypoints)",
                    run_no,
                    cfg.coords.waypoints.len()
                ),
            });
            let mut route_ok = true;
            for (idx, &wp) in cfg.coords.waypoints.iter().enumerate() {
                let frac = (idx + 1) as f32 / total_wp as f32;
                self.set_phase(
                    BotState::Running,
                    match lang {
                        Lang::Ru => format!("Маршрут: шаг {}/{}", idx + 1, total_wp),
                        Lang::En => format!("Route: step {}/{}", idx + 1, total_wp),
                    },
                    0.15 + 0.30 * frac,
                );
                if !self.move_step(&cfg, session_start, wp, move_vk, move_scan) {
                    route_ok = false;
                    break;
                }
            }
            if !route_ok {
                break;
            }

            // 4. Ожидание на точке (0 мин = сразу выход в меню для быстрых забегов)
            let total_wait_secs = (cfg.tomb_minutes as u64) * 60;
            let check_step_secs = (cfg.pixel_check_interval_secs.clamp(5, 60)) as u64;
            let mut waited_secs: u64 = 0;
            let mut run_failed = false;

            if total_wait_secs == 0 {
                self.push_log(match lang {
                    Lang::Ru => format!(
                        "Забег #{}: маршрут пройден, ожидание 0 мин — сразу перезаход",
                        run_no
                    ),
                    Lang::En => format!(
                        "Run #{}: route complete, 0 min wait — relogging immediately",
                        run_no
                    ),
                });
            } else {
                self.push_log(match lang {
                    Lang::Ru => format!(
                        "Забег #{}: персонаж на точке, фарм {} мин",
                        run_no, cfg.tomb_minutes
                    ),
                    Lang::En => format!(
                        "Run #{}: hero on spot, farming {} min",
                        run_no, cfg.tomb_minutes
                    ),
                });

                while waited_secs < total_wait_secs {
                    if !self.wait_ready(&cfg, session_start) {
                        break;
                    }

                    let step_lang = self.lang();
                    if cfg.pixel_mode != PixelMode::Disabled {
                        let screen = win_api::screen_resolution();
                        let (px, py) = cfg.map_point(cfg.coords.minimap_pixel, screen);
                        if let Some((r, g, b)) = win_api::get_pixel(px, py) {
                            if cfg
                                .pixel_mode
                                .is_not_in_tomb(r, g, b, cfg.pixel_black_threshold)
                            {
                                self.push_log(match step_lang {
                                    Lang::Ru => format!(
                                        "Забег #{}: проверка гробницы не пройдена — RGB({},{})=({},{},{}) -> выход",
                                        run_no, px, py, r, g, b
                                    ),
                                    Lang::En => format!(
                                        "Run #{}: tomb check failed — RGB({},{})=({},{},{}) -> exiting",
                                        run_no, px, py, r, g, b
                                    ),
                                });
                                run_failed = true;
                                break;
                            }
                        } else if waited_secs == 0 {
                            self.push_log(step_lang.tr(
                                "Не удалось считать пиксель миникарты — продолжаем по таймеру",
                                "Failed to read minimap pixel — continuing by timer",
                            ));
                        }
                    }

                    let frac = waited_secs as f32 / total_wait_secs as f32;
                    self.set_phase(
                        BotState::Running,
                        format!(
                            "{}: {} / {}",
                            step_lang.tr("Фарм на точке", "Farming on spot"),
                            format_mm_ss(waited_secs),
                            format_mm_ss(total_wait_secs)
                        ),
                        0.45 + 0.45 * frac,
                    );

                    let chunk = (total_wait_secs - waited_secs).min(check_step_secs);
                    if !self.sleep_active_ms(&cfg, session_start, chunk * 1000) {
                        break;
                    }
                    waited_secs += chunk;
                }
            }

            if !self.is_active() {
                break;
            }

            if run_failed {
                failed += 1;
                consecutive_fails += 1;
            } else {
                consecutive_fails = 0;
            }

            // 5. Выход в главное меню (с запасом времени на выгрузку мира)
            let exit_lang = self.lang();
            self.push_log(match exit_lang {
                Lang::Ru => format!("Забег #{}: выход в главное меню", run_no),
                Lang::En => format!("Run #{}: exiting to main menu", run_no),
            });
            let exit_pts = [
                (
                    cfg.coords.exit_menu,
                    exit_lang.tr("меню выхода (1/3)", "exit menu (1/3)"),
                ),
                (
                    cfg.coords.exit_confirm_1,
                    exit_lang.tr("выход в гл. меню (2/3)", "exit to main menu (2/3)"),
                ),
                (
                    cfg.coords.exit_confirm_2,
                    exit_lang.tr("подтверждение выхода (3/3)", "confirm exit (3/3)"),
                ),
            ];
            let mut exit_ok = true;
            for (idx, (pt, label)) in exit_pts.iter().enumerate() {
                self.set_phase(
                    BotState::Running,
                    match exit_lang {
                        Lang::Ru => format!("Выход в главное меню ({}/3)", idx + 1),
                        Lang::En => format!("Exiting to main menu ({}/3)", idx + 1),
                    },
                    0.90 + 0.025 * ((idx + 1) as f32),
                );
                let after_ms = if idx == 2 { 300 } else { cfg.click_delay_ms };
                if !self.click_point(&cfg, session_start, *pt, after_ms, label) {
                    exit_ok = false;
                    break;
                }
            }
            if !exit_ok {
                break;
            }

            if cfg.exit_wait_secs > 0 {
                self.set_phase(
                    BotState::Running,
                    match exit_lang {
                        Lang::Ru => format!("Ожидание выхода в меню ({} сек)", cfg.exit_wait_secs),
                        Lang::En => format!("Waiting for main menu ({}s)", cfg.exit_wait_secs),
                    },
                    0.98,
                );
                if !self.sleep_active_ms(&cfg, session_start, (cfg.exit_wait_secs as u64) * 1000) {
                    break;
                }
            }

            completed += 1;
            if let Ok(mut g) = self.shared.lock() {
                g.snapshot.completed_runs = completed;
                g.snapshot.failed_runs = failed;
                g.snapshot.consecutive_fails = consecutive_fails;
                g.snapshot.elapsed_secs = session_start.elapsed().as_secs();
            }

            self.push_log(match exit_lang {
                Lang::Ru => format!(
                    "Забег #{} завершён (всего: {}, ошибок: {})",
                    run_no, completed, failed
                ),
                Lang::En => format!(
                    "Run #{} completed (total: {}, failed: {})",
                    run_no, completed, failed
                ),
            });

            if cfg.max_consecutive_fails > 0 && consecutive_fails >= cfg.max_consecutive_fails {
                self.push_log(match exit_lang {
                    Lang::Ru => format!(
                        "Остановка: {} неудачных забегов подряд (проверь разрешение/маршрут)",
                        consecutive_fails
                    ),
                    Lang::En => format!(
                        "Stopped: {} consecutive failed runs (check resolution/route)",
                        consecutive_fails
                    ),
                });
                break;
            }

            if cfg.max_runs > 0 && completed >= cfg.max_runs {
                self.push_log(match exit_lang {
                    Lang::Ru => format!("Достигнут лимит забегов ({}) — готово!", cfg.max_runs),
                    Lang::En => format!("Run limit reached ({}) — done!", cfg.max_runs),
                });
                break;
            }

            run_no += 1;
        }

        let end_lang = self.lang();
        self.run_active.store(false, Ordering::SeqCst);
        self.paused.store(false, Ordering::SeqCst);
        self.set_phase(
            BotState::Idle,
            match end_lang {
                Lang::Ru => format!("Остановлен (забегов: {}, ошибок: {})", completed, failed),
                Lang::En => format!("Stopped (runs: {}, failed: {})", completed, failed),
            },
            0.0,
        );
        self.push_log(match end_lang {
            Lang::Ru => format!(
                "Сессия завершена. Забегов: {}, ошибок: {}, время: {}",
                completed,
                failed,
                format_hms(session_start.elapsed().as_secs())
            ),
            Lang::En => format!(
                "Session finished. Runs: {}, failed: {}, time: {}",
                completed,
                failed,
                format_hms(session_start.elapsed().as_secs())
            ),
        });
    }

    fn run_test_route_once(
        &self,
        cfg: &BotConfig,
        session_start: Instant,
        move_vk: u16,
        move_scan: u16,
        buff_pairs: &[(char, u16, u16)],
    ) {
        let lang = cfg.effective_lang();
        let aborted_msg = lang.tr("Тест маршрута прерван", "Route test aborted");

        if !buff_pairs.is_empty() {
            self.push_log(match lang {
                Lang::Ru => format!("Тест: активация баффов ({})", cfg.buff_keys),
                Lang::En => format!("Test: activating buffs ({})", cfg.buff_keys),
            });
            for (idx, &(ch, vk, scan)) in buff_pairs.iter().enumerate() {
                self.set_phase(
                    BotState::Running,
                    match lang {
                        Lang::Ru => {
                            format!("Тест: бафф '{}' ({}/{})", ch, idx + 1, buff_pairs.len())
                        }
                        Lang::En => {
                            format!("Test: buff '{}' ({}/{})", ch, idx + 1, buff_pairs.len())
                        }
                    },
                    0.05 + 0.10 * ((idx + 1) as f32 / buff_pairs.len() as f32),
                );
                if !self.press_key(cfg, session_start, vk, scan, cfg.buff_delay_ms) {
                    self.finish_test_route(aborted_msg);
                    return;
                }
            }
        }

        let total_wp = cfg.coords.waypoints.len().max(1);
        self.push_log(match lang {
            Lang::Ru => format!(
                "Тест: пробег по маршруту ({} точек)",
                cfg.coords.waypoints.len()
            ),
            Lang::En => format!(
                "Test: running route ({} waypoints)",
                cfg.coords.waypoints.len()
            ),
        });
        for (idx, &wp) in cfg.coords.waypoints.iter().enumerate() {
            let frac = (idx + 1) as f32 / total_wp as f32;
            self.set_phase(
                BotState::Running,
                match lang {
                    Lang::Ru => format!("Тест маршрута: шаг {}/{}", idx + 1, total_wp),
                    Lang::En => format!("Route test: step {}/{}", idx + 1, total_wp),
                },
                0.15 + 0.80 * frac,
            );
            if !self.move_step(cfg, session_start, wp, move_vk, move_scan) {
                self.finish_test_route(aborted_msg);
                return;
            }
        }

        let summary = if cfg.pixel_mode == PixelMode::Disabled {
            match lang {
                Lang::Ru => format!(
                    "Тест маршрута завершён ({} шагов). Проверь глазами, что герой добежал до нужной точки.",
                    cfg.coords.waypoints.len()
                ),
                Lang::En => format!(
                    "Route test finished ({} steps). Visually confirm the hero reached the target spot.",
                    cfg.coords.waypoints.len()
                ),
            }
        } else {
            let screen = win_api::screen_resolution();
            let (px, py) = cfg.map_point(cfg.coords.minimap_pixel, screen);
            match win_api::get_pixel(px, py) {
                Some((r, g, b)) => {
                    if cfg
                        .pixel_mode
                        .is_not_in_tomb(r, g, b, cfg.pixel_black_threshold)
                    {
                        match lang {
                            Lang::Ru => format!(
                                "Тест завершён: проверка гробницы не пройдена — RGB({},{})=({},{},{})",
                                px, py, r, g, b
                            ),
                            Lang::En => format!(
                                "Test finished: tomb check failed — RGB({},{})=({},{},{})",
                                px, py, r, g, b
                            ),
                        }
                    } else {
                        match lang {
                            Lang::Ru => format!(
                                "Тест УСПЕШЕН: персонаж в гробнице! RGB({},{})=({},{},{})",
                                px, py, r, g, b
                            ),
                            Lang::En => format!(
                                "Test PASSED: hero is in the tomb! RGB({},{})=({},{},{})",
                                px, py, r, g, b
                            ),
                        }
                    }
                }
                None => lang
                    .tr(
                        "Тест завершён (не удалось считать пиксель миникарты)",
                        "Test finished (failed to read minimap pixel)",
                    )
                    .to_string(),
            }
        };
        self.finish_test_route(&summary);
    }

    fn finish_test_route(&self, msg: &str) {
        self.run_active.store(false, Ordering::SeqCst);
        self.paused.store(false, Ordering::SeqCst);
        self.set_phase(BotState::Idle, msg, 0.0);
        self.push_log(msg);
    }
}

pub fn format_hms(secs: u64) -> String {
    let h = secs / 3600;
    let m = (secs % 3600) / 60;
    let s = secs % 60;
    format!("{:02}:{:02}:{:02}", h, m, s)
}

fn format_mm_ss(secs: u64) -> String {
    let m = secs / 60;
    let s = secs % 60;
    format!("{:02}:{:02}", m, s)
}
