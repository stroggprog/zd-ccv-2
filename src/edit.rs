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
        // Tags and lorebook are not editable.
        assert!(!pointers.contains(&"/tags"));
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
        // Not editable.
        assert!(!pointers.contains(&"/metadata/tags"));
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
}
