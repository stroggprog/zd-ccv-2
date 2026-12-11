# SillyTavern Lorebook (World Info) JSON Specification

## Overview
- **Format:** UTF-8 JSON object
- **File Extension:** `.json`
- **Default Directory:** `SillyTavern/data/<user>/worlds/`
- **Top-Level Structure:** Root object containing a single `"entries"` dictionary mapped by stringified integer IDs (`"0"`, `"1"`, `"2"`, ...).

---

## Minimal Valid Schema
SillyTavern auto-populates omitted optional properties with defaults upon import.

```json
{
  "entries": {
    "0": {
      "uid": 0,
      "key": ["primary_trigger"],
      "content": "Injected prompt payload."
    }
  }
}
```

---

## Complete Entry Schema

```json
{
  "entries": {
    "0": {
      "uid": 0,
      "key": ["Seventh Drainage District", "drainage district"],
      "keysecondary": ["flood", "missing"],
      "comment": "Location: Seventh Drainage District",
      "content": "The Seventh Drainage District was sealed after a flood ten years ago.",
      "constant": false,
      "vectorized": false,
      "selective": true,
      "selectiveLogic": 0,
      "addMemo": true,
      "order": 100,
      "position": 0,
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
}
```

---

## Field Reference

### Required / Core Fields

| Key | Type | Default | Description |
| :--- | :--- | :--- | :--- |
| `uid` | `integer` | `0` | Unique integer ID; must match the parent dictionary key string. |
| `key` | `string[]` | `[]` | Primary trigger keywords or `/regex/flags` patterns. |
| `content` | `string` | `""` | Text injected into the context prompt upon activation. |
| `comment` | `string` | `""` | UI display title/memo (excluded from prompt injection). |

### Trigger & Matching Logic

| Key | Type | Default | Enum / Constraints |
| :--- | :--- | :--- | :--- |
| `keysecondary` | `string[]` | `[]` | Secondary filter keywords evaluated when `selective` is `true`. |
| `selective` | `boolean` | `false` | Enables secondary keyword filtering (`keysecondary`). |
| `selectiveLogic` | `integer` | `0` | `0`: AND ANY, `1`: NOT ALL, `2`: NOT ANY, `3`: AND ALL |
| `constant` | `boolean` | `false` | `true`: Always active regardless of keyword matches. |
| `vectorized` | `boolean` | `false` | `true`: Activates via vector similarity search instead of keywords. |
| `disable` | `boolean` | `false` | `true`: Entry is disabled and will not trigger. |
| `probability` | `integer` | `100` | Activation chance (`0` to `100`) when matched. |
| `useProbability` | `boolean` | `true` | Enables `probability` check. |
| `scanDepth` | `integer \| null` | `null` | Entry-level message scan depth override (`null` = use global). |
| `caseSensitive` | `boolean \| null` | `null` | Entry-level case sensitivity override (`null` = use global). |
| `matchWholeWords` | `boolean \| null` | `null` | Entry-level whole-word match override (`null` = use global). |

### Prompt Placement & Ordering

| Key | Type | Default | Enum / Constraints |
| :--- | :--- | :--- | :--- |
| `order` | `integer` | `100` | Insertion priority. Lower values inject earlier; higher values inject closer to the bottom of the prompt. |
| `position` | `integer` | `0` | `0`: Before Char Defs, `1`: After Char Defs, `2`: Top of Author's Note, `3`: Bottom of Author's Note, `4`: @ Depth, `5`: Top of Example Messages, `6`: Bottom of Example Messages, `7`: Outlet |
| `depth` | `integer` | `4` | Chat history depth from bottom (`0` = after latest message). Used only when `position == 4`. |
| `role` | `integer \| null` | `null` | Message role used when `position == 4`. `0`: System, `1`: User, `2`: Assistant, `null`: Default/System. |

### Recursion, Grouping & Timed States

| Key | Type | Default | Description |
| :--- | :--- | :--- | :--- |
| `excludeRecursion` | `boolean` | `false` | Entry will not be scanned by other entries during recursive checks. |
| `preventRecursion` | `boolean` | `false` | Entry's `content` will not trigger other entries recursively. |
| `delayUntilRecursion` | `boolean` | `false` | Entry can only activate during recursive scanning passes. |
| `group` | `string` | `""` | Inclusion group identifier; only one entry per group activates per turn. |
| `groupOverride` | `boolean` | `false` | Prioritizes this entry over others in the same `group`. |
| `groupWeight` | `integer` | `100` | Selection weight when multiple entries in a `group` match. |
| `useGroupScoring` | `boolean \| null` | `null` | Overrides global group keyword scoring behavior. |
| `sticky` | `integer` | `0` | Number of turns entry stays active after triggering. |
| `cooldown` | `integer` | `0` | Number of turns entry cannot re-trigger after deactivating. |
| `delay` | `integer` | `0` | Minimum chat message count required before entry can trigger. |

### UI & Automation Metadata

| Key | Type | Default | Description |
| :--- | :--- | :--- | :--- |
| `addMemo` | `boolean` | `true` | Displays `comment` as the entry title in the UI. |
| `displayIndex` | `integer` | `0` | Sort index for UI rendering. |
| `automationId` | `string` | `""` | Quick Reply / STscript automation ID triggered on activation. |

---

## Variant Note: Embedded V2/V3 Character Card Format
When embedded inside a character card (`data.character_book`), the schema differs from standalone World Info files:
- `entries` is an **array of objects** (`[]`), not a keyed dictionary (`{}`).
- Primary keys use `"keys"` (plural) instead of `"key"`.
- Secondary keys use `"secondary_keys"` instead of `"keysecondary"`.
-Insertion order uses `"insertion_order"` instead of `"order"`, and `"enabled"` (boolean) replaces `"disable"` (inverted boolean).
