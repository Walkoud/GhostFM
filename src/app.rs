//! Interface graphique GhostFM (eframe / egui).
//!
//! Theme sombre neon inspire du logo (cyan -> violet), cartes arrondies,
//! interrupteurs et boutons animes, egaliseur anime, transition entre
//! l'ecran simple et les options avancees. L'interface ne fait aucun appel
//! bloquant : elle lit un instantane de l'etat partage et envoie des commandes
//! au moteur.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError};
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align2, Color32, FontId, Pos2, Rect, RichText, Stroke, StrokeKind, TextStyle, Vec2,
};

use crate::core::engine::{GameId, LogLevel, Phase};
use crate::core::worker::EngineCommand;
use crate::games::cs2::{gsi_config_text, install_cs2_config};
use crate::i18n::{self, Lang};
use crate::state::{AdapterView, EngineSnapshot, SharedState, StatusLevel};
use crate::update::{self, UpdateInfo};

// ---------------------------------------------------------------------------
// Palette (reprise du logo : fond nuit, cyan electrique, violet, magenta)
// ---------------------------------------------------------------------------
const BG: Color32 = Color32::from_rgb(7, 10, 18);
const TITLE_BAR: Color32 = Color32::from_rgb(9, 13, 24);
const CARD: Color32 = Color32::from_rgb(15, 21, 36);
const CARD_HOVER: Color32 = Color32::from_rgb(20, 28, 48);
const CARD_SOFT: Color32 = Color32::from_rgb(11, 16, 28);
const BORDER: Color32 = Color32::from_rgb(34, 44, 68);
const TEXT: Color32 = Color32::from_rgb(238, 243, 252);
const MUTED: Color32 = Color32::from_rgb(150, 164, 194);
const FAINT: Color32 = Color32::from_rgb(94, 108, 140);
const CYAN: Color32 = Color32::from_rgb(56, 224, 240);
const PURPLE: Color32 = Color32::from_rgb(164, 104, 255);
const MAGENTA: Color32 = Color32::from_rgb(216, 92, 255);
const GREEN: Color32 = Color32::from_rgb(72, 226, 170);
const AMBER: Color32 = Color32::from_rgb(255, 190, 92);
const RED: Color32 = Color32::from_rgb(255, 100, 118);
const VALORANT_RED: Color32 = Color32::from_rgb(255, 70, 86);
const CS2_AMBER: Color32 = Color32::from_rgb(255, 170, 70);

const LOGO_PNG: &[u8] = include_bytes!("../assets/logo-mark.png");
const ICON_PNG: &[u8] = include_bytes!("../assets/icon-64.png");

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mood {
    Idle,
    Paused,
    Playing,
    Off,
}

#[derive(Clone, Copy)]
enum Btn {
    Primary,
    Secondary,
    Success,
    Danger,
}

struct InstallFeedback {
    ok: bool,
    text: String,
}

enum UpdateMsg {
    Checked(Result<Option<UpdateInfo>, String>),
    Downloaded(Result<(), String>),
}

#[derive(Clone, PartialEq, Eq)]
enum UpdateKind {
    Idle,
    Checking,
    UpToDate,
    Available,
    Downloading,
    Restarting,
    Failed(String),
}

/// Etat de l'auto-update (verification GitHub Releases + installation).
struct Updater {
    kind: UpdateKind,
    info: Option<UpdateInfo>,
    rx: Option<Receiver<UpdateMsg>>,
    /// Verification automatique au demarrage.
    auto: bool,
}

impl Updater {
    fn new(auto: bool) -> Self {
        Self {
            kind: UpdateKind::Idle,
            info: None,
            rx: None,
            auto,
        }
    }

    fn busy(&self) -> bool {
        matches!(self.kind, UpdateKind::Checking | UpdateKind::Downloading | UpdateKind::Restarting)
    }
}

pub struct GhostFmApp {
    shared: Arc<SharedState>,
    tx: Sender<EngineCommand>,
    val_enabled: Arc<AtomicBool>,
    cs2_enabled: Arc<AtomicBool>,
    cs2_port: u16,
    copied_at: Option<Instant>,
    install_feedback: Option<InstallFeedback>,
    /// Page « Options avancees » : tests, journal, config CS2.
    show_advanced: bool,
    /// Langue de l'interface (anglais par defaut).
    lang: Lang,
    /// Progression de l'animation d'entree de page (0 -> 1).
    page_anim: f32,
    last_advanced: bool,
    logo: Option<egui::TextureHandle>,
    updater: Updater,
}

impl GhostFmApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        shared: Arc<SharedState>,
        tx: Sender<EngineCommand>,
        val_enabled: Arc<AtomicBool>,
        cs2_enabled: Arc<AtomicBool>,
        cs2_port: u16,
        auto_update_check: bool,
    ) -> Self {
        configure_style(&cc.egui_ctx);
        let logo = load_logo_texture(&cc.egui_ctx);
        // Rafraichissement a la demande uniquement : la GUI se redessine quand
        // l'etat change ou quand l'utilisateur interagit, jamais en continu.
        let ctx = cc.egui_ctx.clone();
        shared.set_notifier(Arc::new(move || ctx.request_repaint()));
        let updater = Updater::new(auto_update_check);
        let mut app = Self {
            shared,
            tx,
            val_enabled,
            cs2_enabled,
            cs2_port,
            copied_at: None,
            install_feedback: None,
            show_advanced: false,
            lang: i18n::current(),
            page_anim: 1.0,
            last_advanced: false,
            logo,
            updater,
        };
        if auto_update_check {
            app.start_update_check(&cc.egui_ctx);
        }
        app
    }

    // -----------------------------------------------------------------------
    // Auto-update (GitHub Releases)
    // -----------------------------------------------------------------------
    fn start_update_check(&mut self, ctx: &egui::Context) {
        if self.updater.busy() {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        self.updater.rx = Some(rx);
        self.updater.kind = UpdateKind::Checking;
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = update::check_for_update();
            let _ = tx.send(UpdateMsg::Checked(result));
            ctx.request_repaint();
        });
    }

    fn start_update_download(&mut self, ctx: &egui::Context, info: UpdateInfo) {
        if self.updater.busy() {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        self.updater.rx = Some(rx);
        self.updater.info = Some(info.clone());
        self.updater.kind = UpdateKind::Downloading;
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = update::download_update(&info)
                .and_then(|path| update::apply_update_and_restart(&path));
            let _ = tx.send(UpdateMsg::Downloaded(result));
            ctx.request_repaint();
        });
    }

    fn poll_updater(&mut self) {
        let Some(rx) = &self.updater.rx else { return };
        loop {
            match rx.try_recv() {
                Ok(UpdateMsg::Checked(Ok(Some(info)))) => {
                    self.updater.info = Some(info);
                    self.updater.kind = UpdateKind::Available;
                    self.updater.rx = None;
                    if let Some(info) = &self.updater.info {
                        let version = info.version.clone();
                        let text = i18n::tr_args("update_log_available", &[("version", &version)]);
                        self.shared.log("Update", LogLevel::Info, text);
                    }
                    break;
                }
                Ok(UpdateMsg::Checked(Ok(None))) => {
                    self.updater.info = None;
                    self.updater.kind = UpdateKind::UpToDate;
                    self.updater.rx = None;
                    break;
                }
                Ok(UpdateMsg::Checked(Err(error))) => {
                    self.updater.kind = UpdateKind::Failed(error);
                    self.updater.rx = None;
                    break;
                }
                Ok(UpdateMsg::Downloaded(Ok(()))) => {
                    self.updater.kind = UpdateKind::Restarting;
                    self.updater.rx = None;
                    break;
                }
                Ok(UpdateMsg::Downloaded(Err(error))) => {
                    self.updater.kind = UpdateKind::Failed(error);
                    self.updater.rx = None;
                    break;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    if self.updater.busy() {
                        self.updater.kind = UpdateKind::Failed("update thread stopped".to_string());
                    }
                    self.updater.rx = None;
                    break;
                }
            }
        }
    }

    /// Carte "Updates" des options avancees.
    fn updates_card(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang;
        let ctx = ui.ctx().clone();
        let version = update::CURRENT_VERSION;
        let kind = self.updater.kind.clone();
        let has_update = self.updater.info.is_some();
        let mut check_clicked = false;
        let mut update_clicked = false;
        let mut release_link = false;
        card_frame(CYAN, 0.30).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 6.0;
            ui.horizontal(|ui| {
                ui.label(RichText::new(i18n::t(lang, "update_title")).size(17.0).strong().color(TEXT));
                ui.label(
                    RichText::new(i18n::tr_args("update_version", &[("version", &format!("v{version}"))]))
                        .size(12.0)
                        .color(FAINT),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let mut auto = self.updater.auto;
                    if ghost_toggle(ui, "auto_update_toggle", &mut auto, CYAN) {
                        self.updater.auto = auto;
                        let _ = self.tx.send(EngineCommand::SetAutoUpdate(auto));
                        if auto {
                            check_clicked = true;
                        }
                    }
                    ui.add_space(2.0);
                    ui.label(RichText::new(i18n::t(lang, "update_auto")).size(12.5).color(MUTED));
                });
            });
            let (status_text, status_color) = match &kind {
                UpdateKind::Idle => (String::new(), FAINT),
                UpdateKind::Checking => (i18n::t(lang, "update_checking").to_string(), CYAN),
                UpdateKind::UpToDate => (i18n::t(lang, "update_uptodate").to_string(), GREEN),
                UpdateKind::Available => (
                    i18n::tr_args(
                        "update_available",
                        &[("version", &self.updater.info.as_ref().map(|i| i.version.clone()).unwrap_or_default())],
                    ),
                    AMBER,
                ),
                UpdateKind::Downloading => (i18n::t(lang, "update_downloading").to_string(), CYAN),
                UpdateKind::Restarting => (i18n::t(lang, "update_restarting").to_string(), GREEN),
                UpdateKind::Failed(error) => (i18n::tr_args("update_failed", &[("error", error)]), RED),
            };
            if !status_text.is_empty() {
                ui.label(RichText::new(status_text).size(13.0).color(status_color));
            }
            ui.add_space(2.0);
            ui.horizontal_wrapped(|ui| {
                let can_check = !self.updater.busy();
                if ghost_button(ui, i18n::t(lang, "update_check"), Btn::Secondary, can_check).clicked() {
                    check_clicked = true;
                }
                let can_update = !self.updater.busy() && has_update;
                if ghost_button(ui, i18n::t(lang, "update_now"), Btn::Primary, can_update).clicked() {
                    update_clicked = true;
                }
                if has_update
                    && ui
                        .link(RichText::new(i18n::t(lang, "update_release_page")).size(12.5).color(CYAN))
                        .clicked()
                {
                    release_link = true;
                }
            });
        });
        if release_link {
            if let Some(info) = &self.updater.info {
                ctx.open_url(egui::OpenUrl::new_tab(&info.html_url));
            } else {
                ctx.open_url(egui::OpenUrl::new_tab(crate::state::REPO_URL));
            }
        }
        if check_clicked {
            self.start_update_check(&ctx);
        }
        if update_clicked {
            if let Some(info) = self.updater.info.clone() {
                self.start_update_download(&ctx, info);
            }
        }
    }

    /// Petit bouton de mise a jour dans la rangee du bas de l'ecran simple.
    fn update_button(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let lang = self.lang;
        let kind = self.updater.kind.clone();
        let version = self
            .updater
            .info
            .as_ref()
            .map(|i| i.version.clone())
            .unwrap_or_default();
        match kind {
            UpdateKind::Available => {
                let label = i18n::tr_args("update_available", &[("version", &version)]);
                if ghost_button(ui, &label, Btn::Success, true).clicked() {
                    if let Some(info) = self.updater.info.clone() {
                        self.start_update_download(ctx, info);
                    }
                }
            }
            UpdateKind::Downloading => {
                ui.label(
                    RichText::new(i18n::t(lang, "update_downloading"))
                        .size(12.5)
                        .color(CYAN),
                );
            }
            UpdateKind::Restarting => {
                ui.label(
                    RichText::new(i18n::t(lang, "update_restarting"))
                        .size(12.5)
                        .color(GREEN),
                );
            }
            _ => {}
        }
    }

    fn apply_atomics(&self, master: bool, valorant: bool, cs2: bool) {
        self.val_enabled.store(master && valorant, Ordering::Relaxed);
        self.cs2_enabled.store(master && cs2, Ordering::Relaxed);
    }

    /// Selecteur de langue : traduction immediate et sauvegarde dans settings.json.
    fn language_combo(&mut self, ui: &mut egui::Ui) {
        let mut selected = self.lang;
        egui::ComboBox::from_id_salt("language_combo")
            .selected_text(RichText::new(selected.native_name()).color(TEXT))
            .width(132.0)
            .show_ui(ui, |ui| {
                for lang in Lang::ALL {
                    ui.selectable_value(&mut selected, lang, lang.native_name());
                }
            });
        if selected != self.lang {
            self.lang = selected;
            i18n::set_lang(selected);
            let _ = self.tx.send(EngineCommand::SetLanguage(selected));
        }
    }

    fn language_selector(&mut self, ui: &mut egui::Ui) {
        // Le parent est en layout droite->gauche : on ajoute d'abord le combo
        // (placé a droite) puis le libelle (a sa gauche) pour lire
        // « Language  [English v] » et non l'inverse.
        let lang = self.lang;
        self.language_combo(ui);
        ui.add_space(4.0);
        ui.label(RichText::new(i18n::t(lang, "language")).size(12.5).color(MUTED));
    }

    // -----------------------------------------------------------------------
    // Barre de titre maison (fenetre sans decoration Windows)
    // -----------------------------------------------------------------------
    fn title_bar(&mut self, ui: &mut egui::Ui) {
        let height = 40.0;
        let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), egui::Sense::hover());
        let drag = ui.interact(rect, ui.scope_id().with("titlebar_drag"), egui::Sense::click_and_drag());
        let ctx = ui.ctx().clone();
        let maximized = ctx.input(|i| i.viewport().maximized).unwrap_or(false);
        if drag.double_clicked() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
        } else if drag.drag_started_by(egui::PointerButton::Primary) {
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }

        {
            let p = ui.painter();
            p.rect_filled(rect, 0.0, TITLE_BAR);
            // Filet degrade cyan -> violet en bas de la barre.
            let line = Rect::from_min_size(
                Pos2::new(rect.left(), rect.bottom() - 1.5),
                Vec2::new(rect.width(), 1.5),
            );
            gradient_bar(p, line, with_alpha(CYAN, 0.55), with_alpha(PURPLE, 0.60));
            if let Some(logo) = &self.logo {
                let size = 22.0;
                let img = Rect::from_min_size(
                    Pos2::new(rect.left() + 14.0, rect.center().y - size / 2.0),
                    Vec2::splat(size),
                );
                p.image(
                    logo.id(),
                    img,
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
            let x = rect.left() + 44.0;
            p.text(
                Pos2::new(x, rect.center().y - 0.5),
                Align2::LEFT_CENTER,
                "Ghost",
                FontId::proportional(14.5),
                Color32::from_rgb(216, 226, 246),
            );
            let fm = Rect::from_min_size(Pos2::new(x + 42.0, rect.center().y - 8.0), Vec2::new(24.0, 16.0));
            p.rect_filled(fm, 5.0, Color32::from_rgb(139, 72, 235));
            p.text(
                fm.center(),
                Align2::CENTER_CENTER,
                "FM",
                FontId::proportional(9.5),
                Color32::WHITE,
            );
        }

        // Boutons reduire / agrandir / fermer, peints main.
        let bw = 42.0;
        let bh = 28.0;
        let gap = 4.0;
        let y = rect.center().y;
        let right = rect.right() - 8.0;
        let close_rect = Rect::from_min_size(Pos2::new(right - bw, y - bh / 2.0), Vec2::new(bw, bh));
        let max_rect = Rect::from_min_size(Pos2::new(right - 2.0 * bw - gap, y - bh / 2.0), Vec2::new(bw, bh));
        let min_rect = Rect::from_min_size(Pos2::new(right - 3.0 * bw - 2.0 * gap, y - bh / 2.0), Vec2::new(bw, bh));

        let close = win_button(ui, close_rect, WinBtn::Close, true, maximized);
        let maximize = win_button(ui, max_rect, WinBtn::Maximize, false, maximized);
        let minimize = win_button(ui, min_rect, WinBtn::Minimize, false, maximized);
        if close {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else if maximize {
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
        } else if minimize {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        }
    }

    // -----------------------------------------------------------------------
    // Header
    // -----------------------------------------------------------------------
    fn header(&mut self, ui: &mut egui::Ui, snap: &crate::state::UiSnapshot) {
        let lang = self.lang;
        ui.horizontal(|ui| {
            if let Some(logo) = &self.logo {
                ui.add(
                    egui::Image::new(logo)
                        .fit_to_exact_size(Vec2::new(60.0, 60.0))
                        .corner_radius(egui::CornerRadius::same(16)),
                );
            }
            ui.add_space(6.0);
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Ghost").size(33.0).strong().color(TEXT));
                    badge_fm(ui);
                });
                ui.label(RichText::new(i18n::t(lang, "subtitle")).size(13.5).color(MUTED));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let mut master = snap.engine.master_enabled;
                if ghost_toggle(ui, "master_toggle", &mut master, CYAN) {
                    let _ = self.tx.send(EngineCommand::SetMasterEnabled(master));
                    self.apply_atomics(master, snap.engine.valorant_enabled, snap.engine.cs2_enabled);
                }
                ui.add_space(2.0);
                ui.label(
                    RichText::new(i18n::t(lang, "automation"))
                        .size(14.5)
                        .strong()
                        .color(if snap.engine.master_enabled { TEXT } else { MUTED }),
                );
                ui.add_space(10.0);
                ui.label(
                    RichText::new(if snap.engine.master_enabled {
                        i18n::t(lang, "state_active")
                    } else {
                        i18n::t(lang, "state_paused")
                    })
                    .size(12.0)
                    .color(if snap.engine.master_enabled { GREEN } else { AMBER }),
                );
            });
        });
    }

    // -----------------------------------------------------------------------
    // Ecran principal (simple)
    // -----------------------------------------------------------------------
    fn simple_page(&mut self, ui: &mut egui::Ui, snap: &crate::state::UiSnapshot) {
        let lang = self.lang;
        self.status_card(ui, snap, false);
        ui.add_space(18.0);

        section_title(ui, i18n::t(lang, "games"), CYAN);
        ui.add_space(4.0);
        ui.columns(2, |cols| {
            let (left, right) = cols.split_at_mut(1);
            self.valorant_card(&mut left[0], snap, false);
            self.cs2_card(&mut right[0], snap, false);
        });
        ui.add_space(22.0);

        ui.horizontal(|ui| {
            if ghost_button(ui, i18n::t(lang, "advanced_button"), Btn::Primary, true).clicked() {
                self.show_advanced = true;
            }
            ui.add_space(4.0);
            let github = ghost_button(ui, i18n::t(lang, "github_button"), Btn::Secondary, true)
                .on_hover_text(i18n::t(lang, "github_tip"));
            if github.clicked() {
                ui.ctx()
                    .open_url(egui::OpenUrl::new_tab(crate::state::REPO_URL));
            }
            let ctx = ui.ctx().clone();
            ui.add_space(4.0);
            self.update_button(ui, &ctx);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                self.language_selector(ui);
            });
        });
        ui.add_space(14.0);
        ui.label(RichText::new(i18n::t(lang, "humor_footer")).size(11.5).color(FAINT));
    }

    // -----------------------------------------------------------------------
    // Options avancees
    // -----------------------------------------------------------------------
    fn advanced_page(&mut self, ui: &mut egui::Ui, snap: &crate::state::UiSnapshot) {
        let lang = self.lang;
        ui.horizontal(|ui| {
            if ghost_button(ui, i18n::t(lang, "back"), Btn::Secondary, true).clicked() {
                self.show_advanced = false;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                self.language_selector(ui);
            });
        });
        ui.add_space(10.0);
        self.status_card(ui, snap, true);
        ui.add_space(12.0);

        section_title(ui, i18n::t(lang, "games"), PURPLE);
        ui.add_space(4.0);
        ui.columns(2, |cols| {
            let (left, right) = cols.split_at_mut(1);
            self.valorant_card(&mut left[0], snap, true);
            self.cs2_card(&mut right[0], snap, true);
        });
        ui.add_space(12.0);

        self.test_card(ui, snap);
        ui.add_space(12.0);
        self.updates_card(ui);
        ui.add_space(12.0);
        self.log_card(ui, snap);
        ui.add_space(8.0);
        ui.label(
            RichText::new(i18n::tr_args(
                "log_footer",
                &[("path", &crate::state::log_path().display().to_string())],
            ))
            .size(11.0)
            .color(FAINT),
        );
        let link = ui.link(
            RichText::new(format!(
                "github.com/Walkoud/GhostFM  ·  GhostFM v{}",
                update::CURRENT_VERSION
            ))
            .size(11.5)
            .color(CYAN),
        );
        if link.clicked() {
            ui.ctx()
                .open_url(egui::OpenUrl::new_tab(crate::state::REPO_URL));
        }
    }

    // -----------------------------------------------------------------------
    // Carte d'etat principale
    // -----------------------------------------------------------------------
    fn status_card(&mut self, ui: &mut egui::Ui, snap: &crate::state::UiSnapshot, show_action: bool) {
        let lang = self.lang;
        let (accent, headline, detail, mood) = status_summary(&snap.engine, lang);
        let card = egui::Frame::new()
            .fill(CARD)
            .corner_radius(egui::CornerRadius::same(18))
            .inner_margin(egui::Margin::symmetric(20, 12));
        let out = card.show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                pulse_dot(ui, accent);
                ui.add_space(6.0);
                ui.label(RichText::new(&headline).size(26.0).strong().color(TEXT));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    equalizer(ui, mood);
                });
            });
            ui.add_space(3.0);
            ui.label(RichText::new(&detail).size(14.5).color(MUTED));
            if !snap.engine.paused_labels.is_empty() {
                ui.add_space(5.0);
                ui.label(
                    RichText::new(snap.engine.paused_labels.join(", "))
                        .size(13.0)
                        .color(accent),
                );
            }
            if show_action && !snap.engine.last_action.is_empty() {
                ui.add_space(5.0);
                ui.label(
                    RichText::new(i18n::tr_args("last_action", &[("text", &snap.engine.last_action)]))
                        .size(12.0)
                        .color(FAINT),
                );
            }
        });
        let rect = out.response.rect;
        let p = ui.painter();
        // Fine ligne degradee cyan -> violet en haut de la carte.
        let bar = Rect::from_min_max(
            Pos2::new(rect.left() + 20.0, rect.top()),
            Pos2::new(rect.right() - 20.0, rect.top() + 2.5),
        );
        gradient_bar(p, bar, CYAN, MAGENTA);
        p.rect_stroke(
            rect,
            egui::CornerRadius::same(18),
            Stroke::new(1.0, with_alpha(accent, 0.45)),
            StrokeKind::Inside,
        );
    }

    // -----------------------------------------------------------------------
    // Cartes de jeu
    // -----------------------------------------------------------------------
    fn valorant_card(&mut self, ui: &mut egui::Ui, snap: &crate::state::UiSnapshot, detailed: bool) {
        let lang = self.lang;
        let mut enabled = snap.engine.valorant_enabled;
        let note = if detailed { Some(i18n::t(lang, "valorant_note")) } else { None };
        let (toggled, _) = game_card(
            ui,
            "val_card",
            "Valorant",
            VALORANT_RED,
            &mut enabled,
            i18n::t(lang, "enabled"),
            &snap.valorant,
            note,
            None::<fn(&mut egui::Ui)>,
        );
        if toggled {
            let _ = self.tx.send(EngineCommand::SetGameEnabled(GameId::Valorant, enabled));
            self.apply_atomics(snap.engine.master_enabled, enabled, snap.engine.cs2_enabled);
        }
    }

    fn cs2_card(&mut self, ui: &mut egui::Ui, snap: &crate::state::UiSnapshot, detailed: bool) {
        let lang = self.lang;
        let mut enabled = snap.engine.cs2_enabled;
        let port = self.cs2_port;
        let note_text = i18n::tr_args("cs2_note", &[("port", &port.to_string())]);
        let note = if detailed { Some(note_text.as_str()) } else { None };
        let state = snap.cs2.clone();
        let shared = Arc::clone(&self.shared);
        let copied_at = &mut self.copied_at;
        let install_feedback = &mut self.install_feedback;
        let (toggled, _) = game_card(
            ui,
            "cs2_card",
            "Counter-Strike 2",
            CS2_AMBER,
            &mut enabled,
            i18n::t(lang, "enabled"),
            &state,
            note,
            if detailed {
                Some(move |ui: &mut egui::Ui| {
                    cs2_advanced_controls(ui, lang, port, &shared, copied_at, install_feedback);
                })
            } else {
                None
            },
        );
        if toggled {
            let _ = self.tx.send(EngineCommand::SetGameEnabled(GameId::Cs2, enabled));
            self.apply_atomics(snap.engine.master_enabled, snap.engine.valorant_enabled, enabled);
        }
    }

    // -----------------------------------------------------------------------
    // Carte de test
    // -----------------------------------------------------------------------
    fn test_card(&mut self, ui: &mut egui::Ui, snap: &crate::state::UiSnapshot) {
        let lang = self.lang;
        card_frame(PURPLE, 0.35).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 7.0;
            ui.horizontal(|ui| {
                ui.label(RichText::new(i18n::t(lang, "test_title")).size(17.0).strong().color(TEXT));
                ui.label(RichText::new(i18n::t(lang, "test_sub")).size(12.0).color(FAINT));
            });
            ui.label(RichText::new(i18n::t(lang, "test_hint")).size(13.0).color(MUTED));
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                if ghost_button(ui, i18n::t(lang, "test_round"), Btn::Primary, true).clicked() {
                    let _ = self.tx.send(EngineCommand::SimulateRoundStart);
                }
                let dead_enabled =
                    snap.engine.active_game == Some(GameId::Test) && snap.engine.phase == Phase::InRound;
                if ghost_button(ui, i18n::t(lang, "test_death"), Btn::Success, dead_enabled).clicked() {
                    let _ = self.tx.send(EngineCommand::SimulateDeath);
                }
                if ghost_button(ui, i18n::t(lang, "test_resume"), Btn::Secondary, true).clicked() {
                    let _ = self.tx.send(EngineCommand::ForceResume);
                }
            });
        });
    }

    // -----------------------------------------------------------------------
    // Journal
    // -----------------------------------------------------------------------
    fn log_card(&mut self, ui: &mut egui::Ui, snap: &crate::state::UiSnapshot) {
        let lang = self.lang;
        card_frame(CYAN, 0.30).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new(i18n::t(lang, "log_title")).size(17.0).strong().color(TEXT));
            ui.add_space(2.0);
            egui::ScrollArea::vertical()
                .id_salt("journal_scroll")
                .max_height(84.0)
                .auto_shrink([false, false])
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    if snap.logs.is_empty() {
                        ui.label(RichText::new(i18n::t(lang, "log_empty")).size(12.5).color(FAINT));
                    }
                    for entry in snap.logs.iter().rev().take(80).collect::<Vec<_>>().into_iter().rev() {
                        let color = log_color(entry.level);
                        ui.label(
                            RichText::new(format!("{}  {:<9}  {}", entry.time, entry.source, entry.text))
                                .monospace()
                                .size(11.5)
                                .color(color),
                        );
                    }
                });
        });
    }
}

/// Boutons d'installation / copie de la config CS2, affiches dans les options
/// avancees de la carte Counter-Strike 2.
fn cs2_advanced_controls(
    ui: &mut egui::Ui,
    lang: Lang,
    port: u16,
    shared: &SharedState,
    copied_at: &mut Option<Instant>,
    install_feedback: &mut Option<InstallFeedback>,
) {
    ui.horizontal_wrapped(|ui| {
        if ghost_button(ui, i18n::t(lang, "cs2_install"), Btn::Danger, true).clicked() {
            match install_cs2_config(port) {
                Ok(path) => {
                    let text = format!("{} {}", i18n::t(lang, "cs2_copied_installed_prefix"), path.display());
                    shared.log("CS2", LogLevel::Action, text.clone());
                    *install_feedback = Some(InstallFeedback { ok: true, text });
                }
                Err(error) => {
                    let error = i18n::localize_log(&error);
                    shared.log("CS2", LogLevel::Error, error.clone());
                    *install_feedback = Some(InstallFeedback { ok: false, text: error });
                }
            }
        }
        if ghost_button(ui, i18n::t(lang, "cs2_copy"), Btn::Secondary, true).clicked() {
            ui.ctx().copy_text(gsi_config_text(port));
            *copied_at = Some(Instant::now());
        }
    });
    if copied_at.is_some_and(|t| t.elapsed() < Duration::from_secs(3)) {
        ui.label(RichText::new(i18n::t(lang, "cs2_copied")).size(12.0).color(GREEN));
    }
    if let Some(feedback) = install_feedback {
        let color = if feedback.ok { GREEN } else { RED };
        ui.label(RichText::new(&feedback.text).size(12.0).color(color));
        if feedback.ok {
            ui.label(RichText::new(i18n::t(lang, "cs2_restart_hint")).size(12.0).color(MUTED));
        }
    }
}

// ---------------------------------------------------------------------------
// eframe::App
// ---------------------------------------------------------------------------
impl eframe::App for GhostFmApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.poll_updater();
        if matches!(self.updater.kind, UpdateKind::Restarting) {
            // Le nouvel exe tourne deja en mode --apply-update : on ferme
            // proprement (le moteur relance la musique), il prendra notre place.
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
        let snap = self.shared.snapshot();
        let dt = ui.input(|i| i.stable_dt).clamp(0.0, 0.1);
        if self.last_advanced != self.show_advanced {
            self.last_advanced = self.show_advanced;
            self.page_anim = 0.0;
            // L'ecran simple tient sans defilement ; les options avancees
            // (tests, mises a jour, journal) ont besoin de plus de hauteur.
            let width = ui.ctx().content_rect().width().max(780.0);
            let height = if self.show_advanced { 1024.0 } else { 568.0 };
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::InnerSize(Vec2::new(width, height)));
        }
        if self.page_anim < 1.0 {
            // Transition de page : quelques images seulement (~0.25 s), puis plus rien.
            self.page_anim = (self.page_anim + dt * 5.0).min(1.0);
            ui.ctx().request_repaint();
        }
        let alpha = ease_out(self.page_anim);

        let full = ui.max_rect();
        let painter = ui.painter().clone();
        painter.rect_filled(full, 0.0, BG);
        paint_glow(&painter, full);

        self.title_bar(ui);

        egui::Frame::new()
            .inner_margin(egui::Margin { left: 20, right: 20, top: 8, bottom: 14 })
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("page_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        self.header(ui, &snap);
                        ui.add_space(14.0);
                        ui.scope(|ui| {
                            ui.set_opacity(alpha);
                            if alpha < 0.999 {
                                ui.add_space((1.0 - alpha) * 14.0);
                            }
                            if self.show_advanced {
                                self.advanced_page(ui, &snap);
                            } else {
                                self.simple_page(ui, &snap);
                            }
                        });
                    });
            });
        // Aucun rafraichissement permanent ici : pas de boucle d'animation,
        // donc aucun rendu GPU quand la fenetre ne change pas.
    }

    fn on_exit(&mut self) {
        let _ = self.tx.send(EngineCommand::Shutdown);
    }
}

// ---------------------------------------------------------------------------
// Style global
// ---------------------------------------------------------------------------
fn configure_style(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = BG;
    visuals.window_fill = CARD;
    visuals.extreme_bg_color = Color32::from_rgb(8, 11, 20);
    visuals.faint_bg_color = CARD_SOFT;
    visuals.override_text_color = Some(TEXT);
    visuals.hyperlink_color = CYAN;
    visuals.window_corner_radius = egui::CornerRadius::same(12);
    visuals.widgets.noninteractive.bg_fill = CARD;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, MUTED);
    visuals.widgets.noninteractive.corner_radius = egui::CornerRadius::same(8);
    visuals.widgets.inactive.bg_fill = Color32::from_rgb(24, 31, 50);
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT);
    visuals.widgets.inactive.corner_radius = egui::CornerRadius::same(8);
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(32, 41, 66);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, CYAN);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.5, TEXT);
    visuals.widgets.hovered.corner_radius = egui::CornerRadius::same(8);
    visuals.widgets.active.bg_fill = Color32::from_rgb(42, 52, 84);
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, CYAN);
    visuals.widgets.active.fg_stroke = Stroke::new(1.5, Color32::WHITE);
    visuals.widgets.active.corner_radius = egui::CornerRadius::same(8);
    visuals.selection.bg_fill = Color32::from_rgb(108, 70, 220);
    visuals.selection.stroke = Stroke::new(1.0, Color32::WHITE);
    ctx.set_theme(egui::Theme::Dark);
    ctx.set_visuals(visuals);
    ctx.style_mut_of(egui::Theme::Dark, |style| {
        style.spacing.item_spacing = egui::vec2(8.0, 8.0);
        style.spacing.button_padding = egui::vec2(14.0, 8.0);
        style.text_styles.insert(TextStyle::Body, FontId::proportional(14.5));
        style.text_styles.insert(TextStyle::Button, FontId::proportional(14.0));
        style.text_styles.insert(TextStyle::Small, FontId::proportional(12.5));
        style.text_styles.insert(TextStyle::Monospace, FontId::monospace(12.0));
    });
}

// ---------------------------------------------------------------------------
// Petits widgets maison (peints a la main)
// ---------------------------------------------------------------------------
#[derive(Clone, Copy)]
enum WinBtn {
    Minimize,
    Maximize,
    Close,
}

/// Bouton de barre de titre (reduire / agrandir-restaurer / fermer).
/// Retourne true quand il est clique.
fn win_button(ui: &mut egui::Ui, rect: Rect, kind: WinBtn, danger: bool, maximized: bool) -> bool {
    let id = ui.scope_id().with(("winbtn", rect.left() as i32, rect.top() as i32));
    let resp = ui.interact(rect, id, egui::Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let hov = ui.ctx().animate_bool_with_time(id.with("hov"), resp.hovered(), 0.12);
    let p = ui.painter();
    let fill = if danger {
        Color32::from_rgb(34, 41, 62).lerp_to_gamma(Color32::from_rgb(226, 68, 86), hov)
    } else {
        with_alpha(Color32::from_rgb(34, 45, 74), hov)
    };
    p.rect_filled(rect, 7.0, fill);
    let fg = MUTED.lerp_to_gamma(Color32::WHITE, hov);
    let c = rect.center();
    let stroke = Stroke::new(1.5, fg);
    match kind {
        WinBtn::Minimize => {
            p.line_segment([Pos2::new(c.x - 5.0, c.y), Pos2::new(c.x + 5.0, c.y)], stroke);
        }
        WinBtn::Maximize => {
            if maximized {
                // Restaurer : deux carres superposes.
                let back = Rect::from_min_max(Pos2::new(c.x - 5.0, c.y - 2.5), Pos2::new(c.x + 2.0, c.y + 5.0));
                p.rect_stroke(back, 1.0, stroke, StrokeKind::Inside);
                let front = Rect::from_min_max(Pos2::new(c.x - 2.0, c.y - 5.0), Pos2::new(c.x + 5.0, c.y + 2.0));
                p.rect_stroke(front, 1.0, stroke, StrokeKind::Inside);
            } else {
                let r = Rect::from_center_size(c, Vec2::splat(10.0));
                p.rect_stroke(r, 1.0, stroke, StrokeKind::Inside);
            }
        }
        WinBtn::Close => {
            p.line_segment([Pos2::new(c.x - 5.0, c.y - 5.0), Pos2::new(c.x + 5.0, c.y + 5.0)], stroke);
            p.line_segment([Pos2::new(c.x - 5.0, c.y + 5.0), Pos2::new(c.x + 5.0, c.y - 5.0)], stroke);
        }
    }
    resp.clicked()
}
fn with_alpha(color: Color32, alpha: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), (alpha.clamp(0.0, 1.0) * 255.0) as u8)
}

fn ease_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

/// Halo radial lisse (degrade par sommets, aucun cercle visible).
fn radial_glow(p: &egui::Painter, center: Pos2, radius: f32, color: Color32, alpha: f32) {
    const SEGMENTS: usize = 40;
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(center, with_alpha(color, alpha));
    let mid = radius * 0.45;
    for i in 0..SEGMENTS {
        let a = std::f32::consts::TAU * i as f32 / SEGMENTS as f32;
        let (s, c) = a.sin_cos();
        mesh.colored_vertex(Pos2::new(center.x + c * mid, center.y + s * mid), with_alpha(color, alpha * 0.42));
        mesh.colored_vertex(Pos2::new(center.x + c * radius, center.y + s * radius), with_alpha(color, 0.0));
    }
    for i in 0..SEGMENTS {
        let n = (i + 1) % SEGMENTS;
        let m0 = 1 + i * 2;
        let e0 = m0 + 1;
        let m1 = 1 + n * 2;
        let e1 = m1 + 1;
        mesh.add_triangle(0, m0 as u32, m1 as u32);
        mesh.add_triangle(m0 as u32, e0 as u32, e1 as u32);
        mesh.add_triangle(m0 as u32, e1 as u32, m1 as u32);
    }
    p.add(egui::Shape::mesh(mesh));
}

/// Fond fixe (aucune animation) : deux halos doux cyan et violet.
fn paint_glow(p: &egui::Painter, rect: Rect) {
    let c1 = Pos2::new(rect.left() + 130.0, rect.top() + 40.0);
    radial_glow(p, c1, 520.0, CYAN, 0.16);
    let c2 = Pos2::new(rect.right() - 60.0, rect.top() + 450.0);
    radial_glow(p, c2, 500.0, PURPLE, 0.18);
    let c3 = Pos2::new(rect.center().x, rect.bottom() + 40.0);
    radial_glow(p, c3, 420.0, MAGENTA, 0.10);
}

fn gradient_bar(p: &egui::Painter, rect: Rect, left: Color32, right: Color32) {
    let steps = 28;
    let w = rect.width() / steps as f32;
    for i in 0..steps {
        let t = i as f32 / (steps - 1) as f32;
        let c = left.lerp_to_gamma(right, t);
        let r = Rect::from_min_size(
            Pos2::new(rect.left() + i as f32 * w, rect.top()),
            Vec2::new(w + 0.6, rect.height()),
        );
        p.rect_filled(r, 1.0, c);
    }
}

/// Badge « FM » violet, comme dans le logo.
fn badge_fm(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(44.0, 25.0), egui::Sense::hover());
    let r = rect.translate(Vec2::new(0.0, 4.0));
    let p = ui.painter();
    p.rect_filled(r, 7.0, Color32::from_rgb(139, 72, 235));
    p.rect_stroke(
        r,
        7.0,
        Stroke::new(1.0, Color32::from_rgb(196, 140, 255)),
        StrokeKind::Inside,
    );
    p.text(
        r.center(),
        Align2::CENTER_CENTER,
        "FM",
        FontId::proportional(15.0),
        Color32::WHITE,
    );
}

/// Interrupteur pilule anime. Retourne true quand l'utilisateur clique.
fn ghost_toggle(ui: &mut egui::Ui, id_salt: &str, value: &mut bool, accent: Color32) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(46.0, 24.0), egui::Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let mut clicked = false;
    if resp.clicked() {
        *value = !*value;
        clicked = true;
    }
    let t = ui
        .ctx()
        .animate_bool_with_time(resp.id.with(("toggle", id_salt)), *value, 0.16);
    let p = ui.painter();
    let track_off = Color32::from_rgb(26, 33, 54);
    let track_on = Color32::from_rgb(70, 52, 150).lerp_to_gamma(accent, 0.35);
    p.rect_filled(rect, 12.0, track_off.lerp_to_gamma(track_on, t));
    p.rect_stroke(
        rect,
        12.0,
        Stroke::new(1.0, BORDER.lerp_to_gamma(accent, t)),
        StrokeKind::Inside,
    );
    let cx_off = rect.left() + 12.0;
    let cx_on = rect.right() - 12.0;
    let cx = cx_off + (cx_on - cx_off) * t;
    let cy = rect.center().y;
    if t > 0.05 {
        p.circle_filled(Pos2::new(cx, cy), 12.5, with_alpha(accent, 0.30 * t));
    }
    let knob = Color32::from_rgb(120, 132, 160).lerp_to_gamma(Color32::WHITE, t);
    p.circle_filled(Pos2::new(cx, cy), 8.5, knob);
    clicked
}

/// Bouton arrondi avec halo anime au survol.
fn ghost_button(ui: &mut egui::Ui, text: &str, style: Btn, enabled: bool) -> egui::Response {
    let (fill, fg, border) = match style {
        Btn::Primary => (Color32::from_rgb(118, 72, 238), Color32::WHITE, Color32::from_rgb(90, 208, 240)),
        Btn::Secondary => (Color32::from_rgb(24, 31, 50), TEXT, BORDER),
        Btn::Success => (Color32::from_rgb(34, 168, 130), Color32::from_rgb(6, 26, 20), Color32::from_rgb(90, 232, 190)),
        Btn::Danger => (Color32::from_rgb(196, 56, 84), Color32::WHITE, Color32::from_rgb(255, 132, 152)),
    };
    let btn = egui::Button::new(RichText::new(text).strong().size(14.0).color(fg))
        .fill(if enabled { fill } else { Color32::from_rgb(22, 27, 42) })
        .stroke(Stroke::new(1.0, if enabled { border } else { BORDER }))
        .corner_radius(egui::CornerRadius::same(10))
        .min_size(Vec2::new(0.0, 36.0));
    let resp = ui.add_enabled(enabled, btn);
    let hov = ui
        .ctx()
        .animate_bool_with_time(resp.id.with("hover"), resp.hovered() && enabled, 0.15);
    if hov > 0.01 {
        let glow = match style {
            Btn::Primary => CYAN,
            Btn::Secondary => PURPLE,
            Btn::Success => GREEN,
            Btn::Danger => RED,
        };
        let p = ui.painter();
        p.rect_stroke(
            resp.rect.expand(1.0 + 2.0 * hov),
            egui::CornerRadius::same(11),
            Stroke::new(1.5, with_alpha(glow, 0.70 * hov)),
            StrokeKind::Outside,
        );
        if matches!(style, Btn::Primary) {
            // Reflet cyan -> transparent sur la moitie gauche du bouton.
            let rect = resp.rect.shrink(1.5);
            let steps = 18;
            let w = rect.width() / steps as f32;
            for i in 0..steps {
                let t = i as f32 / (steps - 1) as f32;
                let a = 0.20 * (1.0 - t) * hov;
                p.rect_filled(
                    Rect::from_min_size(
                        Pos2::new(rect.left() + i as f32 * w, rect.top()),
                        Vec2::new(w + 0.5, rect.height()),
                    ),
                    2.0,
                    with_alpha(CYAN, a),
                );
            }
        }
    }
    resp
}

/// Point d'etat avec un halo doux (statique : aucun rendu continu).
fn pulse_dot(ui: &mut egui::Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(28.0, 28.0), egui::Sense::hover());
    let c = rect.center();
    let p = ui.painter();
    for (radius, alpha) in [(15.0, 0.10), (11.5, 0.20), (9.2, 0.35)] {
        p.circle_filled(c, radius, with_alpha(color, alpha));
    }
    p.circle_filled(c, 6.5, color);
}

/// Petites barres facon egaliseur, hauteurs fixes selon l'etat.
fn equalizer(ui: &mut egui::Ui, mood: Mood) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(78.0, 36.0), egui::Sense::hover());
    let p = ui.painter();
    let bars = 6usize;
    let bw = 5.0;
    let gap = 5.5;
    let total = bars as f32 * bw + (bars - 1) as f32 * gap;
    let x0 = rect.center().x - total / 2.0;
    let mid = rect.center().y;
    const PLAYING: [f32; 6] = [17.0, 25.0, 13.0, 23.0, 16.0, 21.0];
    const IDLE: [f32; 6] = [5.0, 9.0, 6.0, 8.0, 5.0, 7.0];
    for i in 0..bars {
        let fi = i as f32;
        let h = match mood {
            Mood::Playing => PLAYING[i],
            Mood::Idle => IDLE[i],
            Mood::Paused => 3.0,
            Mood::Off => 2.0,
        };
        let x = x0 + fi * (bw + gap);
        let color = CYAN
            .lerp_to_gamma(PURPLE, fi / (bars - 1) as f32)
            .lerp_to_gamma(MAGENTA, (fi / (bars - 1) as f32).powi(2) * 0.6);
        let color = if matches!(mood, Mood::Paused | Mood::Off) {
            with_alpha(color, 0.35)
        } else {
            color
        };
        let r = Rect::from_center_size(Pos2::new(x + bw / 2.0, mid), Vec2::new(bw, h));
        p.rect_filled(r, 2.5, color);
    }
}

/// Carte de jeu : titre, interrupteur anime, etat, note eventuelle.
#[allow(clippy::too_many_arguments)]
fn game_card<F: FnOnce(&mut egui::Ui)>(
    ui: &mut egui::Ui,
    id_salt: &str,
    title: &str,
    accent: Color32,
    enabled: &mut bool,
    enabled_label: &str,
    view: &AdapterView,
    note: Option<&str>,
    extra: Option<F>,
) -> (bool, egui::Response) {
    let mut changed = false;
    let frame = egui::Frame::new()
        .fill(CARD)
        .corner_radius(egui::CornerRadius::same(16))
        .inner_margin(egui::Margin::symmetric(16, 11));
    let out = frame.show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 5.0;
        ui.horizontal(|ui| {
            ui.label(RichText::new(title).size(18.0).strong().color(TEXT));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ghost_toggle(ui, id_salt, enabled, accent) {
                    changed = true;
                }
                ui.add_space(2.0);
                ui.label(
                    RichText::new(enabled_label)
                        .size(12.0)
                        .color(if *enabled { MUTED } else { FAINT }),
                );
            });
        });
        status_line(ui, view);
        if let Some(note) = note {
            ui.add_space(2.0);
            ui.label(RichText::new(note).size(11.5).color(FAINT));
        }
        if let Some(extra) = extra {
            ui.add_space(4.0);
            extra(ui);
        }
    });
    let rect = out.response.rect;
    let hover = ui
        .ctx()
        .animate_bool_with_time(out.response.id.with(("card_hover", id_salt)), out.response.hovered(), 0.18);
    let p = ui.painter();
    // Petit trait d'accent a gauche, facon logo.
    let bar = Rect::from_min_size(
        Pos2::new(rect.left(), rect.top() + 15.0),
        Vec2::new(3.0, 24.0),
    );
    p.rect_filled(bar, 2.0, with_alpha(accent, 0.55 + 0.45 * hover));
    // Contour : bordure neutre -> teinte accent au survol (la carte "s'allume").
    let fill_t = hover * 0.5;
    if fill_t > 0.01 {
        // Voile leger pour simuler l'eclaircissement sans repeindre le fond.
        let _ = (CARD_HOVER, fill_t);
    }
    p.rect_stroke(
        rect,
        egui::CornerRadius::same(16),
        Stroke::new(1.0, BORDER.lerp_to_gamma(with_alpha(accent, 0.62), hover)),
        StrokeKind::Inside,
    );
    (changed, out.response)
}

fn card_frame(accent: Color32, border_alpha: f32) -> egui::Frame {
    egui::Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0, with_alpha(accent, border_alpha)))
        .corner_radius(egui::CornerRadius::same(16))
        .inner_margin(egui::Margin::symmetric(18, 11))
}

fn section_title(ui: &mut egui::Ui, text: &str, accent: Color32) {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::new(4.0, 12.0), egui::Sense::hover());
        ui.painter().rect_filled(rect, 2.0, accent);
        ui.label(RichText::new(text).size(12.0).strong().color(MUTED));
    });
}

fn status_line(ui: &mut egui::Ui, view: &AdapterView) {
    let color = match view.level {
        StatusLevel::Neutral => FAINT,
        StatusLevel::Ok => GREEN,
        StatusLevel::Busy => PURPLE,
        StatusLevel::Warning => AMBER,
        StatusLevel::Error => RED,
    };
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("●").size(12.0).color(color));
        ui.label(RichText::new(&view.headline).size(14.0).strong().color(TEXT));
    });
    ui.label(RichText::new(&view.detail).size(12.5).color(MUTED));
}

fn log_color(level: LogLevel) -> Color32 {
    match level {
        LogLevel::Info => Color32::from_rgb(160, 172, 198),
        LogLevel::Action => Color32::from_rgb(110, 224, 178),
        LogLevel::Warning => Color32::from_rgb(255, 193, 98),
        LogLevel::Error => Color32::from_rgb(255, 122, 138),
    }
}

fn status_summary(engine: &EngineSnapshot, lang: Lang) -> (Color32, String, String, Mood) {
    let t = |key: &str| i18n::t(lang, key).to_string();
    if !engine.master_enabled {
        return (AMBER, t("status_off_h"), t("status_off_d"), Mood::Off);
    }
    let game = engine.active_game.map(|g| g.label()).unwrap_or("");
    match engine.phase {
        Phase::Idle => (CYAN, t("status_idle_h"), t("status_idle_d"), Mood::Idle),
        Phase::InRound => {
            if engine.holding_media {
                (
                    PURPLE,
                    t("status_round_paused_h"),
                    i18n::tr_args("status_round_paused_d", &[("game", game)]),
                    Mood::Paused,
                )
            } else {
                (
                    CYAN,
                    t("status_round_free_h"),
                    i18n::tr_args("status_round_free_d", &[("game", game)]),
                    Mood::Playing,
                )
            }
        }
        Phase::Dead => (GREEN, t("status_dead_h"), t("status_dead_d"), Mood::Playing),
        Phase::RoundEnded => (GREEN, t("status_dead_h"), t("status_end_d"), Mood::Playing),
    }
}

fn load_logo_texture(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let img = image::load_from_memory(LOGO_PNG).ok()?.to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    let color = egui::ColorImage::from_rgba_unmultiplied(size, img.as_flat_samples().as_slice());
    Some(ctx.load_texture("ghostfm-logo", color, egui::TextureOptions::LINEAR))
}

/// Icone de fenetre / application (logo GhostFM, 64x64 RGBA).
pub fn app_icon() -> egui::IconData {
    match image::load_from_memory(ICON_PNG) {
        Ok(img) => {
            let img = img.to_rgba8();
            egui::IconData {
                rgba: img.as_raw().clone(),
                width: img.width(),
                height: img.height(),
            }
        }
        Err(_) => egui::IconData { rgba: vec![0; 64 * 64 * 4], width: 64, height: 64 },
    }
}
