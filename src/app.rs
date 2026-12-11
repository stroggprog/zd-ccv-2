//! The zd-ccv-2 viewer: a port of the original zd-ccv viewer UI
//! (github.com/stroggprog/zd-ccv) with the version plumbing of the
//! fork. Stage 3 of docs/IMPLEMENTATION.md: v1 feature parity.
//!
//! Editing features follow in Stage 4+ (docs/PLAN2.md).

use crate::card::{CardFile, FieldValue};
use clap::Parser;
use eframe::egui::{self, Align, Layout, RichText, ScrollArea, Sense, Vec2};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use crate::edit::{self, EditKind, EditField};

/// Viewer and editor for SillyTavern and AICC character cards.
#[derive(Parser, Debug)]
#[command(
    name = "zd-ccv2",
    version, // sets the version string; the built-in -V flag is
             // disabled so a lowercase -v can be defined below
    disable_version_flag = true,
    about = "Viewer and editor for SillyTavern and AICC character cards"
)]
pub struct Cli {
    /// Print version
    #[arg(short = 'v', long = "version", action = clap::ArgAction::Version)]
    version_flag: (),

    /// Card PNG files or folders to open; only `.png` files are loaded
    /// (folders contribute their direct files, subfolders are not
    /// traversed). Without arguments a folder picker opens at startup.
    pub paths: Vec<PathBuf>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Theme {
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

    fn from_label(label: &str) -> Option<Theme> {
        Theme::ALL.into_iter().find(|t| t.label() == label)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ExportKind {
    Character,
    Lorebook,
    WorldInfo,
    All,
}

#[derive(Debug, Clone, Copy)]
enum PendingDialog {
    Files,
    Folder,
}

/// Actions that discard unsaved changes and therefore need a
/// confirmation while the card is dirty (PLAN2.md, State model / UX
/// plumbing): switching cards, loading files, exiting.
#[derive(Debug, Clone, Copy)]
enum PendingAction {
    Step(isize),
    OpenFiles,
    OpenFolder,
    Quit,
    /// Edit > Load JSON: replaces the displayed chunk (discarding only
    /// that chunk's edits).
    LoadJson,
    /// Edit > Load Image: replaces the image (discarding only a
    /// previous image replacement).
    LoadImage,
    /// Edit > New Character ST / AICC: creates a new card, discarding
    /// an unsaved new card in its place (PLAN2.md, unrecoverable-data
    /// confirmation).
    NewCharacterSt,
    NewCharacterAicc,
}

/// A card file on disk; unloaded when left, reloaded on return
/// (unsaved edits are lost, per PLAN2.md).
struct NewCard {
    /// The in-memory card (one payload, blank or loaded from JSON).
    card: crate::card::CardFile,
    /// The base image the card is built around; its own card chunks
    /// are stripped on save.
    image: Vec<u8>,
    /// Where the image came from: the default save folder.
    image_path: std::path::PathBuf,
}

/// One entry of the card list (PLAN2.md): a file on disk, or a new
/// card created in the app that has no file yet.
enum CardSource {
    File(PathBuf),
    New(NewCard),
}

/// Character data loaded for a new card: either a full card JSON
/// (replacing the blank chunk) or a lorebook (filling the blank
/// chunk's book).
enum LoadedChunk {
    Card {
        raw: serde_json::Value,
        spec: crate::card::SpecVersion,
        data: Option<serde_json::Value>,
    },
    Lorebook {
        name: Option<String>,
        entries: Vec<serde_json::Value>,
    },
}

/// The in-app "Save File" dialog (PLAN2.md: the user can edit the
/// filename). The OS save dialogs go through the XDG desktop portal,
/// whose backends do not reliably honor the starting directory, so the
/// default full path is prefilled in an egui text field instead.
struct SaveDialog {
    /// The editable full path of the file to write.
    path: String,
}

/// Frames during which the data panel is pinned to the top after a card
/// load or chunk switch, so that residual smoothed wheel input (which egui
/// keeps feeding for several frames after the user scrolls) cannot scroll
/// the freshly loaded tall card away from the top. The wheel momentum
/// decay is far past its tail after this budget.
const SCROLL_PIN_FRAMES: u8 = 30;

struct Viewer {
    files: Vec<CardSource>,
    index: usize,
    card: Option<CardFile>,
    textures: HashMap<PathBuf, egui::TextureHandle>,
    /// Note about the last texture (decode error); keyed by path.
    texture_errors: HashMap<PathBuf, String>,
    theme: Theme,
    system_dark: bool,
    applied_dark: Option<bool>,
    zoom: f32,
    pan: Vec2,
    /// Index of the embedded chunk currently displayed (see CardFile.payloads).
    display_chunk: usize,
    /// Remaining frames of the data-panel top pin (SCROLL_PIN_FRAMES).
    scroll_pin: u8,
    /// Last export result or error, shown in the status bar until
    /// dismissed or replaced (cleared on card change).
    status: Option<(String, bool)>,
    /// Whether the modal About dialog is open.
    about_open: bool,
    /// Receiver for the background update check, while one is running.
    updater: Option<std::sync::mpsc::Receiver<(String, bool)>>,
    /// Result of the last update check: (message, is_error).
    update_result: Option<(String, bool)>,
    #[cfg(test)]
    last_scroll_id: Option<egui::Id>,
    pending_dialog: Option<PendingDialog>,
    startup_dialog_done: bool,
    /// Edit Fields mode (PLAN2.md): the data panel shows editable
    /// widgets instead of static field blocks.
    edit_mode: bool,
    /// In-memory edits of the displayed card, keyed by payload index.
    /// Switching cards discards them (after a warning); saving commits
    /// all of them to a new file.
    edits: BTreeMap<usize, crate::card::ChunkEdit>,
    /// Action awaiting the unsaved-changes confirmation.
    confirm: Option<PendingAction>,
    /// The in-app save dialog, while open.
    save_dialog: Option<SaveDialog>,
    /// Replacement image loaded via Edit > Load Image (raw PNG bytes).
    /// In-memory only until Save (PLAN2.md, Load Image).
    image_override: Option<Vec<u8>>,
    /// Texture for the replacement image, lazily decoded.
    override_texture: Option<egui::TextureHandle>,
    /// Decode failure for the replacement image.
    override_error: Option<String>,
    /// Message shown in a rejection modal (invalid Load JSON input).
    reject_modal: Option<String>,
    /// In-memory image of the displayed card when it is a new card
    /// (CardSource::New); None for file-backed cards.
    current_image: Option<Vec<u8>>,
    /// Starting directory for file dialogs: the last folder the user
    /// picked in, falling back to the current card's folder.
    last_pick_dir: Option<PathBuf>,
    /// Pending new-card creation: image picked, awaiting the
    /// blank-vs-JSON choice.
    new_card_pending: Option<NewCardPending>,
    /// Whether the new-card choice modal is open.
    new_card_choice_open: bool,
}

/// A new-card creation in progress: the base image is picked, the
/// chunk kind (ST/AICC) chosen in the menu; the blank-vs-JSON choice
/// is pending.
struct NewCardPending {
    image: Vec<u8>,
    image_path: std::path::PathBuf,
    st: bool,
}

impl Clone for NewCardPending {
    fn clone(&self) -> Self {
        NewCardPending {
            image: self.image.clone(),
            image_path: self.image_path.clone(),
            st: self.st,
        }
    }
}

impl Viewer {
    fn new(cc: &eframe::CreationContext<'_>, files: Vec<PathBuf>) -> Self {
        let theme = cc
            .storage
            .and_then(|s| eframe::get_value::<String>(s, "theme"))
            .and_then(|s| Theme::from_label(&s))
            .unwrap_or(Theme::System);
        let system_dark = detect_system_dark();

        let mut viewer = Viewer {
            files: files.into_iter().map(CardSource::File).collect(),
            index: 0,
            card: None,
            textures: HashMap::new(),
            texture_errors: HashMap::new(),
            theme,
            system_dark,
            applied_dark: None,
            zoom: 1.0,
            pan: Vec2::ZERO,
            display_chunk: 0,
            scroll_pin: 0,
            status: None,
            about_open: false,
            updater: None,
            update_result: None,
            #[cfg(test)]
            last_scroll_id: None,
            pending_dialog: None,
            startup_dialog_done: false,
            edit_mode: false,
            edits: BTreeMap::new(),
            confirm: None,
            save_dialog: None,
            image_override: None,
            override_texture: None,
            override_error: None,
            reject_modal: None,
            current_image: None,
            last_pick_dir: None,
            new_card_pending: None,
            new_card_choice_open: false,
        };
        viewer.reload_card();
        viewer
    }

    fn reload_card(&mut self) {
        let (card, current_image) = match self.files.get(self.index) {
            Some(CardSource::File(path)) => (Some(crate::card::load(path)), None),
            Some(CardSource::New(new_card)) => {
                (Some(new_card.card.clone()), Some(new_card.image.clone()))
            }
            None => (None, None),
        };
        self.card = card;
        self.current_image = current_image;
        // The in-memory image (if any) needs re-decoding.
        self.override_texture = None;
        self.override_error = None;
        self.zoom = 1.0;
        self.pan = Vec2::ZERO;
        self.display_chunk = 0;
        self.scroll_pin = SCROLL_PIN_FRAMES;
        self.status = None;
    }

    fn set_files(&mut self, mut files: Vec<PathBuf>) {
        files.sort();
        self.files = files.into_iter().map(CardSource::File).collect();
        self.index = 0;
        self.reload_card();
    }

    fn file_name(&self) -> String {
        match self.files.get(self.index) {
            Some(CardSource::File(path)) => path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "no card loaded".into()),
            Some(CardSource::New(new_card)) => {
                let name = new_card
                    .card
                    .payloads
                    .first()
                    .and_then(|p| p.data.get("name").and_then(|n| n.as_str()))
                    .unwrap_or("");
                if name.is_empty() {
                    "new character (unsaved)".into()
                } else {
                    format!("{name} (unsaved)")
                }
            }
            None => "no card loaded".into(),
        }
    }

    /// Whether the currently displayed card is a new, not-yet-saved
    /// card (no file on disk; leaving it discards it - PLAN2.md).
    fn current_is_new(&self) -> bool {
        matches!(self.files.get(self.index), Some(CardSource::New(_)))
    }

    /// The current card's folder (file cards: the file's folder; new
    /// cards: the base image's folder).
    fn current_card_dir(&self) -> Option<PathBuf> {
        match self.files.get(self.index) {
            Some(CardSource::File(path)) => path.parent().map(|d| d.to_path_buf()),
            Some(CardSource::New(new_card)) => {
                new_card.image_path.parent().map(|d| d.to_path_buf())
            }
            None => None,
        }
    }

    /// Starting directory for a file dialog: the last folder the user
    /// picked in, falling back to the current card's folder.
    fn dialog_dir(&self) -> Option<PathBuf> {
        self.last_pick_dir
            .clone()
            .or_else(|| self.current_card_dir())
    }

    /// Remember the folder of a picked path for the next dialog.
    fn remember_pick_dir(&mut self, path: &std::path::Path) {
        let dir = if path.is_dir() {
            path.to_path_buf()
        } else {
            path.parent()
                .map(|d| d.to_path_buf())
                .unwrap_or_else(|| path.to_path_buf())
        };
        self.last_pick_dir = Some(dir);
    }

    fn effective_dark(&self) -> bool {
        match self.theme {
            Theme::Light => false,
            Theme::Dark => true,
            Theme::System => self.system_dark,
        }
    }

    fn step(&mut self, delta: isize) {
        if self.files.is_empty() {
            return;
        }
        let next = self.index as isize + delta;
        if next < 0 || next >= self.files.len() as isize {
            return;
        }
        self.index = next as usize;
        self.reload_card();
    }

    /// Whether the displayed card has unsaved changes (PLAN2.md, State
    /// model / UX plumbing): edited chunks, a pending image
    /// replacement, or an unsaved new card (which is savable as soon
    /// as it is created - PLAN2.md: the Save File button appears when a
    /// new one is created).
    fn dirty(&self) -> bool {
        !self.edits.is_empty() || self.image_override.is_some() || self.current_is_new()
    }

    /// Discard unsaved changes and return to the original card data:
    /// reload from disk (payloads may have been mutated in memory) and
    /// drop all in-memory state. Restoring also leaves Edit Fields
    /// mode; saving destroys restore data (PLAN2.md, Restore
    /// semantics).
    fn restore(&mut self) {
        let keep_chunk = self.display_chunk;
        self.discard_all();
        self.reload_card();
        self.display_chunk = keep_chunk.min(
            self.card
                .as_ref()
                .map(|c| c.payloads.len().saturating_sub(1))
                .unwrap_or(0),
        );
        self.status =
            Some(("Unsaved changes discarded; original card restored".into(), false));
    }

    /// Drop every unsaved in-memory change (used when switching cards,
    /// quitting, opening files).
    fn discard_all(&mut self) {
        self.edits.clear();
        self.image_override = None;
        self.override_texture = None;
        self.override_error = None;
        self.current_image = None;
        self.edit_mode = false;
    }

    /// Remove the current entry when it is an unsaved new card (it is
    /// being left, so it is discarded - PLAN2.md). Returns whether an
    /// entry was removed; the index then points at the slot the
    /// discarded card occupied.
    fn remove_current_if_new(&mut self) -> bool {
        if self.current_is_new() && self.index < self.files.len() {
            self.files.remove(self.index);
            true
        } else {
            false
        }
    }

    /// Edit > New Character ST / AICC: pick a base PNG, then choose
    /// blank vs. JSON (PLAN2.md).
    fn new_character_flow(&mut self, st: bool, ctx: &egui::Context) {
        let start_dir = self.dialog_dir();
        let Some(path) = rfd::FileDialog::new()
            .set_title("Choose a base image for the new character")
            .set_directory(start_dir.unwrap_or_else(|| PathBuf::from(".")))
            .add_filter("PNG images", &["png"])
            .pick_file()
        else {
            return;
        };
        self.remember_pick_dir(&path);
        let image = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            Err(e) => {
                self.reject_modal =
                    Some(format!("Could not read {}: {e}", path.display()));
                return;
            }
        };
        if !crate::card::is_png_bytes(&image) {
            self.reject_modal =
                Some(format!("{} is not a valid PNG file", path.display()));
            return;
        }
        self.new_card_pending = Some(NewCardPending { image, image_path: path, st });
        self.new_card_choice_open = true;
        ctx.request_repaint();
    }

    /// The blank-vs-JSON choice modal of the new-card flow.
    fn new_card_choice_modal(&mut self, ui: &mut egui::Ui) {
        if !self.new_card_choice_open || self.new_card_pending.is_none() {
            return;
        }
        enum Choice {
            Blank,
            Cancel,
        }
        let mut choice: Option<Choice> = None;
        let mut load_json = false;
        let response = egui::Modal::new(ui.make_persistent_id("new_card_choice")).show(
            ui.ctx(),
            |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(4.0);
                    ui.strong("New character");
                    ui.label(
                        "Start with a blank chunk, or load character data from a JSON file?",
                    );
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button("Blank").clicked() {
                            choice = Some(Choice::Blank);
                            ui.close();
                        }
                        if ui.button("Load JSON...").clicked() {
                            load_json = true;
                            ui.close();
                        }
                        if ui.button("Cancel").clicked() {
                            choice = Some(Choice::Cancel);
                            ui.close();
                        }
                    });
                    ui.add_space(4.0);
                });
            },
        );
        // Escape or click outside cancels the flow.
        if choice.is_none() && !load_json && response.should_close() {
            choice = Some(Choice::Cancel);
        }
        match choice {
            Some(Choice::Blank) => {
                if let Some(pending) = self.new_card_pending.take() {
                    self.new_card_choice_open = false;
                    self.finish_new_card(pending, None);
                }
            }
            Some(Choice::Cancel) => {
                self.new_card_pending = None;
                self.new_card_choice_open = false;
            }
            None => {
                if load_json {
                    self.load_json_for_new_card(ui);
                }
            }
        }
        ui.ctx().request_repaint();
    }

    /// Load a JSON file for the pending new card. On success the new
    /// card is built from the loaded card JSON (or a blank chunk plus
    /// the loaded lorebook); on failure the flow is aborted with the
    /// rejection modal.
    fn load_json_for_new_card(&mut self, ui: &mut egui::Ui) {
        let Some(_pending) = self.new_card_pending.clone() else {
            return;
        };
        let start_dir = self.dialog_dir();
        let Some(path) = rfd::FileDialog::new()
            .set_title("Choose a card or lorebook JSON file")
            .set_directory(start_dir.unwrap_or_else(|| PathBuf::from(".")))
            .add_filter("JSON files", &["json"])
            .pick_file()
        else {
            return; // dialog cancelled: the flow is aborted silently
        };
        self.remember_pick_dir(&path);
        let abort = |viewer: &mut Self, message: String| {
            viewer.reject_modal = Some(message);
            viewer.new_card_pending = None;
            viewer.new_card_choice_open = false;
        };
        let finish = |viewer: &mut Self, loaded: LoadedChunk| {
            if let Some(pending) = viewer.new_card_pending.take() {
                viewer.new_card_choice_open = false;
                viewer.finish_new_card(pending, Some(loaded));
            }
        };
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) => {
                abort(self, format!("Could not read {}: {e}", path.display()));
                return;
            }
        };
        let value: serde_json::Value = match serde_json::from_str(&text) {
            Ok(v) => v,
            Err(e) => {
                abort(
                    self,
                    format!("{} is not valid JSON: {e}", path.display()),
                );
                return;
            }
        };
        match edit::classify_loaded_json(&value) {
            edit::LoadedJson::Card(raw, spec, data) => {
                finish(
                    self,
                    LoadedChunk::Card {
                        raw,
                        spec,
                        data: Some(data),
                    },
                );
            }
            edit::LoadedJson::Lorebook(name, entries) => {
                finish(
                    self,
                    LoadedChunk::Lorebook {
                        name,
                        entries,
                    },
                );
            }
            edit::LoadedJson::Invalid(reason) => {
                abort(
                    self,
                    format!("Could not load {}: {reason}", path.display()),
                );
            }
        }
        ui.ctx().request_repaint();
    }

    /// Build the new card and insert it into the list directly after
    /// the current entry (taking the slot of a discarded unsaved new
    /// card), then make it the displayed card (PLAN2.md, New
    /// Character). The previous card's in-memory state is discarded,
    /// and the new card opens in Edit Fields mode immediately - a blank
    /// card is invalid until edited.
    fn finish_new_card(&mut self, pending: NewCardPending, loaded: Option<LoadedChunk>) {
        // The previous card's in-memory state is discarded (the
        // confirmation already covered it; cancelling the flow in the
        // choice modal keeps it).
        self.discard_all();
        let (mut raw, spec) = if pending.st {
            (crate::convert::blank_st_raw(), crate::card::SpecVersion::V3)
        } else {
            (
                crate::convert::blank_aicc_raw(),
                crate::card::SpecVersion::Aicc,
            )
        };
        match loaded {
            Some(LoadedChunk::Card { raw: loaded_raw, spec: loaded_spec, data }) => {
                raw = loaded_raw;
                let data = data.unwrap_or_else(|| {
                    raw.get("data").cloned().unwrap_or(serde_json::json!({}))
                });
                raw["data"] = data.clone();
                let kind = match loaded_spec {
                    crate::card::SpecVersion::V3 => crate::card::PayloadKind::Ccv3,
                    _ => crate::card::PayloadKind::Chara,
                };
                let payload = crate::card::CardPayload {
                    kind,
                    file_kind: kind,
                    spec: loaded_spec,
                    data,
                    raw: raw.clone(),
                    chunk_index: 0,
                    chunk_total: 1,
                };
                let card = crate::card::CardFile {
                    path: pending.image_path.clone(),
                    warnings: Vec::new(),
                    payloads: vec![payload],
                };
                self.insert_new_card(NewCard {
                    card,
                    image: pending.image,
                    image_path: pending.image_path,
                });
            }
            Some(LoadedChunk::Lorebook { name, entries }) => {
                let mut data = raw.get("data").cloned().unwrap_or(serde_json::json!({}));
                if !edit::apply_lorebook(&mut data, spec, name.as_deref(), entries) {
                    self.reject_modal =
                        Some("the lorebook could not be applied".into());
                    return;
                }
                raw["data"] = data.clone();
                let kind = match spec {
                    crate::card::SpecVersion::V3 => crate::card::PayloadKind::Ccv3,
                    _ => crate::card::PayloadKind::Chara,
                };
                let payload = crate::card::CardPayload {
                    kind,
                    file_kind: kind,
                    spec,
                    data,
                    raw: raw.clone(),
                    chunk_index: 0,
                    chunk_total: 1,
                };
                let card = crate::card::CardFile {
                    path: pending.image_path.clone(),
                    warnings: Vec::new(),
                    payloads: vec![payload],
                };
                self.insert_new_card(NewCard {
                    card,
                    image: pending.image,
                    image_path: pending.image_path,
                });
            }
            None => {
                let data = raw.get("data").cloned().unwrap_or(serde_json::json!({}));
                let kind = match spec {
                    crate::card::SpecVersion::V3 => crate::card::PayloadKind::Ccv3,
                    _ => crate::card::PayloadKind::Chara,
                };
                let payload = crate::card::CardPayload {
                    kind,
                    file_kind: kind,
                    spec,
                    data,
                    raw: raw.clone(),
                    chunk_index: 0,
                    chunk_total: 1,
                };
                let card = crate::card::CardFile {
                    path: pending.image_path.clone(),
                    warnings: Vec::new(),
                    payloads: vec![payload],
                };
                self.insert_new_card(NewCard {
                    card,
                    image: pending.image,
                    image_path: pending.image_path,
                });
            }
        }
        self.status = Some(("New character created (unsaved)".into(), false));
        // A blank card is invalid until edited: open in Edit Fields
        // mode immediately.
        self.edit_mode = true;
    }

    /// Insert a new card into the list directly after the current
    /// entry (taking the slot of a discarded unsaved new card) and
    /// select it.
    fn insert_new_card(&mut self, new_card: NewCard) {
        let replaced = self.remove_current_if_new();
        let pos = if replaced {
            self.index
        } else {
            (self.index + 1).min(self.files.len())
        };
        self.files.insert(pos, CardSource::New(new_card));
        self.index = pos;
        self.reload_card();
    }

    /// Convert the displayed chunk to the other format (PLAN2.md:
    /// unsaved, ready for editing). The conversion operates on the
    /// chunk's current state (unsaved edits included) and replaces it;
    /// the conversion itself is the edit.
    fn convert_displayed(&mut self, to: crate::card::SpecVersion) {
        let idx = self.display_chunk;
        let edit_entry = self.edits.get(&idx).cloned();
        let Some(card) = self.card.as_mut() else {
            return;
        };
        let Some(payload) = card.payloads.get_mut(idx) else {
            return;
        };
        let effective_raw = match &edit_entry {
            Some(e) => match &e.raw {
                Some(raw) => raw.clone(),
                None => payload.edited_raw(e),
            },
            None => payload.raw.clone(),
        };
        let new_raw = match to {
            crate::card::SpecVersion::Aicc => {
                crate::convert::st_to_aicc(&effective_raw)
            }
            _ => crate::convert::aicc_to_st(&effective_raw),
        };
        let data = new_raw.get("data").cloned().unwrap_or(serde_json::json!({}));
        if to == crate::card::SpecVersion::V3 {
            payload.kind = crate::card::PayloadKind::Ccv3;
        }
        payload.spec = to;
        payload.data = data.clone();
        payload.raw = new_raw.clone();
        let label = to.label();
        self.edits.insert(
            idx,
            crate::card::ChunkEdit {
                data,
                spec: to,
                raw: Some(new_raw),
            },
        );
        self.status = Some((format!("Converted to {label} (unsaved)"), false));
    }

    /// Save all edited chunks of the displayed card to a new file,
    /// never the original (PLAN2.md, Saving). Opens the in-app save
    /// dialog with the default `<name>_<type>_NN.png` path prefilled.
    fn save_file(&mut self, ui: &mut egui::Ui) {
        let Some(card) = self.card.as_ref() else {
            return;
        };
        if !self.dirty() {
            return;
        }
        // Type tag from the displayed chunk's spec: `aicc` for AICC
        // cards, `st` otherwise.
        let idx = self.display_chunk.min(card.payloads.len().saturating_sub(1));
        let spec = card.payloads[idx].spec;
        let tag = if spec == crate::card::SpecVersion::Aicc { "aicc" } else { "st" };

        // A new card has no source basename: the name is provided by
        // the user (PLAN2.md), prefilled with the character name in the
        // base image's folder.
        let default_path = match self.files.get(self.index) {
            Some(CardSource::New(new_card)) => {
                let name = card.payloads[idx]
                    .data
                    .get("name")
                    .and_then(|n| n.as_str())
                    .unwrap_or("");
                if name.is_empty() {
                    PathBuf::new()
                } else {
                    let base = crate::card::sanitize_file_name(name);
                    new_card
                        .image_path
                        .parent()
                        .unwrap_or(std::path::Path::new("."))
                        .join(format!("{base}.{tag}.00.png"))
                }
            }
            _ => crate::card::save_file_path(&card.path, tag),
        };
        self.save_dialog = Some(SaveDialog {
            path: default_path.display().to_string(),
        });
        ui.ctx().request_repaint();
    }

    /// Write the edits to `chosen`. Falls back to the default name when
    /// the user points at the original file, and bumps the digits when
    /// the chosen file already exists (PLAN2.md, Saving).
    fn save_to(&mut self, mut chosen: PathBuf) {
        let Some(card) = self.card.as_ref() else {
            return;
        };
        let is_new = self.current_is_new();
        let idx = self.display_chunk.min(card.payloads.len().saturating_sub(1));
        let spec = card.payloads[idx].spec;
        let tag = if spec == crate::card::SpecVersion::Aicc { "aicc" } else { "st" };

        if chosen == card.path || chosen.exists() {
            // Never overwrite the original; increment the digits when
            // the chosen file already exists.
            chosen = crate::card::save_file_path(&chosen, tag);
            if chosen == card.path {
                chosen = crate::card::save_file_path(&card.path, tag);
            }
        }

        // In-memory image: a replacement (Load Image) or the base image
        // of a new card; the save is then built around that image.
        let image_bytes = self
            .image_override
            .clone()
            .or_else(|| self.current_image.clone());
        let outcome = if let Some(image) = image_bytes {
            match self.embedded_chunks() {
                Ok(chunks) => crate::card::write_card_onto_image(&image, &chunks)
                    .and_then(|bytes| std::fs::write(&chosen, bytes).map_err(|e| e.to_string())),
                Err(e) => Err(e),
            }
        } else if is_new {
            Err("the new card has no base image".to_string())
        } else {
            std::fs::read(&card.path)
                .map_err(|e| e.to_string())
                .and_then(|orig| crate::card::write_edited_png(&orig, card, &self.edits))
                .and_then(|bytes| std::fs::write(&chosen, bytes).map_err(|e| e.to_string()))
        };
        match outcome {
            Ok(()) => {
                let saved = chosen.display().to_string();
                // A saved new card becomes a file entry; the display
                // reloads from disk (the saved file), and the restore
                // data is destroyed.
                if let Some(CardSource::New(_)) = self.files.get(self.index) {
                    self.files[self.index] = CardSource::File(chosen.clone());
                }
                self.discard_all();
                self.reload_card();
                self.status = Some((format!("Saved: {saved}"), false));
            }
            Err(e) => {
                self.status =
                    Some((format!("Save to {} failed: {e}", chosen.display()), true));
            }
        }
    }

    /// The card's chunks as (keyword, full JSON) pairs, with edits
    /// applied - the embedding for a save around a replacement image.
    fn embedded_chunks(&self) -> Result<Vec<(&'static str, serde_json::Value)>, String> {
        let card = self.card.as_ref().ok_or("no card loaded")?;
        Ok(card
            .payloads
            .iter()
            .enumerate()
            .map(|(i, payload)| match self.edits.get(&i) {
                Some(edit) => (payload.edited_keyword(edit), payload.edited_raw(edit)),
                None => (payload.kind.keyword(), payload.raw.clone()),
            })
            .collect())
    }

    /// The rejection modal for invalid Load JSON input (PLAN2.md:
    /// "reject with a warning in a modal dialogue").
    fn reject_modal_ui(&mut self, ui: &mut egui::Ui) {
        let Some(message) = self.reject_modal.clone() else {
            return;
        };
        let response = egui::Modal::new(ui.make_persistent_id("reject_modal")).show(
            ui.ctx(),
            |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(4.0);
                    ui.strong("Could not load");
                    ui.label(&message);
                    ui.add_space(8.0);
                    if ui.button("OK").clicked() {
                        self.reject_modal = None;
                        ui.close();
                    }
                    ui.add_space(4.0);
                });
            },
        );
        if response.should_close() {
            self.reject_modal = None;
        }
    }

    /// The in-app save dialog: the full path prefilled and editable,
    /// with a reminder that the original is never overwritten. Escape
    /// or a click outside cancels.
    fn save_modal(&mut self, ui: &mut egui::Ui) {
        let Some(source) = self.card.as_ref().map(|c| c.path.clone()) else {
            self.save_dialog = None;
            return;
        };
        let mut result: Option<Option<PathBuf>> = None;
        if let Some(dialog) = self.save_dialog.as_mut() {
            let response = egui::Modal::new(ui.make_persistent_id("save_modal")).show(
                ui.ctx(),
                |ui| {
                    ui.vertical_centered(|ui| {
                        ui.add_space(4.0);
                        ui.strong("Save edited card as a new file");
                        ui.label(format!(
                            "The original ({}) is never overwritten.",
                            source.display()
                        ));
                        ui.add_space(8.0);
                        ui.add(
                            egui::TextEdit::singleline(&mut dialog.path)
                                .desired_width(380.0),
                        );
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            if ui
                                .add_enabled(
                                    !dialog.path.trim().is_empty(),
                                    egui::Button::new("Save"),
                                )
                                .clicked()
                            {
                                result = Some(Some(PathBuf::from(dialog.path.trim())));
                                ui.close();
                            }
                            if ui.button("Cancel").clicked() {
                                result = Some(None);
                                ui.close();
                            }
                        });
                        ui.add_space(4.0);
                    });
                },
            );
            if result.is_none() && response.should_close() {
                result = Some(None);
            }
        }
        match result {
            Some(None) => self.save_dialog = None,
            Some(Some(path)) => {
                self.save_dialog = None;
                self.save_to(path);
            }
            None => {}
        }
    }

    /// Edit > Load JSON: pick a JSON file (PLAN2.md, Load JSON).
    fn load_json_dialog(&mut self, ctx: &egui::Context) {
        let start_dir = self.dialog_dir();
        let Some(path) = rfd::FileDialog::new()
            .set_title("Choose a card or lorebook JSON file")
            .set_directory(start_dir.unwrap_or_else(|| PathBuf::from(".")))
            .add_filter("JSON files", &["json"])
            .pick_file()
        else {
            return;
        };
        self.remember_pick_dir(&path);
        match std::fs::read_to_string(&path) {
            Ok(text) => self.load_json_text(&text, &path, ctx),
            Err(e) => {
                self.reject_modal =
                    Some(format!("Could not read {}: {e}", path.display()));
            }
        }
    }

    /// Apply loaded JSON to the displayed chunk (PLAN2.md, Load JSON).
    fn load_json_text(&mut self, text: &str, path: &std::path::Path, ctx: &egui::Context) {
        let value: serde_json::Value = match serde_json::from_str(text) {
            Ok(v) => v,
            Err(e) => {
                self.reject_modal = Some(format!("{} is not valid JSON: {e}", path.display()));
                return;
            }
        };
        let idx = self.display_chunk;
        let loaded = edit::classify_loaded_json(&value);
        match loaded {
            edit::LoadedJson::Card(raw, spec, data) => {
                if let Some(card) = self.card.as_mut() {
                    let payload = match card.payloads.get_mut(idx) {
                        Some(p) => p,
                        None => {
                            self.reject_modal = Some("no card chunk to replace".into());
                            return;
                        }
                    };
                    let kind = match spec {
                        crate::card::SpecVersion::V3 => crate::card::PayloadKind::Ccv3,
                        crate::card::SpecVersion::Aicc => payload.kind,
                        _ => crate::card::PayloadKind::Chara,
                    };
                    payload.kind = kind;
                    payload.spec = spec;
                    payload.data = data.clone();
                    payload.raw = raw.clone();
                    self.edits.insert(
                        idx,
                        crate::card::ChunkEdit {
                            data,
                            spec,
                            raw: Some(raw),
                        },
                    );
                    let name = path
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("?");
                    self.status = Some((
                        format!("Loaded {name}: replaces {}", payload.label()),
                        false,
                    ));
                }
            }
            edit::LoadedJson::Lorebook(name, entries) => {
                if let Some(card) = self.card.as_mut() {
                    let payload = match card.payloads.get_mut(idx) {
                        Some(p) => p,
                        None => {
                            self.reject_modal = Some("no card chunk to load into".into());
                            return;
                        }
                    };
                    let spec = payload.spec;
                    let mut data = self
                        .edits
                        .get(&idx)
                        .map(|e| e.data.clone())
                        .unwrap_or_else(|| payload.data.clone());
                    let count = entries.len();
                    if !edit::apply_lorebook(&mut data, spec, name.as_deref(), entries) {
                        self.reject_modal = Some(
                            "the lorebook could not be applied to this chunk".into(),
                        );
                        return;
                    }
                    // Same-spec edit: the envelope is derived from the
                    // payload's raw, with data replaced.
                    let chunk_edit = crate::card::ChunkEdit {
                        data: data.clone(),
                        spec,
                        raw: None,
                    };
                    payload.data = data;
                    payload.raw = payload.edited_raw(&chunk_edit);
                    self.edits.insert(idx, chunk_edit);
                    let name = path
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("?");
                    self.status = Some((
                        format!(
                            "Loaded lorebook from {name}: {} entr{} replace {}",
                            count,
                            if count == 1 { "y" } else { "ies" },
                            payload.label()
                        ),
                        false,
                    ));
                }
            }
            edit::LoadedJson::Invalid(reason) => {
                self.reject_modal =
                    Some(format!("Could not load {}: {reason}", path.display()));
            }
        }
        ctx.request_repaint();
    }

    /// Edit > Load Image: pick a replacement PNG (PLAN2.md, Load
    /// Image). Any PNG is accepted; it replaces the image in memory
    /// only, until Save.
    fn load_image_dialog(&mut self, ctx: &egui::Context) {
        let start_dir = self.dialog_dir();
        let Some(path) = rfd::FileDialog::new()
            .set_title("Choose a replacement image")
            .set_directory(start_dir.unwrap_or_else(|| PathBuf::from(".")))
            .add_filter("PNG images", &["png"])
            .pick_file()
        else {
            return;
        };
        self.remember_pick_dir(&path);
        match std::fs::read(&path) {
            Ok(bytes) => {
                if !crate::card::is_png_bytes(&bytes) {
                    self.reject_modal =
                        Some(format!("{} is not a valid PNG file", path.display()));
                    return;
                }
                self.image_override = Some(bytes);
                self.override_texture = None;
                self.override_error = None;
                let name = path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("?");
                self.status = Some((
                    format!("Image replaced with {name} (in-memory until Save)"),
                    false,
                ));
            }
            Err(e) => {
                self.reject_modal = Some(format!("Could not read {}: {e}", path.display()));
            }
        }
        ctx.request_repaint();
    }

    /// Run an action that may discard unsaved changes, asking for
    /// confirmation first when it actually does (PLAN2.md: warn, but
    /// not when the user restores on purpose). Loading JSON only
    /// discards the displayed chunk's edits; loading an image only
    /// discards a previous image replacement; everything else discards
    /// the whole card's in-memory state.
    fn request(&mut self, action: PendingAction, ctx: &egui::Context) {
        let needs_confirm = match action {
            PendingAction::LoadJson => self.edits.contains_key(&self.display_chunk),
            PendingAction::LoadImage => self.image_override.is_some(),
            // Leaving an unsaved new card discards it - unrecoverable
            // (PLAN2.md, New Character).
            PendingAction::NewCharacterSt | PendingAction::NewCharacterAicc => {
                self.current_is_new() || self.dirty()
            }
            _ => self.dirty() || self.current_is_new(),
        };
        if needs_confirm {
            self.confirm = Some(action);
        } else {
            self.perform(action, ctx);
        }
    }

    fn perform(&mut self, action: PendingAction, ctx: &egui::Context) {
        match action {
            PendingAction::Step(delta) => {
                self.discard_all();
                // Leaving an unsaved new card removes it from the list.
                // After removal the step target sits one slot earlier
                // for a forward step (it slid into the freed slot) and
                // at index-1 for a backward step.
                let removed = self.remove_current_if_new();
                let adjusted = if removed { delta.min(0) } else { delta };
                self.step(adjusted);
            }
            PendingAction::OpenFiles => {
                self.discard_all();
                self.pending_dialog = Some(PendingDialog::Files);
            }
            PendingAction::OpenFolder => {
                self.discard_all();
                self.pending_dialog = Some(PendingDialog::Folder);
            }
            PendingAction::Quit => {
                // Leaving an unsaved new card discards it: removing it
                // clears the new-card part of the dirty state, so the
                // close proceeds after the confirmation.
                self.remove_current_if_new();
                self.discard_all();
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            PendingAction::LoadJson => {
                // Replacing the displayed chunk discards only that
                // chunk's edits (PLAN2.md: "replaces only the currently
                // displayed chunk").
                self.edits.remove(&self.display_chunk);
                self.load_json_dialog(ctx);
            }
            PendingAction::LoadImage => {
                self.image_override = None;
                self.override_texture = None;
                self.override_error = None;
                self.load_image_dialog(ctx);
            }
            PendingAction::NewCharacterSt => self.new_character_flow(true, ctx),
            PendingAction::NewCharacterAicc => self.new_character_flow(false, ctx),
        }
    }

    /// Texture for the current card, decoding and uploading it lazily.
    /// In-memory images take precedence: a replacement image (Edit >
    /// Load Image) or the base image of a new card.
    fn texture_for(&mut self, ui: &mut egui::Ui) -> Option<egui::TextureHandle> {
        let in_memory = self
            .image_override
            .clone()
            .or_else(|| self.current_image.clone());
        if let Some(bytes) = in_memory {
            if let Some(tex) = self.override_texture.clone() {
                return Some(tex);
            }
            return match decode_image_bytes(&bytes) {
                Ok(color_image) => {
                    let tex = ui.ctx().load_texture(
                        "replacement image",
                        color_image,
                        egui::TextureOptions::LINEAR,
                    );
                    self.override_texture = Some(tex.clone());
                    Some(tex)
                }
                Err(e) => {
                    self.override_error = Some(e);
                    None
                }
            };
        }
        let Some(CardSource::File(path)) = self.files.get(self.index) else {
            return None;
        };
        let path = path.clone();
        if let Some(tex) = self.textures.get(&path) {
            return Some(tex.clone());
        }
        if self.texture_errors.contains_key(&path) {
            return None;
        }
        match decode_to_color_image(&path) {
            Ok((color_image, name)) => {
                let tex = ui
                    .ctx()
                    .load_texture(name, color_image, egui::TextureOptions::LINEAR);
                self.textures.insert(path, tex.clone());
                Some(tex)
            }
            Err(e) => {
                self.texture_errors.insert(path, e);
                None
            }
        }
    }
}

fn decode_to_color_image(path: &std::path::Path) -> Result<(egui::ColorImage, String), String> {
    let bytes = std::fs::read(path).map_err(|e| format!("could not open image: {e}"))?;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "texture".into());
    Ok((decode_image_bytes(&bytes)?, name))
}

fn decode_image_bytes(bytes: &[u8]) -> Result<egui::ColorImage, String> {
    let img = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| format!("could not read image: {e}"))?
        .decode()
        .map_err(|e| format!("could not decode image: {e}"))?;
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    let mut size_ok = (w as usize, h as usize);
    const MAX_SIDE: u32 = 8192;
    let rgba = if w > MAX_SIDE || h > MAX_SIDE {
        let scale = MAX_SIDE as f32 / w.max(h) as f32;
        let nw = ((w as f32 * scale) as u32).max(1);
        let nh = ((h as f32 * scale) as u32).max(1);
        size_ok = (nw as usize, nh as usize);
        image::imageops::resize(&rgba, nw, nh, image::imageops::FilterType::Triangle)
    } else {
        rgba
    };
    let color =
        egui::ColorImage::from_rgba_unmultiplied(size_ok.into(), rgba.as_flat_samples().as_slice());
    Ok(color)
}

fn detect_system_dark() -> bool {
    match dark_light::detect() {
        Ok(dark_light::Mode::Dark) => true,
        Ok(dark_light::Mode::Light) => false,
        // Unspecified or undetectable: assume dark.
        _ => true,
    }
}

impl eframe::App for Viewer {
    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, "theme", &self.theme.label().to_string());
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if !self.startup_dialog_done {
            self.startup_dialog_done = true;
            if self.files.is_empty() {
                self.pending_dialog = Some(PendingDialog::Folder);
            }
        }
        apply_theme(ui.ctx(), self);
        self.poll_update(ui);

        // Intercept the OS close button (the X) while the card has
        // unsaved changes: cancel the close and ask for confirmation
        // first (PLAN2.md, unsaved-changes warning on exit).
        let close_requested = ui.input(|i| i.viewport().close_requested());
        if close_requested && self.dirty() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if self.confirm.is_none() {
                self.confirm = Some(PendingAction::Quit);
            }
        }

        egui::Panel::top("menubar").show(ui, |ui| {
            egui::MenuBar::new().ui(ui, |ui| {
                ui.menu_button("File", |ui| {
                    if ui.button("Open Files...").clicked() {
                        self.request(PendingAction::OpenFiles, ui.ctx());
                        ui.close();
                    }
                    if ui.button("Open Folder...").clicked() {
                        self.request(PendingAction::OpenFolder, ui.ctx());
                        ui.close();
                    }
                    ui.separator();
                    if ui
                        .add_enabled(
                            self.dirty(),
                            egui::Button::new("Save File"),
                        )
                        .clicked()
                    {
                        self.save_file(ui);
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("Quit").clicked() {
                        self.request(PendingAction::Quit, ui.ctx());
                        ui.close();
                    }
                });
                ui.menu_button("Edit", |ui| {
                    // PLAN2.md: Edit Fields toggles the editable data
                    // panel; V1/V2 chunks upgrade to V3 when edited.
                    if ui
                        .add(egui::Checkbox::new(
                            &mut self.edit_mode,
                            "Edit Fields",
                        ))
                        .changed()
                    {
                        ui.ctx().request_repaint();
                    }
                    ui.separator();
                    // Load JSON and Load Image (PLAN2.md); both need a
                    // displayed chunk to act on.
                    let has_card = self
                        .card
                        .as_ref()
                        .is_some_and(|c| !c.payloads.is_empty());
                    if ui
                        .add_enabled(has_card, egui::Button::new("Load JSON"))
                        .clicked()
                    {
                        self.request(PendingAction::LoadJson, ui.ctx());
                        ui.close();
                    }
                    if ui
                        .add_enabled(has_card, egui::Button::new("Load Image"))
                        .clicked()
                    {
                        self.request(PendingAction::LoadImage, ui.ctx());
                        ui.close();
                    }
                    if ui
                        .add_enabled(self.dirty(), egui::Button::new("Restore"))
                        .clicked()
                    {
                        self.restore();
                        ui.close();
                    }
                    ui.separator();
                    // Conversions (PLAN2.md: unsaved, ready for editing).
                    // Enabled per the displayed chunk's format.
                    let chunk_spec = self
                        .card
                        .as_ref()
                        .and_then(|c| c.payloads.get(self.display_chunk))
                        .map(|p| p.spec);
                    let is_st = matches!(
                        chunk_spec,
                        Some(
                            crate::card::SpecVersion::V1
                                | crate::card::SpecVersion::V2
                                | crate::card::SpecVersion::V3
                        )
                    );
                    let is_aicc =
                        matches!(chunk_spec, Some(crate::card::SpecVersion::Aicc));
                    if ui
                        .add_enabled(
                            is_st,
                            egui::Button::new("Convert to AICC"),
                        )
                        .on_hover_text("Convert this SillyTavern chunk to AICC format (flat mapping, unsaved)")
                        .clicked()
                    {
                        self.convert_displayed(crate::card::SpecVersion::Aicc);
                        ui.close();
                    }
                    if ui
                        .add_enabled(
                            is_aicc,
                            egui::Button::new("Convert to ST"),
                        )
                        .on_hover_text("Convert this AICC chunk to a SillyTavern V3 chunk (fold, unsaved)")
                        .clicked()
                    {
                        self.convert_displayed(crate::card::SpecVersion::V3);
                        ui.close();
                    }
                    ui.separator();
                    // New Character (PLAN2.md): PNG + blank/loaded
                    // chunk; leaving an unsaved new card discards it.
                    if ui.button("New Character ST").clicked() {
                        self.request(PendingAction::NewCharacterSt, ui.ctx());
                        ui.close();
                    }
                    if ui.button("New Character AICC").clicked() {
                        self.request(PendingAction::NewCharacterAicc, ui.ctx());
                        ui.close();
                    }
                });
                ui.menu_button("Help", |ui| {
                    // The AICC card format reference (docs/PLAN2.md,
                    // Folding) - opens in the system web browser.
                    if ui.button("AICC format").clicked() {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(
                            "https://rin.chat/card-format/".to_string(),
                        ));
                        ui.close();
                    }
                    // The SillyTavern Character Card V3 spec (docs/
                    // PLAN.md, Card format).
                    if ui.button("STv3 format").clicked() {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(
                            "https://github.com/kwaroran/character-card-spec-v3/blob/main/SPEC_V3.md".to_string(),
                        ));
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("About").clicked() {
                        self.about_open = true;
                        ui.close();
                    }
                });
            });
        });

        self.toolbar(ui);
        self.export_bar(ui);
        self.status_bar(ui);
        self.data_panel(ui);
        self.image_panel(ui);
        self.about_modal(ui);
        self.confirm_modal(ui);
        self.save_modal(ui);
        self.reject_modal_ui(ui);
        self.new_card_choice_modal(ui);

        if let Some(kind) = self.pending_dialog.take() {
            match kind {
                PendingDialog::Files => {
                    let start_dir = self.dialog_dir();
                    if let Some(files) = rfd::FileDialog::new()
                        .set_title("Choose character card files")
                        .set_directory(start_dir.unwrap_or_else(|| PathBuf::from(".")))
                        .add_filter("PNG character cards", &["png"])
                        .pick_files()
                    {
                        if let Some(first) = files.first() {
                            self.remember_pick_dir(first);
                        }
                        self.set_files(crate::files::collect_png_files(&files));
                    }
                }
                PendingDialog::Folder => {
                    let start_dir = self.dialog_dir();
                    if let Some(folder) = rfd::FileDialog::new()
                        .set_title("Choose a folder")
                        .set_directory(start_dir.unwrap_or_else(|| PathBuf::from(".")))
                        .pick_folder()
                    {
                        self.remember_pick_dir(&folder);
                        self.set_files(crate::files::folder_png_files(&folder));
                    }
                }
            }
            ui.ctx().request_repaint();
        }

        // Keyboard navigation: ctrl+left/right for previous/next card
        // (PLAN2.md, keyboard shortcuts).
        let prev_card = ui.input(|i| {
            i.modifiers.ctrl && i.key_pressed(egui::Key::ArrowLeft)
        });
        let next_card = ui.input(|i| {
            i.modifiers.ctrl && i.key_pressed(egui::Key::ArrowRight)
        });
        if prev_card {
            self.request(PendingAction::Step(-1), ui.ctx());
        }
        if next_card {
            self.request(PendingAction::Step(1), ui.ctx());
        }
    }
}

fn apply_theme(ctx: &egui::Context, viewer: &mut Viewer) {
    // Re-detect the OS theme whenever System mode is active and the
    // window regains focus; cheap enough and covers live changes.
    let dark = viewer.effective_dark();
    if viewer.applied_dark != Some(dark) {
        let visuals = if dark {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        };
        ctx.set_visuals(visuals);
        viewer.applied_dark = Some(dark);
    }
}

impl Viewer {
    /// Collects the result of a running background update check. While a
    /// check is in flight the UI keeps polling at a gentle interval.
    fn poll_update(&mut self, ui: &mut egui::Ui) {
        let Some(rx) = self.updater.as_ref() else {
            return;
        };
        match rx.try_recv() {
            Ok(outcome) => {
                self.updater = None;
                self.update_result = Some(outcome.clone());
                self.status = Some(outcome);
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.updater = None;
                let outcome = ("Update check failed: the worker stopped".to_string(), true);
                self.update_result = Some(outcome.clone());
                self.status = Some(outcome);
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(250));
            }
        }
    }

    fn start_update_check(&mut self, ui: &mut egui::Ui) {
        if self.updater.is_some() {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let outcome = crate::update::check_outcome();
            let _ = tx.send(outcome);
        });
        self.updater = Some(rx);
        self.update_result = None;
        ui.ctx().request_repaint();
    }

    fn about_modal(&mut self, ui: &mut egui::Ui) {
        if !self.about_open {
            return;
        }
        let modal_id = ui.make_persistent_id("about_modal");
        let checking = self.updater.is_some();
        let result = self.update_result.clone();
        let warn = ui.visuals().warn_fg_color;
        let mut start_check = false;
        let response = egui::Modal::new(modal_id).show(ui.ctx(), |ui| {
            ui.vertical_centered(|ui| {
                ui.heading("zd-ccv2");
                ui.add_space(4.0);
                ui.label(format!(
                    "Version {}",
                    crate::version::Version::CURRENT.as_string()
                ));
                ui.weak("A cross-platform viewer and editor for SillyTavern and AICC character cards");
                ui.add_space(8.0);
                // PLAN2.md (Fork Bookkeeping): the link shows the actual
                // repository URL.
                ui.hyperlink(crate::update::REPO_URL);
                ui.add_space(8.0);
                let check_button = ui.add_enabled_ui(!checking, |ui| {
                    ui.button("Check 4 Update").on_hover_text(
                        "Compare this build with the version in the repository's Cargo.toml",
                    )
                });
                if check_button.inner.clicked() {
                    start_check = true;
                }
                if checking {
                    ui.spinner();
                    ui.weak("Checking\u{2026}");
                }
                if let Some((message, is_error)) = &result {
                    ui.add_space(4.0);
                    if *is_error {
                        ui.colored_label(warn, message);
                    } else {
                        ui.label(message);
                    }
                }
                ui.add_space(8.0);
                if ui.button("Close").clicked() {
                    ui.close();
                }
            });
        });
        if start_check {
            self.start_update_check(ui);
        }
        if response.should_close() {
            self.about_open = false;
        }
    }

    fn export(&mut self, kind: ExportKind) {
        let outcome = self
            .card
            .as_ref()
            .and_then(|card| {
                let idx = self
                    .display_chunk
                    .min(card.payloads.len().saturating_sub(1));
                let payload = card.payloads.get(idx)?;
                let (path, content) = match kind {
                    ExportKind::Character => (
                        crate::card::json_sibling(&card.path),
                        crate::card::export_character(payload),
                    ),
                    ExportKind::All => (crate::card::json_sibling(&card.path), crate::card::export_all(payload)),
                    ExportKind::Lorebook => {
                        let book = crate::card::export_lorebook(payload)?;
                        let name =
                            crate::card::lorebook_file_name(payload).unwrap_or_else(|| "lorebook".into());
                        let dir = card.path.parent().unwrap_or(std::path::Path::new("."));
                        (dir.join(format!("{name}.json")), book)
                    }
                    ExportKind::WorldInfo => {
                        let book = crate::card::export_world_info(payload)?;
                        let name =
                            crate::card::lorebook_file_name(payload).unwrap_or_else(|| "lorebook".into());
                        let dir = card.path.parent().unwrap_or(std::path::Path::new("."));
                        (dir.join(format!("{name}.json")), book)
                    }
                };
                Some((
                    path.clone(),
                    std::fs::write(&path, content).map_err(|e| e.to_string()),
                ))
            })
            .unwrap_or_else(|| {
                (
                    PathBuf::from("(none)"),
                    Err("no card data is displayed".to_string()),
                )
            });
        let (path, result) = outcome;
        self.status = Some(match result {
            Ok(()) => (
                format!("Exported: {} (overwrites existing files)", path.display()),
                false,
            ),
            Err(e) => (format!("Export to {} failed: {e}", path.display()), true),
        });
    }

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        let count = self.files.len();
        egui::Panel::top("toolbar").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.add_enabled_ui(count > 1 && self.index > 0, |ui| {
                    if ui.button("<").on_hover_text("Previous card").clicked() {
                        self.request(PendingAction::Step(-1), ui.ctx());
                    }
                });
                ui.add_enabled_ui(count > 1 && self.index + 1 < count, |ui| {
                    if ui.button(">").on_hover_text("Next card").clicked() {
                        self.request(PendingAction::Step(1), ui.ctx());
                    }
                });
                ui.separator();
                if count == 0 {
                    ui.weak("No cards loaded");
                } else {
                    ui.label(format!("{} / {}", self.index + 1, count));
                    let name = self.file_name();
                    let path = self
                        .card
                        .as_ref()
                        .map(|c| c.path.display().to_string())
                        .unwrap_or_default();
                    ui.strong(name).on_hover_text(path);
                }
                // PLAN2.md: while the card has unsaved changes, Save File
                // and Restore buttons appear in the toolbar as a reminder.
                // They disappear again when there is nothing to save.
                if self.dirty() {
                    if ui
                        .button("Save File")
                        .on_hover_text("Save all edited chunks to a new file (the original is never overwritten)")
                        .clicked()
                    {
                        self.save_file(ui);
                    }
                    if ui
                        .button("Restore")
                        .on_hover_text("Discard unsaved changes and show the original card data")
                        .clicked()
                    {
                        self.restore();
                    }
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    egui::ComboBox::from_id_salt("theme")
                        .selected_text(self.theme.label())
                        .show_ui(ui, |ui| {
                            for theme in Theme::ALL {
                                if ui
                                    .selectable_value(&mut self.theme, theme, theme.label())
                                    .changed()
                                {
                                    self.applied_dark = None;
                                    if theme == Theme::System {
                                        self.system_dark = detect_system_dark();
                                    }
                                    ui.ctx().request_repaint();
                                }
                            }
                        });
                    ui.label("Theme:");
                });
            });
        });
    }

    /// The export toolbar: a fixed second row directly below the
    /// navigation toolbar, so the buttons keep a constant position no
    /// matter how long the current file name is.
    fn export_bar(&mut self, ui: &mut egui::Ui) {
        let has_payloads = self.card.as_ref().is_some_and(|c| !c.payloads.is_empty());
        let has_book = self.card.as_ref().is_some_and(|c| {
            let idx = self.display_chunk.min(c.payloads.len().saturating_sub(1));
            c.payloads.get(idx).is_some_and(crate::card::has_lorebook)
        });
        let mut export: Option<ExportKind> = None;
        egui::Panel::top("export_bar").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.add_enabled_ui(has_payloads, |ui| {
                    if ui
                        .button("Export Character")
                        .on_hover_text("Write the character data (without any lorebook) to <image name>.json next to the image")
                        .clicked()
                    {
                        export = Some(ExportKind::Character);
                    }
                    ui.add_enabled_ui(has_book, |ui| {
                        if ui
                            .button("Export Lorebook")
                            .on_hover_text(if has_book {
                                "Write the embedded lorebook in its own character_book format to <lorebook name>.json in the image folder"
                            } else {
                                "The displayed chunk has no embedded lorebook"
                            })
                            .clicked()
                        {
                            export = Some(ExportKind::Lorebook);
                        }
                        if ui
                            .button("Export World Info")
                            .on_hover_text(if has_book {
                                "Write the embedded lorebook converted to a standalone SillyTavern World Info file (entries dictionary) for SillyTavern's World Info panel"
                            } else {
                                "The displayed chunk has no embedded lorebook"
                            })
                            .clicked()
                        {
                            export = Some(ExportKind::WorldInfo);
                        }
                    });
                    if ui
                        .button("Export All")
                        .on_hover_text("Write the complete card data, including any lorebook, to <image name>.json next to the image")
                        .clicked()
                    {
                        export = Some(ExportKind::All);
                    }
                });
            });
        });
        if let Some(kind) = export {
            self.export(kind);
        }
    }

    /// Confirmation modal for actions that discard unsaved changes
    /// (PLAN2.md: the user must confirm losing data). Escape or a click
    /// outside cancels and keeps editing.
    fn confirm_modal(&mut self, ui: &mut egui::Ui) {
        let Some(action) = self.confirm else {
            return;
        };
        let response = egui::Modal::new(ui.make_persistent_id("confirm_discard")).show(
            ui.ctx(),
            |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(4.0);
                    ui.strong("There are unsaved changes");
                    ui.label("Discard the unsaved changes and continue?");
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button("Discard changes").clicked() {
                            self.perform(action, ui.ctx());
                            self.confirm = None;
                            ui.close();
                        }
                        if ui.button("Continue editing").clicked() {
                            self.confirm = None;
                            ui.close();
                        }
                    });
                    ui.add_space(4.0);
                });
            },
        );
        // Escape or click outside: keep editing.
        if response.should_close() {
            self.confirm = None;
        }
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        let Some((text, is_error)) = self.status.clone() else {
            return;
        };
        egui::Panel::bottom("status").show(ui, |ui| {
            ui.horizontal(|ui| {
                if is_error {
                    ui.colored_label(ui.visuals().warn_fg_color, text);
                } else {
                    ui.label(text);
                }
                if ui.small_button("Dismiss").clicked() {
                    self.status = None;
                }
            });
        });
    }

    fn data_panel(&mut self, ui: &mut egui::Ui) {
        // Edit Fields mode (PLAN2.md): the displayed fields are replaced
        // with inline edit fields and multiline boxes.
        if self.edit_mode && self.card.is_some() {
            self.edit_panel(ui);
            return;
        }
        let Some(card) = self.card.as_ref() else {
            egui::Panel::right("data").show(ui, |ui| {
                ui.weak("Open files or a folder from the File menu.");
            });
            return;
        };
        let display_chunk = &mut self.display_chunk;
        let scroll_pin = &mut self.scroll_pin;
        #[cfg(test)]
        let last_scroll_id = &mut self.last_scroll_id;
        let force_top = *scroll_pin > 0;
        egui::Panel::right("data")
            .resizable(true)
            .default_size(460.0)
            .min_size(240.0)
            .show(ui, |ui| {
                // Stable id across cards. The scroll reset is done
                // deterministically while the pin is active: purge the
                // ScrollArea's persisted state (offset, kinetic velocity,
                // animation targets), pin the offset to 0, and consume
                // residual wheel smoothing, so a freshly loaded tall card
                // cannot end up displayed halfway down.
                let scroll_id = ui.make_persistent_id(egui::IdSalt::new("card_fields"));
                #[cfg(test)]
                {
                    *last_scroll_id = Some(scroll_id);
                }
                if force_top {
                    ui.ctx()
                        .data_mut(|d| d.remove::<egui::containers::scroll_area::State>(scroll_id));
                }
                let mut scroll = ScrollArea::vertical()
                    .id_salt("card_fields")
                    .auto_shrink([false, false]);
                if force_top {
                    scroll = scroll.vertical_scroll_offset(0.0);
                }
                scroll.show(ui, |ui| {
                    for warning in &card.warnings {
                        warning_block(ui, warning);
                    }
                    if card.payloads.is_empty() {
                        warning_block(ui, "No character card data in this file.");
                        return;
                    }
                    let selected = (*display_chunk).min(card.payloads.len() - 1);
                    if card.payloads.len() > 1 {
                        ui.horizontal(|ui| {
                            ui.strong("Embedded chunk:");
                            egui::ComboBox::from_id_salt("chunk_select")
                                .selected_text(card.payloads[selected].label())
                                .show_ui(ui, |ui| {
                                    for (i, payload) in card.payloads.iter().enumerate() {
                                        if ui
                                            .selectable_label(i == selected, payload.label())
                                            .clicked()
                                            && *display_chunk != i
                                        {
                                            *display_chunk = i;
                                            *scroll_pin = SCROLL_PIN_FRAMES;
                                        }
                                    }
                                });
                        });
                        ui.weak(
                            "Duplicate chunks can hold different data; pick the one to display.",
                        );
                    } else {
                        ui.weak(card.payloads[selected].label());
                    }
                    ui.add_space(4.0);
                    let idx = (*display_chunk).min(card.payloads.len() - 1);
                    let payload = &card.payloads[idx];
                    for field in crate::card::fields(&payload.data, payload.spec) {
                        field_block(ui, &field);
                    }
                    raw_json_block(ui, payload);
                });
                if force_top {
                    // Drop adjustments made during this frame (leftover
                    // momentum, queued scroll-requests) before storing.
                    ui.ctx()
                        .data_mut(|d| d.remove::<egui::containers::scroll_area::State>(scroll_id));
                    // Consume any wheel smoothing still queued for this
                    // frame (the ScrollArea may have already applied part
                    // of it; the state purge above undoes that).
                    ui.ctx().input_mut(|i| i.smooth_scroll_delta = Vec2::ZERO);
                    // Keep pinning for the frame budget so decaying wheel
                    // momentum cannot scroll the new card off the top.
                    *scroll_pin = scroll_pin.saturating_sub(1);
                    ui.ctx().request_repaint();
                }
            });
    }

    /// The data panel in Edit Fields mode: the editable fields of the
    /// displayed chunk as widgets; every change lands in `self.edits`.
    /// V1/V2 chunks upgrade to V3 as soon as they are edited (the
    /// upgrade itself is an edit and can be saved immediately).
    fn edit_panel(&mut self, ui: &mut egui::Ui) {
        // Snapshot everything needed from the card so `self.edits` can
        // be mutated while rendering.
        let Some(card) = self.card.as_ref() else {
            return;
        };
        let idx = self.display_chunk.min(card.payloads.len().saturating_sub(1));
        let spec = card.payloads[idx].spec;
        let warnings = card.warnings.clone();
        let chunk_count = card.payloads.len();
        let payload_label = card.payloads[idx].label();
        let labels: Vec<String> = card.payloads.iter().map(|p| p.label()).collect();
        let upgraded = matches!(
            spec,
            crate::card::SpecVersion::V1 | crate::card::SpecVersion::V2
        );
        if upgraded && !self.edits.contains_key(&idx) {
            let data = card.payloads[idx].data.clone();
            self.edits.insert(
                idx,
                crate::card::ChunkEdit {
                    data,
                    spec: crate::card::SpecVersion::V3,
                    raw: None,
                },
            );
        }
        let mut data = self
            .edits
            .get(&idx)
            .map(|e| e.data.clone())
            .unwrap_or_else(|| card.payloads[idx].data.clone());
        let spec_after = if upgraded {
            crate::card::SpecVersion::V3
        } else {
            spec
        };

        let force_top = self.scroll_pin > 0;
        egui::Panel::right("data")
            .resizable(true)
            .default_size(460.0)
            .min_size(240.0)
            .show(ui, |ui| {
                let scroll_id = ui.make_persistent_id(egui::IdSalt::new("card_fields_edit"));
                if force_top {
                    ui.ctx()
                        .data_mut(|d| d.remove::<egui::containers::scroll_area::State>(scroll_id));
                }
                let mut scroll = ScrollArea::vertical()
                    .id_salt("card_fields_edit")
                    .auto_shrink([false, false]);
                if force_top {
                    scroll = scroll.vertical_scroll_offset(0.0);
                }
                scroll.show(ui, |ui| {
                    for warning in &warnings {
                        warning_block(ui, warning);
                    }
                    if chunk_count > 1 {
                        ui.horizontal(|ui| {
                            ui.strong("Embedded chunk:");
                            egui::ComboBox::from_id_salt("chunk_select_edit")
                                .selected_text(&labels[idx])
                                .show_ui(ui, |ui| {
                                    for (i, label) in labels.iter().enumerate() {
                                        if ui
                                            .selectable_label(i == idx, label)
                                            .clicked()
                                            && idx != i
                                        {
                                            self.display_chunk = i;
                                            self.scroll_pin = SCROLL_PIN_FRAMES;
                                        }
                                    }
                                });
                        });
                        ui.weak(
                            "Duplicate chunks can hold different data; pick the one to edit.",
                        );
                    } else {
                        ui.weak(&payload_label);
                    }
                    ui.weak(format!("Editing as {}", spec_after.label()));
                    ui.add_space(4.0);
                    let mut changed_any = false;
                    for field in edit::edit_fields(spec_after) {
                        changed_any |= editable_field(ui, field, &mut data, "edit_fields");
                    }
                    if changed_any {
                        self.edits.insert(
                            idx,
                            crate::card::ChunkEdit {
                                data,
                                spec: spec_after,
                                raw: None,
                            },
                        );
                    }
                    ui.add_space(4.0);
                    ui.weak(
                        "Lorebook/worldbook entries and extensions are not editable here.",
                    );
                });
                if force_top {
                    ui.ctx()
                        .data_mut(|d| d.remove::<egui::containers::scroll_area::State>(scroll_id));
                    ui.ctx().input_mut(|i| i.smooth_scroll_delta = Vec2::ZERO);
                    self.scroll_pin = self.scroll_pin.saturating_sub(1);
                    ui.ctx().request_repaint();
                }
            });
    }

    fn image_panel(&mut self, ui: &mut egui::Ui) {
        egui::CentralPanel::default().show(ui, |ui| {
            let outer = ui.available_rect_before_wrap();
            let texture = self.texture_for(ui);
            let path = match self.files.get(self.index) {
                Some(CardSource::File(path)) => Some(path.clone()),
                _ => None,
            };
            let error = if self.image_override.is_some() || self.current_image.is_some() {
                self.override_error.clone()
            } else {
                path.as_ref().and_then(|p| self.texture_errors.get(p).cloned())
            };

            match texture {
                Some(tex) => {
                    let avail = outer.size();
                    let tex_size = tex.size_vec2();
                    if avail.x > 0.0 && avail.y > 0.0 {
                        let fit = (avail.x / tex_size.x).min(avail.y / tex_size.y);
                        let disp = tex_size * fit * self.zoom;

                        // Wheel zoom while hovering the image area.
                        let hovered = ui.rect_contains_pointer(outer);
                        if hovered {
                            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
                            if scroll != 0.0 {
                                self.zoom = (self.zoom * (1.0 + scroll * 0.0015)).clamp(0.1, 40.0);
                            }
                        }

                        let (rect, response) =
                            ui.allocate_exact_size(avail, Sense::click_and_drag());
                        if response.dragged() {
                            self.pan += response.drag_delta();
                        }
                        if response.double_clicked() {
                            self.zoom = 1.0;
                            self.pan = Vec2::ZERO;
                        }
                        let img_rect = egui::Rect::from_center_size(
                            rect.center() + self.pan,
                            disp.max(Vec2::splat(1.0)),
                        );
                        ui.put(
                            img_rect,
                            egui::Image::from_texture(&tex)
                                .fit_to_exact_size(disp)
                                .sense(Sense::hover()),
                        );
                    }
                }
                None => {
                    if let Some(err) = error {
                        warning_block(ui, &err);
                    } else {
                        ui.centered_and_justified(|ui| {
                            ui.heading("zd-ccv2");
                            ui.weak("Open character cards via File > Open Files... or File > Open Folder...");
                        });
                    }
                }
            }
        });
    }
}

fn warning_block(ui: &mut egui::Ui, text: &str) {
    let warn = ui.visuals().warn_fg_color;
    egui::Frame::group(ui.style())
        .stroke(egui::Stroke::new(1.0, warn.linear_multiply(0.6)))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Warning").strong().color(warn));
                ui.label(text);
            });
        });
    ui.add_space(4.0);
}

fn field_block(ui: &mut egui::Ui, field: &crate::card::Field) {
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.strong(field.label);
            if matches!(field.value, FieldValue::Empty) {
                ui.weak("(not set)");
            }
        });
        match &field.value {
            FieldValue::Empty => {}
            FieldValue::Text(s) => {
                ui.separator();
                selectable_text(ui, s);
            }
            FieldValue::Dialogue(parts) => {
                ui.separator();
                for (i, part) in parts.iter().enumerate() {
                    if parts.len() > 1 {
                        ui.add_space(2.0);
                        ui.weak(format!("Conversation {}", i + 1));
                    }
                    selectable_text(ui, part);
                }
            }
            FieldValue::Strings(items) => {
                ui.separator();
                for (i, item) in items.iter().enumerate() {
                    if items.len() > 1 {
                        ui.add_space(2.0);
                        ui.weak(format!("#{}", i + 1));
                    }
                    selectable_text(ui, item);
                }
            }
            FieldValue::Lorebook(book) => {
                ui.separator();
                lorebook_blocks(ui, book);
            }
            FieldValue::Json(value) => {
                ui.separator();
                let pretty = serde_json::to_string_pretty(value).unwrap_or_default();
                selectable_text(ui, &pretty);
            }
        }
    });
    ui.add_space(4.0);
}

fn lorebook_blocks(ui: &mut egui::Ui, book: &serde_json::Value) {
    if let Some(name) = book.get("name").and_then(|v| v.as_str()) {
        if !name.is_empty() {
            ui.label(RichText::new(name).italics());
        }
    }
    let Some(entries) = book.get("entries").and_then(|v| v.as_array()) else {
        selectable_text(ui, &serde_json::to_string_pretty(book).unwrap_or_default());
        return;
    };
    ui.weak(format!("{} entries", entries.len()));
    for (i, entry) in entries.iter().enumerate() {
        let comment = entry
            .get("comment")
            .and_then(|v| v.as_str())
            .or_else(|| entry.get("name").and_then(|v| v.as_str()))
            .map(|s| s.to_string());
        let keys = entry
            .get("keys")
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|k| k.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_default();
        let title = match (comment, keys.is_empty()) {
            (Some(c), false) => format!("[{}] {c}", i + 1),
            (Some(c), true) => format!("[{}] {c}", i + 1),
            (None, _) => format!("[{}] {keys}", i + 1),
        };
        egui::CollapsingHeader::new(title).show(ui, |ui| {
            if !keys.is_empty() {
                ui.weak(format!("Keys: {keys}"));
            }
            if let Some(content) = entry.get("content").and_then(|v| v.as_str()) {
                selectable_text(ui, content);
            }
        });
    }
}

fn raw_json_block(ui: &mut egui::Ui, payload: &crate::card::CardPayload) {
    ui.add_space(2.0);
    let title = format!("Raw JSON ({})", payload.kind.keyword());
    egui::CollapsingHeader::new(RichText::new(title).weak()).show(ui, |ui| {
        let pretty = serde_json::to_string_pretty(&payload.raw).unwrap_or_default();
        selectable_text(ui, &pretty);
    });
}

fn selectable_text(ui: &mut egui::Ui, text: &str) {
    ui.add(
        egui::Label::new(RichText::new(text).monospace())
            .selectable(true)
            .wrap_mode(egui::TextWrapMode::Wrap),
    );
}

/// A multiline edit box inside a vertically resizable container: the
/// drag handle grows it, the width is fixed to the current panel
/// width (and tracks panel resizes), and the default height matches
/// the plain three-row edit box exactly (the container starts small
/// and auto-expands to the edit box's natural height; the id salt is
/// versioned so persisted sizes from older builds are discarded).
fn resizable_multiline(
    ui: &mut egui::Ui,
    field_id: (&str, &str),
    text: &mut String,
) -> egui::Response {
    let width = ui.available_width();
    let line_h = ui.text_style_height(&egui::TextStyle::Body);
    let edit = egui::TextEdit::multiline(text)
        .desired_rows(3)
        .desired_width(f32::INFINITY)
        .id_salt(egui::IdSalt::new(field_id));
    egui::Resize::default()
        .id_salt(egui::IdSalt::new(("edit2", field_id.0, field_id.1, "resize")))
        .resizable([false, true])
        .min_width(width)
        .max_width(width)
        .min_height(line_h)
        .default_size([width, line_h])
        .show(ui, |ui| ui.add(edit))
}

/// One editable field block (PLAN2.md, Editing): inline widgets writing
/// straight into the chunk's data JSON. Returns whether anything
/// changed this frame.
fn editable_field(
    ui: &mut egui::Ui,
    field: &EditField,
    data: &mut serde_json::Value,
    group: &str,
) -> bool {
    let mut changed = false;
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.strong(field.label);
        ui.add_space(2.0);
        match field.kind {
            EditKind::Single => {
                let mut s = edit::get_string(data, field.pointer);
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut s)
                            .id_salt(egui::IdSalt::new((group, field.pointer))),
                    )
                    .changed()
                {
                    edit::set_string(data, field.pointer, &s);
                    changed = true;
                }
            }
            EditKind::Multi => {
                let mut s = edit::get_string(data, field.pointer);
                let response = resizable_multiline(
                    ui,
                    (group, field.pointer),
                    &mut s,
                );
                if response.changed() {
                    edit::set_string(data, field.pointer, &s);
                    changed = true;
                }
            }
            EditKind::StList => {
                // One box, items separated by blank lines (PLAN2.md),
                // vertically resizable like the multiline fields.
                let mut text = edit::st_list_to_text(&edit::get_list(data, field.pointer));
                let response = resizable_multiline(
                    ui,
                    (group, field.pointer),
                    &mut text,
                );
                if response.changed() {
                    edit::set_list(data, field.pointer, edit::st_list_from_text(&text));
                    changed = true;
                }
            }
            EditKind::AiccList => {
                // One box per item, following the AICC structure; items
                // can be removed and added (PLAN2.md: AICC list items
                // follow the AICC specification).
                let mut items = edit::get_list(data, field.pointer);
                let mut list_changed = false;
                let mut i = 0;
                while i < items.len() {
                    let mut removed = false;
                    ui.horizontal(|ui| {
                        let mut s = items[i].clone();
                        if ui
                            .add(
                                egui::TextEdit::multiline(&mut s)
                                    .desired_rows(2)
                                    .id_salt(egui::IdSalt::new((group, field.pointer, i))),
                            )
                            .changed()
                        {
                            items[i] = s;
                            list_changed = true;
                        }
                        if ui
                            .small_button("x")
                            .on_hover_text("Remove this item")
                            .clicked()
                        {
                            items.remove(i);
                            list_changed = true;
                            removed = true;
                        }
                    });
                    if !removed {
                        i += 1;
                    }
                }
                if ui.small_button("+ Add item").clicked() {
                    items.push(String::new());
                    list_changed = true;
                }
                if list_changed {
                    edit::set_list(data, field.pointer, items);
                    changed = true;
                }
            }
        }
    });
    ui.add_space(4.0);
    changed
}

pub fn run() -> eframe::Result {
    let args = Cli::parse();
    let files = if args.paths.is_empty() {
        Vec::new()
    } else {
        crate::files::collect_png_files(&args.paths)
    };

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            // Window title; the storage identity (app_id) stays
            // "zd-ccv" so persisted state (theme) survives the rename.
            .with_title("zd-ccv2")
            .with_app_id("zd-ccv")
            .with_inner_size([1150.0, 720.0]),
        ..Default::default()
    };
    eframe::run_native(
        "zd-ccv2",
        options,
        Box::new(move |cc| Ok(Box::new(Viewer::new(cc, files)))),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::{engine::general_purpose::STANDARD, Engine as _};
    use egui::{
        containers::scroll_area::State, Event, Modifiers, MouseWheelUnit, Pos2, RawInput, Rect,
    };

    fn chunk(typ: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&(body.len() as u32).to_be_bytes());
        out.extend_from_slice(typ);
        out.extend_from_slice(body);
        out.extend_from_slice(&[0, 0, 0, 0]);
        out
    }

    fn png_card(name: &str, description: &str) -> Vec<u8> {
        let json = serde_json::json!({
            "spec": "chara_card_v2",
            "spec_version": "2.0",
            "data": {
                "name": name,
                "description": description,
                "personality": "calm",
                "scenario": "",
                "first_mes": "",
                "mes_example": "",
                "creator_notes": "",
                "system_prompt": "",
                "post_history_instructions": "",
                "alternate_greetings": [],
                "tags": [],
                "creator": "",
                "character_version": "",
                "extensions": {}
            }
        });
        let payload = STANDARD.encode(json.to_string());
        let mut body = b"chara".to_vec();
        body.push(0);
        body.extend_from_slice(payload.as_bytes());
        let mut out = vec![0x89u8, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
        out.extend_from_slice(&chunk(b"IHDR", &[0u8; 13]));
        out.extend_from_slice(&chunk(b"IDAT", b"fake"));
        out.extend_from_slice(&chunk(b"tEXt", &body));
        out.extend_from_slice(&chunk(b"IEND", b""));
        out
    }

    fn temp_card(tag: &str, name: &str, words: usize) -> PathBuf {
        let description = (0..words)
            .map(|i| format!("alpha{i} beta gamma"))
            .collect::<Vec<_>>()
            .join(" ");
        let mut path = std::env::temp_dir();
        path.push(format!("zd-ccv-scroll-{tag}-{}.png", std::process::id()));
        std::fs::write(&path, png_card(name, &description)).unwrap();
        path
    }

    fn make_viewer(files: Vec<PathBuf>) -> Viewer {
        let first = crate::card::load(&files[0]);
        let mut viewer = Viewer {
            files: files.into_iter().map(CardSource::File).collect(),
            index: 0,
            card: None,
            textures: HashMap::new(),
            texture_errors: HashMap::new(),
            theme: Theme::Light,
            system_dark: false,
            applied_dark: None,
            zoom: 1.0,
            pan: Vec2::ZERO,
            display_chunk: 0,
            scroll_pin: 0,
            status: None,
            about_open: false,
            updater: None,
            update_result: None,
            last_scroll_id: None,
            pending_dialog: None,
            startup_dialog_done: true,
            edit_mode: false,
            edits: BTreeMap::new(),
            confirm: None,
            save_dialog: None,
            image_override: None,
            override_texture: None,
            override_error: None,
            reject_modal: None,
            current_image: None,
            last_pick_dir: None,
            new_card_pending: None,
            new_card_choice_open: false,
        };
        viewer.card = Some(first);
        viewer
    }

    fn frame(ctx: &egui::Context, viewer: &mut Viewer, t: f64, events: Vec<Event>) {
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 600.0))),
            time: Some(t),
            events,
            ..Default::default()
        };
        let full_output = ctx.run_ui(raw, |ui| viewer.data_panel(ui));
        // Headless harness: there is no GPU, so drop texture deltas
        // explicitly (font atlas etc.) to satisfy egui's debug assert.
        let mut delta = full_output.textures_delta;
        delta.clear();
        drop(delta);
    }

    fn scroll_offset(ctx: &egui::Context, viewer: &Viewer) -> f32 {
        let id = viewer.last_scroll_id.expect("panel must render");
        State::load(ctx, id)
            .map(|s| s.clamped_offset().y)
            .unwrap_or(0.0)
    }

    fn wheel(in_panel: Pos2) -> Vec<Event> {
        vec![
            Event::PointerMoved(in_panel),
            Event::MouseWheel {
                unit: MouseWheelUnit::Point,
                delta: Vec2::new(0.0, -400.0),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Wheel,
                modifiers: Modifiers::NONE,
            },
        ]
    }

    /// Regression: converting an AICC chunk to ST changes the
    /// payload's `kind` in memory; the PNG writer must still match the
    /// file's `chara` chunk against the payload (via `file_kind`) and
    /// write the converted chunk. Without this, the edit was silently
    /// dropped and the saved file was a copy of the original
    /// (user report, v2.0.24).
    #[test]
    fn convert_to_st_then_save_writes_the_converted_chunk() {
        let path = std::path::Path::new("samples/test/Queen-Matilda.aicc.png");
        if !path.is_file() {
            eprintln!("fixture missing, skip");
            return;
        }
        let mut viewer = make_viewer(vec![path.to_path_buf()]);
        assert_eq!(
            viewer.card.as_ref().unwrap().payloads[0].spec,
            crate::card::SpecVersion::Aicc
        );
        viewer.convert_displayed(crate::card::SpecVersion::V3);
        assert!(viewer.dirty(), "conversion must dirty the card");

        let out = std::env::temp_dir().join(format!("repro-qm-{}.png", std::process::id()));
        viewer.save_to(out.clone());
        let saved = crate::card::load(&out);
        assert_eq!(saved.payloads.len(), 1, "converted chunk replaces the original");
        assert_eq!(saved.payloads[0].spec, crate::card::SpecVersion::V3);
        assert_eq!(saved.payloads[0].kind, crate::card::PayloadKind::Ccv3);
        assert_eq!(
            saved.payloads[0].data["name"],
            viewer.card.as_ref().unwrap().payloads[0].data["name"]
        );
        std::fs::remove_file(&out).ok();
    }

    #[test]
    fn export_buttons_write_files_next_to_the_card() {
        let dir = std::env::temp_dir().join(format!("zd-ccv-export-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let png = dir.join("hero.png");
        std::fs::write(&png, {
            let mut body = b"chara".to_vec();
            body.push(0);
            let json = serde_json::json!({
                "spec": "chara_card_v2",
                "spec_version": "2.0",
                "data": {
                    "name": "Hero",
                    "description": "d",
                    "character_book": {"name": "My World", "entries": [{"content": "x"}]}
                }
            });
            body.extend_from_slice(STANDARD.encode(json.to_string()).as_bytes());
            let mut out = vec![0x89u8, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
            out.extend_from_slice(&chunk(b"IHDR", &[0u8; 13]));
            out.extend_from_slice(&chunk(b"IDAT", b"fake"));
            out.extend_from_slice(&chunk(b"tEXt", &body));
            out.extend_from_slice(&chunk(b"IEND", b""));
            out
        })
        .unwrap();

        let mut viewer = make_viewer(vec![png.clone()]);
        viewer.status = None;

        viewer.export(ExportKind::Character);
        let text = std::fs::read_to_string(dir.join("hero.json")).unwrap();
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert!(v["data"].get("character_book").is_none());
        assert_eq!(v["data"]["name"], "Hero");

        viewer.export(ExportKind::Lorebook);
        let text = std::fs::read_to_string(dir.join("My World.json")).unwrap();
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        // Export Lorebook keeps the character_book format.
        assert_eq!(v["name"], "My World");
        assert!(v["entries"].is_array());

        viewer.export(ExportKind::WorldInfo);
        let text = std::fs::read_to_string(dir.join("My World.json")).unwrap();
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        // Export World Info converts it to the entries dictionary.
        assert!(v["entries"].is_object());
        assert_eq!(v["entries"]["0"]["content"], "x");

        viewer.export(ExportKind::All);
        let text = std::fs::read_to_string(dir.join("hero.json")).unwrap();
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert!(v["data"]["character_book"].is_object());

        assert!(
            !viewer.status.as_ref().unwrap().1,
            "exports reported errors"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn unnamed_lorebook_exports_as_character_lore_json() {
        let dir = std::env::temp_dir().join(format!("zd-ccv-lore-fallback-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let png = dir.join("main_dia-4475d1c2c371_spec_v2.png");
        let mut body = b"chara".to_vec();
        body.push(0);
        let json = serde_json::json!({
            "spec": "chara_card_v2",
            "spec_version": "2.0",
            "data": {
                "name": "Dia",
                "description": "d",
                "character_book": {"name": "", "entries": [{"content": "x"}]}
            }
        });
        body.extend_from_slice(STANDARD.encode(json.to_string()).as_bytes());
        let mut out = vec![0x89u8, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
        out.extend_from_slice(&chunk(b"IHDR", &[0u8; 13]));
        out.extend_from_slice(&chunk(b"IDAT", b"fake"));
        out.extend_from_slice(&chunk(b"tEXt", &body));
        out.extend_from_slice(&chunk(b"IEND", b""));
        std::fs::write(&png, out).unwrap();

        let mut viewer = make_viewer(vec![png]);
        viewer.export(ExportKind::Lorebook);
        let text = std::fs::read_to_string(dir.join("Dia_lore.json")).unwrap();
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v["name"], "Dia");
        let expected = format!(
            "Exported: {} (overwrites existing files)",
            dir.join("Dia_lore.json").display()
        );
        assert_eq!(viewer.status.as_ref().unwrap().0, expected);

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn about_modal_opens_and_closes_on_escape() {
        let a = temp_card("am", "Alice", 20);
        let ctx = egui::Context::default();
        let mut viewer = make_viewer(vec![a.clone()]);

        let about_frame = |viewer: &mut Viewer, t: f64, events: Vec<Event>| {
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 600.0))),
                time: Some(t),
                events,
                ..Default::default()
            };
            let out = ctx.run_ui(raw, |ui| viewer.about_modal(ui));
            let mut delta = out.textures_delta;
            delta.clear();
        };

        // Closed by default; rendering while closed is a no-op.
        assert!(!viewer.about_open);
        about_frame(&mut viewer, 0.0, vec![]);
        assert!(!viewer.about_open);

        // Opening it keeps it open across frames without input.
        viewer.about_open = true;
        about_frame(&mut viewer, 1.0 / 60.0, vec![]);
        assert!(
            viewer.about_open,
            "modal must stay open without dismiss input"
        );

        // Escape closes it.
        about_frame(
            &mut viewer,
            2.0 / 60.0,
            vec![Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
        );
        assert!(!viewer.about_open, "escape must close the About dialog");

        std::fs::remove_file(a).ok();
    }

    #[test]
    fn save_with_image_replacement_writes_new_image_and_edits() {
        // The card: one V2 chunk. The replacement image: a different
        // (fake) image body with its own stray card chunk, which must
        // be stripped.
        let dir = std::env::temp_dir().join(format!("zd-ccv-imgsave-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let card_png = dir.join("hero.png");
        std::fs::write(&card_png, png_card("Hero", "d")).unwrap();

        let replacement = {
            let mut body = b"chara".to_vec();
            body.push(0);
            let json = serde_json::json!({"name": "Other", "description": "x"});
            body.extend_from_slice(STANDARD.encode(json.to_string()).as_bytes());
            let mut out = vec![0x89u8, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
            out.extend_from_slice(&chunk(b"IHDR", &[0u8; 13]));
            out.extend_from_slice(&chunk(b"IDAT", b"new-image-data"));
            out.extend_from_slice(&chunk(b"tEXt", &body));
            out.extend_from_slice(&chunk(b"IEND", b""));
            out
        };

        let mut viewer = make_viewer(vec![card_png]);
        viewer.display_chunk = 0;
        let data = viewer.card.as_ref().unwrap().payloads[0].data.clone();
        viewer.edits.insert(
            0,
            crate::card::ChunkEdit {
                data: serde_json::json!({"name": "Heroa", "description": "d"}),
                spec: crate::card::SpecVersion::V2,
                raw: None,
            },
        );
        viewer.image_override = Some(replacement);

        let out_path = dir.join("out.st.00.png");
        viewer.save_to(out_path.clone());

        let saved = crate::card::load(&out_path);
        assert_eq!(saved.payloads.len(), 1, "replacement image's chunk stripped");
        assert_eq!(saved.payloads[0].data["name"], "Heroa");
        let bytes = std::fs::read(&out_path).unwrap();
        assert!(bytes
            .windows(b"new-image-data".len())
            .any(|w| w == b"new-image-data"));
        assert!(!bytes
            .windows(b"fake-image-data".len())
            .any(|w| w == b"fake-image-data"));
        assert!(
            !viewer.dirty(),
            "saving destroys the restore data (override + edits)"
        );

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn blank_chunks_are_ready_for_editing() {
        let st = crate::convert::blank_st_raw();
        assert_eq!(st["spec"], serde_json::json!("chara_card_v3"));
        assert_eq!(st["data"]["name"], serde_json::json!(""));
        assert_eq!(st["data"]["alternate_greetings"], serde_json::json!([]));

        let aicc = crate::convert::blank_aicc_raw();
        assert_eq!(aicc["spec"], serde_json::json!("aicc_card"));
        assert_eq!(aicc["data"]["personality"]["core"], serde_json::json!(""));
        assert!(aicc["id"].as_str().is_some_and(|id| !id.is_empty()));
    }

    fn blank_new_card(image_path: PathBuf) -> NewCard {
        let raw = crate::convert::blank_st_raw();
        let payload = crate::card::CardPayload {
            kind: crate::card::PayloadKind::Ccv3,
            file_kind: crate::card::PayloadKind::Ccv3,
            spec: crate::card::SpecVersion::V3,
            data: raw["data"].clone(),
            raw: raw.clone(),
            chunk_index: 0,
            chunk_total: 1,
        };
        NewCard {
            card: crate::card::CardFile {
                path: image_path.clone(),
                warnings: Vec::new(),
                payloads: vec![payload],
            },
            image: test_png_image(),
            image_path,
        }
    }

    /// A minimal valid PNG body for tests (no card chunks).
    fn test_png_image() -> Vec<u8> {
        let mut out = vec![0x89u8, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
        out.extend_from_slice(&chunk(b"IHDR", &[0u8; 13]));
        out.extend_from_slice(&chunk(b"IDAT", b"new-image-data"));
        out.extend_from_slice(&chunk(b"IEND", b""));
        out
    }

    #[test]
    fn new_card_lifecycle_insert_and_discard_on_step() {
        let a = temp_card("nca", "Alice", 5);
        let b = temp_card("ncb", "Bella", 5);
        let mut viewer = make_viewer(vec![a.clone(), b.clone()]);

        // Creating a new card inserts it directly after the current
        // file and advances the selection (PLAN2.md).
        viewer.insert_new_card(blank_new_card(a.clone()));
        assert_eq!(viewer.files.len(), 3);
        assert_eq!(viewer.index, 1);
        assert!(viewer.current_is_new());
        assert!(viewer.dirty(), "a new card is savable immediately");
        assert!(viewer.file_name().contains("(unsaved)"));

        // Stepping forward away from it discards it: [A, B], B at 1.
        let ctx = egui::Context::default();
        viewer.perform(PendingAction::Step(1), &ctx);
        assert_eq!(viewer.files.len(), 2);
        assert_eq!(viewer.index, 1);
        assert!(!viewer.current_is_new());
        assert!(!viewer.dirty());

        // Back to A, insert again, then step backward: the new card is
        // discarded and A is selected.
        viewer.perform(PendingAction::Step(-1), &ctx);
        assert_eq!(viewer.index, 0);
        viewer.insert_new_card(blank_new_card(a.clone()));
        assert_eq!(viewer.files.len(), 3);
        assert_eq!(viewer.index, 1);
        viewer.perform(PendingAction::Step(-1), &ctx);
        assert_eq!(viewer.files.len(), 2);
        assert_eq!(viewer.index, 0);
        assert!(!viewer.current_is_new());

        std::fs::remove_file(a).ok();
        std::fs::remove_file(b).ok();
    }

    #[test]
    fn saving_a_new_card_turns_it_into_a_file_entry() {
        let dir = std::env::temp_dir().join(format!("zd-ccv-newsave-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let image_path = dir.join("base.png");
        std::fs::write(&image_path, b"png").unwrap();

        let mut viewer = make_viewer(vec![image_path.clone()]);
        viewer.insert_new_card(blank_new_card(image_path.clone()));
        viewer.edits.insert(
            0,
            crate::card::ChunkEdit {
                data: serde_json::json!({"name": "Nova", "description": ""}),
                spec: crate::card::SpecVersion::V3,
                raw: None,
            },
        );

        let out = dir.join("Nova.st.00.png");
        viewer.save_to(out.clone());

        let saved = crate::card::load(&out);
        assert_eq!(saved.payloads.len(), 1);
        assert_eq!(saved.payloads[0].data["name"], "Nova");
        assert_eq!(viewer.files.len(), 2, "new entry became a file entry");
        assert!(!viewer.current_is_new());
        assert!(!viewer.dirty());
        assert_eq!(
            viewer.status.as_ref().map(|(m, _)| m.clone()),
            Some(format!("Saved: {}", out.display()))
        );

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn new_card_opens_in_edit_fields_mode() {
        let a = temp_card("nce", "Alice", 5);
        let mut viewer = make_viewer(vec![a.clone()]);
        viewer.finish_new_card(
            NewCardPending {
                image: test_png_image(),
                image_path: a.clone(),
                st: true,
            },
            None,
        );
        assert!(
            viewer.edit_mode,
            "a blank new card must be editable immediately"
        );
        assert!(viewer.current_is_new());
        assert_eq!(viewer.index, 1);
        assert_eq!(viewer.files.len(), 2);
        // The previous card's edits do not leak into the new card.
        assert!(viewer.edits.is_empty());

        std::fs::remove_file(a).ok();
    }

    #[test]
    fn quitting_discards_an_unsaved_new_card() {
        let a = temp_card("ncq", "Alice", 5);
        let mut viewer = make_viewer(vec![a.clone()]);
        viewer.insert_new_card(blank_new_card(a.clone()));
        assert!(viewer.dirty());

        // "Discard changes" on quit: the new card is removed, so the
        // close is no longer intercepted.
        let ctx = egui::Context::default();
        viewer.perform(PendingAction::Quit, &ctx);
        assert!(
            !viewer.dirty(),
            "after discarding, the quit must proceed (no re-confirmation loop)"
        );
        assert_eq!(viewer.files.len(), 1);

        std::fs::remove_file(a).ok();
    }

    #[test]
    fn dialog_start_dir_follows_picks_and_card() {
        let a = temp_card("dird", "Alice", 5);
        let mut viewer = make_viewer(vec![a.clone()]);
        let card_dir = a.parent().unwrap().to_path_buf();

        // Falls back to the current card's folder.
        assert_eq!(viewer.dialog_dir(), Some(card_dir.clone()));

        // A remembered pick wins.
        let other = std::env::temp_dir();
        viewer.remember_pick_dir(&other);
        assert_eq!(viewer.dialog_dir(), Some(other));

        // A new card's base image folder is the card folder.
        viewer.last_pick_dir = None;
        viewer.insert_new_card(blank_new_card(a.clone()));
        assert_eq!(viewer.current_card_dir(), Some(card_dir));

        std::fs::remove_file(a).ok();
    }

    #[test]
    fn tall_card_switch_shows_panel_at_top() {
        let a = temp_card("a", "Alice", 200);
        let b = temp_card("b", "Bella", 200);
        let ctx = egui::Context::default();
        let mut viewer = make_viewer(vec![a.clone(), b.clone()]);

        for i in 0..3 {
            frame(&ctx, &mut viewer, i as f64 / 60.0, vec![]);
        }
        assert_eq!(scroll_offset(&ctx, &viewer), 0.0, "fresh card at top");

        viewer.step(1);
        for i in 3..12 {
            frame(&ctx, &mut viewer, i as f64 / 60.0, vec![]);
            assert_eq!(
                scroll_offset(&ctx, &viewer),
                0.0,
                "switched to another tall card: panel must show the top (frame {i})"
            );
        }

        std::fs::remove_file(a).ok();
        std::fs::remove_file(b).ok();
    }

    #[test]
    fn switch_pins_top_despite_wheel_momentum() {
        let a = temp_card("c", "Alice", 200);
        let b = temp_card("d", "Bella", 200);
        let ctx = egui::Context::default();
        let mut viewer = make_viewer(vec![a.clone(), b.clone()]);

        let in_panel = Pos2::new(800.0, 300.0);
        // No pin is active in this fixture (viewer built without reload);
        // verify the harness scrolls at all.
        frame(&ctx, &mut viewer, 0.0, vec![Event::PointerMoved(in_panel)]);
        frame(&ctx, &mut viewer, 1.0 / 60.0, wheel(in_panel));
        for i in 2..10 {
            frame(
                &ctx,
                &mut viewer,
                i as f64 / 60.0,
                vec![Event::PointerMoved(in_panel)],
            );
        }
        let scrolled = scroll_offset(&ctx, &viewer);
        assert!(
            scrolled > 100.0,
            "harness sanity: wheel must move the offset, got {scrolled}"
        );

        // Switch cards while the pointer hovers the panel and the wheel
        // smoothing is still feeding the scroll area.
        viewer.step(1);
        frame(
            &ctx,
            &mut viewer,
            10.0 / 60.0,
            vec![Event::PointerMoved(in_panel)],
        );
        for i in 11..30 {
            frame(
                &ctx,
                &mut viewer,
                i as f64 / 60.0,
                vec![Event::PointerMoved(in_panel)],
            );
            assert_eq!(
                scroll_offset(&ctx, &viewer),
                0.0,
                "new card must stay at top despite wheel momentum (frame {i})"
            );
        }
        // After the pin budget expires, the fully decayed momentum must
        // no longer be able to move the panel away from the top.
        for i in 30..60 {
            frame(
                &ctx,
                &mut viewer,
                i as f64 / 60.0,
                vec![Event::PointerMoved(in_panel)],
            );
        }
        assert!(
            scroll_offset(&ctx, &viewer) < 2.0,
            "residual momentum after the pin window must be negligible, got {}",
            scroll_offset(&ctx, &viewer)
        );

        std::fs::remove_file(a).ok();
        std::fs::remove_file(b).ok();
    }
}

