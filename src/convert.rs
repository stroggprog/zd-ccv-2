//! Conversion between SillyTavern and AICC cards (PLAN2.md, Folding /
//! ST to AICC; samples/rin/card-format.md).
//!
//! GUI-free and unit tested. Two directions:
//!
//! - `aicc_to_st`: folds an AICC card into a SillyTavern V3 card,
//!   exactly like Rin Chat's own export: extra fields are folded into
//!   the flat text fields under labels, lorebook becomes
//!   `character_book`, the depth prompt and regex scripts travel via
//!   `extensions`, AICC extras (features, persona sheet, doc styles,
//!   chat style, site id) are kept under `extensions.aicc`, and
//!   generators, image prefixes, group-only greetings and the display
//!   name are dropped. `extensions.zd_ccv`, when present, is restored
//!   so ST -> AICC -> ST is lossless.
//! - `st_to_aicc`: the flat reverse mapping - text is placed in the
//!   mapped AICC field as-is, labeled sections produced by the fold
//!   are not unfolded, ST-only fields are stored as named sub-keys
//!   under `extensions.zd_ccv` for the round trip back.

use serde_json::{json, Map, Value};

/// Read a string from a JSON path (each segment a key); "" when absent
/// or not a string.
fn s(value: &Value, path: &[&str]) -> String {
    let mut node = value;
    for key in path {
        match node.get(key) {
            Some(child) => node = child,
            None => return String::new(),
        }
    }
    node.as_str().unwrap_or("").to_string()
}

/// Read a string list from a JSON path; empty when absent.
fn list(value: &Value, path: &[&str]) -> Vec<String> {
    let mut node = value;
    for key in path {
        match node.get(key) {
            Some(child) => node = child,
            None => return Vec::new(),
        }
    }
    node.as_array()
        .map(|a| {
            a.iter()
                .map(|v| v.as_str().unwrap_or("").to_string())
                .collect()
        })
        .unwrap_or_default()
}

fn append_section(text: &mut String, label: &str, body: &str) {
    if !body.trim().is_empty() {
        if !text.is_empty() {
            text.push_str("\n\n");
        }
        text.push_str(label);
        text.push('\n');
        text.push_str(body);
    }
}

/// The Speech style section: "Tone: ... . Verbosity: ... . Format: ..."
/// with "Patterns: ..." on its own line, matching the Rin export style.
fn fold_speech_style(style: &Value) -> String {
    let mut parts: Vec<String> = Vec::new();
    let tone = s(style, &["tone"]);
    let verbosity = s(style, &["verbosity"]);
    let format = s(style, &["format"]);
    if !tone.is_empty() {
        parts.push(format!("Tone: {tone}"));
    }
    if !verbosity.is_empty() {
        parts.push(format!("Verbosity: {verbosity}"));
    }
    if !format.is_empty() {
        parts.push(format!("Format: {format}"));
    }
    let mut out = String::new();
    if !parts.is_empty() {
        out.push_str(&parts.join(". "));
    }
    let patterns = list(style, &["patterns"]);
    if !patterns.is_empty() {
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(&format!("Patterns: {}", patterns.join(", ")));
    }
    out
}

/// Merge the `extensions.zd_ccv` sub-keys back into ST data:
/// sub-key "extensions" merges into `data.extensions`, every other
/// sub-key becomes a data key (that is where st_to_aicc stored them).
fn restore_zdccv(data: &mut Value, zd_ccv: Option<&Value>) {
    let Some(items) = zd_ccv.and_then(|v| v.as_object()) else {
        return;
    };
    for (key, value) in items {
        if key == "extensions" {
            let Some(extra) = value.as_object() else {
                continue;
            };
            if !data.is_object() {
                *data = json!({});
            }
            let obj = data.as_object_mut().unwrap();
            let ext = obj
                .entry("extensions")
                .or_insert_with(|| json!({}));
            if let Some(ext_obj) = ext.as_object_mut() {
                for (k, v) in extra {
                    ext_obj.insert(k.clone(), v.clone());
                }
            }
        } else if let Some(obj) = data.as_object_mut() {
            obj.insert(key.clone(), value.clone());
        }
    }
}

/// Fold an AICC card into a SillyTavern V3 card (full JSON,
/// `chara_card_v3`).
pub fn aicc_to_st(aicc_raw: &Value) -> Value {
    let data = aicc_raw.get("data").cloned().unwrap_or_else(|| json!({}));
    let metadata = data.get("metadata").cloned().unwrap_or_else(|| json!({}));

    // description: general_description + (labeled) appearance.
    let mut description = s(&data, &["general_description"]);
    append_section(&mut description, "Appearance:", &s(&data, &["appearance"]));

    // personality: core + (labeled) behavior rules + (labeled) speech style.
    let mut personality = s(&data, &["personality", "core"]);
    let rules = list(&data, &["personality", "behavior_rules"]);
    if !rules.is_empty() {
        let bullets = rules
            .iter()
            .map(|rule| format!("- {rule}"))
            .collect::<Vec<_>>()
            .join("\n");
        append_section(&mut personality, "Behavior rules:", &bullets);
    }
    append_section(
        &mut personality,
        "Speech style:",
        &fold_speech_style(&data.pointer("/personality/speech_style").unwrap_or(&Value::Null)),
    );

    // scenario: world/setting + (labeled) background/history.
    let mut scenario = s(&data, &["world_setting_context"]);
    append_section(
        &mut scenario,
        "Background:",
        &s(&data, &["background_history"]),
    );

    // greetings: the first opens a new chat, the rest are alternates.
    let greetings = list(&data, &["dialogue", "greetings"]);
    let first_mes = greetings.first().cloned().unwrap_or_default();
    let alternate_greetings: Vec<Value> = greetings
        .iter()
        .skip(1)
        .map(|g| Value::String(g.clone()))
        .collect();

    // dialogue examples: each item starts with <START>.
    let examples = list(&data, &["dialogue", "dialogue_examples"]);
    let mes_example = examples
        .iter()
        .map(|e| format!("<START>\n{e}"))
        .collect::<Vec<_>>()
        .join("\n\n");

    // prompts and extensions.
    let depth_text = s(&data, &["prompts", "depth_prompt", "text"]);
    let mut extensions = Map::new();
    if !depth_text.is_empty() {
        extensions.insert(
            "depth_prompt".into(),
            json!({
                "prompt": depth_text,
                "depth": data.pointer("/prompts/depth_prompt/depth").cloned().unwrap_or(json!(4)),
                "role": data.pointer("/prompts/depth_prompt/role").cloned().unwrap_or(json!("system")),
            }),
        );
    }
    let regex_scripts = data.get("regex_scripts").cloned().unwrap_or(json!([]));
    if regex_scripts.as_array().is_some_and(|a| !a.is_empty()) {
        extensions.insert("regex_scripts".into(), regex_scripts);
    }
    // AICC extras kept under extensions.aicc (samples/rin/card-format.md,
    // compatibility table).
    let mut aicc_ext = Map::new();
    if let Some(id) = aicc_raw.get("aicc_id").and_then(|v| v.as_str()) {
        aicc_ext.insert("id".into(), json!(id));
    }
    for (source_key, target_key) in [
        ("features", "features"),
        ("persona_sheet", "persona_sheet"),
        ("doc_styles", "doc_styles"),
        ("chat_style", "chat_style"),
    ] {
        let from = match source_key {
            "features" | "persona_sheet" => metadata.get(source_key).filter(|v| !v.is_null()),
            _ => data.get(source_key).filter(|v| !v.is_null()),
        };
        if let Some(value) = from {
            aicc_ext.insert(target_key.into(), value.clone());
        }
    }
    if !aicc_ext.is_empty() {
        extensions.insert("aicc".into(), Value::Object(aicc_ext));
    }

    // world -> character_book.
    let worldbook_entries = data
        .pointer("/world/worldbook_entries")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let worldbook_name = s(&data, &["world", "worldbook_name"]);
    let character_book = if !worldbook_entries.is_empty() || !worldbook_name.is_empty() {
        json!({
            "name": worldbook_name,
            "entries": worldbook_entries,
        })
    } else {
        Value::Null
    };

    let mut st_data = json!({
        "name": s(&data, &["name"]),
        "description": description,
        "personality": personality,
        "scenario": scenario,
        "first_mes": first_mes,
        "alternate_greetings": alternate_greetings,
        "mes_example": mes_example,
        "creator_notes": s(&metadata, &["notes"]),
        "system_prompt": s(&data, &["prompts", "system_prompt"]),
        "post_history_instructions": s(&data, &["prompts", "post_history_instructions"]),
        "tags": metadata.get("tags").cloned().unwrap_or(json!([])),
        "creator": s(&metadata, &["creator"]),
        "character_version": s(&metadata, &["version"]),
        "extensions": Value::Object(extensions),
    });
    if !character_book.is_null() {
        st_data["character_book"] = character_book;
    }

    // Our own ST->AICC marker: restore the ST-only fields it carried.
    restore_zdccv(&mut st_data, data.pointer("/extensions/zd_ccv"));

    json!({
        "spec": "chara_card_v3",
        "spec_version": "3.0",
        "data": st_data,
    })
}

/// The blank AICC data object, every field present and blank (not
/// null), in export order (samples/rin/card-format.md).
fn blank_aicc_data() -> Value {
    json!({
        "name": "",
        "general_description": "",
        "appearance": "",
        "personality": {
            "core": "",
            "behavior_rules": [],
            "speech_style": { "tone": "", "verbosity": "", "format": "", "patterns": [] }
        },
        "background_history": "",
        "world_setting_context": "",
        "dialogue": { "greetings": [], "dialogue_examples": [], "group_only_greetings": [] },
        "prompts": {
            "system_prompt": "",
            "post_history_instructions": "",
            "depth_prompt": { "text": "", "depth": 4, "role": "system" }
        },
        "world": { "worldbook_name": "", "worldbook_entries": [] },
        "metadata": {
            "card_format": "AICC-Chat",
            "char_ui_name": "",
            "creator": "",
            "notes": "",
            "version": "",
            "tags": []
        }
    })
}

/// A blank SillyTavern card as full JSON (`chara_card_v3`), all fields
/// blank and ready for editing (PLAN2.md, New Character ST).
pub fn blank_st_raw() -> Value {
    json!({
        "spec": "chara_card_v3",
        "spec_version": "3.0",
        "data": {
            "name": "",
            "description": "",
            "personality": "",
            "scenario": "",
            "first_mes": "",
            "alternate_greetings": [],
            "mes_example": "",
            "creator_notes": "",
            "system_prompt": "",
            "post_history_instructions": "",
            "tags": [],
            "creator": "",
            "character_version": "",
            "extensions": {}
        }
    })
}

/// A blank AICC card as full JSON (`aicc_card`), fresh UUID, all
/// fields blank and ready for editing (PLAN2.md, New Character AICC).
pub fn blank_aicc_raw() -> Value {
    json!({
        "spec": "aicc_card",
        "spec_version": "1.0",
        "id": uuid::Uuid::new_v4().to_string(),
        "data": blank_aicc_data(),
    })
}

/// Split an ST `mes_example` string into one item per `<START>` block.
fn split_mes_example(text: &str) -> Vec<String> {
    text.split("<START>")
        .map(|part| part.trim())
        .filter(|part| !part.is_empty())
        .map(|part| part.to_string())
        .collect()
}

/// Convert an ST card (full JSON of any ST spec) into an AICC card
/// (full JSON, `aicc_card`), flat mapping per PLAN2.md.
pub fn st_to_aicc(st_raw: &Value) -> Value {
    let data = st_raw
        .get("data")
        .cloned()
        .unwrap_or_else(|| st_raw.clone());
    let extensions = data.get("extensions").cloned().unwrap_or_else(|| json!({}));
    let mut zd_ccv_nickname: Option<String> = None;

    let mut aicc_data = blank_aicc_data();
    aicc_data["name"] = json!(s(&data, &["name"]));
    aicc_data["general_description"] = json!(s(&data, &["description"]));
    aicc_data["personality"]["core"] = json!(s(&data, &["personality"]));
    aicc_data["world_setting_context"] = json!(s(&data, &["scenario"]));

    let mut greetings: Vec<Value> = Vec::new();
    let first_mes = s(&data, &["first_mes"]);
    if !first_mes.is_empty() {
        greetings.push(json!(first_mes));
    }
    greetings.extend(
        data.get("alternate_greetings")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default(),
    );
    aicc_data["dialogue"]["greetings"] = Value::Array(greetings);
    aicc_data["dialogue"]["dialogue_examples"] =
        Value::Array(split_mes_example(&s(&data, &["mes_example"])).into_iter().map(Value::String).collect());

    aicc_data["prompts"]["system_prompt"] = json!(s(&data, &["system_prompt"]));
    aicc_data["prompts"]["post_history_instructions"] =
        json!(s(&data, &["post_history_instructions"]));

    aicc_data["metadata"]["notes"] = json!(s(&data, &["creator_notes"]));
    aicc_data["metadata"]["creator"] = json!(s(&data, &["creator"]));
    aicc_data["metadata"]["version"] = json!(s(&data, &["character_version"]));
    aicc_data["metadata"]["tags"] = data.get("tags").cloned().unwrap_or(json!([]));
    // nickname -> char_ui_name (PLAN2.md table). Because the fold drops
    // char_ui_name, the nickname additionally travels under
    // extensions.zd_ccv so ST -> AICC -> ST stays lossless.
    let nickname = s(&data, &["nickname"]);
    if !nickname.is_empty() {
        aicc_data["metadata"]["char_ui_name"] = json!(nickname.clone());
        zd_ccv_nickname = Some(nickname);
    }

    // character_book -> world.
    if let Some(book) = data.get("character_book") {
        aicc_data["world"]["worldbook_name"] = book.get("name").cloned().unwrap_or(json!(""));
        aicc_data["world"]["worldbook_entries"] =
            book.get("entries").cloned().unwrap_or(json!([]));
    }

    // extensions.depth_prompt (ST key "prompt" -> AICC "text").
    let depth_prompt = extensions.get("depth_prompt").cloned();
    if let Some(dp) = depth_prompt {
        let text = dp.get("prompt").cloned().unwrap_or(json!(""));
        if text.as_str().is_some_and(|t| !t.is_empty()) {
            aicc_data["prompts"]["depth_prompt"] = json!({
                "text": text,
                "depth": dp.get("depth").cloned().unwrap_or(json!(4)),
                "role": dp.get("role").cloned().unwrap_or(json!("system")),
            });
        }
    }
    // extensions.regex_scripts -> top level (same ST shape).
    if let Some(scripts) = extensions.get("regex_scripts") {
        if scripts.as_array().is_some_and(|a| !a.is_empty()) {
            aicc_data["regex_scripts"] = scripts.clone();
        }
    }
    // extensions.aicc: restore the AICC extras an earlier fold kept.
    let mut aicc_id: Option<String> = None;
    if let Some(aicc_ext) = extensions.get("aicc").and_then(|v| v.as_object()) {
        if let Some(id) = aicc_ext.get("id").and_then(|v| v.as_str()) {
            aicc_id = Some(id.to_string());
        }
        if let Some(features) = aicc_ext.get("features") {
            aicc_data["metadata"]["features"] = features.clone();
        }
        if let Some(sheet) = aicc_ext.get("persona_sheet") {
            aicc_data["metadata"]["persona_sheet"] = sheet.clone();
        }
        for key in ["doc_styles", "chat_style"] {
            if let Some(value) = aicc_ext.get(key) {
                aicc_data[key] = value.clone();
            }
        }
    }

    // ST-only data keys (source, dates, creator_notes_multilingual,
    // assets, ...) and leftover extension keys travel under
    // extensions.zd_ccv for the round trip back.
    let mapped: &[&str] = &[
        "name",
        "description",
        "personality",
        "scenario",
        "first_mes",
        "alternate_greetings",
        "mes_example",
        "creator_notes",
        "system_prompt",
        "post_history_instructions",
        "tags",
        "creator",
        "character_version",
        "character_book",
        "nickname",
        "extensions",
    ];
    let mut zd_ccv = Map::new();
    if let Some(obj) = data.as_object() {
        for (key, value) in obj {
            if !mapped.contains(&key.as_str()) && !value.is_null() {
                zd_ccv.insert(key.clone(), value.clone());
            }
        }
    }
    if let Some(nickname) = zd_ccv_nickname {
        zd_ccv.insert("nickname".into(), json!(nickname));
    }
    let mut leftover_extensions = Map::new();
    if let Some(ext) = extensions.as_object() {
        for (key, value) in ext {
            if !matches!(key.as_str(), "depth_prompt" | "regex_scripts" | "aicc")
                && !value.is_null()
            {
                leftover_extensions.insert(key.clone(), value.clone());
            }
        }
    }
    if !leftover_extensions.is_empty() {
        zd_ccv.insert("extensions".into(), Value::Object(leftover_extensions));
    }
    if !zd_ccv.is_empty() {
        aicc_data["extensions"] = json!({ "zd_ccv": Value::Object(zd_ccv) });
    }

    let mut aicc_raw = json!({
        "spec": "aicc_card",
        "spec_version": "1.0",
        "id": uuid::Uuid::new_v4().to_string(),
        "data": aicc_data,
    });
    if let Some(id) = aicc_id {
        aicc_raw["aicc_id"] = json!(id);
    }
    aicc_raw
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An AICC card in the shape of the Rin documentation's example
    /// (shortened to the fields under test).
    fn sample_aicc() -> Value {
        json!({
            "spec": "aicc_card",
            "spec_version": "1.0",
            "id": "6b1f2d0e-93a4-4c7e-b5d8-2f1a0c9e7d42",
            "data": {
                "name": "Ines Varga",
                "general_description": "{{char}} is a night-ferry pilot.",
                "appearance": "Lean and weathered, dark curly hair.",
                "personality": {
                    "core": "Wry, patient and private.",
                    "behavior_rules": [
                        "Never speak, act or decide for {{user}}.",
                        "Keep each reply to one scene beat."
                    ],
                    "speech_style": {
                        "tone": "dry, low-key",
                        "verbosity": "medium",
                        "format": "third-person narration in past tense",
                        "patterns": ["calls {{user}} 'passenger'"]
                    }
                },
                "background_history": "Her father ran the ferry before her.",
                "world_setting_context": "Lowmarsh is a canal city.",
                "dialogue": {
                    "greetings": [
                        "Rain hissed on the canal.",
                        "The Heron bumped against the lock."
                    ],
                    "dialogue_examples": [
                        "{{user}}: Scared?\n{{char}}: Not of the rain."
                    ],
                    "group_only_greetings": ["Group opening."]
                },
                "prompts": {
                    "system_prompt": "Stay in character.",
                    "post_history_instructions": "One scene beat per reply.",
                    "depth_prompt": { "text": "The river is high.", "depth": 4, "role": "system" }
                },
                "world": {
                    "worldbook_name": "Lowmarsh",
                    "worldbook_entries": [
                        {"keys": ["Heron"], "content": "Ines's ferry."}
                    ]
                },
                "metadata": {
                    "card_format": "AICC-Chat",
                    "char_ui_name": "Ines Varga, Night Ferry",
                    "creator": "Rin Chat",
                    "notes": "A slow-burn mystery.",
                    "version": "1.0",
                    "tags": ["fantasy", "adult"],
                    "image_prompt_prefix": "adult woman"
                },
                "generators": [{"id": "g1", "name": "Night Passenger"}]
            }
        })
    }

    #[test]
    fn fold_places_labeled_sections() {
        let st = aicc_to_st(&sample_aicc());
        let data = &st["data"];

        let description = data["description"].as_str().unwrap();
        assert!(description.starts_with("{{char}} is a night-ferry pilot."));
        assert!(description.contains("\n\nAppearance:\nLean and weathered"));

        let personality = data["personality"].as_str().unwrap();
        assert!(personality.starts_with("Wry, patient and private."));
        assert!(personality.contains("\n\nBehavior rules:\n- Never speak"));
        assert!(personality.contains("\n\nSpeech style:\n"));
        assert!(personality.contains("Tone: dry, low-key"));
        assert!(personality.contains("Verbosity: medium"));
        assert!(personality.contains("Patterns: calls {{user}} 'passenger'"));

        let scenario = data["scenario"].as_str().unwrap();
        assert!(scenario.starts_with("Lowmarsh is a canal city."));
        assert!(scenario.contains("\n\nBackground:\nHer father ran the ferry"));
    }

    #[test]
    fn fold_maps_dialogue_and_metadata() {
        let st = aicc_to_st(&sample_aicc());
        let data = &st["data"];

        assert_eq!(data["first_mes"], json!("Rain hissed on the canal."));
        assert_eq!(
            data["alternate_greetings"].as_array().unwrap().len(),
            1
        );
        assert_eq!(
            data["alternate_greetings"][0],
            json!("The Heron bumped against the lock.")
        );
        let mes = data["mes_example"].as_str().unwrap();
        assert!(mes.starts_with("<START>\n{{user}}: Scared?"));

        assert_eq!(data["creator_notes"], json!("A slow-burn mystery."));
        assert_eq!(data["creator"], json!("Rin Chat"));
        assert_eq!(data["character_version"], json!("1.0"));
        assert_eq!(data["tags"], json!(["fantasy", "adult"]));
        assert_eq!(data["system_prompt"], json!("Stay in character."));
        assert_eq!(
            data["post_history_instructions"],
            json!("One scene beat per reply.")
        );
    }

    #[test]
    fn fold_routes_lorebook_and_extensions() {
        let st = aicc_to_st(&sample_aicc());
        let data = &st["data"];

        assert_eq!(data["character_book"]["name"], json!("Lowmarsh"));
        assert_eq!(
            data["character_book"]["entries"][0]["content"],
            json!("Ines's ferry.")
        );
        assert_eq!(
            data["extensions"]["depth_prompt"]["prompt"],
            json!("The river is high.")
        );
        assert_eq!(data["extensions"]["depth_prompt"]["depth"], json!(4));
        assert_eq!(
            st["spec"], json!("chara_card_v3"),
        );
        // group_only_greetings, char_ui_name, generators and image
        // prefixes are dropped.
        let text = st.to_string();
        assert!(!text.contains("Group opening."));
        assert!(!text.contains("Night Ferry"));
        assert!(!text.contains("Night Passenger"));
        assert!(!text.contains("adult woman"));
        assert_eq!(st["data"]["name"], json!("Ines Varga"));
    }

    #[test]
    fn fold_skips_empty_sections() {
        let minimal = json!({
            "spec": "aicc_card", "spec_version": "1.0",
            "data": {"name": "Ines", "general_description": "A pilot."}
        });
        let st = aicc_to_st(&minimal);
        assert_eq!(st["data"]["description"], json!("A pilot."));
        assert!(!st["data"]["description"].as_str().unwrap().contains("Appearance:"));
        assert_eq!(st["data"]["personality"], json!(""));
        assert_eq!(st["data"]["scenario"], json!(""));
        assert_eq!(st["data"]["first_mes"], json!(""));
    }

    fn sample_st() -> Value {
        json!({
            "spec": "chara_card_v3",
            "spec_version": "3.0",
            "data": {
                "name": "Ines Varga",
                "description": "{{char}} is a night-ferry pilot.",
                "personality": "Wry, patient and private.",
                "scenario": "Lowmarsh is a canal city.",
                "first_mes": "Rain hissed on the canal.",
                "alternate_greetings": ["The Heron bumped against the lock."],
                "mes_example": "<START>\n{{user}}: Scared?\n{{char}}: Not of the rain.\n\n<START>\n{{user}}: Cold?\n{{char}}: Wear a coat.",
                "creator_notes": "A slow-burn mystery.",
                "system_prompt": "Stay in character.",
                "post_history_instructions": "One scene beat per reply.",
                "tags": ["fantasy", "adult"],
                "creator": "Rin Chat",
                "character_version": "1.0",
                "nickname": "Ines Varga, Night Ferry",
                "character_book": {
                    "name": "Lowmarsh",
                    "entries": [{"keys": ["Heron"], "content": "Ines's ferry."}]
                },
                "source": "aicharactercards.com",
                "creation_date": 1700000000,
                "extensions": {
                    "depth_prompt": {"prompt": "The river is high.", "depth": 4, "role": "system"},
                    "regex_scripts": [{"scriptName": "log", "findRegex": "/x/g", "replaceString": "y"}]
                }
            }
        })
    }

    #[test]
    fn reverse_mapping_places_flat_fields() {
        let aicc = st_to_aicc(&sample_st());
        assert_eq!(aicc["spec"], json!("aicc_card"));
        assert_eq!(aicc["spec_version"], json!("1.0"));
        let data = &aicc["data"];

        // Envelope: fresh random UUID.
        assert!(aicc["id"]
            .as_str()
            .is_some_and(|id| id.len() == 36 && id.chars().filter(|c| *c == '-').count() == 4));

        assert_eq!(data["name"], json!("Ines Varga"));
        assert_eq!(
            data["general_description"],
            json!("{{char}} is a night-ferry pilot.")
        );
        assert_eq!(data["personality"]["core"], json!("Wry, patient and private."));
        assert_eq!(data["world_setting_context"], json!("Lowmarsh is a canal city."));
        // Unused AICC fields are blank (not null).
        assert_eq!(data["appearance"], json!(""));
        assert_eq!(data["background_history"], json!(""));
        assert_eq!(data["personality"]["behavior_rules"], json!([]));

        let greetings = data["dialogue"]["greetings"].as_array().unwrap();
        assert_eq!(greetings.len(), 2);
        assert_eq!(greetings[0], json!("Rain hissed on the canal."));
        assert_eq!(greetings[1], json!("The Heron bumped against the lock."));
        let examples = data["dialogue"]["dialogue_examples"].as_array().unwrap();
        assert_eq!(examples.len(), 2);
        assert!(examples[0].as_str().unwrap().starts_with("{{user}}: Scared?"));

        assert_eq!(data["prompts"]["system_prompt"], json!("Stay in character."));
        assert_eq!(
            data["prompts"]["depth_prompt"]["text"],
            json!("The river is high.")
        );
        assert_eq!(data["prompts"]["depth_prompt"]["depth"], json!(4));

        assert_eq!(data["metadata"]["notes"], json!("A slow-burn mystery."));
        assert_eq!(data["metadata"]["creator"], json!("Rin Chat"));
        assert_eq!(data["metadata"]["version"], json!("1.0"));
        assert_eq!(data["metadata"]["tags"], json!(["fantasy", "adult"]));
        assert_eq!(
            data["metadata"]["char_ui_name"],
            json!("Ines Varga, Night Ferry")
        );
        assert_eq!(data["metadata"]["card_format"], json!("AICC-Chat"));

        assert_eq!(data["world"]["worldbook_name"], json!("Lowmarsh"));
        assert_eq!(
            data["world"]["worldbook_entries"][0]["content"],
            json!("Ines's ferry.")
        );
        assert_eq!(
            aicc["data"]["regex_scripts"][0]["scriptName"],
            json!("log")
        );

        // ST-only fields are stored in extensions.zd_ccv.
        assert_eq!(
            data["extensions"]["zd_ccv"]["source"],
            json!("aicharactercards.com")
        );
        assert_eq!(data["extensions"]["zd_ccv"]["creation_date"], json!(1700000000));
    }

    #[test]
    fn st_aicc_st_round_trip_is_lossless() {
        let st = sample_st();
        let aicc = st_to_aicc(&st);
        let back = aicc_to_st(&aicc);
        let original = &st["data"];
        let restored = &back["data"];

        for key in [
            "name",
            "description",
            "personality",
            "scenario",
            "first_mes",
            "mes_example",
            "creator_notes",
            "system_prompt",
            "post_history_instructions",
            "tags",
            "creator",
            "character_version",
            "nickname",
        ] {
            assert_eq!(restored[key], original[key], "key {key} must round trip");
        }
        assert_eq!(restored["alternate_greetings"], original["alternate_greetings"]);
        assert_eq!(restored["character_book"], original["character_book"]);
        assert_eq!(
            restored["extensions"]["depth_prompt"],
            original["extensions"]["depth_prompt"]
        );
        assert_eq!(
            restored["extensions"]["regex_scripts"],
            original["extensions"]["regex_scripts"]
        );
        // ST-only fields restored from extensions.zd_ccv.
        assert_eq!(restored["source"], original["source"]);
        assert_eq!(restored["creation_date"], original["creation_date"]);
    }

    #[test]
    fn aicc_st_aicc_merges_grouped_pairs() {
        let aicc = sample_aicc();
        let st = aicc_to_st(&aicc);
        let back = st_to_aicc(&st);
        let data = &back["data"];

        // The folded description (with its Appearance: section) lands in
        // general_description; the AICC-specific fields stay blank.
        let description = data["general_description"].as_str().unwrap();
        assert!(description.contains("night-ferry pilot"));
        assert!(description.contains("Appearance:"));
        assert_eq!(data["appearance"], json!(""));

        // background_history ends up inside world_setting_context.
        let setting = data["world_setting_context"].as_str().unwrap();
        assert!(setting.contains("Lowmarsh is a canal city."));
        assert!(setting.contains("Background:"));
        assert!(setting.contains("Her father ran the ferry"));
        assert_eq!(data["background_history"], json!(""));

        // Name, greetings and lorebook survive the merge.
        assert_eq!(data["name"], json!("Ines Varga"));
        assert_eq!(data["dialogue"]["greetings"][0], json!("Rain hissed on the canal."));
        assert_eq!(data["world"]["worldbook_name"], json!("Lowmarsh"));
    }

    #[test]
    fn st_to_aicc_preserves_aicc_extras_from_a_earlier_fold() {
        // Fold AICC -> ST, then back: extensions.aicc extras (features)
        // return to their AICC homes.
        let st = aicc_to_st(&sample_aicc());
        let back = st_to_aicc(&st);
        // The sample has no features/persona_sheet, but the site id
        // would round trip if present; verify the structure is a valid
        // AICC card.
        assert_eq!(back["spec"], json!("aicc_card"));
        assert_eq!(back["data"]["metadata"]["card_format"], json!("AICC-Chat"));

        let with_extras = json!({
            "spec": "chara_card_v3", "spec_version": "3.0",
            "data": {
                "name": "X",
                "extensions": {
                    "aicc": {
                        "id": "site-id-1",
                        "features": {"card_type": "character"}
                    }
                }
            }
        });
        let aicc = st_to_aicc(&with_extras);
        assert_eq!(aicc["aicc_id"], json!("site-id-1"));
        assert_eq!(
            aicc["data"]["metadata"]["features"]["card_type"],
            json!("character")
        );
    }
}
