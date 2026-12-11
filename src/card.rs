//! SillyTavern character card parser.
//!
//! Deliberately free of GUI dependencies so it can be unit tested against
//! the fixture set in `samples/`. Parses the card JSON embedded in PNG
//! `tEXt`/`zTXt`/`iTXt` chunks (keyword `chara` for V1/V2, `ccv3` for V3).
//! Only PNG files are loaded; other formats are ignored by the viewer.

use base64::{engine::general_purpose::STANDARD, Engine};
use flate2::read::ZlibDecoder;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

/// Where a card payload was embedded in the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PayloadKind {
    /// PNG tEXt chunk with keyword `chara` (V1/V2).
    Chara,
    /// PNG tEXt chunk with keyword `ccv3` (V3).
    Ccv3,
}

impl PayloadKind {
    pub fn keyword(self) -> &'static str {
        match self {
            PayloadKind::Chara => "chara",
            PayloadKind::Ccv3 => "ccv3",
        }
    }
}

/// Card specification version detected from the payload structure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpecVersion {
    V1,
    V2,
    V3,
    /// The AICC card format used by Rin Chat (`spec: "aicc_card"`),
    /// embedded in PNGs under the same `chara`/`ccv3` keywords.
    Aicc,
    Unknown,
}

impl SpecVersion {
    pub fn label(self) -> &'static str {
        match self {
            SpecVersion::V1 => "Character Card V1",
            SpecVersion::V2 => "Character Card V2",
            SpecVersion::V3 => "Character Card V3",
            SpecVersion::Aicc => "AICC Card",
            SpecVersion::Unknown => "Unknown card format",
        }
    }
}

/// One decoded card payload.
#[derive(Debug, Clone)]
pub struct CardPayload {
    pub kind: PayloadKind,
    pub spec: SpecVersion,
    /// The kind the payload was loaded from the file with. Edits and
    /// conversions may change `kind` (a converted chunk is displayed
    /// and saved as `ccv3`), but `file_kind` stays put: the PNG writer
    /// matches file chunks against it.
    pub file_kind: PayloadKind,
    /// The field object (`data` for V2/V3, the whole object for V1).
    pub data: serde_json::Value,
    /// The full decoded JSON as embedded in the file.
    pub raw: serde_json::Value,
    /// 0-based index of this chunk among chunks with the same keyword.
    pub chunk_index: usize,
    /// Total number of chunks with this keyword in the file.
    pub chunk_total: usize,
}

impl CardPayload {
    /// A human-readable label identifying the source chunk, e.g.
    /// `chara chunk 2 of 2 (Character Card V2)`.
    pub fn label(&self) -> String {
        let position = if self.chunk_total > 1 {
            format!(" {} of {}", self.chunk_index + 1, self.chunk_total)
        } else {
            String::new()
        };
        format!(
            "{}{} ({})",
            self.kind.keyword(),
            position,
            self.spec.label()
        )
    }
}

/// A card file loaded from disk: display payloads and non-fatal problems.
#[derive(Debug, Clone)]
pub struct CardFile {
    pub path: PathBuf,
    pub warnings: Vec<String>,
    /// Every successfully decoded card payload, ordered the way
    /// SillyTavern resolves them: `ccv3` chunks before `chara` chunks,
    /// and within a keyword in file order. The first entry is the one
    /// SillyTavern would use; viewers may offer the others for
    /// selection.
    pub payloads: Vec<CardPayload>,
}

const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];

/// Recognized card chunk kinds by (case-insensitive) keyword.
fn kind_for_keyword(keyword: &str) -> Option<PayloadKind> {
    if keyword.eq_ignore_ascii_case("chara") {
        Some(PayloadKind::Chara)
    } else if keyword.eq_ignore_ascii_case("ccv3") {
        Some(PayloadKind::Ccv3)
    } else {
        None
    }
}

/// Load a card from a PNG file. Never fails on malformed card data:
/// problems are collected as warnings.
pub fn load(path: &Path) -> CardFile {
    let mut warnings = Vec::new();
    let payloads = load_png_file(path, &mut warnings);
    CardFile {
        path: path.to_path_buf(),
        warnings,
        payloads,
    }
}

fn load_png_file(path: &Path, warnings: &mut Vec<String>) -> Vec<CardPayload> {
    let bytes = match fs::read(path) {
        Ok(b) => b,
        Err(e) => {
            warnings.push(format!("could not read file: {e}"));
            return Vec::new();
        }
    };
    let chunks = walk_text_chunks(&bytes, warnings);
    if chunks.is_empty() {
        warnings
            .push("image contains no character card data (no chara or ccv3 text chunks)".into());
        return Vec::new();
    }

    let mut payloads = Vec::new();
    for kind in [PayloadKind::Ccv3, PayloadKind::Chara] {
        let matching: Vec<&String> = chunks
            .iter()
            .filter(|(k, _)| *k == kind)
            .map(|(_, text)| text)
            .collect();
        if matching.is_empty() {
            continue;
        }
        // Keep every chunk: tools may add a second `chara` chunk with new
        // data, so the viewer offers a selection instead of discarding.
        for (i, text) in matching.iter().enumerate() {
            match decode_payload(text) {
                Ok(value) => payloads.push(classify(kind, value, i, matching.len())),
                Err(e) => warnings.push(format!(
                    "could not decode `{}` chunk {} of {}: {e}",
                    kind.keyword(),
                    i + 1,
                    matching.len()
                )),
            }
        }
    }
    payloads
}

/// Decode a base64 text payload into JSON.
fn decode_payload(text: &str) -> Result<serde_json::Value, String> {
    let trimmed = text.trim();
    let json_bytes = STANDARD
        .decode(trimmed)
        .map_err(|e| format!("base64 error: {e}"))?;
    let json_text =
        String::from_utf8(json_bytes).map_err(|e| format!("payload is not valid UTF-8: {e}"))?;
    serde_json::from_str(&json_text).map_err(|e| format!("JSON error: {e}"))
}

/// Determine the spec version of a decoded payload and extract its data.
fn classify(
    kind: PayloadKind,
    value: serde_json::Value,
    chunk_index: usize,
    chunk_total: usize,
) -> CardPayload {
    let spec = match value.get("spec").and_then(|s| s.as_str()) {
        Some("chara_card_v2") => SpecVersion::V2,
        Some("chara_card_v3") => SpecVersion::V3,
        Some("aicc_card") => SpecVersion::Aicc,
        None => {
            if value.is_object() && value.get("name").is_some() {
                SpecVersion::V1
            } else {
                SpecVersion::Unknown
            }
        }
        Some(_) => SpecVersion::Unknown,
    };
    let data = match spec {
        SpecVersion::V1 => value.clone(),
        SpecVersion::V2 | SpecVersion::V3 | SpecVersion::Aicc => value
            .get("data")
            .cloned()
            .unwrap_or(serde_json::Value::Null),
        SpecVersion::Unknown => serde_json::Value::Null,
    };
    CardPayload {
        kind,
        file_kind: kind,
        spec,
        data,
        raw: value,
        chunk_index,
        chunk_total,
    }
}

/// Walk every chunk of a PNG file and collect card-relevant text chunks.
///
/// Card data is stored *after* the image data, so the whole file is
/// scanned. CRC values are not verified. Truncated or malformed files
/// yield whatever was collected up to that point.
fn walk_text_chunks(data: &[u8], warnings: &mut Vec<String>) -> Vec<(PayloadKind, String)> {
    if !data.starts_with(&PNG_SIGNATURE) {
        warnings.push("file is not a valid PNG".into());
        return Vec::new();
    }
    let mut chunks = Vec::new();
    let mut i = PNG_SIGNATURE.len();
    while i + 8 <= data.len() {
        let len = u32::from_be_bytes([data[i], data[i + 1], data[i + 2], data[i + 3]]) as usize;
        let typ = &data[i + 4..i + 8];
        let body_start = i + 8;
        if body_start + len + 4 > data.len() {
            warnings.push("truncated chunk in PNG stream".into());
            break;
        }
        let body = &data[body_start..body_start + len];
        if let Some(kind) = text_chunk_keyword(typ, body).and_then(|kw| kind_for_keyword(&kw)) {
            let text = text_chunk_content(typ, body, warnings);
            chunks.push((kind, text));
        }
        if typ == b"IEND" {
            break;
        }
        i = body_start + len + 4; // skip body and CRC
    }
    chunks
}

/// The keyword of a text-type chunk, if it is one.
fn text_chunk_keyword(typ: &[u8], body: &[u8]) -> Option<String> {
    if !matches!(typ, b"tEXt" | b"zTXt" | b"iTXt") {
        return None;
    }
    let nul = body.iter().position(|&b| b == 0)?;
    Some(String::from_utf8_lossy(&body[..nul]).into_owned())
}

/// The (possibly decompressed) text content of a text-type chunk.
fn text_chunk_content(typ: &[u8], body: &[u8], warnings: &mut Vec<String>) -> String {
    let nul = match body.iter().position(|&b| b == 0) {
        Some(n) => n,
        None => return String::new(),
    };
    let rest = &body[nul + 1..];
    match typ {
        b"tEXt" => String::from_utf8_lossy(rest).into_owned(),
        b"zTXt" => {
            if rest.first() != Some(&0) {
                warnings.push("zTXt chunk uses an unsupported compression method".into());
                return String::new();
            }
            inflate(&rest[1..], warnings)
        }
        b"iTXt" => {
            // keyword NUL comp_flag comp_method lang NUL translated_keyword NUL text
            let compressed = rest.first() == Some(&1);
            let mut parts = rest[2.min(rest.len())..].splitn(3, |&b| b == 0);
            let _lang = parts.next();
            let text = parts.next().and_then(|_| parts.next());
            match text {
                Some(text) if compressed => inflate(text, warnings),
                Some(text) => String::from_utf8_lossy(text).into_owned(),
                None => {
                    warnings.push("malformed iTXt chunk".into());
                    String::new()
                }
            }
        }
        _ => String::new(),
    }
}

fn inflate(bytes: &[u8], warnings: &mut Vec<String>) -> String {
    let mut out = Vec::new();
    match ZlibDecoder::new(bytes).read_to_end(&mut out) {
        Ok(_) => String::from_utf8_lossy(&out).into_owned(),
        Err(e) => {
            warnings.push(format!("could not decompress text chunk: {e}"));
            String::new()
        }
    }
}

// ---------------------------------------------------------------------------
// Field model for the UI
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub enum FieldValue {
    /// Absent or empty.
    Empty,
    /// Plain multiline text.
    Text(String),
    /// Example message list split on `<START>` markers.
    Dialogue(Vec<String>),
    /// A list of strings (greetings, tags, ...).
    Strings(Vec<String>),
    /// Embedded lorebook (`character_book`).
    Lorebook(serde_json::Value),
    /// Structured content shown as formatted JSON.
    Json(serde_json::Value),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Field {
    pub label: &'static str,
    pub value: FieldValue,
}

/// The card fields in display order. Fields that do not apply to `spec`
/// are skipped entirely; applicable but absent fields become `Empty`.
pub fn fields(data: &serde_json::Value, spec: SpecVersion) -> Vec<Field> {
    if spec == SpecVersion::Aicc {
        return aicc_fields(data);
    }
    let mut out: Vec<Field> = Vec::new();
    let mut push = |label: &'static str, value: FieldValue| {
        out.push(Field { label, value });
    };

    let str_field = |key: &str| -> FieldValue {
        match data.get(key).and_then(|v| v.as_str()) {
            Some(s) if !s.trim().is_empty() => FieldValue::Text(s.to_string()),
            _ => FieldValue::Empty,
        }
    };

    push("Name", str_field("name"));
    if spec == SpecVersion::V3 {
        push("Nickname", str_field("nickname"));
    }
    push("Description", str_field("description"));
    push("Personality", str_field("personality"));
    push("Scenario", str_field("scenario"));
    push("First Message", str_field("first_mes"));

    let greetings = string_array(data, "alternate_greetings");
    if !greetings.is_empty() {
        push("Alternate Greetings", FieldValue::Strings(greetings));
    }

    push(
        "Example Messages",
        match data.get("mes_example").and_then(|v| v.as_str()) {
            Some(s) if !s.trim().is_empty() => FieldValue::Dialogue(split_dialogue(s)),
            _ => FieldValue::Empty,
        },
    );

    let group = string_array(data, "group_only_greetings");
    if spec == SpecVersion::V3 && !group.is_empty() {
        push("Group-Only Greetings", FieldValue::Strings(group));
    }

    push("Creator Notes", str_field("creator_notes"));
    if spec == SpecVersion::V3 {
        push(
            "Creator Notes (Multilingual)",
            json_field(data, "creator_notes_multilingual"),
        );
    }
    push("System Prompt", str_field("system_prompt"));
    push(
        "Post-History Instructions",
        str_field("post_history_instructions"),
    );

    let tags = string_array(data, "tags");
    if !tags.is_empty() {
        push("Tags", FieldValue::Strings(tags));
    }

    push("Creator", str_field("creator"));
    push("Character Version", str_field("character_version"));

    if spec == SpecVersion::V3 {
        let source = string_array(data, "source");
        if !source.is_empty() {
            push("Source", FieldValue::Strings(source));
        }
        push("Creation Date", unix_date_field(data, "creation_date"));
        push(
            "Modification Date",
            unix_date_field(data, "modification_date"),
        );
        if data.get("assets").is_some() {
            push("Assets", json_field(data, "assets"));
        }
    }

    if let Some(book) = data.get("character_book") {
        if !book.is_null() {
            push("Lorebook", FieldValue::Lorebook(book.clone()));
        }
    }

    if let Some(ext) = data.get("extensions") {
        if !ext.is_null() && ext.as_object().is_none_or(|o| !o.is_empty()) {
            push("Extensions", FieldValue::Json(ext.clone()));
        }
    }

    out
}

fn string_array(data: &serde_json::Value, key: &str) -> Vec<String> {
    data.get(key)
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .map(|v| match v {
                    serde_json::Value::String(s) => s.clone(),
                    other => other.to_string(),
                })
                .filter(|s| !s.trim().is_empty())
                .collect()
        })
        .unwrap_or_default()
}

fn json_field(data: &serde_json::Value, key: &str) -> FieldValue {
    match data.get(key) {
        Some(v) if !v.is_null() && v != &serde_json::Value::Object(Default::default()) => {
            FieldValue::Json(v.clone())
        }
        Some(v) if v.is_array() && v.as_array().is_some_and(|a| !a.is_empty()) => {
            FieldValue::Json(v.clone())
        }
        _ => FieldValue::Empty,
    }
}

/// Split `mes_example` on `<START>` markers into per-conversation blocks.
fn split_dialogue(text: &str) -> Vec<String> {
    let parts: Vec<String> = text
        .split("<START>")
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty())
        .collect();
    if parts.is_empty() {
        vec![text.trim().to_string()]
    } else {
        parts
    }
}

fn unix_date_field(data: &serde_json::Value, key: &str) -> FieldValue {
    match data.get(key).and_then(|v| v.as_i64()) {
        Some(n) if n > 0 => FieldValue::Text(format!("{} (unix {})", format_unix(n), n)),
        _ => FieldValue::Empty,
    }
}

/// Convert unix seconds to a `YYYY-MM-DD` UTC string (civil algorithm).
fn format_unix(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}")
}

/// AICC (Rin Chat) cards: `data` is a nested object where each aspect of
/// the character has its own field. Fields are emitted in the order the
/// format's export writes them; optional blocks appear only when present.
fn aicc_fields(data: &serde_json::Value) -> Vec<Field> {
    let mut out: Vec<Field> = Vec::new();
    let mut push = |label: &'static str, value: FieldValue| out.push(Field { label, value });

    let get = |path: &[&str]| -> Option<&serde_json::Value> {
        let mut cur = data;
        for key in path {
            cur = cur.get(*key)?;
        }
        Some(cur)
    };
    let str_field = |path: &[&str]| -> FieldValue {
        match get(path).and_then(|v| v.as_str()) {
            Some(s) if !s.trim().is_empty() => FieldValue::Text(s.to_string()),
            _ => FieldValue::Empty,
        }
    };
    let list_field = |path: &[&str]| -> FieldValue {
        let items = get(path).map(string_array_of).unwrap_or_default();
        if items.is_empty() {
            FieldValue::Empty
        } else {
            FieldValue::Strings(items)
        }
    };
    let obj_present = |path: &[&str]| -> bool {
        get(path).is_some_and(|v| match v {
            serde_json::Value::Null => false,
            serde_json::Value::String(s) => !s.trim().is_empty(),
            serde_json::Value::Array(a) => !a.is_empty(),
            serde_json::Value::Object(o) => {
                !o.is_empty()
                    && o.values().any(|v| match v {
                        serde_json::Value::String(s) => !s.trim().is_empty(),
                        serde_json::Value::Array(a) => !a.is_empty(),
                        serde_json::Value::Object(o2) => !o2.is_empty(),
                        _ => true,
                    })
            }
            _ => true,
        })
    };

    push("Name", str_field(&["name"]));
    push("Description", str_field(&["general_description"]));
    push("Appearance", str_field(&["appearance"]));
    push("Personality", str_field(&["personality", "core"]));
    push(
        "Behavior Rules",
        list_field(&["personality", "behavior_rules"]),
    );
    push(
        "Speech Tone",
        str_field(&["personality", "speech_style", "tone"]),
    );
    push(
        "Speech Verbosity",
        str_field(&["personality", "speech_style", "verbosity"]),
    );
    push(
        "Speech Format",
        str_field(&["personality", "speech_style", "format"]),
    );
    push(
        "Speech Patterns",
        list_field(&["personality", "speech_style", "patterns"]),
    );
    push("Background & History", str_field(&["background_history"]));
    push(
        "World, Setting & Context",
        str_field(&["world_setting_context"]),
    );
    push("Greetings", list_field(&["dialogue", "greetings"]));
    push(
        "Example Dialogue",
        list_field(&["dialogue", "dialogue_examples"]),
    );
    push(
        "Group-Only Greetings",
        list_field(&["dialogue", "group_only_greetings"]),
    );
    push("System Prompt", str_field(&["prompts", "system_prompt"]));
    push(
        "Post-History Instructions",
        str_field(&["prompts", "post_history_instructions"]),
    );
    push(
        "Depth Prompt",
        str_field(&["prompts", "depth_prompt", "text"]),
    );

    if obj_present(&["world"]) {
        let name = get(&["world", "worldbook_name"])
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let entries = get(&["world", "worldbook_entries"])
            .cloned()
            .unwrap_or_default();
        push(
            "Worldbook",
            FieldValue::Lorebook(serde_json::json!({ "name": name, "entries": entries })),
        );
    }

    push("Display Name", str_field(&["metadata", "char_ui_name"]));
    push("Creator", str_field(&["metadata", "creator"]));
    push("Creator Notes", str_field(&["metadata", "notes"]));
    push("Card Version", str_field(&["metadata", "version"]));
    push("Tags", list_field(&["metadata", "tags"]));
    push("Card Format", str_field(&["metadata", "card_format"]));

    if obj_present(&["metadata", "image_prompt_prefix"]) {
        push(
            "Image Prompt Prefix",
            str_field(&["metadata", "image_prompt_prefix"]),
        );
    }
    if obj_present(&["metadata", "image_negative_prefix"]) {
        push(
            "Image Negative Prefix",
            list_field(&["metadata", "image_negative_prefix"]),
        );
    }
    for (path, label) in [
        (&["generators"][..], "Generators"),
        (&["regex_scripts"][..], "Regex Scripts"),
        (&["metadata", "features"][..], "Features"),
        (&["assets"][..], "Assets"),
        (&["doc_styles"][..], "Doc Styles"),
        (&["chat_style"][..], "Chat Style"),
    ] {
        if obj_present(path) {
            let value = get(path).cloned().unwrap_or_default();
            push(label, FieldValue::Json(value));
        }
    }

    out
}

/// The strings of a JSON array value (non-strings coerced, blanks dropped).
fn string_array_of(value: &serde_json::Value) -> Vec<String> {
    value
        .as_array()
        .map(|arr| {
            arr.iter()
                .map(|v| match v {
                    serde_json::Value::String(s) => s.clone(),
                    other => other.to_string(),
                })
                .filter(|s| !s.trim().is_empty())
                .collect()
        })
        .unwrap_or_default()
}

// ---------------------------------------------------------------------------
// Export
// ---------------------------------------------------------------------------

/// Whether the payload embeds a usable lorebook: a SillyTavern
/// `character_book` object (many real-world cards store `"character_book":
/// null`, which does not count), or, for AICC cards, a `world` block with
/// at least one worldbook entry.
pub fn has_lorebook(payload: &CardPayload) -> bool {
    if payload.spec == SpecVersion::Aicc {
        return aicc_entries(&payload.data).is_some_and(|e| !e.is_empty());
    }
    payload
        .data
        .get("character_book")
        .is_some_and(|b| b.is_object())
}

/// Target path for character/all exports: the source file with a `.json`
/// extension.
pub fn json_sibling(path: &Path) -> PathBuf {
    path.with_extension("json")
}

/// The currently displayed character as a standalone card JSON document,
/// with any embedded lorebook removed.
pub fn export_character(payload: &CardPayload) -> String {
    let mut raw = payload.raw.clone();
    match payload.spec {
        SpecVersion::V2 | SpecVersion::V3 => {
            if let Some(data) = raw.get_mut("data").and_then(|v| v.as_object_mut()) {
                data.remove("character_book");
            }
        }
        _ => {
            if let Some(obj) = raw.as_object_mut() {
                obj.remove("character_book");
            }
        }
    }
    to_pretty(&raw)
}

fn aicc_entries(data: &serde_json::Value) -> Option<&Vec<serde_json::Value>> {
    data.get("world")?.get("worldbook_entries")?.as_array()
}

fn aicc_book(data: &serde_json::Value) -> Option<serde_json::Value> {
    let entries = aicc_entries(data)?;
    if entries.is_empty() {
        return None;
    }
    let name = data
        .get("world")
        .and_then(|w| w.get("worldbook_name"))
        .and_then(|n| n.as_str())
        .unwrap_or("")
        .to_string();
    Some(serde_json::json!({
        "name": name,
        "entries": serde_json::Value::Array(entries.clone()),
    }))
}

/// The embedded `character_book` (also the shape AICC worldbooks use)
/// as a standalone SillyTavern World Info document (docs/book_world.md,
/// docs/book_differences.md): `entries` becomes a dictionary keyed by
/// the stringified entry id, each entry gains a `uid`, and the fields
/// are converted to the World Info schema - `key`/`keysecondary`/
/// `order`/`disable` (inverted from `enabled`), the integer prompt
/// position, and the SillyTavern extension fields moved flat to the
/// entry root with camelCase names. Book-level metadata (`name`,
/// `description`, ...) has no World Info home and is dropped.
pub fn book_to_world_info(book: &serde_json::Value) -> serde_json::Value {
    let entries: &[serde_json::Value] = book
        .get("entries")
        .and_then(|e| e.as_array())
        .map(|v| v.as_slice())
        .unwrap_or(&[]);
    let mut out_entries = serde_json::Map::new();
    for (i, entry) in entries.iter().enumerate() {
        let id = entry
            .get("id")
            .and_then(|v| v.as_u64())
            .unwrap_or(i as u64);
        let mut wi = serde_json::Map::new();
        wi.insert("uid".into(), serde_json::json!(id));
        wi.insert(
            "key".into(),
            entry.get("keys").cloned().unwrap_or(serde_json::json!([])),
        );
        wi.insert(
            "keysecondary".into(),
            entry
                .get("secondary_keys")
                .cloned()
                .unwrap_or(serde_json::json!([])),
        );
        if let Some(content) = entry.get("content") {
            wi.insert("content".into(), content.clone());
        }
        for same in ["selective", "constant"] {
            if let Some(value) = entry.get(same) {
                wi.insert(same.into(), value.clone());
            }
        }
        // The UI title: `comment`, falling back to `name`.
        let comment = entry
            .get("comment")
            .and_then(|v| v.as_str())
            .or_else(|| entry.get("name").and_then(|v| v.as_str()));
        if let Some(comment) = comment {
            wi.insert("comment".into(), serde_json::json!(comment));
        }
        // Insertion priority.
        wi.insert(
            "order".into(),
            entry
                .get("insertion_order")
                .cloned()
                .unwrap_or(serde_json::json!(100)),
        );
        // Prompt position: the exact integer from extensions wins, the
        // root string form ("before_char"/"after_char") falls back.
        let position = entry
            .pointer("/extensions/position")
            .and_then(|v| v.as_u64())
            .filter(|p| *p <= 7)
            .or_else(|| {
                entry.get("position").and_then(|v| v.as_str()).and_then(|p| {
                    (p == "after_char").then_some(1)
                })
            })
            .unwrap_or(0);
        wi.insert("position".into(), serde_json::json!(position));
        // Logical inversion: enabled === !disable.
        let enabled = entry.get("enabled").and_then(|v| v.as_bool()).unwrap_or(true);
        wi.insert("disable".into(), serde_json::json!(!enabled));
        // World Info only: displays `comment` as the entry title.
        wi.insert("addMemo".into(), serde_json::json!(true));
        // SillyTavern extension fields move flat to the entry root;
        // most keep their name, the snake_case ones become camelCase.
        let ext = entry.get("extensions").and_then(|v| v.as_object());
        let pairs: [(&str, &str); 20] = [
            ("selectiveLogic", "selectiveLogic"),
            ("useProbability", "useProbability"),
            ("probability", "probability"),
            ("depth", "depth"),
            ("role", "role"),
            ("group", "group"),
            ("vectorized", "vectorized"),
            ("sticky", "sticky"),
            ("cooldown", "cooldown"),
            ("delay", "delay"),
            ("excludeRecursion", "exclude_recursion"),
            ("preventRecursion", "prevent_recursion"),
            ("delayUntilRecursion", "delay_until_recursion"),
            ("displayIndex", "display_index"),
            ("groupOverride", "group_override"),
            ("groupWeight", "group_weight"),
            ("useGroupScoring", "use_group_scoring"),
            ("scanDepth", "scan_depth"),
            ("matchWholeWords", "match_whole_words"),
            ("automationId", "automation_id"),
        ];
        for (wi_name, ext_name) in pairs {
            if let Some(value) = ext.and_then(|e| e.get(ext_name)) {
                wi.insert(wi_name.into(), value.clone());
            }
        }
        // caseSensitive comes from extensions, falling back to the
        // entry-root `case_sensitive` the V2/V3 spec allows.
        let case_sensitive = ext
            .and_then(|e| e.get("case_sensitive"))
            .or_else(|| entry.get("case_sensitive"));
        if let Some(value) = case_sensitive {
            wi.insert("caseSensitive".into(), value.clone());
        }
        out_entries.insert(id.to_string(), serde_json::Value::Object(wi));
    }
    serde_json::json!({ "entries": serde_json::Value::Object(out_entries) })
}

#[cfg(test)]
mod book_tests {
    use super::book_to_world_info;
    use crate::edit::world_info_to_book_entries;
    use serde_json::json;

    /// The docs' complete World Info entry (docs/book_world.md).
    fn sample_world_info() -> serde_json::Value {
        json!({
            "entries": {
                "0": {
                    "uid": 0,
                    "key": ["Seventh Drainage District", "drainage district"],
                    "keysecondary": ["flood", "missing"],
                    "comment": "Location: Seventh Drainage District",
                    "content": "The Seventh Drainage District was sealed after a flood.",
                    "constant": false,
                    "vectorized": false,
                    "selective": true,
                    "selectiveLogic": 0,
                    "addMemo": true,
                    "order": 100,
                    "position": 4,
                    "disable": false,
                    "excludeRecursion": false,
                    "preventRecursion": false,
                    "delayUntilRecursion": false,
                    "probability": 100,
                    "useProbability": true,
                    "depth": 4,
                    "group": "",
                    "groupOverride": false,
                    "groupWeight": 100,
                    "scanDepth": null,
                    "caseSensitive": null,
                    "matchWholeWords": null,
                    "useGroupScoring": null,
                    "automationId": "",
                    "role": null,
                    "sticky": 0,
                    "cooldown": 0,
                    "delay": 0,
                    "displayIndex": 0
                }
            }
        })
    }

    #[test]
    fn export_converts_the_embedded_book_to_world_info() {
        // An embedded book in the shape of docs/book_character.md's
        // complete example (shortened), with a @ Depth position that
        // only survives in extensions.
        let book = json!({
            "name": "Seventh Drainage District Lore",
            "description": "World info embedded in character card.",
            "scan_depth": 4,
            "token_budget": 500,
            "recursive_scanning": false,
            "extensions": {},
            "entries": [
                {
                    "id": 0,
                    "keys": ["Seventh Drainage District", "drainage district"],
                    "secondary_keys": ["flood", "missing"],
                    "comment": "Location: Seventh Drainage District",
                    "name": "Location: Seventh Drainage District",
                    "content": "The Seventh Drainage District was sealed after a flood.",
                    "constant": false,
                    "selective": true,
                    "insertion_order": 100,
                    "enabled": true,
                    "position": "before_char",
                    "use_regex": true,
                    "case_sensitive": false,
                    "priority": 10,
                    "extensions": {
                        "position": 4,
                        "exclude_recursion": false,
                        "display_index": 0,
                        "probability": 100,
                        "useProbability": true,
                        "depth": 4,
                        "selectiveLogic": 0,
                        "group": "",
                        "group_override": false,
                        "group_weight": 100,
                        "prevent_recursion": false,
                        "delay_until_recursion": false,
                        "scan_depth": null,
                        "match_whole_words": null,
                        "use_group_scoring": null,
                        "case_sensitive": null,
                        "automation_id": "",
                        "role": 0,
                        "vectorized": false,
                        "sticky": 0,
                        "cooldown": 0,
                        "delay": 0
                    }
                },
                {
                    "keys": ["ferry"],
                    "content": "The Heron is Ines's ferry.",
                    "enabled": false,
                    "insertion_order": 90,
                    "position": "after_char"
                }
            ]
        });

        let wi = book_to_world_info(&book);
        // Root: entries dictionary only (book metadata dropped).
        assert!(wi["entries"].is_object(), "{}", wi);
        assert!(wi.get("name").is_none());
        assert!(wi.get("description").is_none());

        // Entry 0: uid matches the dict key; WI field names.
        let e = &wi["entries"]["0"];
        assert_eq!(e["uid"], json!(0));
        assert_eq!(e["key"], json!(["Seventh Drainage District", "drainage district"]));
        assert_eq!(e["keysecondary"], json!(["flood", "missing"]));
        assert_eq!(e["comment"], json!("Location: Seventh Drainage District"));
        assert_eq!(e["content"], json!("The Seventh Drainage District was sealed after a flood."));
        assert_eq!(e["selective"], json!(true));
        assert_eq!(e["constant"], json!(false));
        assert_eq!(e["order"], json!(100));
        assert_eq!(e["disable"], json!(false), "enabled true -> disable false");
        assert_eq!(e["addMemo"], json!(true));
        // The @ Depth position survives via the extensions integer.
        assert_eq!(e["position"], json!(4));
        // Extension fields move flat, snake_case -> camelCase.
        assert_eq!(e["excludeRecursion"], json!(false));
        assert_eq!(e["displayIndex"], json!(0));
        assert_eq!(e["probability"], json!(100));
        assert_eq!(e["useProbability"], json!(true));
        assert_eq!(e["depth"], json!(4));
        assert_eq!(e["selectiveLogic"], json!(0));
        assert_eq!(e["role"], json!(0));
        assert_eq!(e["groupOverride"], json!(false));
        assert_eq!(e["groupWeight"], json!(100));
        assert_eq!(e["matchWholeWords"], json!(null));
        assert_eq!(e["automationId"], json!(""));
        // use_regex and priority have no World Info home.
        assert!(e.get("use_regex").is_none());
        assert!(e.get("priority").is_none());

        // Entry 1 (no id): dict key from the array index; enabled=false
        // -> disable=true; after_char -> position 1.
        let e1 = &wi["entries"]["1"];
        assert_eq!(e1["uid"], json!(1));
        assert_eq!(e1["disable"], json!(true));
        assert_eq!(e1["position"], json!(1));
        assert_eq!(e1["order"], json!(90));
        // Required World Info fields get defaults.
        assert_eq!(e1["key"], json!(["ferry"]));
        assert_eq!(e1["addMemo"], json!(true));
    }

    #[test]
    fn import_converts_world_info_to_the_book_schema() {
        let loaded = world_info_to_book_entries(&sample_world_info()["entries"]);
        assert_eq!(loaded.len(), 1);
        let e = &loaded[0];

        assert_eq!(e["id"], json!(0));
        assert_eq!(e["keys"], json!(["Seventh Drainage District", "drainage district"]));
        assert_eq!(e["secondary_keys"], json!(["flood", "missing"]));
        assert_eq!(e["content"], json!("The Seventh Drainage District was sealed after a flood."));
        assert_eq!(e["comment"], json!("Location: Seventh Drainage District"));
        assert_eq!(e["selective"], json!(true));
        assert_eq!(e["constant"], json!(false));
        assert_eq!(e["insertion_order"], json!(100));
        assert_eq!(e["enabled"], json!(true), "disable false -> enabled true");
        assert_eq!(e["use_regex"], json!(true));
        // Root string form + exact integer in extensions.
        assert_eq!(e["position"], json!("before_char"));
        assert_eq!(e["extensions"]["position"], json!(4));
        // Flat World Info fields move into extensions, camelCase ->
        // snake_case; nulls are dropped.
        assert_eq!(e["extensions"]["exclude_recursion"], json!(false));
        assert_eq!(e["extensions"]["display_index"], json!(0));
        assert_eq!(e["extensions"]["probability"], json!(100));
        assert_eq!(e["extensions"]["useProbability"], json!(true));
        assert_eq!(e["extensions"]["depth"], json!(4));
        assert_eq!(e["extensions"]["selectiveLogic"], json!(0));
        // role is null in the World Info fixture: dropped, not copied.
        assert!(e["extensions"].get("role").is_none());
        assert_eq!(e["extensions"]["group_override"], json!(false));
        assert_eq!(e["extensions"]["group_weight"], json!(100));
        assert!(e["extensions"].get("scan_depth").is_none(), "null fields are dropped");
        assert!(e["extensions"].get("case_sensitive").is_none());
        // addMemo and uid have no book home.
        assert!(e.get("addMemo").is_none());
        assert!(e.get("uid").is_none());
    }

    #[test]
    fn world_info_book_world_info_round_trips() {
        let wi = sample_world_info();
        let book_entries = world_info_to_book_entries(&wi["entries"]);
        let book = json!({"name": "Lore", "entries": book_entries});
        let back = book_to_world_info(&book);

        let original = &wi["entries"]["0"];
        let restored = &back["entries"]["0"];
        for key in [
            "uid",
            "key",
            "keysecondary",
            "comment",
            "content",
            "constant",
            "selective",
            "selectiveLogic",
            "addMemo",
            "order",
            "position",
            "disable",
            "excludeRecursion",
            "preventRecursion",
            "delayUntilRecursion",
            "probability",
            "useProbability",
            "depth",
            "group",
            "groupOverride",
            "groupWeight",
            "automationId",
            "role",
            "sticky",
            "cooldown",
            "delay",
            "displayIndex",
        ] {
            assert_eq!(restored[key], original[key], "field {key} must round trip");
        }
    }

    #[test]
    fn import_defaults_fill_required_book_fields() {
        // docs/book_world.md's minimal schema: uid, key, content only.
        let minimal = json!({
            "0": { "uid": 0, "key": ["primary_trigger"], "content": "Injected prompt payload." }
        });
        let loaded = world_info_to_book_entries(&minimal);
        let e = &loaded[0];
        assert_eq!(e["id"], json!(0));
        assert_eq!(e["keys"], json!(["primary_trigger"]));
        assert_eq!(e["secondary_keys"], json!([]));
        assert_eq!(e["insertion_order"], json!(100));
        assert_eq!(e["enabled"], json!(true));
        assert_eq!(e["use_regex"], json!(true));
        assert_eq!(e["position"], json!("before_char"));
    }

    #[test]
    fn import_falls_back_to_the_dictionary_key_for_id() {
        // uid absent: the stringified dict key is the id.
        let entries = json!({
            "7": { "key": ["x"], "content": "c" }
        });
        let loaded = world_info_to_book_entries(&entries);
        assert_eq!(loaded[0]["id"], json!(7));
    }
}

/// The embedded lorebook as a standalone `character_book` JSON
/// document, if present - the book's own format, verbatim. A lorebook
/// without a completed `name` gets the character's name inserted into
/// its `name` field on export. AICC cards store their lore in
/// `world.worldbook_entries`, which uses the same entry schema and is
/// exported as a `character_book`.
pub fn export_lorebook(payload: &CardPayload) -> Option<String> {
    let mut book = if payload.spec == SpecVersion::Aicc {
        aicc_book(&payload.data)?
    } else {
        payload
            .data
            .get("character_book")
            .filter(|b| b.is_object())?
            .clone()
    };
    let unnamed = trimmed_str(book.get("name")).is_none();
    if unnamed {
        let character = trimmed_str(payload.data.get("name"))
            .unwrap_or("lorebook")
            .to_string();
        book.as_object_mut()?
            .insert("name".to_string(), serde_json::Value::String(character));
    }
    Some(to_pretty(&book))
}

/// The embedded lorebook as a standalone SillyTavern World Info JSON
/// document, if present (docs/book_world.md, docs/book_differences.md):
/// the embedded `character_book` is converted to the World Info schema
/// (entries dictionary keyed by id, `key`/`order`/`disable`, flat
/// camelCase entry fields) so it can be imported into SillyTavern's
/// World Info panel. AICC cards store their lore in
/// `world.worldbook_entries`, which goes through the same conversion.
/// The lorebook's `name` has no World Info home; it lives on in the
/// exported file's name (see `lorebook_file_name`).
pub fn export_world_info(payload: &CardPayload) -> Option<String> {
    let book = if payload.spec == SpecVersion::Aicc {
        aicc_book(&payload.data)?
    } else {
        payload
            .data
            .get("character_book")
            .filter(|b| b.is_object())?
            .clone()
    };
    Some(to_pretty(&book_to_world_info(&book)))
}

/// The base file name for the lorebook export (no extension): the
/// lorebook's own `name` when set, otherwise the character's name
/// with `_lore` appended.
pub fn lorebook_file_name(payload: &CardPayload) -> Option<String> {
    if payload.spec == SpecVersion::Aicc {
        let book = aicc_book(&payload.data)?;
        return Some(match trimmed_str(book.get("name")) {
            Some(name) => sanitize_file_name(name),
            None => {
                let character = trimmed_str(payload.data.get("name")).unwrap_or("");
                format!("{}_lore", sanitize_file_name(character))
            }
        });
    }
    let book = payload
        .data
        .get("character_book")
        .filter(|b| b.is_object())?;
    Some(match trimmed_str(book.get("name")) {
        Some(name) => sanitize_file_name(name),
        None => {
            let character = trimmed_str(payload.data.get("name")).unwrap_or("");
            format!("{}_lore", sanitize_file_name(character))
        }
    })
}

/// A non-empty trimmed string from a JSON value, if it is one.
fn trimmed_str(value: Option<&serde_json::Value>) -> Option<&str> {
    value
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

/// The full embedded payload, including any lorebook.
pub fn export_all(payload: &CardPayload) -> String {
    to_pretty(&payload.raw)
}

fn to_pretty(value: &serde_json::Value) -> String {
    let mut text = serde_json::to_string_pretty(value).unwrap_or_else(|_| value.to_string());
    text.push('\n');
    text
}

/// Make a string safe to use as a file name: path separators and other
/// characters that are illegal on Windows are replaced, control
/// characters stripped, and the result is length-capped.
pub fn sanitize_file_name(name: &str) -> String {
    let mut cleaned: String = name
        .trim()
        .chars()
        .map(|c| {
            if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
                || (c as u32) < 0x20
            {
                '_'
            } else {
                c
            }
        })
        .collect();
    if cleaned.len() > 120 {
        cleaned = cleaned.chars().take(120).collect();
    }
    let cleaned = cleaned
        .trim_matches(|c: char| c == '.' || c == ' ')
        .to_string();
    if cleaned.is_empty() {
        "lorebook".into()
    } else {
        cleaned
    }
}

// ---------------------------------------------------------------------------
// Editing: in-memory chunk edits and the PNG writer (PLAN2.md, Saving)
// ---------------------------------------------------------------------------

use std::collections::BTreeMap;

/// An in-memory edit of one chunk: the edited character data plus the
/// spec it should be saved as. V1/V2 chunks upgrade to V3 when edited
/// (PLAN2.md, Editing), so the spec after an edit may differ from the
/// chunk's original spec.
#[derive(Debug, Clone)]
pub struct ChunkEdit {
    /// Edited character data (the payload's `data` object).
    pub data: serde_json::Value,
    /// The spec to save the chunk as.
    pub spec: SpecVersion,
    /// Full JSON to embed instead of deriving it from the original
    /// payload. Used by Load JSON, which replaces the whole chunk
    /// (PLAN2.md): the loaded file's envelope (spec, id, ...) is kept.
    pub raw: Option<serde_json::Value>,
}

impl CardPayload {
    /// The chunk's keyword after the edit. A chunk upgraded to V3 (or
    /// loaded as V3) is written as a `ccv3` chunk; a V1/V2 chunk needs
    /// the `chara` keyword; AICC keeps the keyword it was embedded
    /// under.
    pub fn edited_keyword(&self, edit: &ChunkEdit) -> &'static str {
        match edit.spec {
            SpecVersion::V3 => PayloadKind::Ccv3.keyword(),
            SpecVersion::Aicc => self.kind.keyword(),
            _ => PayloadKind::Chara.keyword(),
        }
    }

    /// The full card JSON for the edited chunk, as it will be embedded
    /// in the saved PNG.
    ///
    /// A `raw` override (Load JSON) is used as-is. Otherwise a V3 (or
    /// upgraded-to-V3) chunk gets a fresh `chara_card_v3` envelope -
    /// the original chunk is discarded on upgrade (PLAN2.md, Saving).
    /// AICC and same-spec chunks keep their original envelope with only
    /// `data` replaced; a V1 chunk keeps its flat shape.
    pub fn edited_raw(&self, edit: &ChunkEdit) -> serde_json::Value {
        if let Some(raw) = &edit.raw {
            return raw.clone();
        }
        match edit.spec {
            SpecVersion::V3 => {
                let mut raw = match self.raw.as_object() {
                    Some(map) => map.clone(),
                    None => serde_json::Map::new(),
                };
                raw.insert(
                    "spec".into(),
                    serde_json::Value::String("chara_card_v3".into()),
                );
                raw.insert(
                    "spec_version".into(),
                    serde_json::Value::String("3.0".into()),
                );
                raw.insert("data".into(), edit.data.clone());
                serde_json::Value::Object(raw)
            }
            _ => {
                if self.spec == SpecVersion::V1 {
                    edit.data.clone()
                } else {
                    let mut raw = self.raw.clone();
                    if let Some(obj) = raw.as_object_mut() {
                        obj.insert("data".into(), edit.data.clone());
                    }
                    raw
                }
            }
        }
    }
}

/// CRC-32 (IEEE, as used by PNG).
fn crc32(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xffff_ffff;
    for &byte in data {
        crc ^= byte as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xedb8_8320 & mask);
        }
    }
    !crc
}

/// A PNG chunk's byte span and type.
type ChunkSpan = (usize, usize, [u8; 4]);

/// Walk the chunk spans of a PNG byte stream. CRCs are not verified.
fn chunk_spans(data: &[u8]) -> Result<Vec<ChunkSpan>, String> {
    if !data.starts_with(&PNG_SIGNATURE) {
        return Err("file is not a valid PNG".into());
    }
    let mut spans = Vec::new();
    let mut i = PNG_SIGNATURE.len();
    while i + 8 <= data.len() {
        let len = u32::from_be_bytes([data[i], data[i + 1], data[i + 2], data[i + 3]]) as usize;
        let end = i + 8 + len + 4;
        if end > data.len() {
            return Err("truncated chunk in PNG stream".into());
        }
        let typ = [data[i + 4], data[i + 5], data[i + 6], data[i + 7]];
        let is_iend = typ == *b"IEND";
        spans.push((i, end, typ));
        i = end;
        if is_iend {
            break;
        }
    }
    Ok(spans)
}

fn chunk_bytes(typ: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(body.len() + 12);
    out.extend_from_slice(&(body.len() as u32).to_be_bytes());
    out.extend_from_slice(typ);
    out.extend_from_slice(body);
    let mut crc_input = Vec::with_capacity(body.len() + 4);
    crc_input.extend_from_slice(typ);
    crc_input.extend_from_slice(body);
    out.extend_from_slice(&crc32(&crc_input).to_be_bytes());
    out
}

/// A fresh `tEXt` chunk carrying a base64-encoded card payload.
fn card_text_chunk(keyword: &str, payload_b64: &str) -> Vec<u8> {
    let mut body = keyword.as_bytes().to_vec();
    body.push(0);
    body.extend_from_slice(payload_b64.as_bytes());
    chunk_bytes(b"tEXt", &body)
}

/// Serialize an edited card payload the way it is embedded in a PNG:
/// compact JSON, base64-encoded.
fn encode_payload(value: &serde_json::Value) -> String {
    STANDARD.encode(value.to_string().as_bytes())
}

/// Write a PNG with edited chunks, preserving everything else
/// (PLAN2.md, Saving).
///
/// All image chunks, metadata and non-edited character data are
/// preserved byte-for-byte; only edited payload chunks are replaced
/// (with fresh `tEXt` chunks). An edited chunk that was not the first
/// character-data chunk in the file is moved to the front, so
/// SillyTavern (which reads the first chunk) loads the edited data;
/// all other character-data chunks follow in their original order. A
/// chunk upgraded to V3 is discarded and written as a `ccv3` chunk.
///
/// `edits` maps payload indices (as in `CardFile::payloads`) to their
/// edits.
pub fn write_edited_png(
    orig: &[u8],
    file: &CardFile,
    edits: &BTreeMap<usize, ChunkEdit>,
) -> Result<Vec<u8>, String> {
    if edits.is_empty() {
        return Err("no edits to save".into());
    }
    let spans = chunk_spans(orig)?;

    // Classify each span. Payload chunk identity is recovered by
    // counting text chunks per keyword in file order, matching
    // CardPayload::chunk_index. Chunks that failed to decode are not in
    // `payloads` but are still counted, so indices line up.
    enum Slot<'a> {
        Other,
        Payload(usize, &'a CardPayload),
    }
    let mut slots: Vec<Slot> = Vec::with_capacity(spans.len());
    let mut counters: [usize; 2] = [0, 0];
    for &(start, end, typ) in &spans {
        let body = &orig[start + 8..end - 4];
        let slot = match text_chunk_keyword(&typ, body).and_then(|kw| kind_for_keyword(&kw)) {
            Some(kind) => {
                let idx = counters[kind as usize];
                counters[kind as usize] += 1;
                match file
                    .payloads
                    .iter()
                    .position(|p| p.file_kind == kind && p.chunk_index == idx)
                {
                    Some(payload_idx) => Slot::Payload(payload_idx, &file.payloads[payload_idx]),
                    None => Slot::Other, // undecodable chunk: preserved as-is
                }
            }
            None => Slot::Other,
        };
        slots.push(slot);
    }

    // The edit insertion point: where the first character-data chunk
    // sits. Edited chunks are inserted there so they come first.
    let insertion_at = spans
        .iter()
        .zip(&slots)
        .find(|(_, slot)| matches!(slot, Slot::Payload(..)))
        .map(|(&(start, _, _), _)| start);
    let insertion_at = insertion_at.unwrap_or_else(|| {
        // No character-data chunks at all: insert before IEND.
        spans
            .iter()
            .find(|(_, _, typ)| *typ == *b"IEND")
            .map(|&(start, _, _)| start)
            .unwrap_or(orig.len())
    });

    // Fresh bytes for edited chunks, in file order.
    let mut edited_bytes: Vec<Vec<u8>> = Vec::new();
    for (slot, _) in slots.iter().zip(&spans) {
        if let Slot::Payload(payload_idx, payload) = slot {
            if let Some(edit) = edits.get(payload_idx) {
                let json = payload.edited_raw(edit);
                edited_bytes.push(card_text_chunk(
                    payload.edited_keyword(edit),
                    &encode_payload(&json),
                ));
            }
        }
    }

    let mut out = Vec::with_capacity(orig.len() + 256);
    out.extend_from_slice(&PNG_SIGNATURE);
    for (&(start, end, _), _) in spans.iter().zip(&slots) {
        if start < insertion_at {
            out.extend_from_slice(&orig[start..end]);
        }
    }
    for bytes in &edited_bytes {
        out.extend_from_slice(bytes);
    }
    for (slot, &(start, end, _)) in slots.iter().zip(&spans) {
        if start >= insertion_at {
            match slot {
                // Edited chunks were emitted at the insertion point; the
                // original bytes are dropped (an upgraded chunk is
                // discarded, per PLAN2.md).
                Slot::Payload(idx, _) if edits.contains_key(idx) => {}
                _ => out.extend_from_slice(&orig[start..end]),
            }
        }
    }
    Ok(out)
}

/// Whether the bytes start with the PNG signature.
pub fn is_png_bytes(data: &[u8]) -> bool {
    data.starts_with(&PNG_SIGNATURE)
}

/// Build a card PNG around a (new) image (PLAN2.md, Load Image):
/// all card text chunks of the image itself are stripped (any image is
/// accepted; if it is a valid card its chunks must not survive), all
/// other chunks are preserved byte-for-byte, and the given card chunks
/// are inserted as fresh `tEXt` chunks directly before IEND.
///
/// `chunks` are (keyword, full card JSON) pairs.
pub fn write_card_onto_image(
    image_png: &[u8],
    chunks: &[(&'static str, serde_json::Value)],
) -> Result<Vec<u8>, String> {
    let spans = chunk_spans(image_png)?;
    let is_card_chunk = |typ: &[u8; 4], body: &[u8]| {
        text_chunk_keyword(typ, body)
            .is_some_and(|kw| kw.eq_ignore_ascii_case("chara") || kw.eq_ignore_ascii_case("ccv3"))
    };
    let mut out = Vec::with_capacity(image_png.len() + 256);
    out.extend_from_slice(&PNG_SIGNATURE);
    for &(start, end, typ) in &spans {
        let body = &image_png[start + 8..end - 4];
        if is_card_chunk(&typ, body) {
            continue; // the image's own card chunks are stripped
        }
        if typ == *b"IEND" {
            for (keyword, json) in chunks {
                out.extend_from_slice(&card_text_chunk(keyword, &encode_payload(json)));
            }
        }
        out.extend_from_slice(&image_png[start..end]);
    }
    Ok(out)
}

/// Known format tags whose save suffixes and markers are stripped
/// from the base name - both formats, regardless of what is being
/// saved, so re-saving a converted card starts from the plain base
/// name (`Arisa.aicc.00` + ST save -> `Arisa`).
const SAVE_TAGS: [&str; 2] = ["st", "aicc"];

/// The file stem for saving, with any existing
/// `<sep><tag><sep><digits>` suffix removed - tried for both format
/// tags with both the current `.` separators and the earlier `_`
/// variants - and any trailing format marker (`.<tag>` / `_<tag>`)
/// removed as well (PLAN2.md, Saving). Only the basename survives:
/// `card.st.00` stays `card`, and `Arisa.aicc` becomes `Arisa`.
pub fn save_base_name(path: &Path) -> String {
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("card")
        .to_string();
    let base = stem.as_str();

    // Strip an existing `<sep><tag><sep><digits>` suffix.
    for tag in SAVE_TAGS {
        for tag_sep in [".", "_"] {
            for digit_sep in [".", "_"] {
                let marker = format!("{tag_sep}{tag}{digit_sep}");
                if let Some(pos) = base.rfind(&marker) {
                    let after = &base[pos + marker.len()..];
                    if !after.is_empty() && after.chars().all(|c| c.is_ascii_digit()) {
                        return base[..pos].to_string();
                    }
                }
            }
        }
    }
    // Strip a bare format marker (`.<tag>` - the site's style - or
    // `_<tag>`).
    for tag in SAVE_TAGS {
        for tag_sep in [".", "_"] {
            let marker = format!("{tag_sep}{tag}");
            if let Some(rest) = base.strip_suffix(&marker) {
                if !rest.is_empty() {
                    return rest.to_string();
                }
            }
        }
    }
    base.to_string()
}

/// The default save path next to the source file:
/// `<name>.<type>.<digits>.png` with the lowest digits whose file does
/// not exist yet (00, 01, ...). The `.aicc` infix stays intact so other
/// programs that recognise AICC cards by it keep working.
pub fn save_file_path(path: &Path, type_tag: &str) -> PathBuf {
    let base = save_base_name(path);
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    let mut n = 0u32;
    loop {
        let digits = if n < 100 {
            format!("{:02}", n)
        } else {
            format!("{}", n)
        };
        let candidate = dir.join(format!("{base}.{type_tag}.{digits}.png"));
        if !candidate.exists() {
            return candidate;
        }
        n += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    /// Build a chunk with a (dummy) CRC; the walker ignores CRCs.
    fn chunk(typ: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&(body.len() as u32).to_be_bytes());
        out.extend_from_slice(typ);
        out.extend_from_slice(body);
        out.extend_from_slice(&[0, 0, 0, 0]); // CRC placeholder
        out
    }

    fn text_chunk(keyword: &str, text: &str) -> Vec<u8> {
        let mut body = keyword.as_bytes().to_vec();
        body.push(0);
        body.extend_from_slice(text.as_bytes());
        chunk(b"tEXt", &body)
    }

    fn png_with(chunks: &[Vec<u8>]) -> Vec<u8> {
        let mut out = PNG_SIGNATURE.to_vec();
        let ihdr: Vec<u8> = vec![0u8; 13];
        out.extend_from_slice(&chunk(b"IHDR", &ihdr));
        for c in chunks {
            out.extend_from_slice(c);
        }
        let idat = chunk(b"IDAT", b"fake-image-data");
        out.extend_from_slice(&idat);
        out.extend_from_slice(&chunk(b"IEND", b""));
        out
    }

    fn card_json(name: &str, spec: Option<&str>) -> String {
        let inner = format!(r#"{{"name":"{name}","description":"desc"}}"#);
        match spec {
            Some(s) => {
                let data: serde_json::Value = serde_json::from_str(&inner).unwrap();
                serde_json::json!({"spec": s, "spec_version": "2.0", "data": data}).to_string()
            }
            None => inner,
        }
    }

    fn b64(s: &str) -> String {
        STANDARD.encode(s.as_bytes())
    }

    fn temp_file(name: &str, bytes: &[u8]) -> PathBuf {
        let mut path = std::env::temp_dir();
        let unique = format!(
            "zd-ccv-test-{}-{}-{name}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        path.push(unique);
        fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn parses_single_chara_chunk() {
        let file = png_with(&[text_chunk(
            "chara",
            &b64(&card_json("Alice", Some("chara_card_v2"))),
        )]);
        let path = temp_file("single.png", &file);
        let card = load(&path);
        assert_eq!(card.payloads.len(), 1);
        assert_eq!(card.payloads[0].spec, SpecVersion::V2);
        assert_eq!(card.payloads[0].kind, PayloadKind::Chara);
        let name = fields(&card.payloads[0].data, SpecVersion::V2)
            .into_iter()
            .find(|f| f.label == "Name")
            .unwrap();
        assert_eq!(name.value, FieldValue::Text("Alice".into()));
        fs::remove_file(path).ok();
    }

    #[test]
    fn duplicate_chunks_are_all_kept_first_is_preferred() {
        // SillyTavern reads the *first* `chara` chunk, and other tools may
        // add a second one; the viewer keeps every chunk for selection.
        let file = png_with(&[
            text_chunk("chara", &b64(&card_json("First", Some("chara_card_v2")))),
            text_chunk("chara", &b64(&card_json("Second", Some("chara_card_v2")))),
        ]);
        let path = temp_file("dup.png", &file);
        let card = load(&path);
        assert_eq!(card.payloads.len(), 2);
        assert!(card.warnings.is_empty(), "warnings: {:?}", card.warnings);
        assert!(card.payloads[0].raw.to_string().contains("First"));
        assert_eq!(card.payloads[0].chunk_index, 0);
        assert_eq!(card.payloads[1].chunk_index, 1);
        assert_eq!(card.payloads[0].chunk_total, 2);
        assert!(card.payloads[0].label().contains("1 of 2"));
        fs::remove_file(path).ok();
    }

    #[test]
    fn one_undecodable_duplicate_still_keeps_the_rest() {
        let file = png_with(&[
            text_chunk("chara", "not*base64!!"),
            text_chunk("chara", &b64(&card_json("Ok", Some("chara_card_v2")))),
        ]);
        let path = temp_file("dupbad.png", &file);
        let card = load(&path);
        assert_eq!(card.payloads.len(), 1);
        assert!(card
            .warnings
            .iter()
            .any(|w| w.contains("chunk 1 of 2") && w.contains("chara")));
        fs::remove_file(path).ok();
    }

    #[test]
    fn ccv3_takes_precedence_over_chara() {
        let file = png_with(&[
            text_chunk("chara", &b64(&card_json("V2Name", Some("chara_card_v2")))),
            text_chunk("ccv3", &b64(&card_json("V3Name", Some("chara_card_v3")))),
        ]);
        let path = temp_file("precedence.png", &file);
        let card = load(&path);
        assert_eq!(card.payloads[0].kind, PayloadKind::Ccv3);
        assert_eq!(card.payloads[0].spec, SpecVersion::V3);
        fs::remove_file(path).ok();
    }

    #[test]
    fn v1_flat_json_is_normalized() {
        let file = png_with(&[text_chunk("chara", &b64(&card_json("FlatV1", None)))]);
        let path = temp_file("v1.png", &file);
        let card = load(&path);
        assert_eq!(card.payloads[0].spec, SpecVersion::V1);
        fs::remove_file(path).ok();
    }

    #[test]
    fn undecodable_chunk_warns_without_panicking() {
        let file = png_with(&[text_chunk("chara", "not*base64!!")]);
        let path = temp_file("bad.png", &file);
        let card = load(&path);
        assert!(card.payloads.is_empty());
        assert!(card.warnings.iter().any(|w| w.contains("chara")));
        fs::remove_file(path).ok();
    }

    #[test]
    fn missing_card_data_warns() {
        let file = png_with(&[]);
        let path = temp_file("plain.png", &file);
        let card = load(&path);
        assert!(card.payloads.is_empty());
        assert!(card
            .warnings
            .iter()
            .any(|w| w.contains("no character card data")));
        fs::remove_file(path).ok();
    }

    #[test]
    fn ztxt_payload_is_inflated() {
        let json = b64(&card_json("Zed", Some("chara_card_v2")));
        let mut enc = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        enc.write_all(json.as_bytes()).unwrap();
        let compressed = enc.finish().unwrap();
        let mut body = b"chara".to_vec();
        body.push(0);
        body.push(0); // compression method: deflate
        body.extend_from_slice(&compressed);
        let file = png_with(&[chunk(b"zTXt", &body)]);
        let path = temp_file("ztxt.png", &file);
        let card = load(&path);
        assert_eq!(card.payloads.len(), 1);
        assert_eq!(card.payloads[0].spec, SpecVersion::V2);
        fs::remove_file(path).ok();
    }

    #[test]
    fn chunks_after_idat_are_found() {
        // Real cards store the payload right before IEND, after IDAT.
        let mut out = PNG_SIGNATURE.to_vec();
        out.extend_from_slice(&chunk(b"IHDR", &[0u8; 13]));
        out.extend_from_slice(&chunk(b"IDAT", b"fake-image-data"));
        out.extend_from_slice(&text_chunk(
            "chara",
            &b64(&card_json("LateChunk", Some("chara_card_v2"))),
        ));
        out.extend_from_slice(&chunk(b"IEND", b""));
        let path = temp_file("late.png", &out);
        let card = load(&path);
        assert_eq!(card.payloads.len(), 1);
        fs::remove_file(path).ok();
    }

    #[test]
    fn unix_date_formatting() {
        assert_eq!(format_unix(0), "1970-01-01");
        assert_eq!(format_unix(1_700_000_000), "2023-11-14");
    }

    #[test]
    fn export_character_strips_embedded_lorebook() {
        let raw = serde_json::json!({
            "spec": "chara_card_v2",
            "spec_version": "2.0",
            "data": {
                "name": "Alice",
                "description": "d",
                "character_book": {"name": "Book of Alice", "entries": []}
            }
        });
        let payload = classify(PayloadKind::Chara, raw, 0, 1);
        let out: serde_json::Value = serde_json::from_str(&export_character(&payload)).unwrap();
        assert!(out["data"].get("character_book").is_none());
        assert_eq!(out["data"]["name"], "Alice");

        let all: serde_json::Value = serde_json::from_str(&export_all(&payload)).unwrap();
        assert!(all["data"]["character_book"].is_object());

        let book = export_lorebook(&payload).unwrap();
        let v: serde_json::Value = serde_json::from_str(&book).unwrap();
        // Export Lorebook keeps the book's own character_book format.
        assert_eq!(v["name"], "Book of Alice");
        assert!(v["entries"].is_array());
        // Export World Info converts it to the World Info schema.
        let wi: serde_json::Value =
            serde_json::from_str(&export_world_info(&payload).unwrap()).unwrap();
        assert!(wi["entries"].is_object());
        assert_eq!(
            lorebook_file_name(&payload).as_deref(),
            Some("Book of Alice")
        );
    }

    #[test]
    fn export_handles_card_without_lorebook() {
        let raw = serde_json::json!({
            "spec": "chara_card_v2",
            "spec_version": "2.0",
            "data": {"name": "Solo", "description": "d"}
        });
        let payload = classify(PayloadKind::Chara, raw, 0, 1);
        assert!(export_lorebook(&payload).is_none());
        assert!(lorebook_file_name(&payload).is_none());
        assert!(!has_lorebook(&payload), "absent book is no book");

        let raw_null = serde_json::json!({
            "spec": "chara_card_v2",
            "spec_version": "2.0",
            "data": {"name": "Nullish", "character_book": null}
        });
        let null_payload = classify(PayloadKind::Chara, raw_null, 0, 1);
        assert!(!has_lorebook(&null_payload), "a null book is no book");
        assert!(
            export_lorebook(&null_payload).is_none(),
            "null book exports nothing"
        );
        let out: serde_json::Value = serde_json::from_str(&export_character(&payload)).unwrap();
        assert_eq!(out["data"]["name"], "Solo");
    }

    #[test]
    fn unnamed_lorebook_falls_back_to_character_name() {
        let raw = serde_json::json!({
            "spec": "chara_card_v2",
            "spec_version": "2.0",
            "data": {
                "name": "Dia",
                "description": "d",
                "character_book": {"name": "", "entries": [{"content": "x"}]}
            }
        });
        let payload = classify(PayloadKind::Chara, raw, 0, 1);
        let text = export_lorebook(&payload).unwrap();
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(
            v["name"], "Dia",
            "empty lorebook name is filled with the character name"
        );
        assert_eq!(lorebook_file_name(&payload).as_deref(), Some("Dia_lore"));
        // World Info export has no name field; the name is only in the
        // file name.
        let wi: serde_json::Value =
            serde_json::from_str(&export_world_info(&payload).unwrap()).unwrap();
        assert!(wi["entries"].is_object());
        assert!(wi.get("name").is_none());

        // Same when the name key is entirely absent.
        let raw = serde_json::json!({
            "spec": "chara_card_v2",
            "spec_version": "2.0",
            "data": {"name": "Sakura", "character_book": {"entries": []}}
        });
        let payload = classify(PayloadKind::Chara, raw, 0, 1);
        let text = export_lorebook(&payload).unwrap();
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v["name"], "Sakura");
        assert_eq!(lorebook_file_name(&payload).as_deref(), Some("Sakura_lore"));
    }

    #[test]
    fn sanitize_file_name_replaces_bad_characters() {
        let name = sanitize_file_name("world/lore:book*?\"<>|");
        for bad in ['/', '\\', ':', '*', '?', '"', '<', '>', '|'] {
            assert!(!name.contains(bad), "{name} still contains {bad}");
        }
        assert_eq!(sanitize_file_name("  spaced. "), "spaced");
        assert_eq!(sanitize_file_name("."), "lorebook");
        assert_eq!(sanitize_file_name(""), "lorebook");
    }

    #[test]
    fn json_sibling_replaces_extension() {
        assert_eq!(
            json_sibling(std::path::Path::new("/x/card.png")),
            PathBuf::from("/x/card.json")
        );
    }

    fn aicc_card_json(name: &str) -> String {
        serde_json::json!({
            "spec": "aicc_card",
            "spec_version": "1.0",
            "id": "6b1f2d0e-93a4-4c7e-b5d8-2f1a0c9e7d42",
            "data": {
                "name": name,
                "general_description": "Night-ferry pilot.",
                "appearance": "Lean and weathered.",
                "personality": {
                    "core": "Wry, patient, private.",
                    "behavior_rules": ["Never speak for {{user}}."],
                    "speech_style": {
                        "tone": "dry",
                        "verbosity": "medium",
                        "format": "third person",
                        "patterns": ["calls {{user}} 'passenger'"]
                    }
                },
                "background_history": "Father drowned.",
                "world_setting_context": "Flooded canal city.",
                "dialogue": {
                    "greetings": ["Last crossing, passenger."],
                    "dialogue_examples": ["{{user}}: Scared?\n{{char}}: Never."],
                    "group_only_greetings": []
                },
                "prompts": {
                    "system_prompt": "",
                    "post_history_instructions": "",
                    "depth_prompt": { "text": "River is high.", "depth": 4, "role": "system" }
                },
                "world": {
                    "worldbook_name": "",
                    "worldbook_entries": [
                        { "id": 0, "keys": ["Heron"], "comment": "The Heron", "content": "The ferry." }
                    ]
                },
                "metadata": {
                    "card_format": "AICC-Chat",
                    "char_ui_name": "Ines Varga",
                    "creator": "maker",
                    "notes": "try the night greeting",
                    "version": "1.2",
                    "tags": ["fantasy", "adult"]
                }
            },
            "aicc_id": "b541e858-cc37-4b9e-aed6-12363c0a32f8"
        })
        .to_string()
    }

    #[test]
    fn detects_and_maps_aicc_cards() {
        let file = png_with(&[text_chunk("ccv3", &b64(&aicc_card_json("Ines Varga")))]);
        let path = temp_file("aicc.png", &file);
        let loaded = load(&path);
        assert_eq!(loaded.payloads.len(), 1);
        let payload = &loaded.payloads[0];
        assert_eq!(payload.spec, SpecVersion::Aicc);

        let fields = fields(&payload.data, payload.spec);
        let labels: Vec<&str> = fields.iter().map(|f| f.label).collect();
        for expected in [
            "Name",
            "Description",
            "Appearance",
            "Personality",
            "Behavior Rules",
            "Speech Tone",
            "Speech Patterns",
            "Background & History",
            "World, Setting & Context",
            "Greetings",
            "Example Dialogue",
            "Depth Prompt",
            "Worldbook",
            "Display Name",
            "Creator",
            "Creator Notes",
            "Card Version",
            "Tags",
            "Card Format",
        ] {
            assert!(
                labels.contains(&expected),
                "missing AICC field {expected} in {labels:?}"
            );
        }

        let field = |label: &str| {
            fields
                .iter()
                .find(|f| f.label == label)
                .map(|f| f.value.clone())
        };
        assert_eq!(
            field("Description"),
            Some(FieldValue::Text("Night-ferry pilot.".into()))
        );
        assert_eq!(
            field("Behavior Rules"),
            Some(FieldValue::Strings(
                vec!["Never speak for {{user}}.".into()]
            ))
        );
        // Empty fields still render (as muted "not set" blocks) so the
        // order stays stable across cards.
        assert_eq!(field("System Prompt"), Some(FieldValue::Empty));
        assert_eq!(field("Group-Only Greetings"), Some(FieldValue::Empty));
        fs::remove_file(path).ok();
    }

    #[test]
    fn aicc_worldbook_counts_as_lorebook_for_export() {
        let raw: serde_json::Value = serde_json::from_str(&aicc_card_json("Dia")).unwrap();
        let payload = classify(PayloadKind::Ccv3, raw, 0, 1);
        assert!(has_lorebook(&payload));

        let text = export_lorebook(&payload).unwrap();
        let book: serde_json::Value = serde_json::from_str(&text).unwrap();
        // Export Lorebook keeps the AICC worldbook's own format; the
        // unnamed worldbook's name is filled with the character name.
        assert_eq!(book["name"], "Dia");
        assert_eq!(book["entries"].as_array().unwrap().len(), 1);
        // Export World Info converts it; the name lives only in the
        // file name.
        let wi: serde_json::Value =
            serde_json::from_str(&export_world_info(&payload).unwrap()).unwrap();
        assert!(wi["entries"].is_object());
        assert_eq!(wi["entries"]["0"]["content"], "The ferry.");

        assert_eq!(lorebook_file_name(&payload).as_deref(), Some("Dia_lore"));

        // A named worldbook keeps its own name.
        let mut raw: serde_json::Value = serde_json::from_str(&aicc_card_json("Dia")).unwrap();
        raw["data"]["world"]["worldbook_name"] = serde_json::json!("Lowmarsh");
        let payload = classify(PayloadKind::Ccv3, raw, 0, 1);
        assert_eq!(lorebook_file_name(&payload).as_deref(), Some("Lowmarsh"));
        let book: serde_json::Value =
            serde_json::from_str(&export_lorebook(&payload).unwrap()).unwrap();
        assert_eq!(book["name"], "Lowmarsh");

        // No entries means no lorebook.
        let mut raw: serde_json::Value = serde_json::from_str(&aicc_card_json("Dia")).unwrap();
        raw["data"]["world"]["worldbook_entries"] = serde_json::json!([]);
        let payload = classify(PayloadKind::Ccv3, raw, 0, 1);
        assert!(!has_lorebook(&payload));
        assert!(export_lorebook(&payload).is_none());
    }

    #[test]
    fn export_character_keeps_aicc_world() {
        let raw: serde_json::Value = serde_json::from_str(&aicc_card_json("Ines")).unwrap();
        let payload = classify(PayloadKind::Chara, raw, 0, 1);
        let out: serde_json::Value = serde_json::from_str(&export_character(&payload)).unwrap();
        assert_eq!(out["spec"], "aicc_card");
        assert!(
            out["data"]["world"]["worldbook_entries"].is_array(),
            "AICC lore lives in data.world and is not stripped by character export"
        );
    }

    #[test]
    fn mix_folder_contains_both_formats_and_all_parse() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("samples/mix");
        if !dir.is_dir() {
            eprintln!("samples/mix not present, skipping");
            return;
        }
        let mut entries = Vec::new();
        collect_sample_pngs(&dir, &mut entries);
        assert!(entries.len() >= 2, "expected a mixed fixture set");
        let mut saw_v2 = false;
        let mut saw_aicc = false;
        for path in entries {
            let card = load(&path);
            let payload = card.payloads.first().unwrap_or_else(|| {
                panic!(
                    "{}: no payloads, warnings {:?}",
                    path.display(),
                    card.warnings
                )
            });
            let name = fields(&payload.data, payload.spec)
                .into_iter()
                .find(|f| f.label == "Name")
                .expect("name field");
            assert_ne!(name.value, FieldValue::Empty, "{}", path.display());
            match payload.spec {
                SpecVersion::V2 => saw_v2 = true,
                SpecVersion::Aicc => saw_aicc = true,
                other => panic!("{}: unexpected spec {other:?}", path.display()),
            }
        }
        assert!(
            saw_v2 && saw_aicc,
            "mix folder must hold both V2 and AICC cards"
        );
    }

    #[test]
    fn all_rin_samples_parse_as_aicc() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("samples/rin");
        if !dir.is_dir() {
            eprintln!("samples/rin not present, skipping");
            return;
        }
        let mut count = 0;
        for entry in fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().and_then(|e| e.to_str()) != Some("png") {
                continue;
            }
            let card = load(&path);
            assert!(
                !card.payloads.is_empty(),
                "{}: expected card payloads, warnings: {:?}",
                path.display(),
                card.warnings
            );
            let payload = &card.payloads[0];
            // The folder also holds the user's working files (e.g.
            // `.st.` conversions); only `.aicc`-marked files must be
            // native AICC cards.
            let is_aicc_named = path
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.contains(".aicc."));
            if is_aicc_named {
                assert_eq!(payload.spec, SpecVersion::Aicc, "{}", path.display());
            }
            let name = fields(&payload.data, payload.spec)
                .into_iter()
                .find(|f| f.label == "Name")
                .expect("name field");
            assert_ne!(
                name.value,
                FieldValue::Empty,
                "{}: empty name",
                path.display()
            );
            count += 1;
        }
        assert!(count >= 4, "expected the sample AICC cards");
    }

    fn samples_dir() -> Option<PathBuf> {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("samples");
        dir.is_dir().then_some(dir)
    }

    /// Every `.png` fixture under samples/, recursing into the format
    /// subfolders (ccv2/, rin/, mix/, ...).
    fn collect_sample_pngs(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                collect_sample_pngs(&path, out);
            } else if path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("png"))
            {
                out.push(path);
            }
        }
    }

    #[test]
    fn all_samples_parse() {
        let Some(dir) = samples_dir() else {
            eprintln!("samples/ not present, skipping");
            return;
        };
        let mut entries = Vec::new();
        collect_sample_pngs(&dir, &mut entries);
        let mut count = 0;
        for path in entries {
            let card = load(&path);
            assert!(
                !card.payloads.is_empty(),
                "{}: expected card payloads, warnings: {:?}",
                path.display(),
                card.warnings
            );
            let payload = &card.payloads[0];
            let name = fields(&payload.data, payload.spec)
                .into_iter()
                .find(|f| f.label == "Name")
                .expect("name field");
            assert_ne!(
                name.value,
                FieldValue::Empty,
                "{}: empty name",
                path.display()
            );
            count += 1;
        }
        assert!(count > 0, "no samples found");
    }

    #[test]
    fn samples_have_duplicate_chara_chunks() {
        // The real-world fixture set is known to carry two identical or
        // conflicting chara chunks in every PNG; the walker must surface
        // them all for the duplicate/conflict warning to fire.
        let Some(dir) = samples_dir() else {
            eprintln!("samples/ not present, skipping");
            return;
        };
        let path = dir.join("ccv2/main_alice-89fca9a6_spec_v2.png");
        if !path.is_file() {
            return;
        }
        let mut warnings = Vec::new();
        let bytes = fs::read(&path).unwrap();
        let chunks = walk_text_chunks(&bytes, &mut warnings);
        let chara = chunks
            .iter()
            .filter(|(k, _)| *k == PayloadKind::Chara)
            .count();
        assert_eq!(chara, 2, "expected two chara chunks in the Alice fixture");
    }

    // -- editing and saving (Stage 4) ------------------------------------

    use std::collections::BTreeMap;

    #[test]
    fn edited_chunk_round_trips_through_save() {
        let orig = png_with(&[text_chunk(
            "chara",
            &b64(&card_json("Alice", Some("chara_card_v2"))),
        )]);
        let path = temp_file("rt-orig.png", &orig);
        let card = load(&path);

        let mut data = card.payloads[0].data.clone();
        data["name"] = serde_json::json!("Alicia");
        let mut edits = BTreeMap::new();
        // Editing a V2 chunk upgrades it to V3.
        edits.insert(0, ChunkEdit { data, spec: SpecVersion::V3, raw: None });

        let saved = write_edited_png(&orig, &card, &edits).unwrap();
        let saved_path = temp_file("rt-saved.png", &saved);
        let reloaded = load(&saved_path);

        assert_eq!(reloaded.payloads.len(), 1);
        assert_eq!(reloaded.payloads[0].spec, SpecVersion::V3);
        assert_eq!(reloaded.payloads[0].kind, PayloadKind::Ccv3);
        assert_eq!(reloaded.payloads[0].data["name"], "Alicia");
        assert_eq!(
            reloaded.payloads[0].raw["spec"],
            serde_json::json!("chara_card_v3")
        );
        assert!(reloaded.warnings.is_empty(), "{:?}", reloaded.warnings);
    }

    #[test]
    fn save_preserves_image_and_untouched_chunks() {
        // [chara A, chara B]: edit only B; A and the image data survive.
        let a = text_chunk("chara", &b64(&card_json("Alice", Some("chara_card_v2"))));
        let b = text_chunk("chara", &b64(&card_json("Bella", Some("chara_card_v2"))));
        let orig = png_with(&[a.clone(), b.clone()]);
        let path = temp_file("pres-orig.png", &orig);
        let card = load(&path);
        assert_eq!(card.payloads.len(), 2);

        // Payload 0 = first chara (Alice); payload 1 = Bella. Edit only
        // payload 1.
        let mut data = card.payloads[1].data.clone();
        data["name"] = serde_json::json!("Bianca");
        let mut edits = BTreeMap::new();
        edits.insert(1, ChunkEdit { data, spec: SpecVersion::V2, raw: None });

        let saved = write_edited_png(&orig, &card, &edits).unwrap();

        // The untouched chunks survive byte-for-byte.
        let a_bytes = a.clone();
        assert!(saved.windows(a_bytes.len()).any(|w| w == a_bytes.as_slice()));
        // The image data survives byte-for-byte.
        assert!(saved
            .windows(b"fake-image-data".len())
            .any(|w| w == b"fake-image-data"));

        // The edited chunk moved to the front: reloaded payloads are
        // (both chara, file order) Bianca first, then Alice.
        let saved_path = temp_file("pres-saved.png", &saved);
        let reloaded = load(&saved_path);
        assert_eq!(reloaded.payloads.len(), 2);
        assert_eq!(reloaded.payloads[0].data["name"], "Bianca");
        assert_eq!(reloaded.payloads[0].chunk_index, 0);
        assert_eq!(reloaded.payloads[1].data["name"], "Alice");
        assert_eq!(reloaded.payloads[1].chunk_index, 1);
    }

    #[test]
    fn upgrade_discards_the_original_chunk() {
        // Two chara chunks; the second (Bella) is upgraded to V3. The
        // original chara chunk for Bella is discarded; Alice survives.
        let a = text_chunk("chara", &b64(&card_json("Alice", Some("chara_card_v2"))));
        let b = text_chunk("chara", &b64(&card_json("Bella", Some("chara_card_v2"))));
        let orig = png_with(&[a, b]);
        let path = temp_file("upg-orig.png", &orig);
        let card = load(&path);

        let mut data = card.payloads[1].data.clone();
        data["name"] = serde_json::json!("Bianca");
        let mut edits = BTreeMap::new();
        edits.insert(1, ChunkEdit { data, spec: SpecVersion::V3, raw: None });

        let saved = write_edited_png(&orig, &card, &edits).unwrap();
        let saved_path = temp_file("upg-saved.png", &saved);
        let reloaded = load(&saved_path);

        // ccv3 first (Bianca), then the untouched chara (Alice).
        assert_eq!(reloaded.payloads.len(), 2);
        assert_eq!(reloaded.payloads[0].spec, SpecVersion::V3);
        assert_eq!(reloaded.payloads[0].data["name"], "Bianca");
        assert_eq!(reloaded.payloads[1].spec, SpecVersion::V2);
        assert_eq!(reloaded.payloads[1].data["name"], "Alice");
    }

    #[test]
    fn aicc_edit_keeps_its_spec_and_keyword() {
        let json = serde_json::json!({
            "spec": "aicc_card", "spec_version": "1.0",
            "id": "6b1f2d0e-93a4-4c7e-b5d8-2f1a0c9e7d42",
            "data": {"name": "Ines", "personality": {"core": "wry"}}
        })
        .to_string();
        let orig = png_with(&[text_chunk("chara", &b64(&json))]);
        let path = temp_file("aicc-orig.png", &orig);
        let card = load(&path);
        assert_eq!(card.payloads[0].spec, SpecVersion::Aicc);

        let mut data = card.payloads[0].data.clone();
        data["name"] = serde_json::json!("Ines Varga");
        let mut edits = BTreeMap::new();
        edits.insert(0, ChunkEdit { data, spec: SpecVersion::Aicc, raw: None });

        let saved = write_edited_png(&orig, &card, &edits).unwrap();
        let saved_path = temp_file("aicc-saved.png", &saved);
        let reloaded = load(&saved_path);
        assert_eq!(reloaded.payloads.len(), 1);
        assert_eq!(reloaded.payloads[0].spec, SpecVersion::Aicc);
        assert_eq!(reloaded.payloads[0].data["name"], "Ines Varga");
        assert_eq!(
            reloaded.payloads[0].raw["id"],
            serde_json::json!("6b1f2d0e-93a4-4c7e-b5d8-2f1a0c9e7d42")
        );
        assert_eq!(reloaded.payloads[0].raw["spec"], serde_json::json!("aicc_card"));
    }

    #[test]
    fn card_onto_image_strips_the_images_own_chunks() {
        // The replacement image is itself a card; its chunk must not
        // survive, ours are inserted before IEND.
        let image = png_with(&[
            text_chunk("chara", &b64(&card_json("Other", Some("chara_card_v2")))),
        ]);
        let json: serde_json::Value =
            serde_json::from_str(&card_json("Alice", Some("chara_card_v2"))).unwrap();
        let out = write_card_onto_image(&image, &[("chara", json.clone())]).unwrap();

        let path = temp_file("onto.png", &out);
        let card = load(&path);
        assert_eq!(card.payloads.len(), 1, "image's own chunk stripped");
        assert_eq!(card.payloads[0].data["name"], "Alice");
        assert!(card.warnings.is_empty(), "{:?}", card.warnings);
        // The image data survives.
        assert!(out
            .windows(b"fake-image-data".len())
            .any(|w| w == b"fake-image-data"));
        // Our chunk sits directly before IEND.
        let iend = out.windows(4).position(|w| w == b"IEND").unwrap();
        let chara = out
            .windows(5)
            .position(|w| w == b"chara")
            .unwrap();
        assert!(chara < iend);
    }

    #[test]
    fn save_base_name_strips_existing_suffix() {
        assert_eq!(save_base_name(Path::new("card.st.00.png")), "card");
        assert_eq!(save_base_name(Path::new("card.aicc.07.png")), "card");
        // Earlier iterations' separators are still stripped.
        assert_eq!(save_base_name(Path::new("card_st_00.png")), "card");
        assert_eq!(save_base_name(Path::new("card.st_00.png")), "card");
        // The suffix of the *other* format is stripped too: converting
        // 'Arisa.aicc.00.png' to ST offers 'Arisa.st.00.png'.
        assert_eq!(save_base_name(Path::new("Arisa.aicc.00.png")), "Arisa");
        // The site's '.aicc' marker is stripped as well:
        // 'Arisa.aicc.png' saves as 'Arisa.aicc.00.png' (AICC) or
        // 'Arisa.st.00.png' (ST).
        assert_eq!(save_base_name(Path::new("Arisa.aicc.png")), "Arisa");
        assert_eq!(save_base_name(Path::new("card.png")), "card");
        // A name that merely ends in digits is kept.
        assert_eq!(save_base_name(Path::new("unit_42.png")), "unit_42");
        assert_eq!(save_base_name(Path::new("unit.st.png")), "unit");
    }

    #[test]
    fn save_file_path_finds_a_free_slot() {
        let dir = std::env::temp_dir().join(format!(
            "zd-ccv-savepath-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("hero.png");
        std::fs::write(&src, b"png").unwrap();

        let first = save_file_path(&src, "st");
        assert_eq!(first, dir.join("hero.st.00.png"));
        std::fs::write(&first, b"png").unwrap();
        let second = save_file_path(&src, "st");
        assert_eq!(second, dir.join("hero.st.01.png"));
        std::fs::write(&second, b"png").unwrap();
        // Re-saving an already-saved card: the base name is filtered.
        let again = save_file_path(&first, "st");
        assert_eq!(again, dir.join("hero.st.02.png"));

        // AICC cards keep the site's naming style: the '.aicc' infix
        // stays intact for other programs.
        let aicc_src = dir.join("Arisa.aicc.png");
        std::fs::write(&aicc_src, b"png").unwrap();
        let aicc_first = save_file_path(&aicc_src, "aicc");
        assert_eq!(aicc_first, dir.join("Arisa.aicc.00.png"));
        std::fs::write(&aicc_first, b"png").unwrap();
        assert_eq!(
            save_file_path(&aicc_src, "aicc"),
            dir.join("Arisa.aicc.01.png")
        );

        // Converting a saved AICC card to ST: only the basename is used.
        assert_eq!(
            save_file_path(&aicc_first, "st"),
            dir.join("Arisa.st.00.png")
        );

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn writer_rejects_non_png_and_empty_edits() {
        let card_file = png_with(&[text_chunk(
            "chara",
            &b64(&card_json("Alice", Some("chara_card_v2"))),
        )]);
        let path = temp_file("rej.png", &card_file);
        let card = load(&path);
        assert!(write_edited_png(&card_file, &card, &BTreeMap::new()).is_err());
        assert!(write_edited_png(b"not a png", &card, &{
            let mut e = BTreeMap::new();
            e.insert(
                0,
                ChunkEdit { data: card.payloads[0].data.clone(), spec: SpecVersion::V2, raw: None },
            );
            e
        })
        .is_err());
    }
}
