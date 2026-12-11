//! Editable-field model for the Edit Fields mode (PLAN2.md, Editing).
//!
//! Deliberately free of GUI dependencies: this module only describes
//! which character-data fields are editable (by JSON pointer into the
//! payload's `data` object), how they are presented, and how values are
//! read from / written back into the JSON.
//!
//! Not editable (PLAN2.md): tags, lorebook/worldbook entries, and the
//! raw `extensions` block. V1/V2 chunks are upgraded to V3 before
//! editing, so the ST edit list is the V3 field set.

use crate::card::SpecVersion;

/// How an editable field is presented.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditKind {
    /// Single-line text.
    Single,
    /// Multiline text box.
    Multi,
    /// ST list: one box, items separated by blank lines
    /// (e.g. `alternate_greetings`).
    StList,
    /// AICC list: one box per item, following the AICC structure
    /// (e.g. `dialogue.greetings`, `personality.behavior_rules`).
    AiccList,
}

/// One editable field: a JSON pointer into the `data` object.
#[derive(Debug, Clone, Copy)]
pub struct EditField {
    pub pointer: &'static str,
    pub label: &'static str,
    pub kind: EditKind,
}

const ST_FIELDS: &[EditField] = &[
    EditField { pointer: "/name", label: "Name", kind: EditKind::Single },
    EditField { pointer: "/nickname", label: "Nickname", kind: EditKind::Single },
    EditField { pointer: "/description", label: "Description", kind: EditKind::Multi },
    EditField { pointer: "/personality", label: "Personality", kind: EditKind::Multi },
    EditField { pointer: "/scenario", label: "Scenario", kind: EditKind::Multi },
    EditField { pointer: "/first_mes", label: "First message", kind: EditKind::Multi },
    EditField {
        pointer: "/alternate_greetings",
        label: "Alternate greetings",
        kind: EditKind::StList,
    },
    EditField { pointer: "/mes_example", label: "Message examples", kind: EditKind::Multi },
    EditField { pointer: "/creator_notes", label: "Creator notes", kind: EditKind::Multi },
    EditField { pointer: "/system_prompt", label: "System prompt", kind: EditKind::Multi },
    EditField {
        pointer: "/post_history_instructions",
        label: "Post-history instructions",
        kind: EditKind::Multi,
    },
    EditField { pointer: "/creator", label: "Creator", kind: EditKind::Single },
    EditField {
        pointer: "/character_version",
        label: "Character version",
        kind: EditKind::Single,
    },
    EditField { pointer: "/tags", label: "Tags", kind: EditKind::AiccList },
];

const AICC_FIELDS: &[EditField] = &[
    EditField { pointer: "/name", label: "Name", kind: EditKind::Single },
    EditField {
        pointer: "/general_description",
        label: "General description",
        kind: EditKind::Multi,
    },
    EditField { pointer: "/appearance", label: "Appearance", kind: EditKind::Multi },
    EditField {
        pointer: "/personality/core",
        label: "Personality core",
        kind: EditKind::Multi,
    },
    EditField {
        pointer: "/personality/behavior_rules",
        label: "Behavior rules",
        kind: EditKind::AiccList,
    },
    EditField {
        pointer: "/personality/speech_style/tone",
        label: "Speech tone",
        kind: EditKind::Single,
    },
    EditField {
        pointer: "/personality/speech_style/verbosity",
        label: "Speech verbosity",
        kind: EditKind::Single,
    },
    EditField {
        pointer: "/personality/speech_style/format",
        label: "Speech format",
        kind: EditKind::Multi,
    },
    EditField {
        pointer: "/personality/speech_style/patterns",
        label: "Speech patterns",
        kind: EditKind::AiccList,
    },
    EditField {
        pointer: "/background_history",
        label: "Background & history",
        kind: EditKind::Multi,
    },
    EditField {
        pointer: "/world_setting_context",
        label: "World, setting & context",
        kind: EditKind::Multi,
    },
    EditField { pointer: "/dialogue/greetings", label: "Greetings", kind: EditKind::AiccList },
    EditField {
        pointer: "/dialogue/dialogue_examples",
        label: "Example dialogue",
        kind: EditKind::AiccList,
    },
    EditField {
        pointer: "/dialogue/group_only_greetings",
        label: "Group-only greetings",
        kind: EditKind::AiccList,
    },
    EditField {
        pointer: "/prompts/system_prompt",
        label: "System prompt",
        kind: EditKind::Multi,
    },
    EditField {
        pointer: "/prompts/post_history_instructions",
        label: "Post-history instructions",
        kind: EditKind::Multi,
    },
    EditField {
        pointer: "/prompts/depth_prompt/text",
        label: "Depth prompt text",
        kind: EditKind::Multi,
    },
    EditField {
        pointer: "/metadata/char_ui_name",
        label: "Display name",
        kind: EditKind::Single,
    },
    EditField { pointer: "/metadata/creator", label: "Creator", kind: EditKind::Single },
    EditField { pointer: "/metadata/notes", label: "Creator notes", kind: EditKind::Multi },
    EditField { pointer: "/metadata/version", label: "Card version", kind: EditKind::Single },
    EditField { pointer: "/metadata/tags", label: "Tags", kind: EditKind::AiccList },
];

/// The editable fields for a spec. ST chunks are always edited as V3
/// (V1/V2 upgrade on first edit).
pub fn edit_fields(spec: SpecVersion) -> &'static [EditField] {
    match spec {
        SpecVersion::Aicc => AICC_FIELDS,
        _ => ST_FIELDS,
    }
}

/// The string at a JSON pointer, or "" when absent (unused AICC fields
/// are blank, not null).
pub fn get_string(data: &serde_json::Value, pointer: &str) -> String {
    data.pointer(pointer)
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string()
}

/// The string list at a JSON pointer, or empty when absent.
pub fn get_list(data: &serde_json::Value, pointer: &str) -> Vec<String> {
    data.pointer(pointer)
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .map(|v| v.as_str().unwrap_or("").to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// Set the string at a JSON pointer, creating intermediate objects as
/// needed. An empty string is stored as "" (blank, not null).
pub fn set_string(data: &mut serde_json::Value, pointer: &str, value: &str) {
    let mut parts = pointer.split('/').filter(|p| !p.is_empty()).peekable();
    let mut node = data;
    while let Some(part) = parts.next() {
        if parts.peek().is_none() {
            if let Some(obj) = node.as_object_mut() {
                obj.insert(part.to_string(), serde_json::Value::String(value.to_string()));
            }
            return;
        }
        if !node.is_object() {
            *node = serde_json::Value::Object(serde_json::Map::new());
        }
        node = node
            .as_object_mut()
            .unwrap()
            .entry(part.to_string())
            .or_insert(serde_json::Value::Object(serde_json::Map::new()));
    }
}

/// Set the string list at a JSON pointer, creating intermediate objects
/// as needed.
pub fn set_list(data: &mut serde_json::Value, pointer: &str, items: Vec<String>) {
    let mut parts = pointer.split('/').filter(|p| !p.is_empty()).peekable();
    let mut node = data;
    while let Some(part) = parts.next() {
        if parts.peek().is_none() {
            if let Some(obj) = node.as_object_mut() {
                obj.insert(
                    part.to_string(),
                    serde_json::Value::Array(
                        items.into_iter().map(serde_json::Value::String).collect(),
                    ),
                );
            }
            return;
        }
        if !node.is_object() {
            *node = serde_json::Value::Object(serde_json::Map::new());
        }
        node = node
            .as_object_mut()
            .unwrap()
            .entry(part.to_string())
            .or_insert(serde_json::Value::Object(serde_json::Map::new()));
    }
}

/// Render an ST list as one text box: items separated by blank lines.
pub fn st_list_to_text(items: &[String]) -> String {
    items.join("\n\n")
}

/// Split an ST list text box back into items on blank lines. Empty
/// paragraphs are dropped; an empty box yields an empty list.
pub fn st_list_from_text(text: &str) -> Vec<String> {
    let mut items = Vec::new();
    let mut current = String::new();
    for line in text.lines() {
        if line.trim().is_empty() {
            if !current.trim().is_empty() {
                items.push(current.trim().to_string());
            }
            current.clear();
        } else {
            if !current.is_empty() {
                current.push('\n');
            }
            current.push_str(line);
        }
    }
    if !current.trim().is_empty() {
        items.push(current.trim().to_string());
    }
    items
}

// ---------------------------------------------------------------------------
// Load JSON (PLAN2.md): card and lorebook detection and conversion
// ---------------------------------------------------------------------------

/// What a JSON file loaded via Edit > Load JSON turned out to be.
pub enum LoadedJson {
    /// A card: (full JSON, spec, character data).
    Card(serde_json::Value, crate::card::SpecVersion, serde_json::Value),
    /// A lorebook: (name if the file has one, entries).
    Lorebook(Option<String>, Vec<serde_json::Value>),
    /// Neither a card nor a lorebook; the message explains why.
    Invalid(String),
}

/// Detect what a loaded JSON file is (PLAN2.md, Load JSON): any card
/// JSON (V1/V2/V3/AICC) or one of the three lorebook shapes, all
/// auto-detected. Lorebook entry data is carried over without
/// modifying entry fields.
pub fn classify_loaded_json(value: &serde_json::Value) -> LoadedJson {
    if !value.is_object() {
        return LoadedJson::Invalid("the file is not a JSON object".into());
    }
    // Card?
    match value.get("spec").and_then(|s| s.as_str()) {
        Some("chara_card_v2") => {
            return card_loaded(value, crate::card::SpecVersion::V2);
        }
        Some("chara_card_v3") => {
            return card_loaded(value, crate::card::SpecVersion::V3);
        }
        Some("aicc_card") => {
            return card_loaded(value, crate::card::SpecVersion::Aicc);
        }
        Some(other) => {
            return LoadedJson::Invalid(format!(
                "unknown card spec: {other}"
            ));
        }
        None => {
            // Lorebook shapes first: they may also carry a name, which
            // must not be mistaken for a flat V1 card.
            if value.get("worldbook_entries").is_some() {
                // AICC world object.
                let name = value
                    .get("worldbook_name")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string());
                return LoadedJson::Lorebook(name, entries_of(value, "worldbook_entries"));
            }
            match value.get("entries") {
                Some(entries) if entries.is_array() => {
                    // Embedded character book form.
                    let name = value
                        .get("name")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string());
                    return LoadedJson::Lorebook(name, entries_array(entries));
                }
                Some(entries) if entries.is_object() => {
                    // Standalone SillyTavern world info: entries keyed by id.
                    let list = world_info_to_book_entries(entries);
                    return LoadedJson::Lorebook(None, list);
                }
                _ => {}
            }
            // V1: flat JSON without a spec wrapper.
            if value.get("name").is_some_and(|n| n.is_string()) {
                return card_loaded(value, crate::card::SpecVersion::V1);
            }
        }
    }
    LoadedJson::Invalid(
        "not a card JSON (no known spec) and not a lorebook (no entries)".into(),
    )
}

fn card_loaded(
    value: &serde_json::Value,
    spec: crate::card::SpecVersion,
) -> LoadedJson {
    let data = match spec {
        crate::card::SpecVersion::V1 => value.clone(),
        _ => match value.get("data") {
            Some(data) if data.is_object() => data.clone(),
            _ => {
                return LoadedJson::Invalid(
                    "the card JSON has no data object".into(),
                );
            }
        },
    };
    LoadedJson::Card(value.clone(), spec, data)
}

fn entries_of(value: &serde_json::Value, key: &str) -> Vec<serde_json::Value> {
    value.get(key).map(entries_array).unwrap_or_default()
}

fn entries_array(value: &serde_json::Value) -> Vec<serde_json::Value> {
    value.as_array().cloned().unwrap_or_default()
}

/// Map a standalone SillyTavern World Info file into the embedded
/// `character_book` entry shape (docs/book_world.md,
/// docs/book_differences.md): the entries dictionary becomes an array,
/// each entry gains `id` (from `uid`, falling back to the dictionary
/// key), and the fields are converted to the book schema -
/// `keys`/`secondary_keys`/`insertion_order`/`enabled` (inverted from
/// `disable`), the string-form root `position` with the integer kept
/// in `extensions.position`, and the World Info fields moved into
/// `extensions` with snake_case names. `addMemo` and `uid` have no
/// book home and are dropped. Required book fields (`keys`, `content`,
/// `enabled`, `insertion_order`) get their spec defaults when absent.
pub fn world_info_to_book_entries(entries: &serde_json::Value) -> Vec<serde_json::Value> {
    entries
        .as_object()
        .map(|map| {
            map.iter()
                .enumerate()
                .map(|(i, (dict_key, entry))| {
                    let id = entry
                        .get("uid")
                        .and_then(|v| v.as_u64())
                        .or_else(|| dict_key.parse::<u64>().ok())
                        .unwrap_or(i as u64);
                    let mut book = serde_json::Map::new();
                    book.insert("id".into(), serde_json::json!(id));
                    // Trigger fields: key -> keys, keysecondary ->
                    // secondary_keys (required; default empty).
                    book.insert(
                        "keys".into(),
                        entry.get("key").cloned().unwrap_or(serde_json::json!([])),
                    );
                    book.insert(
                        "secondary_keys".into(),
                        entry
                            .get("keysecondary")
                            .cloned()
                            .unwrap_or(serde_json::json!([])),
                    );
                    if let Some(content) = entry.get("content") {
                        book.insert("content".into(), content.clone());
                    }
                    for same in ["selective", "constant"] {
                        if let Some(value) = entry.get(same) {
                            book.insert(same.into(), value.clone());
                        }
                    }
                    if let Some(comment) = entry.get("comment") {
                        book.insert("comment".into(), comment.clone());
                    }
                    // Insertion priority: order -> insertion_order
                    // (required; spec default 100).
                    book.insert(
                        "insertion_order".into(),
                        entry
                            .get("order")
                            .cloned()
                            .unwrap_or(serde_json::json!(100)),
                    );
                    // Logical inversion: disable -> enabled (default
                    // true).
                    let enabled = entry
                        .get("disable")
                        .and_then(|v| v.as_bool())
                        .map(|disable| !disable)
                        .unwrap_or(true);
                    book.insert("enabled".into(), serde_json::json!(enabled));
                    // use_regex: World Info evaluates /regex/ natively;
                    // the book schema defaults it to true.
                    book.insert("use_regex".into(), serde_json::json!(true));
                    // Prompt position: the World Info integer 0-7 becomes
                    // the string-form root position ("after_char" only
                    // for 1) plus the exact integer in extensions.
                    let position = entry.get("position").and_then(|v| v.as_u64()).unwrap_or(0);
                    book.insert(
                        "position".into(),
                        serde_json::json!(if position == 1 { "after_char" } else { "before_char" }),
                    );
                    let mut ext = serde_json::Map::new();
                    ext.insert("position".into(), serde_json::json!(position));
                    // SillyTavern entry fields move into `extensions`;
                    // most keep their name, the camelCase ones become
                    // snake_case. caseSensitive also lands on the entry
                    // root (the book spec allows both).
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
                        if let Some(value) = entry.get(wi_name) {
                            if !value.is_null() {
                                ext.insert(ext_name.into(), value.clone());
                            }
                        }
                    }
                    if let Some(value) = entry.get("caseSensitive") {
                        if !value.is_null() {
                            ext.insert("case_sensitive".into(), value.clone());
                            book.insert("case_sensitive".into(), value.clone());
                        }
                    }
                    if !ext.is_empty() {
                        book.insert(
                            "extensions".into(),
                            serde_json::Value::Object(ext),
                        );
                    }
                    // addMemo and uid have no book home: dropped.
                    serde_json::Value::Object(book)
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Write a loaded lorebook into a chunk's character data (PLAN2.md,
/// Load JSON): the displayed chunk's own book is replaced wholesale.
/// For ST chunks the `character_book` object is replaced; for AICC
/// chunks `world.worldbook_name` + `world.worldbook_entries` are.
/// Entry data is carried over without modification.
pub fn apply_lorebook(
    data: &mut serde_json::Value,
    spec: crate::card::SpecVersion,
    name: Option<&str>,
    entries: Vec<serde_json::Value>,
) -> bool {
    let Some(obj) = data.as_object_mut() else {
        return false;
    };
    match spec {
        crate::card::SpecVersion::Aicc => {
            let world = obj
                .entry("world")
                .or_insert_with(|| serde_json::json!({}));
            if let Some(world_obj) = world.as_object_mut() {
                if let Some(name) = name {
                    world_obj.insert(
                        "worldbook_name".into(),
                        serde_json::Value::String(name.to_string()),
                    );
                }
                world_obj.insert(
                    "worldbook_entries".into(),
                    serde_json::Value::Array(entries),
                );
                true
            } else {
                false
            }
        }
        _ => {
            // Keep the existing book name when the loaded file has none.
            let book_name = match name {
                Some(name) => serde_json::Value::String(name.to_string()),
                None => obj
                    .get("character_book")
                    .and_then(|b| b.get("name").cloned())
                    .unwrap_or(serde_json::Value::String(String::new())),
            };
            obj.insert(
                "character_book".into(),
                serde_json::json!({
                    "name": book_name,
                    "entries": entries,
                }),
            );
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn st_fields_cover_the_editable_set() {
        let fields = edit_fields(SpecVersion::V3);
        let pointers: Vec<_> = fields.iter().map(|f| f.pointer).collect();
        assert!(pointers.contains(&"/name"));
        assert!(pointers.contains(&"/alternate_greetings"));
        assert!(pointers.contains(&"/tags"));
        // Lorebook and extensions are not editable.
        assert!(!pointers.contains(&"/character_book"));
        assert!(!pointers.contains(&"/extensions"));
    }

    #[test]
    fn aicc_fields_cover_the_editable_set() {
        let fields = edit_fields(SpecVersion::Aicc);
        let pointers: Vec<_> = fields.iter().map(|f| f.pointer).collect();
        assert!(pointers.contains(&"/personality/core"));
        assert!(pointers.contains(&"/dialogue/greetings"));
        assert!(pointers.contains(&"/metadata/char_ui_name"));
        assert!(pointers.contains(&"/metadata/tags"));
        // Not editable.
        assert!(!pointers.contains(&"/world/worldbook_entries"));
    }

    #[test]
    fn strings_round_trip_and_create_nesting() {
        let mut data = json!({"name": "Ines"});
        assert_eq!(get_string(&data, "/name"), "Ines");
        assert_eq!(get_string(&data, "/personality/core"), "");

        set_string(&mut data, "/personality/core", "wry, patient");
        assert_eq!(get_string(&data, "/personality/core"), "wry, patient");
        assert_eq!(data["personality"]["core"], json!("wry, patient"));

        // Blank, not null.
        set_string(&mut data, "/general_description", "");
        assert_eq!(data["general_description"], json!(""));
        assert_eq!(get_string(&data, "/general_description"), "");
    }

    #[test]
    fn lists_round_trip_and_create_nesting() {
        let mut data = json!({});
        set_list(&mut data, "/dialogue/greetings", vec![
            "first".into(),
            "second".into(),
        ]);
        assert_eq!(get_list(&data, "/dialogue/greetings"), vec!["first", "second"]);
        assert_eq!(get_list(&data, "/dialogue/dialogue_examples"), Vec::<String>::new());

        set_list(&mut data, "/dialogue/greetings", vec![]);
        assert_eq!(get_list(&data, "/dialogue/greetings"), Vec::<String>::new());
        assert!(data["dialogue"]["greetings"].is_array());
    }

    #[test]
    fn st_list_text_splits_on_blank_lines() {
        let text = "first greeting\n\nsecond greeting\nspans two lines\n\n\nthird\n  \nfourth";
        assert_eq!(
            st_list_from_text(text),
            vec![
                "first greeting",
                "second greeting\nspans two lines",
                "third",
                "fourth",
            ]
        );
        assert_eq!(st_list_from_text(""), Vec::<String>::new());
        assert_eq!(st_list_from_text("  \n\n  "), Vec::<String>::new());

        let items = vec!["a".to_string(), "b\nc".to_string()];
        assert_eq!(st_list_from_text(&st_list_to_text(&items)), items);
    }

    #[test]
    fn classifies_card_shapes() {
        let v2 = json!({"spec": "chara_card_v2", "spec_version": "2.0", "data": {"name": "A"}});
        match classify_loaded_json(&v2) {
            LoadedJson::Card(_, spec, data) => {
                assert_eq!(spec, crate::card::SpecVersion::V2);
                assert_eq!(data["name"], json!("A"));
            }
            _ => panic!("expected a V2 card"),
        }
        let v1 = json!({"name": "Flat", "description": "d"});
        match classify_loaded_json(&v1) {
            LoadedJson::Card(raw, spec, data) => {
                assert_eq!(spec, crate::card::SpecVersion::V1);
                assert_eq!(raw, v1);
                assert_eq!(data["name"], json!("Flat"));
            }
            _ => panic!("expected a V1 card"),
        }
        let bad_spec = json!({"spec": "chara_card_v9", "data": {}});
        assert!(matches!(classify_loaded_json(&bad_spec), LoadedJson::Invalid(_)));
        let no_data = json!({"spec": "chara_card_v3"});
        assert!(matches!(classify_loaded_json(&no_data), LoadedJson::Invalid(_)));
        let not_object = json!([1, 2, 3]);
        assert!(matches!(classify_loaded_json(&not_object), LoadedJson::Invalid(_)));
        let junk = json!({"foo": "bar"});
        assert!(matches!(classify_loaded_json(&junk), LoadedJson::Invalid(_)));
    }

    #[test]
    fn classifies_the_three_lorebook_shapes() {
        // AICC world object.
        let aicc_world = json!({
            "worldbook_name": "Lowmarsh",
            "worldbook_entries": [{"keys": ["Heron"], "content": "ferry"}]
        });
        match classify_loaded_json(&aicc_world) {
            LoadedJson::Lorebook(name, entries) => {
                assert_eq!(name.as_deref(), Some("Lowmarsh"));
                assert_eq!(entries.len(), 1);
            }
            _ => panic!("expected an AICC world lorebook"),
        }

        // Embedded character book form.
        let book = json!({
            "name": "My World",
            "entries": [{"keys": ["a"], "content": "x"}]
        });
        match classify_loaded_json(&book) {
            LoadedJson::Lorebook(name, entries) => {
                assert_eq!(name.as_deref(), Some("My World"));
                assert_eq!(entries.len(), 1);
            }
            _ => panic!("expected a character book"),
        }

        // Standalone ST world info: entries keyed by id, key/keysecondary
        // field names.
        let world_info = json!({
            "entries": {
                "0": {"uid": 0, "key": ["Heron"], "keysecondary": [], "content": "ferry"},
                "1": {"uid": 1, "key": ["Warden"], "keysecondary": [], "content": "police"}
            }
        });
        match classify_loaded_json(&world_info) {
            LoadedJson::Lorebook(name, entries) => {
                assert!(name.is_none());
                assert_eq!(entries.len(), 2);
                assert!(entries.iter().all(|e| e.get("keys").is_some()));
                assert!(entries.iter().all(|e| e.get("key").is_none()));
                assert!(entries.iter().all(|e| e.get("secondary_keys").is_some()));
            }
            _ => panic!("expected ST world info"),
        }
    }

    #[test]
    fn apply_lorebook_targets_the_right_container() {
        // ST: character_book replaced wholesale.
        let mut st = json!({"name": "Hero", "character_book": {"name": "Old", "entries": []}});
        assert!(apply_lorebook(&mut st, crate::card::SpecVersion::V2, Some("New"), vec![
            json!({"keys": ["a"]})
        ]));
        assert_eq!(st["character_book"]["name"], json!("New"));
        assert_eq!(st["character_book"]["entries"].as_array().unwrap().len(), 1);

        // ST with no name in the file: keep the existing book name.
        let mut st2 = json!({"character_book": {"name": "Kept", "entries": []}});
        assert!(apply_lorebook(&mut st2, crate::card::SpecVersion::V3, None, vec![]));
        assert_eq!(st2["character_book"]["name"], json!("Kept"));

        // AICC: world.worldbook_name + world.worldbook_entries, creating
        // the world object when missing.
        let mut aicc = json!({"name": "Ines"});
        assert!(apply_lorebook(&mut aicc, crate::card::SpecVersion::Aicc, Some("Lowmarsh"), vec![
            json!({"keys": ["Heron"]})
        ]));
        assert_eq!(aicc["world"]["worldbook_name"], json!("Lowmarsh"));
        assert_eq!(
            aicc["world"]["worldbook_entries"].as_array().unwrap().len(),
            1
        );
    }
}
