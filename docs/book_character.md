# Character Card V2/V3 `character_book` JSON Specification

## Overview
- **Location in Card:** `card.data.character_book` (inside PNG `chara`/`ccv3` metadata or standalone V2/V3 JSON card).
- **Specification Standard:** Character Card Spec V2 / V3 (cross-frontend portable lorebook format).
- **Top-Level Structure:** Object containing optional book-level metadata (`name`, `description`, `scan_depth`, `token_budget`, `recursive_scanning`, `extensions`) and an `entries` **array** of entry objects.

---

## Minimal Valid Schema

```json
{
  "name": "Example Lorebook",
  "entries": [
    {
      "keys": ["primary_trigger"],
      "content": "Injected prompt payload.",
      "enabled": true,
      "insertion_order": 100
    }
  ]
}
```

---

## Complete `character_book` Schema (with SillyTavern Extensions)

```json
{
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
      "content": "The Seventh Drainage District was sealed after a flood ten years ago.",
      "constant": false,
      "selective": true,
      "insertion_order": 100,
      "enabled": true,
      "position": "before_char",
      "use_regex": true,
      "case_sensitive": false,
      "priority": 10,
      "extensions": {
        "position": 0,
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
    }
  ]
}
```

---

## Field Reference

### Book-Level Fields (`data.character_book`)

| Key | Type | Required | Description |
| :--- | :--- | :--- | :--- |
| `entries` | `Entry[]` | Yes | Ordered array of lorebook entry objects. |
| `name` | `string` | No | Display name of the embedded lorebook. |
| `description` | `string` | No | Author notes or description for the lorebook. |
| `scan_depth` | `integer` | No | Book-level default message scan depth. |
| `token_budget` | `integer` | No | Book-level token budget limit. |
| `recursive_scanning` | `boolean` | No | Enables recursive entry scanning across the book. |
| `extensions` | `object` | No | Frontend-specific book-level metadata dictionary. |

### Entry-Level Standard Fields (`entries[i]`)

| Key | Type | Required | Default | Description |
| :--- | :--- | :--- | :--- | :--- |
| `keys` | `string[]` | Yes | `[]` | Primary trigger keywords or regex strings. |
| `content` | `string` | Yes | `""` | Text injected into the context prompt upon activation. |
| `enabled` | `boolean` | Yes | `true` | `true`: Active; `false`: Disabled (inverse of World Info `disable`). |
| `insertion_order` | `integer` | Yes | `100` | Insertion priority (equivalent to World Info `order`). |
| `secondary_keys` | `string[]` | No | `[]` | Secondary filter keywords used when `selective` is `true`. |
| `selective` | `boolean` | No | `false` | Enables `secondary_keys` filtering. |
| `constant` | `boolean` | No | `false` | `true`: Always active regardless of keyword matches. |
| `position` | `string` \| `integer` | No | `"before_char"` | V2/V3 standard placement (`"before_char"` or `"after_char"`). SillyTavern and AICC also accept the integer form (`0` = before char, `1` = after char) — zd-lore writes the integer form. Overridden by `extensions.position` in SillyTavern. |
| `name` | `string` | No | `""` | Entry title/identifier in V2/V3 spec. |
| `comment` | `string` | No | `""` | UI memo/comment (SillyTavern maps this to World Info `comment`). |
| `id` | `integer` | No | `0` | Numeric entry ID (equivalent to World Info `uid`). |
| `case_sensitive` | `boolean` | No | `false` | Standard V2/V3 case-sensitivity flag. |
| `priority` | `integer` | No | `10` | Standard V2/V3 token-budget eviction priority. |
| `use_regex` | `boolean` | No | `true` | V3 flag indicating whether `/regex/` syntax in `keys` is evaluated. |
| `extensions` | `object` | No | `{}` | SillyTavern-specific settings preserved across card export/import. |

### SillyTavern `entries[i].extensions` Fields

| Key | Type | World Info Equivalent | Enum / Constraints |
| :--- | :--- | :--- | :--- |
| `position` | `integer` | `position` | `0`: Before Char, `1`: After Char, `2`: Top AN, `3`: Bottom AN, `4`: @ Depth, `5`: Top EM, `6`: Bottom EM, `7`: Outlet |
| `depth` | `integer` | `depth` | Chat history depth from bottom (`0` = after latest message) when `position == 4`. |
| `role` | `integer \| null` | `role` | `0`: System, `1`: User, `2`: Assistant, `null`: Default. |
| `selectiveLogic` | `integer` | `selectiveLogic` | `0`: AND ANY, `1`: NOT ALL, `2`: NOT ANY, `3`: AND ALL. |
| `probability` | `integer` | `probability` | Activation probability (`0` to `100`). |
| `useProbability` | `boolean` | `useProbability` | Enables `probability` check. |
| `exclude_recursion` | `boolean` | `excludeRecursion` | Excludes entry from being triggered by recursive scans. |
| `prevent_recursion` | `boolean` | `preventRecursion` | Prevents entry's `content` from triggering other entries. |
| `delay_until_recursion` | `boolean` | `delayUntilRecursion` | Restricts activation strictly to recursive scanning passes. |
| `group` | `string` | `group` | Inclusion group name. |
| `group_override` | `boolean` | `groupOverride` | Prioritizes entry within its `group`. |
| `group_weight` | `integer` | `groupWeight` | Selection weight within `group`. |
| `use_group_scoring` | `boolean \| null` | `useGroupScoring` | Entry-level group scoring override. |
| `scan_depth` | `integer \| null` | `scanDepth` | Entry-level scan depth override. |
| `case_sensitive` | `boolean \| null` | `caseSensitive` | Entry-level case sensitivity override. |
| `match_whole_words` | `boolean \| null` | `matchWholeWords` | Entry-level whole-word match override. |
| `vectorized` | `boolean` | `vectorized` | Enables vector similarity activation. |
| `sticky` | `integer` | `sticky` | Turns entry remains active after triggering. |
| `cooldown` | `integer` | `cooldown` | Turns entry cannot re-trigger after deactivating. |
| `delay` | `integer` | `delay` | Minimum message count before entry can trigger. |
| `display_index` | `integer` | `displayIndex` | UI sort order index. |
| `automation_id` | `string` | `automationId` | Quick Reply / STscript automation ID. |

---

## Key Mapping Summary (World Info <-> `character_book`)

| World Info (`entries[uid]`) | `character_book` (`entries[i]`) | Transformation Rule |
| :--- | :--- | :--- |
| `uid` | `id` | Direct integer copy (`uid` also matches dict key) |
| `key` | `keys` | Direct `string[]` copy |
| `keysecondary` | `secondary_keys` | Direct `string[]` copy |
| `order` | `insertion_order` | Direct integer copy |
| `disable` | `enabled` | Boolean inversion (`enabled = !disable`) |
| `comment` | `comment` / `name` | String copy (ST populates both on export) |
| `position` (`0`..`7`) | `position` + `extensions.position` | String (`"before_char"`/`"after_char"`) at root; exact int in `extensions` |
| *snake_case / camelCase* | `extensions.<snake_case>` | Most ST properties convert from `camelCase` to `snake_case` inside `extensions` (exceptions: `selectiveLogic`, `useProbability`) |
