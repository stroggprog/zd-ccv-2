//! The egui application (Stage 1: skeleton and plumbing).
//!
//! Menu bar, toolbar shell, theme selection with persistence, and PNG
//! file-list loading. The portrait/data panels follow in Stage 3.

use clap::Parser;
use eframe::egui;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::thread;

use crate::files;
use crate::version::Version;

/// Command line: any number of files and/or folders (PLAN.md, Input
/// handling). Only `.png` files are considered; folders are scanned
/// recursively.
#[derive(Parser, Debug)]
#[command(
    name = "zd-ccv",
    version, // compile-time Cargo.toml version, kept in sync with
             // version.rs by cargo_manifest_version_stays_in_sync
    about = "Viewer and editor for SillyTavern and AICC character cards"
)]
pub struct Cli {
    /// PNG files and/or folders to load
    pub inputs: Vec<PathBuf>,
}

/// User-selectable theme, persisted across runs (PLAN.md, Themes).
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Default,
    serde::Serialize,
    serde::Deserialize,
)]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

impl Theme {
    const ALL: [Theme; 3] = [Theme::System, Theme::Light, Theme::Dark];

    fn label(self) -> &'static str {
        match self {
            Theme::System => "System",
            Theme::Light => "Light",
            Theme::Dark => "Dark",
        }
    }

    fn is_dark(self, system_is_dark: bool) -> bool {
        match self {
            Theme::System => system_is_dark,
            Theme::Light => false,
            Theme::Dark => true,
        }
    }
}

const THEME_KEY: &str = "zd_ccv_theme";

enum DialogRequest {
    OpenFiles,
    OpenFolder,
}

enum DialogOutcome {
    Files(Vec<PathBuf>),
    Cancelled,
}

pub struct ZdCcvApp {
    files: Vec<PathBuf>,
    current: usize,
    theme: Theme,
    /// Desktop theme, detected once per run (PLAN.md: re-checked per run).
    system_is_dark: bool,
    about_open: bool,
    /// Receiver for the outcome of a native file dialog running on a
    /// background thread, so the UI never blocks.
    dialog_outcome: Option<Receiver<DialogOutcome>>,
}

impl ZdCcvApp {
    pub fn new(cli: Cli, cc: &eframe::CreationContext<'_>) -> Self {
        // Match the original: Dark when detectable, default to dark when
        // unspecified or undetectable.
        let system_is_dark = match dark_light::detect() {
            Ok(dark_light::Mode::Light) => false,
            _ => true,
        };
        let theme: Theme = cc
            .storage
            .and_then(|storage| eframe::get_value(storage, THEME_KEY))
            .unwrap_or_default();
        let mut app = Self {
            files: files::collect_png_files(&cli.inputs),
            current: 0,
            theme,
            system_is_dark,
            about_open: false,
            dialog_outcome: None,
        };
        if cli.inputs.is_empty() {
            // PLAN.md: with no arguments, the application opens a native
            // folder picker.
            app.request_dialog(DialogRequest::OpenFolder, &cc.egui_ctx);
        }
        app
    }

    // -- dialogs ---------------------------------------------------------

    fn request_dialog(&mut self, request: DialogRequest, ctx: &egui::Context) {
        // One dialog at a time.
        if self.dialog_outcome.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.dialog_outcome = Some(rx);
        let ctx = ctx.clone();
        thread::spawn(move || {
            let outcome = match request {
                DialogRequest::OpenFiles => {
                    let picked = rfd::FileDialog::new()
                        .add_filter("PNG images", &["png"])
                        .pick_files();
                    match picked {
                        Some(paths) => {
                            DialogOutcome::Files(files::collect_png_files(&paths))
                        }
                        None => DialogOutcome::Cancelled,
                    }
                }
                DialogRequest::OpenFolder => {
                    let picked = rfd::FileDialog::new().pick_folder();
                    match picked {
                        Some(folder) => {
                            DialogOutcome::Files(files::folder_png_files(&folder))
                        }
                        None => DialogOutcome::Cancelled,
                    }
                }
            };
            let _ = tx.send(outcome);
            ctx.request_repaint();
        });
    }

    fn poll_dialog(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.dialog_outcome else {
            return;
        };
        if let Ok(outcome) = rx.try_recv() {
            self.dialog_outcome = None;
            if let DialogOutcome::Files(new_files) = outcome {
                // Dialog selections replace the current list (PLAN.md).
                self.files = new_files;
                self.current = 0;
            }
            ctx.request_repaint();
        }
    }

    // -- ui --------------------------------------------------------------

    fn apply_theme(&self, ctx: &egui::Context) {
        let dark = self.theme.is_dark(self.system_is_dark);
        ctx.set_visuals(if dark {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        });
    }

    fn top_menu(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        egui::Panel::top("menu_bar").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.menu_button("File", |ui| {
                    if ui.button("Open Files...").clicked() {
                        self.request_dialog(DialogRequest::OpenFiles, &ctx);
                    }
                    if ui.button("Open Folder...").clicked() {
                        self.request_dialog(DialogRequest::OpenFolder, &ctx);
                    }
                    ui.separator();
                    // Saving arrives in Stage 4; disabled until then
                    // (PLAN2.md: menu items disabled when nothing to act on).
                    ui.add_enabled(false, egui::Button::new("Save File"));
                    ui.separator();
                    if ui.button("About").clicked() {
                        self.about_open = true;
                    }
                    if ui.button("Quit").clicked() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
            });
        });
    }

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        egui::Panel::top("toolbar").show(ui, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let n = self.files.len();
                let at_start = n == 0 || self.current == 0;
                let at_end = n == 0 || self.current + 1 >= n;
                if ui
                    .add_enabled(!at_start, egui::Button::new("<"))
                    .clicked()
                {
                    self.current -= 1;
                }
                if ui
                    .add_enabled(!at_end, egui::Button::new(">"))
                    .clicked()
                {
                    self.current += 1;
                }
                // "n / N - filename" (PLAN.md, UI layout).
                let position = if n == 0 {
                    "No cards loaded".to_string()
                } else {
                    let name = self.files[self.current]
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("?");
                    format!("{} / {} - {}", self.current + 1, n, name)
                };
                ui.label(position);

                // Theme selector, right-aligned.
                ui.with_layout(
                    egui::Layout::right_to_left(egui::Align::Center),
                    |ui| {
                        egui::ComboBox::from_id_salt("theme_selector")
                            .selected_text(self.theme.label())
                            .show_ui(ui, |ui| {
                                for theme in Theme::ALL {
                                    if ui
                                        .selectable_label(
                                            self.theme == theme,
                                            theme.label(),
                                        )
                                        .clicked()
                                    {
                                        self.theme = theme;
                                    }
                                }
                            });
                    },
                );
            });
            ui.add_space(4.0);
        });
    }

    fn main_panel(&mut self, ui: &mut egui::Ui) {
        egui::CentralPanel::default_margins().show(ui, |ui| {
            if self.files.is_empty() {
                ui.centered_and_justified(|ui| {
                    ui.label(
                        "No cards loaded - use File > Open Files... or \
                         File > Open Folder...",
                    );
                });
                return;
            }
            // Stage 1 placeholder: the loaded file list. The portrait and
            // card data panels arrive in Stage 3.
            egui::ScrollArea::vertical().show(ui, |ui| {
                for (i, path) in self.files.iter().enumerate() {
                    let name = path
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("?");
                    if ui
                        .selectable_label(i == self.current, name)
                        .clicked()
                    {
                        self.current = i;
                    }
                }
            });
        });
    }

    fn about_modal(&mut self, ctx: &egui::Context) {
        if !self.about_open {
            return;
        }
        let modal = egui::Modal::new(egui::Id::unique("about_dialog")).show(
            ctx,
            |ui| {
                ui.set_width(380.0);
                ui.vertical_centered(|ui| {
                    ui.add_space(8.0);
                    ui.heading("zd-ccv");
                    ui.label(format!(
                        "Version {}",
                        Version::CURRENT.as_string()
                    ));
                    ui.add_space(8.0);
                    ui.label(
                        "A viewer and editor for SillyTavern and AICC \
                         character cards.",
                    );
                    ui.add_space(8.0);
                    // Repository hyperlink and update check arrive in
                    // Stage 3 (docs/IMPLEMENTATION.md).
                    if ui.button("Close").clicked() {
                        self.about_open = false;
                    }
                    ui.add_space(8.0);
                });
            },
        );
        // Closes on Escape or a click outside the dialog (PLAN.md).
        if modal.should_close() {
            self.about_open = false;
        }
    }
}

impl eframe::App for ZdCcvApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_dialog(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.apply_theme(&ctx);
        self.top_menu(ui);
        self.toolbar(ui);
        self.main_panel(ui);
        self.about_modal(&ctx);
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        // Only the theme choice is persisted (PLAN.md, Themes).
        eframe::set_value(storage, THEME_KEY, &self.theme);
    }
}
