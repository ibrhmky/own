#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Native desktop UI (egui). No webview.

use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use eframe::egui::{self, Color32, RichText};
use own::profile::{self, Fingerprint, Profile};
use own::session::{self, Session};

// Fluent-style neutral layering: darker surfaces are further back, lighter
// surfaces come forward. One accent, used sparingly, with tinted danger fills.
const ACCENT: Color32 = Color32::from_rgb(61, 220, 151);
const ACCENT_INK: Color32 = Color32::from_rgb(6, 20, 14);
const DIM: Color32 = Color32::from_rgb(158, 165, 176);
const MUTED: Color32 = Color32::from_rgb(118, 126, 138);
const BG: Color32 = Color32::from_rgb(20, 21, 24);
const PANEL: Color32 = Color32::from_rgb(26, 27, 31);
const CARD: Color32 = Color32::from_rgb(32, 33, 38);
const CARD_HI: Color32 = Color32::from_rgb(40, 42, 48);
const STROKE: Color32 = Color32::from_rgb(55, 58, 66);
const DANGER: Color32 = Color32::from_rgb(240, 113, 113);

enum Cmd {
    Start(Profile),
    Stop(String),
    Probe(String),
    Cookies(String, CookieOp),
    CheckProxy(own::proxy_pool::ProxyEntry),
    FetchExt(String),
    CheckUpdates(String),
    RunRobot(own::robot::Job),
    Shutdown,
}

enum CookieOp {
    Export,
    Import,
    Clear,
}

enum Evt {
    Started(String, u16),
    Stopped(String),
    Status(String),
    Error(String),
    Fp(String, String),
    Cookies(String, usize),
    PoolChecked(own::proxy_pool::ProxyEntry),
    Update(String),
    Extension(String),
    Robot(String),
}

#[derive(PartialEq, Clone, Copy)]
enum View {
    Profiles,
    Pool,
    Catalog,
    Sites,
    Robot,
    Activity,
    Settings,
}

fn t(lang: &str, key: &str) -> String {
    own::i18n::tr(lang, key)
}

#[derive(PartialEq, Clone, Copy)]
enum Tab {
    General,
    Fingerprint,
    Network,
    Storage,
    Data,
    Advanced,
    Vault,
    Ai,
    Api,
}

struct App {
    profiles: Vec<Profile>,
    selected: Option<String>,
    edit: Option<Profile>,
    running: Arc<Mutex<HashSet<String>>>,
    tx: tokio::sync::mpsc::UnboundedSender<Cmd>,
    rx: Receiver<Evt>,
    status: String,
    fp_text: String,
    show_fp: bool,
    tab: Tab,
    filter: String,
    folder_filter: String,
    frames: u32,
    shot_done: bool,
    autostart: bool,
    engine_update: Option<u32>,
    error_detail: Option<String>,
    tmpl_name: String,
    start_min: bool,
    cookie_count: Option<usize>,
    view: View,
    pool: Vec<own::proxy_pool::ProxyEntry>,
    pool_input: String,
    vault_text: String,
    ai_text: String,
    ws_new: Option<String>,
    unlocked: bool,
    pin_input: String,
    robot_src: String,
    robot_targets: HashSet<String>,
    site_host: String,
    site_canvas: String,
    site_webrtc: String,
    site_fonts_real: bool,
    update_result: String,
    lang: String,
    bulk_sel: HashSet<String>,
    confirm_delete: Option<String>,
    confirm_bulk: bool,
    import_path: Option<String>,
    export_path: Option<String>,
}

const LOCALES: &[&str] = &[
    "de-DE", "en-US", "en-GB", "tr-TR", "fr-FR", "nl-NL", "es-ES", "pl-PL", "it-IT", "pt-BR", "id-ID", "ja-JP",
];
const SCREENS: &[(u32, u32)] = &[(1920, 1080), (1536, 864), (1366, 768), (2560, 1440), (1600, 900), (1440, 900)];
const GPUS: &[&str] = &[
    "Intel Iris Xe",
    "Intel UHD 630",
    "NVIDIA GeForce RTX 3060",
    "AMD Radeon RX 6600",
    "Intel Arc A770",
];

fn gpu_label(renderer: &str) -> &'static str {
    let hits: [(&str, &str); 5] = [
        ("Iris(R) Xe", GPUS[0]),
        ("UHD Graphics 630", GPUS[1]),
        ("RTX 3060", GPUS[2]),
        ("RX 6600", GPUS[3]),
        ("Arc(TM) A770", GPUS[4]),
    ];
    hits.iter().find(|(needle, _)| renderer.contains(needle)).map(|(_, name)| *name).unwrap_or("custom")
}

fn gpu_pair(name: &str) -> (&'static str, &'static str) {
    match name {
        "Intel Iris Xe" => ("Google Inc. (Intel)", "ANGLE (Intel, Intel(R) Iris(R) Xe Graphics (0x00009A49) Direct3D11 vs_5_0 ps_5_0, D3D11)"),
        "Intel UHD 630" => ("Google Inc. (Intel)", "ANGLE (Intel, Intel(R) UHD Graphics 630 (0x00003E9B) Direct3D11 vs_5_0 ps_5_0, D3D11)"),
        "NVIDIA GeForce RTX 3060" => ("Google Inc. (NVIDIA)", "ANGLE (NVIDIA, NVIDIA GeForce RTX 3060 Direct3D11 vs_5_0 ps_5_0, D3D11)"),
        "AMD Radeon RX 6600" => ("Google Inc. (AMD)", "ANGLE (AMD, AMD Radeon RX 6600 Direct3D11 vs_5_0 ps_5_0, D3D11)"),
        _ => ("Google Inc. (Intel)", "ANGLE (Intel, Intel(R) Arc(TM) A770 Graphics (0x000056A0) Direct3D11 vs_5_0 ps_5_0, D3D11)"),
    }
}

fn bio_for(locale: &str) -> &'static str {
    match locale.split('-').next().unwrap_or("en") {
        "de" => "Technik, Kaffee, lange Wege.",
        "tr" => "kahve, plak, uzun yollar.",
        "fr" => "café, trains, rien d'autre.",
        "nl" => "koffie, fiets, regen.",
        "es" => "café, trenes, calle.",
        "pl" => "kawa, pociągi, miasto.",
        "it" => "caffè, treni, città.",
        "pt" => "café, trilhos, rua.",
        "id" => "kopi, jalan, kota.",
        "ja" => "coffee, trains, city.",
        _ => "coffee, trains, late nights.",
    }
}

fn lines(s: &str) -> Vec<String> {
    s.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect()
}

/// Custom square checkbox matching the rounded card design.
fn sq_check(ui: &mut egui::Ui, checked: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(15.0, 15.0), egui::Sense::click());
    let hovered = resp.hovered();
    let bg = if checked {
        ACCENT
    } else if hovered {
        CARD_HI
    } else {
        Color32::from_rgb(23, 24, 28)
    };
    let stroke = egui::Stroke::new(1.0, if checked { ACCENT } else { Color32::from_rgb(84, 88, 98) });
    ui.painter().rect(rect, egui::Rounding::same(3.0), bg, stroke);
    if checked {
        let c = rect.center();
        let pts = vec![
            egui::pos2(c.x - 3.2, c.y + 0.2),
            egui::pos2(c.x - 0.8, c.y + 2.8),
            egui::pos2(c.x + 3.6, c.y - 2.6),
        ];
        ui.painter().add(egui::Shape::line(pts, egui::Stroke::new(1.8, ACCENT_INK)));
    }
    resp.clicked()
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>, tx: tokio::sync::mpsc::UnboundedSender<Cmd>, rx: Receiver<Evt>, running: Arc<Mutex<HashSet<String>>>) -> Self {
        let mut fonts = egui::FontDefinitions::default();
        if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\segoeui.ttf") {
            fonts.font_data.insert("ui".into(), egui::FontData::from_owned(bytes));
            fonts.families.entry(egui::FontFamily::Proportional).or_default().insert(0, "ui".into());
            fonts.families.entry(egui::FontFamily::Monospace).or_default().push("ui".into());
        }
        cc.egui_ctx.set_fonts(fonts);
        let mut style = (*cc.egui_ctx.style()).clone();
        style.visuals = egui::Visuals::dark();
        let v = &mut style.visuals;
        v.panel_fill = BG;
        v.window_fill = PANEL;
        v.extreme_bg_color = Color32::from_rgb(23, 24, 28);
        v.faint_bg_color = CARD;
        v.window_stroke = egui::Stroke::new(1.0, STROKE);
        v.widgets.noninteractive.bg_fill = PANEL;
        v.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0, STROKE);
        v.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0, DIM);
        v.widgets.inactive.bg_fill = CARD;
        v.widgets.inactive.weak_bg_fill = CARD;
        v.widgets.inactive.bg_stroke = egui::Stroke::new(1.0, STROKE);
        v.widgets.inactive.fg_stroke = egui::Stroke::new(1.0, Color32::from_rgb(226, 230, 236));
        v.widgets.inactive.rounding = egui::Rounding::same(4.0);
        v.widgets.hovered.bg_fill = CARD_HI;
        v.widgets.hovered.weak_bg_fill = CARD_HI;
        v.widgets.hovered.bg_stroke = egui::Stroke::new(1.0, Color32::from_rgb(80, 85, 96));
        v.widgets.hovered.rounding = egui::Rounding::same(4.0);
        v.widgets.active.bg_fill = Color32::from_rgb(48, 50, 58);
        v.widgets.active.weak_bg_fill = Color32::from_rgb(48, 50, 58);
        v.widgets.active.rounding = egui::Rounding::same(4.0);
        v.selection.bg_fill = Color32::from_rgb(28, 68, 51);
        v.selection.stroke = egui::Stroke::new(1.0, ACCENT);
        v.hyperlink_color = ACCENT;
        v.warn_fg_color = Color32::from_rgb(245, 190, 90);
        v.error_fg_color = DANGER;
        style.spacing.item_spacing = egui::vec2(10.0, 9.0);
        style.spacing.button_padding = egui::vec2(11.0, 5.0);
        style.text_styles.insert(egui::TextStyle::Heading, egui::FontId::proportional(18.0));
        style.text_styles.insert(egui::TextStyle::Body, egui::FontId::proportional(13.5));
        style.text_styles.insert(egui::TextStyle::Button, egui::FontId::proportional(13.0));
        style.text_styles.insert(egui::TextStyle::Small, egui::FontId::proportional(11.5));
        style.text_styles.insert(egui::TextStyle::Monospace, egui::FontId::monospace(12.5));
        cc.egui_ctx.set_style(style);

        let profiles = profile::list().unwrap_or_default();
        // own-app <profile-id> preselects it; OWN_AUTOSTART presses Run once.
        let wanted = std::env::args().nth(1);
        let first = wanted
            .as_ref()
            .and_then(|w| profiles.iter().find(|p| &p.id == w || p.name == *w))
            .or_else(|| profiles.first())
            .map(|p| (p.id.clone(), p.clone()));
        App {
            profiles,
            selected: first.as_ref().map(|(id, _)| id.clone()),
            edit: first.map(|(_, p)| p),
            running,
            tx,
            rx,
            status: String::new(),
            fp_text: String::new(),
            show_fp: false,
            tab: Tab::General,
            filter: String::new(),
            folder_filter: String::new(),
            frames: 0,
            shot_done: false,
            autostart: std::env::var("OWN_AUTOSTART").is_ok(),
            engine_update: own::engine_orbita::update_available().map(|b| b.version),
            error_detail: None,
            tmpl_name: String::new(),
            start_min: std::env::var("OWN_MINIMIZED").is_ok(),
            cookie_count: None,
            view: match std::env::var("OWN_VIEW").ok().as_deref() {
                Some("pool") => View::Pool,
                Some("catalog") => View::Catalog,
                Some("sites") => View::Sites,
                Some("robot") => View::Robot,
                Some("activity") => View::Activity,
                Some("settings") => View::Settings,
                _ => View::Profiles,
            },
            pool: own::proxy_pool::load(),
            pool_input: String::new(),
            vault_text: String::new(),
            ai_text: String::new(),
            ws_new: Some(String::new()),
            unlocked: !own::settings::pin_set(),
            pin_input: String::new(),
            robot_src: String::new(),
            robot_targets: HashSet::new(),
            site_host: String::new(),
            site_canvas: "noise".into(),
            site_webrtc: "public".into(),
            site_fonts_real: false,
            update_result: String::new(),
            lang: own::settings::load().language,
            bulk_sel: HashSet::new(),
            confirm_delete: None,
            confirm_bulk: false,
            import_path: None,
            export_path: None,
        }
    }

    /// Start with an engine check; the patched build has to exist first.
    fn start_profile(&mut self, p: Profile) {
        if p.engine == "orbita" {
            match own::engine_orbita::exe() {
                Ok(e) => self.status = format!("starting on orbita ({})", e.display()),
                Err(e) => {
                    self.fail("orbita engine missing", e);
                    return;
                }
            }
        } else {
            self.status = "starting.".into();
        }
        let _ = self.tx.send(Cmd::Start(p));
    }

    /// One line in the status bar, the whole chain kept for copying.
    fn fail(&mut self, prefix: &str, e: impl std::fmt::Display) {
        let full = format!("{e:#}");
        let short: String = full.lines().next().unwrap_or("error").chars().take(110).collect();
        self.status = format!("{prefix}: {short}");
        self.error_detail = Some(full);
    }

    fn reload(&mut self) {
        self.profiles = profile::list().unwrap_or_default();
    }

    fn is_running(&self, id: &str) -> bool {
        self.running.lock().map(|r| r.contains(id)).unwrap_or(false)
    }

    fn select(&mut self, id: String) {
        self.selected = Some(id.clone());
        self.edit = self.profiles.iter().find(|p| p.id == id).cloned();
        self.fp_text.clear();
        self.show_fp = false;
        self.cookie_count = None;
        self.vault_text = own::vault::read(&id);
    }

    fn save_vault(&mut self) {
        if let Some(id) = self.selected.clone() {
            if let Err(e) = own::vault::write(&id, &self.vault_text) { self.fail("vault save failed", e); }
            self.status = "vault saved".into();
        }
    }

    fn save(&mut self, ctx: &egui::Context) {
        if let Some(p) = self.edit.clone() {
            let _ = profile::save(&p);
            if let Some(slot) = self.profiles.iter_mut().find(|x| x.id == p.id) {
                *slot = p;
            }
            self.status = "saved".into();
            ctx.request_repaint();
        }
    }

    /// Mutate the edit buffer and persist immediately.
    fn touch<F: FnOnce(&mut Profile)>(&mut self, ctx: &egui::Context, f: F) {
        if let Some(p) = self.edit.as_mut() {
            f(p);
        }
        self.save(ctx);
    }

    fn maybe_shot(&mut self, ctx: &egui::Context) {
        if std::env::var("OWN_SHOT").is_err() {
            return;
        }
        let pressed = ctx.input(|i| i.key_pressed(egui::Key::F12));
        if pressed {
            self.shot_done = false;
        }
        if self.shot_done {
            return;
        }
        ctx.request_repaint();
        let delay: u32 = std::env::var("OWN_SHOT_DELAY").ok().and_then(|v| v.parse().ok()).unwrap_or(12);
        if pressed || self.frames >= delay {
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot);
        }
        let images: Vec<egui::ColorImage> = ctx.input(|i| {
            i.events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::Screenshot { image, .. } => Some((**image).clone()),
                    _ => None,
                })
                .collect()
        });
        for img in images {
            if let Ok(path) = std::env::var("OWN_SHOT") {
                let _ = save_bmp(&path, &img);
                self.shot_done = true;
                ctx.request_repaint();
            }
        }
    }

    fn handle_events(&mut self, ctx: &egui::Context) {
        while let Ok(evt) = self.rx.try_recv() {
            match evt {
                Evt::Started(id, port) => {
                    if let Ok(mut r) = self.running.lock() {
                        r.insert(id.clone());
                    }
                    if let Some(p) = self.profiles.iter_mut().find(|p| p.id == id) {
                        p.status = "running".into();
                    }
                    self.status = format!("running on {port}");
                }
                Evt::Stopped(id) => {
                    if let Ok(mut r) = self.running.lock() {
                        r.remove(&id);
                    }
                    if let Some(p) = self.profiles.iter_mut().find(|p| p.id == id) {
                        // keep the crash mark; only a live run clears it
                        if p.status != "crashed" {
                            p.status = "ready".into();
                        }
                    }
                    self.status = "stopped".into();
                }
                Evt::Status(s) => self.status = s,
                Evt::Error(e) => {
                    let short: String = e.lines().next().unwrap_or("error").chars().take(110).collect();
                    self.status = short;
                    self.error_detail = Some(e);
                }
                Evt::Fp(id, text) => {
                    if self.selected.as_deref() == Some(id.as_str()) {
                        self.fp_text = text;
                        self.show_fp = true;
                    }
                }
                Evt::Update(text) => {
                    self.update_result = text;
                }
                Evt::Extension(text) => {
                    self.status = text;
                }
                Evt::Robot(text) => {
                    self.status = text;
                }
            Evt::PoolChecked(e) => {
                    if let Some(slot) = self.pool.iter_mut().find(|x| x.url == e.url) {
                        *slot = e.clone();
                    }
                    self.status = if e.ok {
                        format!("{} {}", e.country, e.latency_ms)
                    } else {
                        "proxy failed".into()
                    };
                }
                Evt::Cookies(_, n) => {
                    self.cookie_count = Some(n);
                    self.status = format!("cookies: {n}");
                }
            }
            ctx.request_repaint();
        }
    }

    fn randomize(&mut self, ctx: &egui::Context) {
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(7);
        if let Some(p) = self.edit.as_mut() {
            let locale = p.fingerprint.locale.clone();
            let mut fp = Fingerprint::generate(Some(&locale), seed);
            fp.ua_version = p.fingerprint.ua_version.clone();
            p.fingerprint = fp;
        }
        self.save(ctx);
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.frames = self.frames.saturating_add(1);
        // Windows can start the window minimized (inherited STARTUPINFO show state);
        // a minimized window measures ~160x28, which is the -21333/158x26 rect (winit#2974).

        // Fallback heal while the window is still degenerate (winit#2094 ordering).
        if self.frames > 15 && self.frames < 900 && self.frames % 30 == 0 {
            if let Some(h) = w32::own_window() {
                if w32::width_of(h) < 400 {
                    w32::repair(h);
                    ctx.request_repaint();
                }
            }
        }
        let _ = frame;

        if self.autostart && self.frames == 40 {
            if let Some(id) = self.selected.clone() {
                if !self.is_running(&id) {
                    if let Some(p) = self.profiles.iter().find(|p| p.id == id).cloned() {
                        self.start_profile(p);
                    }
                }
            }
        }
        if self.start_min && self.frames <= 3 {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        }
        self.handle_events(ctx);
        self.maybe_shot(ctx);
        ctx.request_repaint_after(Duration::from_millis(400));

        if ctx.input(|i| i.key_pressed(egui::Key::F2)) && self.selected.is_none() {
            let n = format!("profile-{}", self.profiles.len() + 1);
            if let Ok(p) = profile::new_profile(&n, "", None, "https://browserleaks.com/canvas") {
                self.reload();
                self.select(p.id);
            }
        }
        if ctx.input(|i| i.key_pressed(egui::Key::F5)) {
            if let Some(id) = self.selected.clone() {
                if !self.is_running(&id) {
                    self.save(ctx);
                    if let Some(p) = self.profiles.iter().find(|p| p.id == id).cloned() {
                        self.start_profile(p);
                    }
                }
            }
        }
        if ctx.input(|i| i.key_pressed(egui::Key::F6)) {
            if let Some(id) = self.selected.clone() {
                let _ = self.tx.send(Cmd::Stop(id));
            }
        }
        if ctx.input(|i| i.key_pressed(egui::Key::F7)) {
            if let Some(id) = self.selected.clone() {
                if self.is_running(&id) {
                    let _ = self.tx.send(Cmd::Probe(id));
                }
            }
        }

        egui::TopBottomPanel::top("top").frame(egui::Frame::none().fill(PANEL).inner_margin(12.0)).show(ctx, |ui| {
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(egui::vec2(22.0, 22.0), egui::Sense::hover());
                ui.painter().circle_filled(rect.center(), 10.0, Color32::from_rgb(20, 28, 34));
                ui.painter().circle_stroke(rect.center(), 6.0, egui::Stroke::new(2.2, ACCENT));
                ui.painter().circle_filled(rect.center(), 2.0, Color32::from_rgb(236, 253, 245));
                ui.add_space(2.0);
                ui.label(RichText::new("own").size(18.0).strong().color(Color32::WHITE));
                ui.label(RichText::new("local anti-detect profiles").color(DIM));
                let (wname, members) = profile::workspace();
                ui.label(RichText::new(format!("{}  ·  {} members", wname, members.len())).color(DIM).size(12.0));
                for (v, key) in [
                    (View::Profiles, "profiles"),
                    (View::Pool, "pool"),
                    (View::Catalog, "catalog"),
                    (View::Sites, "sites"),
                    (View::Robot, "robot"),
                    (View::Activity, "activity"),
                    (View::Settings, "settings"),
                ] {
                    let active = std::mem::discriminant(&self.view) == std::mem::discriminant(&v);
                    let pill = egui::Button::new(
                        RichText::new(t(&self.lang, key))
                            .size(13.0)
                            .color(if active { ACCENT_INK } else { DIM }),
                    )
                    .fill(if active { ACCENT } else { Color32::TRANSPARENT })
                    .rounding(14.0)
                    .frame(true);
                    if ui.add(pill).clicked() {
                        if matches!(v, View::Pool) {
                            self.pool = own::proxy_pool::load();
                        }
                        self.view = v;
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(egui::Button::new(RichText::new(t(&self.lang, "new_profile")).strong()).fill(Color32::from_rgb(38, 60, 50)).rounding(6.0)).clicked() {
                        let n = format!("profile-{}", self.profiles.len() + 1);
                        if let Ok(p) = profile::new_profile(&n, "", None, "https://browserleaks.com/canvas") {
                            self.reload();
                            self.select(p.id);
                        }
                    }
                });
            });
        });

        // Global status bar: every view (pool, catalog, sites, robot, settings)
        // reports its result here, not only the profile editor.
        egui::TopBottomPanel::bottom("statusbar").frame(egui::Frame::none().fill(PANEL).inner_margin(egui::Margin::symmetric(14.0, 6.0))).show(ctx, |ui| {
            ui.horizontal(|ui| {
                let (text, color) = if let Some(d) = self.error_detail.clone() {
                    let first: String = d.lines().next().unwrap_or("error").chars().take(120).collect();
                    (format!("{}  ·  {}", self.status, first), DANGER)
                } else if self.status.is_empty() {
                    ("ready".to_string(), MUTED)
                } else {
                    (self.status.clone(), ACCENT)
                };
                ui.label(RichText::new(text).color(color).size(11.5));
                if let Some(d) = self.error_detail.clone() {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("copy").clicked() {
                            ctx.copy_text(d);
                        }
                    });
                }
            });
        });

        egui::SidePanel::left("list").resizable(true).default_width(300.0).frame(egui::Frame::none().fill(PANEL).inner_margin(8.0)).show(ctx, |ui| {
            let needle = self.filter.to_lowercase();
            let folders: Vec<String> = profile::folders().unwrap_or_default();
            ui.horizontal_wrapped(|ui| {
                let total = self.profiles.len();
                ui.label(RichText::new(format!("{total} profiles")).color(DIM).size(12.0));
                ui.add_space(2.0);
                for f in folders.iter().take(4) {
                    let active = self.folder_filter == *f;
                    let b = egui::Button::new(
                        RichText::new(f)
                            .size(11.5)
                            .color(if active { ACCENT_INK } else { DIM }),
                    )
                    .fill(if active { ACCENT } else { CARD })
                    .stroke(egui::Stroke::new(1.0, if active { ACCENT } else { STROKE }))
                    .rounding(11.0);
                    if ui.add(b).clicked() {
                        self.folder_filter = if active { String::new() } else { f.clone() };
                    }
                }
                if !self.folder_filter.is_empty() {
                    let b = egui::Button::new(RichText::new("all").size(11.5).color(DIM)).fill(CARD).rounding(11.0);
                    if ui.add(b).clicked() {
                        self.folder_filter.clear();
                    }
                }
            });
            ui.add_space(2.0);
            ui.add(egui::TextEdit::singleline(&mut self.filter).hint_text("filter name / tag").desired_width(f32::INFINITY));
            let n = self.bulk_sel.len();
            if n > 0 {
                ui.add_space(4.0);
                egui::Frame::none()
                    .fill(CARD)
                    .stroke(egui::Stroke::new(1.0, STROKE))
                    .rounding(8.0)
                    .inner_margin(egui::Margin::symmetric(8.0, 6.0))
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(format!("{n} selected")).color(ACCENT).size(11.5).strong());
                            if ui.small_button("Run").clicked() {
                                for id in self.bulk_sel.clone() {
                                    if let Some(p) = self.profiles.iter().find(|p| p.id == id).cloned() {
                                        self.start_profile(p);
                                    }
                                }
                            }
                            if ui.small_button("Stop").clicked() {
                                for id in self.bulk_sel.clone() {
                                    let _ = self.tx.send(Cmd::Stop(id));
                                }
                            }
                            if ui.small_button("CSV").clicked() {
                                let path = profile::root().join("profiles.csv");
                                match own::bulk::export(&path.display().to_string()) {
                                    Ok(n) => self.status = format!("exported {n} rows to {}", path.display()),
                                    Err(e) => self.fail("export failed", e),
                                }
                            }
                            if ui.small_button("Delete").clicked() {
                                self.confirm_bulk = true;
                            }
                            if ui.small_button("Clear").clicked() {
                                self.bulk_sel.clear();
                            }
                        });
                    });
            }
            ui.separator();
            egui::ScrollArea::vertical().show(ui, |ui| {
                let mut shown = 0usize;
                let rows: Vec<(String, String, String, String, bool, String, String)> = self
                    .profiles
                    .iter()
                    .filter(|p| self.folder_filter.is_empty() || p.folder == self.folder_filter)
                    .filter(|p| needle.is_empty() || p.name.to_lowercase().contains(&needle) || p.tags.iter().any(|t| t.to_lowercase().contains(&needle)))
                    .map(|p| (p.id.clone(), p.name.clone(), p.folder.clone(), p.tags.join(", "), self.is_running(&p.id), p.engine.clone(), p.status.clone()))
                    .collect();
                for (id, name, folder, tags, running, engine, status) in rows {
                    shown += 1;
                    let selected = self.selected.as_deref() == Some(id.as_str());
                    let fill = if selected { Color32::from_rgb(26, 44, 36) } else { Color32::TRANSPARENT };
                    let stroke = egui::Stroke::new(if selected { 1.0 } else { 0.0 }, Color32::from_rgb(44, 96, 72));
                    let mut quick = 0u8;
                    egui::Frame::none().fill(fill).stroke(stroke).rounding(8.0).inner_margin(egui::Margin::symmetric(8.0, 7.0)).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.add_space(3.0);
                                ui.horizontal(|ui| {
                                    let checked = self.bulk_sel.contains(&id);
                                    if sq_check(ui, checked) {
                                        if checked {
                                            self.bulk_sel.remove(&id);
                                        } else {
                                            self.bulk_sel.insert(id.clone());
                                        }
                                    }
                                    let dot = if running {
                                        ACCENT
                                    } else if status == "crashed" {
                                        DANGER
                                    } else {
                                        Color32::from_rgb(70, 80, 92)
                                    };
                                    ui.label(RichText::new("●").color(dot).size(11.0));
                                });
                            });
                            ui.vertical(|ui| {
                                if ui.selectable_label(selected, RichText::new(&name).strong()).clicked() {
                                    self.select(id.clone());
                                }
                                let mut meta = Vec::new();
                                if !folder.is_empty() {
                                    meta.push(folder.clone());
                                }
                                if !tags.is_empty() {
                                    meta.push(tags.clone());
                                }
                                if !engine.is_empty() && engine != "chrome" {
                                    meta.push(engine.clone());
                                }
                                if meta.is_empty() {
                                    let mut label = if running { "running" } else { status.as_str() };
                                    if label.is_empty() || label == "running" {
                                        label = "ready";
                                    }
                                    ui.label(RichText::new(label).color(if running { ACCENT } else if label == "crashed" { DANGER } else { MUTED }).size(11.0));
                                } else {
                                    ui.label(RichText::new(meta.join(" · ")).color(DIM).size(11.0));
                                }
                            });
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let (icon, col, tip) = if running { ("■", DANGER, "Stop") } else { ("▶", ACCENT, "Run") };
                                let b = egui::Button::new(RichText::new(icon).size(10.0).color(col))
                                    .fill(Color32::TRANSPARENT)
                                    .stroke(egui::Stroke::NONE)
                                    .rounding(4.0);
                                if ui.add(b).on_hover_text(tip).clicked() {
                                    quick = if running { 2 } else { 1 };
                                }
                            });
                        });
                    });
                    ui.add_space(2.0);
                    if quick == 1 {
                        if let Some(p) = self.profiles.iter().find(|p| p.id == id).cloned() {
                            self.start_profile(p);
                        }
                    } else if quick == 2 {
                        let _ = self.tx.send(Cmd::Stop(id.clone()));
                    }
                }
                if shown == 0 {
                    ui.add_space(16.0);
                    ui.vertical_centered(|ui| {
                        ui.label(RichText::new("No profiles match").color(DIM));
                        ui.label(RichText::new("clear the filter or create a new profile").color(MUTED).size(11.5));
                    });
                }
            });
        });

        egui::CentralPanel::default().frame(egui::Frame::none().fill(BG).inner_margin(18.0)).show(ctx, |ui| {
            if matches!(self.view, View::Pool) {
                ui.heading(RichText::new("Proxy pool").color(Color32::WHITE));
                ui.label(RichText::new("Stored locally; check runs a real request through each proxy.").color(DIM).size(12.0));
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.pool_input).hint_text("label | http://user:pass@host:port").desired_width(420.0));
                    if ui.button("Add").clicked() {
                        if let Ok(n) = own::proxy_pool::add(&self.pool_input) {
                            self.pool = own::proxy_pool::load();
                            self.status = format!("added {n}");
                            self.pool_input.clear();
                        }
                    }
                });
                ui.separator();
                let mut to_check: Option<own::proxy_pool::ProxyEntry> = None;
                let mut to_remove: Option<String> = None;
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    let entries = self.pool.clone();
                    for e in entries {
                        ui.horizontal(|ui| {
                            let mark = if e.ok { "ok" } else if e.checked.is_empty() { "?" } else { "fail" };
                            let color = if e.ok { ACCENT } else { DIM };
                            ui.label(RichText::new(mark).color(color).size(11.0));
                            ui.label(RichText::new(if e.label.is_empty() { e.url.clone() } else { format!("{} — {}", e.label, e.url) }));
                            if !e.country.is_empty() {
                                ui.label(RichText::new(format!("{} {}ms", e.country, e.latency_ms)).color(DIM).size(11.0));
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.small_button("Delete").clicked() {
                                    to_remove = Some(e.url.clone());
                                }
                                if ui.small_button("Check").clicked() {
                                    to_check = Some(e.clone());
                                }

                            });
                        });
                    }
                });
                if let Some(e) = to_check {
                    let _ = self.tx.send(Cmd::CheckProxy(e));
                }
                if let Some(url) = to_remove {
                    let _ = own::proxy_pool::remove(&url);
                    self.pool = own::proxy_pool::load();
                }
                return;
            }

            if matches!(self.view, View::Catalog) {
                ui.heading(RichText::new("Extension catalog").color(Color32::WHITE));
                ui.label(RichText::new("Fetch unpacks into the local library; a profile loads it by name.").color(DIM).size(12.0));
                ui.separator();
                for item in own::catalog::load() {
                    ui.horizontal(|ui| {
                        let done = own::catalog::installed(&item.name);
                        ui.label(RichText::new(if done { "installed" } else { "-" }).color(if done { ACCENT } else { DIM }).size(11.0));
                        ui.label(RichText::new(&item.name).strong());
                        ui.label(RichText::new(&item.description).color(DIM));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("Remove").clicked() {
                                let _ = own::catalog::remove(&item.name);
                            }
                            if !done && ui.small_button("Fetch").clicked() {
                                self.status = format!("fetching {}", item.name);
                                let _ = self.tx.send(Cmd::FetchExt(item.name.clone()));
                            }
                        });
                    });
                }
                return;
            }

            if matches!(self.view, View::Sites) {
                ui.heading(RichText::new("Per-site rules").color(Color32::WHITE));
                ui.label(RichText::new("Override fingerprint surfaces on one host (e.g. login pages that break with noise).").color(DIM).size(12.0));
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.site_host).hint_text("example.com").desired_width(240.0));
                    egui::ComboBox::from_id_source("s-canvas").selected_text(self.site_canvas.clone()).show_ui(ui, |ui| {
                        for m in ["noise", "real", "block"] {
                            if ui.selectable_label(self.site_canvas == m, m).clicked() { self.site_canvas = m.into(); }
                        }
                    });
                    egui::ComboBox::from_id_source("s-webrtc").selected_text(self.site_webrtc.clone()).show_ui(ui, |ui| {
                        for m in ["public", "real", "off"] {
                            if ui.selectable_label(self.site_webrtc == m, m).clicked() { self.site_webrtc = m.into(); }
                        }
                    });
                    ui.checkbox(&mut self.site_fonts_real, "real fonts");
                    if ui.button("Save rule").clicked() && !self.site_host.trim().is_empty() {
                        let rule = own::sites::SiteRule {
                            canvas: self.site_canvas.clone(),
                            webrtc: self.site_webrtc.clone(),
                            client_rects: String::new(),
                            fonts_real: self.site_fonts_real,
                        };
                        let _ = own::sites::set(&self.site_host, rule);
                        self.status = "rule saved".into();
                    }
                });
                ui.separator();
                for (host, r) in own::sites::load().0 {
                    ui.horizontal(|ui| {
                        ui.label(&host);
                        ui.label(RichText::new(format!("canvas={} webrtc={} real-fonts={}", r.canvas, r.webrtc, r.fonts_real)).color(DIM).size(11.0));
                        if ui.small_button("Delete").clicked() {
                            let _ = own::sites::remove(&host);
                        }
                    });
                }
                return;
            }

            if matches!(self.view, View::Robot) {
                ui.heading(RichText::new("Cookie robot").color(Color32::WHITE));
                ui.label(RichText::new("Pushes one cookie file into the selected running profiles.").color(DIM).size(12.0));
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.robot_src).hint_text("%APPDATA%\\OwnBrowser\\import-cookies.json").desired_width(420.0));
                    if ui.button("Run").clicked() {
                        let job = own::robot::Job { source: self.robot_src.clone(), targets: self.robot_targets.iter().cloned().collect() };
                        let _ = own::robot::save(&job);
                        self.status = format!("robot running on {} profiles…", job.targets.len());
                        let _ = self.tx.send(Cmd::RunRobot(job));
                    }
                });
                ui.separator();
                for p in self.profiles.clone() {
                    let mut on = self.robot_targets.contains(&p.id);
                    if ui.checkbox(&mut on, format!("{} [{}]", p.name, if self.is_running(&p.id) { "running" } else { "stopped" })).changed() {
                        if on {
                            self.robot_targets.insert(p.id.clone());
                        } else {
                            self.robot_targets.remove(&p.id);
                        }
                    }
                }
                return;
            }

            if matches!(self.view, View::Activity) {
                ui.heading(RichText::new("Activity").color(Color32::WHITE));
                ui.separator();
                for e in own::activity::tail(200).into_iter().rev() {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(format!("{} {}", e.kind, e.detail)).color(DIM));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(RichText::new(&e.at).color(DIM).size(11.0));
                        });
                    });
                }
                return;
            }

            if matches!(self.view, View::Settings) {
                let saved = own::settings::load();
                let mut settings = saved.clone();
                ui.heading(RichText::new("Settings").color(Color32::WHITE));
                ui.label(RichText::new("Stored locally on this machine.").color(DIM).size(12.0));
                ui.add_space(10.0);
                egui::Frame::none()
                    .fill(CARD)
                    .stroke(egui::Stroke::new(1.0, STROKE))
                    .rounding(10.0)
                    .inner_margin(egui::Margin::same(18.0))
                    .show(ui, |ui| {
                        ui.set_max_width(760.0);
                        ui.label(RichText::new("GENERAL").color(MUTED).size(10.5).strong());
                        ui.add_space(6.0);
                        egui::Grid::new("set").num_columns(2).spacing([24.0, 12.0]).min_col_width(170.0).show(ui, |ui| {
                            ui.label("Language");
                            egui::ComboBox::from_id_source("lang").selected_text(settings.language.clone()).show_ui(ui, |ui| {
                                for l in ["en", "tr", "de", "es", "ru"] {
                                    if ui.selectable_label(settings.language == l, l).clicked() {
                                        settings.language = l.into();
                                        self.lang = l.into();
                                        match own::settings::save(&settings) {
                                            Ok(_) => self.status = "language saved".into(),
                                            Err(e) => self.fail("save failed", e),
                                        }
                                    }
                                }
                            });
                            ui.end_row();
                            ui.label("Profile limit (0 = none)");
                            let mut n = settings.max_profiles;
                            if ui.add(egui::DragValue::new(&mut n).range(0..=9999)).changed() {
                                settings.max_profiles = n;
                            }
                            ui.end_row();
                            ui.label("Current user");
                            let mut u = settings.current_user.clone();
                            if ui.text_edit_singleline(&mut u).changed() { settings.current_user = u; }
                            ui.end_row();
                        });
                        ui.add_space(12.0);
                        ui.separator();
                        ui.add_space(6.0);
                        ui.label(RichText::new("API & UPDATES").color(MUTED).size(10.5).strong());
                        ui.add_space(6.0);
                        egui::Grid::new("set2").num_columns(2).spacing([24.0, 12.0]).min_col_width(170.0).show(ui, |ui| {
                            ui.label("API token");
                            ui.horizontal(|ui| {
                                let mut token = settings.api_token.clone();
                                if ui.add(egui::TextEdit::singleline(&mut token).desired_width(320.0)).changed() {
                                    settings.api_token = token;
                                }
                                if ui.small_button("rotate").clicked() {
                                    settings.api_token = own::settings::random_token();
                                    self.status = "API token rotated".into();
                                }
                            });
                            ui.end_row();
                            ui.label("PIN lock");
                            ui.horizontal(|ui| {
                                let mut pin = self.pin_input.clone();
                                if ui.add(egui::TextEdit::singleline(&mut pin).password(true).hint_text("PIN").desired_width(140.0)).changed() {
                                    self.pin_input = pin.clone();
                                }
                                let has_pin = !settings.pin_hash.is_empty();
                                if ui.add_enabled(!pin.is_empty(), egui::Button::new("Set PIN")).clicked() {
                                    settings.pin_hash = own::settings::hash_str(&pin);
                                    self.pin_input.clear();
                                    match own::settings::save(&settings) {
                                        Ok(_) => self.status = "PIN set".into(),
                                        Err(e) => self.fail("save failed", e),
                                    }
                                }
                                if ui.add_enabled(has_pin, egui::Button::new("Clear PIN")).clicked() {
                                    settings.pin_hash.clear();
                                    match own::settings::save(&settings) {
                                        Ok(_) => self.status = "PIN cleared".into(),
                                        Err(e) => self.fail("save failed", e),
                                    }
                                }
                                ui.label(RichText::new(if has_pin { "PIN is active" } else { "no PIN" }).color(if has_pin { ACCENT } else { MUTED }).size(11.0));
                            });
                            ui.end_row();
                            ui.label("Update URL");
                            let mut uu = settings.update_url.clone();
                            if ui.add(egui::TextEdit::singleline(&mut uu).hint_text("https://…/version.txt (empty = GitHub release)").desired_width(360.0)).changed() { settings.update_url = uu; }
                            ui.end_row();
                            ui.label("Release channel");
                            ui.horizontal(|ui| {
                                if ui.button("Check for updates").clicked() {
                                    self.update_result = "checking…".into();
                                    let _ = self.tx.send(Cmd::CheckUpdates(settings.update_url.clone()));
                                }
                                if !self.update_result.is_empty() {
                                    ui.label(RichText::new(&self.update_result).color(if self.update_result.contains("failed") { DANGER } else { DIM }).size(12.0));
                                }
                            });
                            ui.end_row();
                        });
                        ui.add_space(12.0);
                        ui.separator();
                        ui.add_space(6.0);
                        ui.label(RichText::new("SYNC").color(MUTED).size(10.5).strong());
                        ui.add_space(6.0);
                        egui::Grid::new("set3").num_columns(2).spacing([24.0, 12.0]).min_col_width(170.0).show(ui, |ui| {
                            ui.label("Sync folder");
                            let mut sd = settings.sync_dir.clone();
                            if ui.add(egui::TextEdit::singleline(&mut sd).hint_text("shared folder path (empty = off)").desired_width(360.0)).changed() { settings.sync_dir = sd; }
                            ui.end_row();
                            ui.label("Sync every (min)");
                            let mut m = settings.sync_minutes as i64;
                            if ui.add(egui::DragValue::new(&mut m).range(1..=1440)).changed() {
                                settings.sync_minutes = m.max(1) as u64;
                            }
                            ui.end_row();
                            ui.label("Workspace export");
                            ui.horizontal(|ui| {
                                if ui.button("Export to sync-out").clicked() {
                                    let dir = own::profile::root().join("sync-out");
                                    match own::sync::export_all(&dir) {
                                        Ok(n) => self.status = format!("exported {n} items to {}", dir.display()),
                                        Err(e) => self.fail("export failed", e),
                                    }
                                }
                                if ui.button("Import from sync-out").clicked() {
                                    let dir = own::profile::root().join("sync-out");
                                    match own::sync::import_all(&dir) {
                                        Ok(n) => {
                                            self.reload();
                                            self.status = format!("imported {n} items");
                                        }
                                        Err(e) => self.fail("import failed", e),
                                    }
                                }
                            });
                            ui.end_row();
                        });
                    });
                let dirty = settings != saved;
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    let b = egui::Button::new(RichText::new("Save settings").strong().color(if dirty { ACCENT_INK } else { MUTED }))
                        .fill(if dirty { ACCENT } else { CARD })
                        .rounding(6.0);
                    if ui.add_enabled(dirty, b).clicked() {
                        match own::settings::save(&settings) {
                            Ok(_) => self.status = "settings saved".into(),
                            Err(e) => self.fail("save failed", e),
                        }
                    }
                    if ui.add_enabled(dirty, egui::Button::new("Discard")).clicked() {
                        self.status = "changes discarded".into();
                    }
                    if dirty {
                        ui.label(RichText::new("●  Unsaved changes").color(Color32::from_rgb(245, 190, 90)).size(12.0));
                    }
                });
                return;
            }
            let Some(p) = self.edit.clone() else {
                ui.vertical_centered(|ui| {
                    ui.add_space(90.0);
                    egui::Frame::none()
                        .fill(CARD)
                        .stroke(egui::Stroke::new(1.0, STROKE))
                        .rounding(14.0)
                        .inner_margin(egui::Margin::same(28.0))
                        .show(ui, |ui| {
                            ui.label(RichText::new("No profile selected").color(Color32::WHITE).size(18.0).strong());
                            ui.add_space(4.0);
                            ui.label(RichText::new("Pick a profile on the left or create a fresh identity.").color(DIM).size(12.5));
                            ui.add_space(12.0);
                            let b = egui::Button::new(RichText::new("+ New profile").strong().color(ACCENT_INK)).fill(ACCENT).rounding(6.0);
                            if ui.add(b).clicked() {
                                let n = format!("profile-{}", self.profiles.len() + 1);
                                if let Ok(p) = profile::new_profile(&n, "", None, "https://browserleaks.com/canvas") {
                                    self.reload();
                                    self.select(p.id);
                                }
                            }
                        });
                });
                return;
            };
            let id = p.id.clone();
            let running = self.is_running(&id);

            ui.horizontal(|ui| {
                ui.heading(RichText::new(&p.name).color(Color32::WHITE));
                let shown = if p.status.is_empty() { "ready" } else { p.status.as_str() };
                let (label, color) = if running {
                    ("running", ACCENT)
                } else if shown == "crashed" {
                    ("crashed", Color32::from_rgb(240, 130, 130))
                } else {
                    (shown, DIM)
                };
                egui::Frame::none()
                    .fill(match label {
                        "running" => Color32::from_rgb(22, 58, 42),
                        "crashed" => Color32::from_rgb(66, 26, 26),
                        _ => CARD,
                    })
                    .rounding(10.0)
                    .inner_margin(egui::Margin::symmetric(9.0, 3.0))
                    .show(ui, |ui| {
                        ui.label(RichText::new(label).color(color).size(11.0).strong());
                    });
            });
            ui.label(RichText::new(&id).color(DIM).size(11.0));
            ui.horizontal_wrapped(|ui| {
                let fp = &p.fingerprint;
                let gpu = fp.gpu_renderer.split('(').nth(1).and_then(|s| s.split(',').next()).unwrap_or("gpu");
                let chips: Vec<String> = vec![
                    fp.locale.clone(),
                    fp.timezone.clone(),
                    format!("{}x{}", fp.screen_w, fp.screen_h),
                    format!("{} cores", fp.hardware_concurrency),
                    format!("{} GB", fp.device_memory),
                    gpu.trim().to_string(),
                ];
                for c in chips {
                    egui::Frame::none()
                        .fill(CARD)
                        .stroke(egui::Stroke::new(1.0, STROKE))
                        .rounding(9.0)
                        .inner_margin(egui::Margin::symmetric(8.0, 2.5))
                        .show(ui, |ui| {
                            ui.label(RichText::new(c).color(DIM).size(10.5));
                        });
                }
            });
            ui.horizontal_wrapped(|ui| {
                for (t, label) in [
                    (Tab::General, "General"),
                    (Tab::Fingerprint, "Fingerprint"),
                    (Tab::Network, "Network"),
                    (Tab::Storage, "Storage"),
                    (Tab::Data, "Cookies & data"),
                    (Tab::Advanced, "Advanced"),
                    (Tab::Vault, "Vault"),
                    (Tab::Ai, "AI"),
                    (Tab::Api, "API"),
                ] {
                    let active = self.tab == t;
                    let tb = egui::Button::new(
                        RichText::new(label)
                            .size(13.0)
                            .color(if active { ACCENT } else { DIM })
                            .strong(),
                    )
                    .fill(if active { Color32::from_rgb(28, 54, 42) } else { Color32::TRANSPARENT })
                    .stroke(egui::Stroke::NONE)
                    .rounding(6.0);
                    if ui.add(tb).clicked() {
                        self.tab = t;
                    }
                }
            });
            ui.add_space(6.0);
            ui.separator();
            ui.add_space(2.0);
            ui.horizontal_wrapped(|ui| {
                if running {
                    let b = egui::Button::new(RichText::new(t(&self.lang, "stop")).strong().color(Color32::from_rgb(255, 214, 214))).fill(Color32::from_rgb(74, 34, 34)).rounding(6.0);
                    if ui.add(b).clicked() {
                        let _ = self.tx.send(Cmd::Stop(id.clone()));
                    }
                    if ui.button(t(&self.lang, "fingerprint")).clicked() {
                        let _ = self.tx.send(Cmd::Probe(id.clone()));
                    }
                } else {
                    let b = egui::Button::new(RichText::new(t(&self.lang, "run")).strong().color(ACCENT_INK)).fill(ACCENT).rounding(6.0);
                    if ui.add(b).clicked() {
                        self.save(ctx);
                        if let Some(p) = self.profiles.iter().find(|p| p.id == id).cloned() {
                            self.start_profile(p);
                        }
                    }
                }
                let rec_on = own::recorder::active(&id).is_some();
                ui.menu_button("More…", |ui| {
                    ui.set_min_width(210.0);
                    if ui.button(t(&self.lang, "duplicate")).clicked() {
                        if let Ok(c) = profile::duplicate(&id) {
                            self.reload();
                            self.select(c.id);
                            self.status = "duplicated".into();
                        }
                        ui.close_menu();
                    }
                    if ui.button(t(&self.lang, "randomize")).clicked() {
                        self.randomize(ctx);
                        ui.close_menu();
                    }
                    if ui.button(t(&self.lang, "repair")).clicked() {
                        let _ = profile::repair(&id);
                        self.reload();
                        self.status = "repaired".into();
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.button("Export profile to file…").clicked() {
                        self.export_path = Some(profile::dir_for(&id).join("export.json").display().to_string());
                        ui.close_menu();
                    }
                    if ui.button("Import profile from file…").clicked() {
                        self.import_path = Some(profile::root().join("import.json").display().to_string());
                        ui.close_menu();
                    }
                    if ui.button(t(&self.lang, "share")).clicked() {
                        if let Ok(link) = profile::share_link(&id) {
                            ctx.copy_text(link.clone());
                            self.status = "share link copied".into();
                        }
                        ui.close_menu();
                    }
                    if ui.button(t(&self.lang, "diagnose")).on_hover_text("write a redacted zip for a bug report").clicked() {
                        match own::diag::bundle(&id) {
                            Ok(p) => {
                                ctx.copy_text(p.display().to_string());
                                self.status = format!("diagnostics: {} (path copied)", p.display());
                            }
                            Err(e) => self.fail("diagnostics failed", e),
                        }
                        ui.close_menu();
                    }
                    if ui.button(if rec_on { t(&self.lang, "stop_rec") } else { t(&self.lang, "record") }).on_hover_text("~1 fps screen recording, 30 min cap").clicked() {
                        if rec_on {
                            match own::recorder::finish(&id) {
                                Some(d) => self.status = format!("recording saved: {}", d.display()),
                                None => self.status = "not recording".into(),
                            }
                        } else {
                            match own::recorder::begin_capture(&id) {
                                Ok(d) => self.status = format!("recording -> {}", d.display()),
                                Err(e) => self.fail("record failed", e),
                            }
                        }
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.button(RichText::new(format!("{} profile", t(&self.lang, "delete"))).color(DANGER)).clicked() {
                        self.confirm_delete = Some(id.clone());
                        ui.close_menu();
                    }
                });
            });

            let mut save_now = false;
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                egui::Frame::none()
                    .fill(CARD)
                    .stroke(egui::Stroke::new(1.0, STROKE))
                    .rounding(10.0)
                    .inner_margin(egui::Margin::same(16.0))
                    .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    match self.tab {
                Tab::General => {
                    egui::Grid::new("g").num_columns(2).spacing([18.0, 10.0]).show(ui, |ui| {
                        ui.label("Name");
                        let mut v = p.name.clone();
                        if ui.add(egui::TextEdit::singleline(&mut v).desired_width(440.0)).changed() { self.edit.as_mut().unwrap().name = v; save_now = true; }
                        ui.end_row();
                        ui.label("Folder");
                        let mut v = p.folder.clone();
                        if ui.add(egui::TextEdit::singleline(&mut v).desired_width(440.0)).changed() { self.edit.as_mut().unwrap().folder = v; save_now = true; }
                        ui.end_row();
                        ui.label("Tags");
                        let mut v = p.tags.join(", ");
                        if ui.add(egui::TextEdit::singleline(&mut v).desired_width(440.0)).changed() { self.edit.as_mut().unwrap().tags = v.split(',').map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).collect(); save_now = true; }
                        ui.end_row();
                        ui.label("Status");
                        egui::ComboBox::from_id_source("status").selected_text(if p.status.is_empty() { "ready".to_string() } else { p.status.clone() }).show_ui(ui, |ui| {
                            for s in ["ready", "running", "error", "disabled"] {
                                if ui.selectable_label(p.status == s, s).clicked() {
                                    self.edit.as_mut().unwrap().status = s.into();
                                    save_now = true;
                                }
                            }
                        });
                        ui.end_row();
                        ui.label("Engine");
                        let cur = if p.engine.is_empty() { "chrome" } else { p.engine.as_str() };
                        egui::ComboBox::from_id_source("engine").selected_text(match cur {
                            "orbita" => "Orbita — patched, no account",
                            "gologin" => "GoLogin — linked cloud profile",
                            _ => "Local Chrome",
                        })
                        .show_ui(ui, |ui| {
                            for (k, label) in [
                                ("chrome", "Local Chrome"),
                                ("orbita", "Orbita — patched, no account"),
                                ("gologin", "GoLogin — linked cloud profile"),
                            ] {
                                if ui.selectable_label(cur == k, label).clicked() {
                                    self.edit.as_mut().unwrap().engine = k.into();
                                    save_now = true;
                                }
                            }
                        });
                        ui.end_row();
                        if cur == "orbita" || cur == "gologin" {
                            ui.label("");
                            match own::engine_orbita::exe() {
                                Ok(e) if cur == "orbita" => {
                                    let folder = e.parent().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                                    ui.label(RichText::new(format!("engine: {folder}")).color(MUTED).size(11.0));
                                    if let Some(v) = self.engine_update {
                                        ui.label(
                                            RichText::new(format!("newer build {v} found - pin it with: own engine pin {v}"))
                                                .color(ACCENT)
                                                .size(11.0),
                                        );
                                    }
                                }
                                Ok(_) => {
                                    ui.label(RichText::new("orbita binary found - install GoLogin or copy its browser folder").color(DIM).size(11.0));
                                }
                                Err(e) => {
                                    ui.label(
                                        RichText::new(format!("no engine binary: {e}")).color(Color32::from_rgb(240, 130, 130)).size(11.0),
                                    );
                                }
                            };
                            ui.end_row();
                        }
                        if cur == "gologin" {
                            ui.label("GoLogin profile id");
                            let mut v = p.engine_profile.clone();
                            if ui.text_edit_singleline(&mut v).changed() {
                                self.edit.as_mut().unwrap().engine_profile = v;
                                save_now = true;
                            }
                            ui.end_row();
                        }
                        ui.label("Notes");
                        let mut v = p.notes.clone();
                        if ui.add(egui::TextEdit::multiline(&mut v).desired_rows(4).desired_width(440.0)).changed() { self.edit.as_mut().unwrap().notes = v; save_now = true; }
                        ui.end_row();
                        ui.label("Start URL");
                        let mut v = p.start_url.clone();
                        if ui.add(egui::TextEdit::singleline(&mut v).desired_width(440.0)).changed() { self.edit.as_mut().unwrap().start_url = v; save_now = true; }
                        ui.end_row();
                        ui.label("Startup tabs");
                        let mut v = p.startup_tabs.join("\n");
                        if ui.add(egui::TextEdit::multiline(&mut v).desired_rows(3).desired_width(440.0)).changed() {
                            self.edit.as_mut().unwrap().startup_tabs = lines(&v);
                            save_now = true;
                        }
                        ui.end_row();
                    });
                }
                Tab::Fingerprint => {
                    egui::Grid::new("fp").num_columns(2).spacing([18.0, 10.0]).show(ui, |ui| {
                        ui.label("Platform");
                        egui::ComboBox::from_id_source("platform").selected_text(p.fingerprint.platform.clone()).show_ui(ui, |ui| {
                            for pl in ["Win32", "MacIntel"] {
                                if ui.selectable_label(p.fingerprint.platform == pl, pl).clicked() {
                                    self.edit.as_mut().unwrap().fingerprint.platform = pl.into();
                                    save_now = true;
                                }
                            }
                        });
                        ui.end_row();
                        ui.label("Locale / timezone");
                        egui::ComboBox::from_id_source("locale")
                            .selected_text(format!("{} · {}", p.fingerprint.locale, p.fingerprint.timezone))
                            .show_ui(ui, |ui| {
                                for l in LOCALES {
                                    if ui.selectable_label(&p.fingerprint.locale == l, *l).clicked() {
                                        let f = Fingerprint::generate(Some(l), 42);
                                        let e = self.edit.as_mut().unwrap();
                                        e.fingerprint.locale = f.locale;
                                        e.fingerprint.timezone = f.timezone;
                                        e.fingerprint.latitude = f.latitude;
                                        e.fingerprint.longitude = f.longitude;
                                        save_now = true;
                                    }
                                }
                            });
                        ui.end_row();
                        ui.label("Auto language from exit IP");
                        let mut b = p.fingerprint.auto_lang;
                        if ui.checkbox(&mut b, "").changed() { self.edit.as_mut().unwrap().fingerprint.auto_lang = b; save_now = true; }
                        ui.end_row();
                        ui.label("Screen");
                        egui::ComboBox::from_id_source("screen")
                            .selected_text(format!("{}x{} @{}", p.fingerprint.screen_w, p.fingerprint.screen_h, p.fingerprint.dpr))
                            .show_ui(ui, |ui| {
                                for (w, h) in SCREENS {
                                    if ui.selectable_label(p.fingerprint.screen_w == *w, format!("{w}x{h}")).clicked() {
                                        self.edit.as_mut().unwrap().fingerprint.screen_w = *w;
                                        self.edit.as_mut().unwrap().fingerprint.screen_h = *h;
                                        save_now = true;
                                    }
                                }
                            });
                        ui.end_row();
                        ui.label("Pixel ratio");
                        let mut d = p.fingerprint.dpr;
                        if ui.add(egui::DragValue::new(&mut d).speed(0.05).range(1.0..=3.0)).changed() {
                            self.edit.as_mut().unwrap().fingerprint.dpr = d;
                            save_now = true;
                        }
                        ui.end_row();
                        ui.label("CPU cores / memory");
                        ui.horizontal(|ui| {
                            let mut hc = p.fingerprint.hardware_concurrency;
                            if ui.add(egui::DragValue::new(&mut hc).range(2..=32)).changed() {
                                self.edit.as_mut().unwrap().fingerprint.hardware_concurrency = hc;
                                save_now = true;
                            }
                            let mut dm = p.fingerprint.device_memory;
                            if ui.add(egui::DragValue::new(&mut dm).range(2..=64)).changed() {
                                self.edit.as_mut().unwrap().fingerprint.device_memory = dm;
                                save_now = true;
                            }
                        });
                        ui.end_row();
                        ui.label("GPU");
                        egui::ComboBox::from_id_source("gpu").selected_text(gpu_label(&p.fingerprint.gpu_renderer)).show_ui(ui, |ui| {
                            for g in GPUS {
                                if ui.selectable_label(gpu_label(&p.fingerprint.gpu_renderer) == *g, *g).clicked() {
                                    let (v, r) = gpu_pair(g);
                                    let e = self.edit.as_mut().unwrap();
                                    e.fingerprint.gpu_vendor = v.into();
                                    e.fingerprint.gpu_renderer = r.into();
                                    save_now = true;
                                }
                            }
                        });
                        ui.end_row();
                        ui.label("Canvas");
                        egui::ComboBox::from_id_source("canvas").selected_text(p.fingerprint.canvas.clone()).show_ui(ui, |ui| {
                            for m in ["real", "noise", "block"] {
                                if ui.selectable_label(p.fingerprint.canvas == m, m).clicked() {
                                    self.edit.as_mut().unwrap().fingerprint.canvas = m.into();
                                    save_now = true;
                                }
                            }
                        });
                        ui.end_row();
                        ui.label("Audio");
                        egui::ComboBox::from_id_source("audio").selected_text(p.fingerprint.audio.clone()).show_ui(ui, |ui| {
                            for m in ["real", "noise", "masked"] {
                                if ui.selectable_label(p.fingerprint.audio == m, m).clicked() {
                                    self.edit.as_mut().unwrap().fingerprint.audio = m.into();
                                    save_now = true;
                                }
                            }
                        });
                        ui.end_row();
                        ui.label("WebRTC");
                        egui::ComboBox::from_id_source("webrtc").selected_text(p.fingerprint.webrtc.clone()).show_ui(ui, |ui| {
                            for m in ["public", "real", "off", "custom"] {
                                if ui.selectable_label(p.fingerprint.webrtc == m, m).clicked() {
                                    self.edit.as_mut().unwrap().fingerprint.webrtc = m.into();
                                    save_now = true;
                                }
                            }
                        });
                        ui.end_row();
                        if p.fingerprint.webrtc == "custom" {
                            ui.label("WebRTC IP");
                            let mut v = p.fingerprint.webrtc_ip.clone();
                            if ui.text_edit_singleline(&mut v).changed() { self.edit.as_mut().unwrap().fingerprint.webrtc_ip = v; save_now = true; }
                            ui.end_row();
                        }
                        ui.label("Client rects");
                        egui::ComboBox::from_id_source("rects").selected_text(p.fingerprint.client_rects.clone()).show_ui(ui, |ui| {
                            for m in ["real", "noise"] {
                                if ui.selectable_label(p.fingerprint.client_rects == m, m).clicked() {
                                    self.edit.as_mut().unwrap().fingerprint.client_rects = m.into();
                                    save_now = true;
                                }
                            }
                        });
                        ui.end_row();
                        ui.label("Fonts");
                        let mut mode = p.fingerprint.font_mode.clone();
                        egui::ComboBox::from_id_source("fonts").selected_text(mode.clone()).show_ui(ui, |ui| {
                            for m in ["real", "masked"] {
                                if ui.selectable_label(mode == m, m).clicked() { mode = m.into(); }
                            }
                        });
                        if mode != p.fingerprint.font_mode {
                            self.edit.as_mut().unwrap().fingerprint.font_mode = mode;
                            save_now = true;
                        }
                        ui.end_row();
                        ui.label("Exposed fonts");
                        let mut v = p.fingerprint.fonts.join(", ");
                        if ui.add(egui::TextEdit::multiline(&mut v).desired_rows(3)).changed() {
                            self.edit.as_mut().unwrap().fingerprint.fonts = v.split(',').map(|f| f.trim().to_string()).filter(|f| !f.is_empty()).collect();
                            save_now = true;
                        }
                        ui.end_row();
                        ui.label("Vendor");
                        let mut v = p.fingerprint.vendor.clone();
                        if ui.text_edit_singleline(&mut v).changed() { self.edit.as_mut().unwrap().fingerprint.vendor = v; save_now = true; }
                        ui.end_row();
                        ui.label("Chrome version");
                        let mut v = p.fingerprint.ua_version.clone();
                        if ui.add(egui::TextEdit::singleline(&mut v).hint_text("installed")).changed() {
                            self.edit.as_mut().unwrap().fingerprint.ua_version = v;
                            save_now = true;
                        }
                        ui.end_row();
                        ui.label("WebGPU description");
                        let mut v = p.fingerprint.webgpu.get("description").and_then(|x| x.as_str()).unwrap_or("").to_string();
                        if ui.text_edit_singleline(&mut v).changed() {
                            self.edit.as_mut().unwrap().fingerprint.webgpu.insert("description".into(), v.into());
                            save_now = true;
                        }
                        ui.end_row();
                        ui.label("Media devices a/i/o");
                        ui.horizontal(|ui| {
                            for key in ["audioinput", "videoinput", "audiooutput"] {
                                let mut n = p.fingerprint.media_devices.get(key).and_then(|x| x.as_u64()).unwrap_or(0) as u32;
                                if ui.add(egui::DragValue::new(&mut n).range(0..=6)).changed() {
                                    self.edit.as_mut().unwrap().fingerprint.media_devices[key] = n.into();
                                    save_now = true;
                                }
                            }
                        });
                        ui.end_row();
                    });
                }
                Tab::Network => {
                    egui::Grid::new("n").num_columns(2).spacing([18.0, 10.0]).show(ui, |ui| {
                        ui.label("Proxy");
                        let mut v = p.proxy.clone();
                        if ui.add(egui::TextEdit::singleline(&mut v).hint_text("http://user:pass@host:port")).changed() {
                            self.edit.as_mut().unwrap().proxy = v;
                            save_now = true;
                        }
                        ui.end_row();
                        ui.label("Rotation");
                        egui::ComboBox::from_id_source("proxymode")
                            .selected_text(match p.proxy_mode.as_str() {
                                "session" => "new proxy every start",
                                "sticky" => "sticky",
                                _ => "off",
                            })
                            .show_ui(ui, |ui| {
                                for (k, t) in [("off", "off"), ("session", "new proxy every start"), ("sticky", "sticky")] {
                                    if ui.selectable_label(p.proxy_mode == k, t).clicked() {
                                        self.edit.as_mut().unwrap().proxy_mode = k.into();
                                        save_now = true;
                                    }
                                }
                            });
                        ui.end_row();
                        if p.proxy_mode == "sticky" {
                            ui.label("Sticky for (s)");
                            let mut v = p.proxy_ttl as i64;
                            if ui.add(egui::DragValue::new(&mut v).range(60..=86_400)).changed() {
                                self.edit.as_mut().unwrap().proxy_ttl = v.max(60) as u64;
                                save_now = true;
                            }
                            ui.end_row();
                        }
                        ui.label("Daily budget (s)");
                        let mut v = p.proxy_daily_seconds as i64;
                        if ui.add(egui::DragValue::new(&mut v).range(0..=86_400)).changed() {
                            self.edit.as_mut().unwrap().proxy_daily_seconds = v.max(0) as u64;
                            save_now = true;
                        }
                        ui.end_row();
                        ui.label("");
                        ui.horizontal(|ui| {
                            if ui.small_button("rotate now").clicked() {
                                let mut prof = p.clone();
                                match own::proxy_rotate::rotate(&mut prof) {
                                    Ok(u) => {
                                        self.edit = Some(prof);
                                        self.status = format!("rotated -> {u}");
                                    }
                                    Err(e) => self.fail("rotate failed", e),
                                }
                            }
                            ui.label(RichText::new(format!("used today: {}s", p.proxy_used_today)).color(DIM).size(11.0));
                        });
                        ui.end_row();
                        ui.label("Template");
                        ui.horizontal(|ui| {
                            ui.add(egui::TextEdit::singleline(&mut self.tmpl_name).hint_text("name").desired_width(140.0));
                            if ui.small_button("save as").clicked() && !self.tmpl_name.trim().is_empty() {
                                let mut prof = p.clone();
                                prof.fingerprint = self.edit.as_ref().map(|e| e.fingerprint.clone()).unwrap_or_else(|| p.fingerprint.clone());
                                match own::template::save(&prof, self.tmpl_name.trim()) {
                                    Ok(f) => self.status = format!("template saved: {}", f.display()),
                                    Err(e) => self.fail("template save failed", e),
                                }
                            }
                            if ui.small_button("new 1").clicked() && !self.tmpl_name.trim().is_empty() {
                                match own::template::load(self.tmpl_name.trim())
                                    .and_then(|t| own::template::instantiate(&t, &t.name, 1, None))
                                {
                                    Ok(ids) => {
                                        self.reload();
                                        if let Some(id) = ids.first() {
                                            self.select(id.clone());
                                        }
                                        self.status = "created from template".into();
                                    }
                                    Err(e) => self.fail("template failed", e),
                                }
                            }
                        });
                        ui.end_row();
                        ui.label("Cloud browser (CDP ws)");
                        let mut v = p.remote_ws.clone();
                        if ui.add(egui::TextEdit::singleline(&mut v).hint_text("wss://… (leave empty to run locally)")).changed() {
                            self.edit.as_mut().unwrap().remote_ws = v;
                            save_now = true;
                        }
                        ui.end_row();
                        ui.label("Verify cookies on start");
                        let mut b = p.fingerprint.check_cookies;
                        if ui.checkbox(&mut b, "").changed() { self.edit.as_mut().unwrap().fingerprint.check_cookies = b; save_now = true; }
                        ui.end_row();
                        ui.label("Custom DNS");
                        let mut v = p.fingerprint.dns.clone();
                        if ui.add(egui::TextEdit::singleline(&mut v).hint_text("1.1.1.1 or https://…/dns-query")).changed() {
                            self.edit.as_mut().unwrap().fingerprint.dns = v;
                            save_now = true;
                        }
                        ui.end_row();
                        ui.label("Permissions");
                        ui.vertical(|ui| {
                            for (key, label) in [
                                ("geolocation", "geolocation"),
                                ("notifications", "notifications"),
                                ("clipboard", "clipboard"),
                                ("media", "camera / mic"),
                                ("midi", "midi"),
                            ] {
                                let mut b = match key {
                                    "geolocation" => p.fingerprint.permissions.geolocation,
                                    "notifications" => p.fingerprint.permissions.notifications,
                                    "clipboard" => p.fingerprint.permissions.clipboard,
                                    "media" => p.fingerprint.permissions.media,
                                    _ => p.fingerprint.permissions.midi,
                                };
                                if ui.checkbox(&mut b, label).changed() {
                                    let e = self.edit.as_mut().unwrap();
                                    match key {
                                        "geolocation" => e.fingerprint.permissions.geolocation = b,
                                        "notifications" => e.fingerprint.permissions.notifications = b,
                                        "clipboard" => e.fingerprint.permissions.clipboard = b,
                                        "media" => e.fingerprint.permissions.media = b,
                                        _ => e.fingerprint.permissions.midi = b,
                                    }
                                    save_now = true;
                                }
                            }
                        });
                        ui.end_row();
                    });
                }
                Tab::Storage => {
                    ui.label(RichText::new("What survives a restart").color(DIM));
                    for (key, label) in [
                        ("local_storage", "localStorage"),
                        ("indexed_db", "IndexedDB"),
                        ("passwords", "saved passwords"),
                        ("tabs", "open tabs / session restore"),
                        ("history", "history"),
                        ("bookmarks", "bookmarks"),
                    ] {
                        let mut b = match key {
                            "local_storage" => p.fingerprint.storage.local_storage,
                            "indexed_db" => p.fingerprint.storage.indexed_db,
                            "passwords" => p.fingerprint.storage.passwords,
                            "tabs" => p.fingerprint.storage.tabs,
                            "history" => p.fingerprint.storage.history,
                            _ => p.fingerprint.storage.bookmarks,
                        };
                        if ui.checkbox(&mut b, label).changed() {
                            let e = self.edit.as_mut().unwrap();
                            match key {
                                "local_storage" => e.fingerprint.storage.local_storage = b,
                                "indexed_db" => e.fingerprint.storage.indexed_db = b,
                                "passwords" => e.fingerprint.storage.passwords = b,
                                "tabs" => e.fingerprint.storage.tabs = b,
                                "history" => e.fingerprint.storage.history = b,
                                _ => e.fingerprint.storage.bookmarks = b,
                            }
                            save_now = true;
                        }
                    }
                }
                Tab::Data => {
                    ui.label(RichText::new(format!("Cookie jar: {} (export needs the profile running)", self.cookie_count.map(|n| n.to_string()).unwrap_or_else(|| "?".into()))).color(DIM));
                    ui.horizontal(|ui| {
                        let can = running;
                        if ui.add_enabled(can, egui::Button::new("Export cookies")).clicked() {
                            let _ = self.tx.send(Cmd::Cookies(id.clone(), CookieOp::Export));
                        }
                        if ui.add_enabled(can, egui::Button::new("Import cookies")).clicked() {
                            let _ = self.tx.send(Cmd::Cookies(id.clone(), CookieOp::Import));
                        }
                        if ui.add_enabled(can, egui::Button::new("Clear cookies")).clicked() {
                            let _ = self.tx.send(Cmd::Cookies(id.clone(), CookieOp::Clear));
                        }
                    });
                    let mut cc = p.fingerprint.check_cookies;
                    if ui.checkbox(&mut cc, "verify cookie jar on start (marks empty as no-cookies)").changed() {
                        self.edit.as_mut().unwrap().fingerprint.check_cookies = cc;
                        save_now = true;
                    }
                    ui.separator();
                    ui.label(RichText::new("Bookmarks (name | url per line)").color(DIM));
                    let mut v: String = p
                        .bookmarks
                        .iter()
                        .map(|[n, u]| format!("{n} | {u}"))
                        .collect::<Vec<_>>()
                        .join("\n");
                    if ui.add(egui::TextEdit::multiline(&mut v).desired_rows(5)).changed() {
                        self.edit.as_mut().unwrap().bookmarks = lines(&v)
                            .into_iter()
                            .filter_map(|l| {
                                let (n, u) = l.split_once('|')?;
                                Some([n.trim().to_string(), u.trim().to_string()])
                            })
                            .collect();
                        save_now = true;
                    }
                }
                Tab::Advanced => {
                    egui::Grid::new("a").num_columns(2).spacing([18.0, 10.0]).show(ui, |ui| {
                        ui.label("Launch arguments");
                        let mut v = p.fingerprint.launch_arguments.join("\n");
                        if ui.add(egui::TextEdit::multiline(&mut v).desired_rows(4)).changed() {
                            self.edit.as_mut().unwrap().fingerprint.launch_arguments = lines(&v);
                            save_now = true;
                        }
                        ui.end_row();
                        ui.label("Headless");
                        let mut h = p.headless;
                        if ui.checkbox(&mut h, "run this profile without a visible window").changed() {
                            self.edit.as_mut().unwrap().headless = h;
                            save_now = true;
                        }
                        ui.end_row();
                        ui.label("Google services");
                        let mut b = p.fingerprint.google_services;
                        if ui.checkbox(&mut b, "allow Google background services / sync / translate").changed() {
                            self.edit.as_mut().unwrap().fingerprint.google_services = b;
                            save_now = true;
                        }
                        ui.end_row();
                        ui.label("debugMode");
                        let mut b = p.fingerprint.debug_mode;
                        if ui.checkbox(&mut b, "open devtools with the first tab").changed() {
                            self.edit.as_mut().unwrap().fingerprint.debug_mode = b;
                            save_now = true;
                        }
                        ui.end_row();
                        ui.label("osSpec");
                        let mut v = p.os_spec.clone();
                        egui::ComboBox::from_id_source("osspec").selected_text(v.clone()).show_ui(ui, |ui| {
                            for spec in ["win11", "macOS"] {
                                if ui.selectable_label(v == spec, spec).clicked() {
                                    v = spec.into();
                                }
                            }
                        });
                        if v != p.os_spec {
                            self.edit.as_mut().unwrap().os_spec = v;
                            save_now = true;
                        }
                        ui.end_row();
                        ui.label("Extensions (one per line)");
                        let mut v = p.extensions.join("\n");
                        if ui.add(egui::TextEdit::multiline(&mut v).desired_rows(3)).changed() {
                            self.edit.as_mut().unwrap().extensions = lines(&v);
                            save_now = true;
                        }
                        ui.end_row();
                        ui.label("Library");
                        ui.vertical(|ui| {
                            let names = profile::library_list();
                            if names.is_empty() {
                                ui.label(RichText::new("empty — drop unpacked extensions into %APPDATA%\\OwnBrowser\\extensions").color(DIM).size(11.0));
                            }
                            for n in names {
                                ui.horizontal(|ui| {
                                    ui.label(&n);
                                    if ui.small_button("Add").clicked() {
                                        if !p.extensions.contains(&n) {
                                            self.edit.as_mut().unwrap().extensions.push(n.clone());
                                            save_now = true;
                                        }
                                    }
                                });
                            }
                        });
                        ui.end_row();
                    });
                }
                Tab::Vault => {
                    ui.label(RichText::new("origin | username | password, one per line").color(DIM));
                    if ui.add(egui::TextEdit::multiline(&mut self.vault_text).desired_rows(12).desired_width(f32::INFINITY)).changed() {
                        self.save_vault();
                    }
                }
                Tab::Ai => {
                    ui.label(RichText::new("Local persona builder from this profile's identity.").color(DIM));
                    if ui.button("Generate").clicked() {
                        let loc = p.fingerprint.locale.clone();
                        let tz = p.fingerprint.timezone.clone();
                        let gpu = gpu_label(&p.fingerprint.gpu_renderer).to_string();
                        self.ai_text = format!(
                            "Locale {loc} ({tz})\nScreen {}x{} @{} · {} cores · {} GB · {gpu}\nSuggested bio: {}\nSuggested note: created {}, keep activity in {tz} hours.",
                            p.fingerprint.screen_w, p.fingerprint.screen_h, p.fingerprint.dpr,
                            p.fingerprint.hardware_concurrency, p.fingerprint.device_memory,
                            bio_for(&loc), p.created
                        );
                    }
                    ui.add_space(6.0);
                    ui.add(egui::TextEdit::multiline(&mut self.ai_text).desired_rows(10).desired_width(f32::INFINITY).font(egui::TextStyle::Monospace));
                    if !self.ai_text.is_empty() && ui.button("Append to notes").clicked() {
                        let extra = self.ai_text.clone();
                        self.touch(ctx, |prof| {
                            if !prof.notes.is_empty() {
                                prof.notes.push('\n');
                            }
                            prof.notes.push_str(&extra);
                        });
                    }
                }
                Tab::Api => {
                    let (wname, members) = profile::workspace();
                    ui.label(RichText::new("Workspace").color(DIM));
                    let mut n = wname;
                    if ui.text_edit_singleline(&mut n).changed() {
                        let _ = profile::save_workspace(&n, &members);
                    }
                    ui.label(RichText::new(format!("members: {}", if members.is_empty() { "—".to_string() } else { members.join(", ") })).color(DIM).size(11.0));
                    ui.horizontal(|ui| {
                        if let Some(w) = self.ws_new.as_mut() {
                            ui.add(egui::TextEdit::singleline(w).hint_text("add member name").desired_width(220.0));
                            if ui.button("Add").clicked() {
                                let mut m = members.clone();
                                m.push(w.clone());
                                let _ = profile::save_workspace(&n, &m);
                                w.clear();
                            }
                        }
                    });
                    ui.separator();
                    ui.label(RichText::new("Local HTTP API (same engine as the CLI)").color(DIM));
                    ui.add_space(6.0);
                    ui.label(RichText::new("own serve --port 8787").monospace());
                    ui.label(RichText::new("GET  /api/state · POST /api/profiles · POST /api/profiles/{id}/{run|stop|fp|delete|repair}").monospace());
                    ui.add_space(6.0);
                    ui.label(RichText::new("CLI: own run <name>, own fp <name>, own cookies <name> export|import|clear").monospace());
                }
                }
                    });
            });

            if save_now {
                self.save(ctx);
            }

            if self.show_fp && !self.fp_text.is_empty() {
                ui.separator();
                ui.label(RichText::new("LIVE FINGERPRINT").color(DIM).size(11.0));
                ui.add(egui::TextEdit::multiline(&mut self.fp_text.as_str()).font(egui::TextStyle::Monospace).desired_width(f32::INFINITY).desired_rows(16));
            }
        });

        if !self.unlocked {
            egui::Window::new("Locked")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.label("PIN required");
                    let resp = ui.add(egui::TextEdit::singleline(&mut self.pin_input).password(true));
                    if (resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))) || ui.button("Unlock").clicked() {
                        if own::settings::pin_ok(&self.pin_input) {
                            self.unlocked = true;
                            self.status = "unlocked".into();
                        } else {
                            self.status = "wrong PIN".into();
                        }
                    }
                });
        }

        // --- Modal dialogs ---------------------------------------------------
        if let Some(del_id) = self.confirm_delete.clone() {
            let name = self
                .profiles
                .iter()
                .find(|p| p.id == del_id)
                .map(|p| p.name.clone())
                .unwrap_or_else(|| del_id.clone());
            let mut close = false;
            let mut do_delete = false;
            egui::Window::new("Delete profile?")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.set_min_width(340.0);
                    ui.label(RichText::new(format!("Delete \"{name}\"?")).strong().size(14.0));
                    ui.add_space(4.0);
                    ui.label(RichText::new("The browser profile and its local data will be removed. This cannot be undone.").color(DIM).size(12.0));
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        if ui.button("Cancel").clicked() {
                            close = true;
                        }
                        let b = egui::Button::new(RichText::new("Delete").strong().color(Color32::WHITE)).fill(Color32::from_rgb(140, 52, 52)).rounding(6.0);
                        if ui.add(b).clicked() {
                            do_delete = true;
                        }
                    });
                });
            if close {
                self.confirm_delete = None;
            }
            if do_delete {
                let _ = self.tx.send(Cmd::Stop(del_id.clone()));
                let _ = std::fs::remove_dir_all(profile::dir_for(&del_id));
                self.bulk_sel.remove(&del_id);
                if self.selected.as_deref() == Some(del_id.as_str()) {
                    self.selected = None;
                    self.edit = None;
                }
                self.reload();
                self.confirm_delete = None;
                self.status = format!("deleted {name}");
            }
        }

        if self.confirm_bulk {
            let n = self.bulk_sel.len();
            let mut close = false;
            let mut do_delete = false;
            egui::Window::new("Delete selected profiles?")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.set_min_width(340.0);
                    ui.label(RichText::new(format!("Delete {n} profiles?")).strong().size(14.0));
                    ui.add_space(4.0);
                    ui.label(RichText::new("Their local data will be removed. This cannot be undone.").color(DIM).size(12.0));
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        if ui.button("Cancel").clicked() {
                            close = true;
                        }
                        let b = egui::Button::new(RichText::new("Delete all").strong().color(Color32::WHITE)).fill(Color32::from_rgb(140, 52, 52)).rounding(6.0);
                        if ui.add(b).clicked() {
                            do_delete = true;
                        }
                    });
                });
            if close {
                self.confirm_bulk = false;
            }
            if do_delete {
                for id in self.bulk_sel.clone() {
                    let _ = self.tx.send(Cmd::Stop(id.clone()));
                    let _ = std::fs::remove_dir_all(profile::dir_for(&id));
                    if self.selected.as_deref() == Some(id.as_str()) {
                        self.selected = None;
                        self.edit = None;
                    }
                }
                self.bulk_sel.clear();
                self.confirm_bulk = false;
                self.reload();
                self.status = format!("deleted {n} profiles");
            }
        }

        if let Some(mut path) = self.import_path.clone() {
            let mut close = false;
            let mut run = false;
            egui::Window::new("Import profile")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.set_min_width(440.0);
                    ui.label(RichText::new("Path to the exported profile .json file").color(DIM).size(12.0));
                    ui.add_space(4.0);
                    ui.add(egui::TextEdit::singleline(&mut path).desired_width(f32::INFINITY));
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        if ui.button("Cancel").clicked() {
                            close = true;
                        }
                        let b = egui::Button::new(RichText::new("Import").strong().color(ACCENT_INK)).fill(ACCENT).rounding(6.0);
                        if ui.add(b).clicked() {
                            run = true;
                        }
                    });
                });
            if close {
                self.import_path = None;
            } else {
                self.import_path = Some(path.clone());
            }
            if run {
                match std::fs::read_to_string(path.trim()) {
                    Ok(txt) => match profile::import_json(&txt) {
                        Ok(p2) => {
                            self.reload();
                            self.select(p2.id);
                            self.status = format!("imported from {}", path.trim());
                            self.import_path = None;
                        }
                        Err(e) => self.fail("import failed", e),
                    },
                    Err(e) => self.fail("import failed", format!("cannot read {}: {e}", path.trim())),
                }
            }
        }

        if let Some(mut path) = self.export_path.clone() {
            let mut close = false;
            let mut run = false;
            let target = self.selected.clone();
            egui::Window::new("Export profile")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.set_min_width(440.0);
                    ui.label(RichText::new("Write the profile configuration to this file").color(DIM).size(12.0));
                    ui.add_space(4.0);
                    ui.add(egui::TextEdit::singleline(&mut path).desired_width(f32::INFINITY));
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        if ui.button("Cancel").clicked() {
                            close = true;
                        }
                        let b = egui::Button::new(RichText::new("Export").strong().color(ACCENT_INK)).fill(ACCENT).rounding(6.0);
                        if ui.add(b).clicked() {
                            run = true;
                        }
                    });
                });
            if close {
                self.export_path = None;
            } else {
                self.export_path = Some(path.clone());
            }
            if run {
                if let Some(id) = target {
                    match profile::export_json(&id) {
                        Ok(txt) => match std::fs::write(path.trim(), &txt) {
                            Ok(_) => {
                                self.status = format!("exported to {}", path.trim());
                                self.export_path = None;
                            }
                            Err(e) => self.fail("export failed", e),
                        },
                        Err(e) => self.fail("export failed", e),
                    }
                }
            }
        }
    }
}

/// Minimal 24-bit BMP writer so screenshots need no image crate.
fn save_bmp(path: &str, img: &egui::ColorImage) -> std::io::Result<()> {
    let (w, h) = (img.size[0] as u32, img.size[1] as u32);
    let row = (w * 3 + 3) & !3;
    let size = 54 + row * h;
    let mut f = std::fs::File::create(path)?;
    let mut head = [0u8; 54];
    head[0] = b'B';
    head[1] = b'M';
    head[2..6].copy_from_slice(&size.to_le_bytes());
    head[10..14].copy_from_slice(&54u32.to_le_bytes());
    head[14..18].copy_from_slice(&40u32.to_le_bytes());
    head[18..22].copy_from_slice(&(w as i32).to_le_bytes());
    head[22..26].copy_from_slice(&(h as i32).to_le_bytes());
    head[26..28].copy_from_slice(&1u16.to_le_bytes());
    head[28..30].copy_from_slice(&24u16.to_le_bytes());
    head[34..38].copy_from_slice(&(row * h).to_le_bytes());
    f.write_all(&head)?;
    let mut line = vec![0u8; row as usize];
    for y in (0..h as usize).rev() {
        for x in 0..w as usize {
            let px = img.pixels[y * w as usize + x];
            let o = x * 3;
            line[o] = px.b();
            line[o + 1] = px.g();
            line[o + 2] = px.r();
        }
        f.write_all(&line)?;
    }
    Ok(())
}

fn worker(mut rx: tokio::sync::mpsc::UnboundedReceiver<Cmd>, tx: Sender<Evt>, running: Arc<Mutex<HashSet<String>>>) {
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
    rt.block_on(async move {
        let mut sessions: HashMap<String, Session> = HashMap::new();
        while let Some(cmd) = rx.recv().await {
            match cmd {
                Cmd::Start(p) => {
                    let id = p.id.clone();
                    if sessions.contains_key(&id) {
                        let _ = tx.send(Evt::Status("already running".into()));
                        continue;
                    }
                    match session::start(&p).await {
                        Ok(s) => {
                            let port = s.port;
                            sessions.insert(id.clone(), s);
                            let _ = tx.send(Evt::Started(id, port));
                        }
                        Err(e) => {
                            let mut bad = p.clone();
                            bad.status = "error".into();
                            let _ = profile::save(&bad);
                            let _ = tx.send(Evt::Error(format!("start failed: {e:#}")));
                        }
                    }
                }
                Cmd::Stop(id) => {
                    if let Some(s) = sessions.remove(&id) {
                        if let Ok(p) = profile::load(&id) {
                            let secs = s.age().as_secs();
                            if !p.proxy.is_empty() {
                                own::proxy_pool::add_usage(&p.proxy, secs);
                            }
                            own::activity::log("stop", &id, &format!("ran {secs}s"));
                            profile::after_stop(&p);
                        }
                    }
                    if let Ok(pid) = std::fs::read_to_string(profile::dir_for(&id).join("pid")) {
                        own::sys::kill_pid(pid.trim());
                    }
                    if let Ok(mut r) = running.lock() {
                        r.remove(&id);
                    }
                    let _ = tx.send(Evt::Stopped(id));
                }
                Cmd::Probe(id) => match sessions.get_mut(&id) {
                    Some(s) => match session::probe_live(s).await {
                        Ok(v) => {
                            let _ = tx.send(Evt::Fp(id, serde_json::to_string_pretty(&v).unwrap_or_default()));
                        }
                        Err(e) => {
                            let _ = tx.send(Evt::Error(format!("probe failed: {e}")));
                        }
                    },
                    None => {
                        let _ = tx.send(Evt::Error("not running".into()));
                    }
                },
                Cmd::Cookies(id, op) => {
                    let Some(s) = sessions.get_mut(&id) else {
                        let _ = tx.send(Evt::Error("not running".into()));
                        continue;
                    };
                    let path = profile::dir_for(&id).join("cookies.json");
                    match op {
                        CookieOp::Export => match session::cookies_export(s.port).await {
                            Ok(v) => {
                                let n = v.as_array().map(|a| a.len()).unwrap_or(0);
                                let _ = std::fs::write(&path, serde_json::to_vec_pretty(&v).unwrap_or_default());
                                let _ = tx.send(Evt::Cookies(id, n));
                            }
                            Err(e) => {
                                let _ = tx.send(Evt::Error(format!("export failed: {e}")));
                            }
                        },
                        CookieOp::Import => match std::fs::read_to_string(&path) {
                            Ok(txt) => {
                                let v: serde_json::Value = serde_json::from_str(&txt).unwrap_or(serde_json::json!([]));
                                match session::cookies_import(s.port, &v).await {
                                    Ok(n) => {
                                        let _ = tx.send(Evt::Cookies(id, n));
                                    }
                                    Err(e) => {
                                        let _ = tx.send(Evt::Error(format!("import failed: {e}")));
                                    }
                                }
                            }
                            Err(_) => {
                                let _ = tx.send(Evt::Error(format!("no cookie file at {}", path.display())));
                            }
                        },
                        CookieOp::Clear => match session::cookies_clear(s.port).await {
                            Ok(_) => {
                                let _ = tx.send(Evt::Cookies(id, 0));
                            }
                            Err(e) => {
                                let _ = tx.send(Evt::Error(format!("clear failed: {e}")));
                            }
                        },
                    }
                }
                Cmd::CheckProxy(e) => {
                    let checked = own::proxy_pool::check(&e).await;
                    let mut list = own::proxy_pool::load();
                    if let Some(slot) = list.iter_mut().find(|x| x.url == checked.url) {
                        *slot = checked.clone();
                    } else {
                        list.push(checked.clone());
                    }
                    let _ = own::proxy_pool::save(&list);
                    let _ = tx.send(Evt::PoolChecked(checked));
                }
                Cmd::FetchExt(name) => {
                    let msg = match own::catalog::fetch(&name).await {
                        Ok(()) => format!("installed {}", name),
                        Err(e) => format!("fetch failed: {e}"),
                    };
                    let _ = tx.send(Evt::Extension(msg));
                }
                Cmd::CheckUpdates(url) => {
                    let text = if url.trim().is_empty() {
                        match own::update::latest().await {
                            Ok(l) => {
                                let cur = env!("CARGO_PKG_VERSION");
                                if own::update::newer(&l.tag, cur) {
                                    format!("update available: {cur} -> {} ({})", l.tag, l.url)
                                } else {
                                    format!("up to date ({cur}, latest {})", l.tag)
                                }
                            }
                            Err(e) => format!("update check failed: {e}"),
                        }
                    } else {
                        match reqwest::get(url.trim()).await {
                            Ok(r) => match r.text().await {
                                Ok(t) => format!("{} says: {}", url.trim(), t.trim().chars().take(80).collect::<String>()),
                                Err(e) => format!("update check failed: {e}"),
                            },
                            Err(e) => format!("update check failed: {e}"),
                        }
                    };
                    let _ = tx.send(Evt::Update(text));
                }
                Cmd::RunRobot(job) => {
                    let msg = match own::robot::run(&job).await {
                        Ok(rows) => {
                            let ok: usize = rows.iter().map(|(_, n, _)| *n).sum();
                            format!("robot done: {ok} cookies into {} profiles", rows.len())
                        }
                        Err(e) => format!("robot failed: {e}"),
                    };
                    let _ = tx.send(Evt::Robot(msg));
                }
                Cmd::Shutdown => break,
            }
            let mut dead: Vec<String> = Vec::new();
            for (id, s) in sessions.iter_mut() {
                if s.age().as_secs() < 6 {
                    continue;
                }
                if !s.alive().await {
                    dead.push(id.clone());
                }
            }
            for id in dead {
                sessions.remove(&id);
                if let Ok(mut r) = running.lock() {
                    r.remove(&id);
                }
            }
        }
        for (id, _) in sessions.drain() {
            if let Ok(pid) = std::fs::read_to_string(profile::dir_for(&id).join("pid")) {
                own::sys::kill_pid(pid.trim());
            }
        }
    });
}

#[cfg(not(windows))]
mod w32 {
    // no Win32 window repair elsewhere; the launch path here is plain
    pub fn own_window() -> Option<isize> {
        None
    }
    pub fn width_of(_h: isize) -> i32 {
        0
    }
    pub fn repair(_h: isize) {}
    pub fn iconic(_h: isize) -> bool {
        false
    }
    pub fn unminimize(_h: isize) {}
    pub fn resize_only(_h: isize) {}
}
#[cfg(windows)]
mod w32 {
    #[link(name = "user32")]
    extern "system" {
        fn EnumWindows(cb: extern "system" fn(isize, isize) -> i32, p: isize) -> i32;
        fn GetWindowThreadProcessId(h: isize, pid: *mut u32) -> u32;
        fn GetClassNameW(h: isize, buf: *mut u16, n: i32) -> i32;
        fn ShowWindow(h: isize, cmd: i32) -> i32;
        fn SetWindowPos(h: isize, after: isize, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> i32;
        fn GetWindowRect(h: isize, r: *mut Rect) -> i32;
        fn IsIconic(h: isize) -> i32;
    }

    #[repr(C)]
    pub struct Rect {
        pub l: i32,
        pub t: i32,
        pub r: i32,
        pub b: i32,
    }

    pub fn own_window() -> Option<isize> {
        static mut FOUND: isize = 0;
        static mut PID: u32 = 0;
        extern "system" fn cb(h: isize, _p: isize) -> i32 {
            unsafe {
                let mut pid = 0u32;
                GetWindowThreadProcessId(h, &mut pid);
                if pid != PID {
                    return 1;
                }
                let mut buf = [0u16; 64];
                let n = GetClassNameW(h, buf.as_mut_ptr(), 64);
                let name = String::from_utf16_lossy(&buf[..n.max(1) as usize]);
                if name == "Window Class" {
                    FOUND = h;
                    return 0;
                }
            }
            1
        }
        unsafe {
            PID = std::process::id();
            FOUND = 0;
            EnumWindows(cb, 0);
            if FOUND != 0 {
                Some(FOUND)
            } else {
                None
            }
        }
    }

    pub fn width_of(h: isize) -> i32 {
        let mut r = Rect { l: 0, t: 0, r: 0, b: 0 };
        unsafe {
            GetWindowRect(h, &mut r);
        }
        r.r - r.l
    }

    pub fn iconic(h: isize) -> bool {
        unsafe { IsIconic(h) != 0 }
    }

    pub fn unminimize(h: isize) {
        unsafe {
            ShowWindow(h, 9);
        }
    }

    pub fn resize_only(h: isize) {
        unsafe {
            SetWindowPos(h, 0, 120, 90, 1793, 1256, 0x0040);
        }
    }

    /// winit can leave the window degenerate until it is shown again.
    pub fn repair(h: isize) {
        unsafe {
            ShowWindow(h, 6);
            std::thread::sleep(std::time::Duration::from_millis(300));
            ShowWindow(h, 9);
            std::thread::sleep(std::time::Duration::from_millis(300));
            SetWindowPos(h, 0, 120, 90, 1793, 1256, 0x0040);
        }
    }
}

/// Window/taskbar icon from the shipped mark (assets/own.png).
fn app_icon() -> egui::IconData {
    static PNG: &[u8] = include_bytes!("../../assets/own.png");
    let dec = png::Decoder::new(PNG);
    if let Ok(mut reader) = dec.read_info() {
        let mut buf = vec![0; reader.output_buffer_size()];
        if reader.next_frame(&mut buf).is_ok() {
            let info = reader.info();
            return egui::IconData { rgba: buf, width: info.width, height: info.height };
        }
    }
    egui::IconData { rgba: vec![0; 4], width: 1, height: 1 }
}

fn main() -> eframe::Result<()> {
    // background tasks need a runtime; the app keeps one for its lifetime
    let rt_for_main = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
    let _guard = rt_for_main.enter();
    own::proxy_rotate::spawn_health();
    own::sync_dir::spawn();
    let (cmd_tx, cmd_rx) = tokio::sync::mpsc::unbounded_channel();
    let (evt_tx, evt_rx) = mpsc::channel();
    let running: Arc<Mutex<HashSet<String>>> = Arc::new(Mutex::new(HashSet::new()));

    let tx = cmd_tx.clone();
    let run_flag = running.clone();
    std::thread::spawn(move || worker(cmd_rx, evt_tx, run_flag));

    // Background-friendly launch: do not take focus, optionally start minimized.
    let activate = std::env::var("OWN_ACTIVATE").is_ok();
    let start_min = std::env::var("OWN_MINIMIZED").is_ok();
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([1180.0, 800.0])
        .with_min_inner_size([900.0, 600.0])
        .with_position([120.0, 90.0])
        .with_icon(app_icon())
        .with_visible(false);
    if !activate {
        viewport = viewport.with_active(false);
    }

    let options = eframe::NativeOptions {
        viewport,
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };
    // A minimized window stops the update loop, so the guards inside update() never
    // run. Nudge it from a detached thread instead (winit#2974 show-state).
    std::thread::spawn(|| {
        for _ in 0..6 {
            std::thread::sleep(std::time::Duration::from_millis(500));
            let keep_min = std::env::var("OWN_MINIMIZED").is_ok();
            if let Some(h) = w32::own_window() {
                let small = w32::width_of(h) < 400;
                if !keep_min && (w32::iconic(h) || small) {
                    w32::unminimize(h);
                    std::thread::sleep(std::time::Duration::from_millis(250));
                    w32::repair(h);
                } else if small {
                    w32::resize_only(h);
                }
            }
        }
    });

    eframe::run_native("own", options, Box::new(move |cc| Ok(Box::new(App::new(cc, cmd_tx, evt_rx, running)))))?;
    let _ = tx.send(Cmd::Shutdown);
    Ok(())
}





















