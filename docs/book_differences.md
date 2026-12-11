# SillyTavern Lorebook Schema Comparison: `world_book` vs `character_book`

## 1. High-Level Architectural Differences

| Aspect | Standalone World Info (`world_book`) | Embedded Character Book (`data.character_book`) |
| :--- | :--- | :--- |
| **Origin / Standard** | SillyTavern / TavernAI native format | Character Card Spec V2 / V3 (cross-platform portable) |
| **Storage Location** | Standalone `.json` in `SillyTavern/data/<user>/worlds/` | Nested under `card.data.character_book` inside PNG/JSON character cards |
| **Root Object Keys** | `{ "entries": { ... } }` (optionally `originalData`) | `{ "name", "description", "scan_depth", "token_budget", "recursive_scanning", "extensions", "entries": [ ... ] }` |
| **`entries` Container** | **Dictionary / Map** keyed by stringified integer ID (`"0"`, `"1"`) | **Ordered Array** of entry objects (`[ {...}, {...} ]`) |
| **Extended Metadata Placement** | Flat at entry root (`entries["0"].depth`) | Nested inside `entries[i].extensions` (`entries[0].extensions.depth`) |
| **Naming Convention** | Primarily `camelCase` | Root uses `snake_case`; `extensions` uses `snake_case` with 2 `camelCase` exceptions |

---

## 2. Entry-Level Field Mapping & Transformations

### Core & Trigger Fields

| World Info (`entries[uid]`) | `character_book` (`entries[i]`) | Type Change | Transformation / Notes |
| :--- | :--- | :--- | :--- |
| `<dict_key>` + `uid` | `id` | `string` + `int` $\leftrightarrow$ `int` | `world_book` requires both the parent object key (`"0"`) and `uid` (`0`) to match. `character_book` uses array index + `id`. |
| `key` | `keys` | `string[]` | Renamed (`key` $\leftrightarrow$ `keys`). |
| `keysecondary` | `secondary_keys` | `string[]` | Renamed (`keysecondary` $\leftrightarrow$ `secondary_keys`). |
| `comment` | `comment` & `name` | `string` | `world_book` uses `comment` for UI title. `character_book` supports both `name` and `comment` (ST populates both on export). |
| `content` | `content` | `string` | Identical. |
| `disable` | `enabled` | `boolean` (Inverted) | **Logical inversion:** `enabled === !disable`. |
| `order` | `insertion_order` | `integer` | Renamed (`order` $\leftrightarrow$ `insertion_order`). |
| `constant` | `constant` | `boolean` | Identical. |
| `selective` | `selective` | `boolean` | Identical. |

### Placement (`position`) Handling

| World Info (`entries[uid].position`) | `character_book` Root (`entries[i].position`) | `character_book` Extension (`entries[i].extensions.position`) |
| :--- | :--- | :--- |
| `0` (Before Char Defs) | `"before_char"` | `0` |
| `1` (After Char Defs) | `"after_char"` | `1` |
| `2` (Top of Author's Note) | `"before_char"` *(fallback)* | `2` |
| `3` (Bottom of Author's Note) | `"before_char"` *(fallback)* | `3` |
| `4` (@ Depth) | `"before_char"` *(fallback)* | `4` |
| `5` (Top of Example Messages) | `"before_char"` *(fallback)* | `5` |
| `6` (Bottom of Example Messages) | `"before_char"` *(fallback)* | `6` |
| `7` (Outlet) | `"before_char"` *(fallback)* | `7` |

- **Rule:** V2/V3 root `position` only accepts `"before_char"` or `"after_char"`. SillyTavern reads `extensions.position` (integer `0–7`) first if present, falling back to root `position` (`"after_char"` $\rightarrow$ `1`, otherwise `0`).

### SillyTavern Extension Fields (Root vs `extensions`)

In `world_book`, all fields below live directly on the entry object. In `character_book`, they live inside `entries[i].extensions`:

| World Info (`entries[uid].<key>`) | `character_book` (`entries[i].extensions.<key>`) | Casing Change |
| :--- | :--- | :--- |
| `selectiveLogic` | `selectiveLogic` | Preserved (`camelCase`) |
| `useProbability` | `useProbability` | Preserved (`camelCase`) |
| `probability` | `probability` | Identical |
| `depth` | `depth` | Identical |
| `role` | `role` | Identical |
| `group` | `group` | Identical |
| `vectorized` | `vectorized` | Identical |
| `sticky` | `sticky` | Identical |
| `cooldown` | `cooldown` | Identical |
| `delay` | `delay` | Identical |
| `excludeRecursion` | `exclude_recursion` | `camelCase` $\leftrightarrow$ `snake_case` |
| `preventRecursion` | `prevent_recursion` | `camelCase` $\leftrightarrow$ `snake_case` |
| `delayUntilRecursion` | `delay_until_recursion` | `camelCase` $\leftrightarrow$ `snake_case` |
| `displayIndex` | `display_index` | `camelCase` $\leftrightarrow$ `snake_case` |
| `groupOverride` | `group_override` | `camelCase` $\leftrightarrow$ `snake_case` |
| `groupWeight` | `group_weight` | `camelCase` $\leftrightarrow$ `snake_case` |
| `useGroupScoring` | `use_group_scoring` | `camelCase` $\leftrightarrow$ `snake_case` |
| `scanDepth` | `scan_depth` | `camelCase` $\leftrightarrow$ `snake_case` |
| `matchWholeWords` | `match_whole_words` | `camelCase` $\leftrightarrow$ `snake_case` |
| `caseSensitive` | `case_sensitive` *(also on entry root)* | `camelCase` $\leftrightarrow$ `snake_case` |
| `automationId` | `automation_id` | `camelCase` $\leftrightarrow$ `snake_case` |

---

## 3. Exclusive / Non-Overlapping Fields

### Present ONLY in `character_book` (V2/V3 Spec)
- **Book-level metadata:** `name`, `description`, `scan_depth`, `token_budget`, `recursive_scanning`, `extensions` (SillyTavern stores these globally in `settings.json` rather than inside standalone `world_book` files).
- **Entry-level `use_regex` (`boolean`):** V3 flag specifying whether `/regex/` patterns in `keys` are parsed (SillyTavern always evaluates `/regex/` patterns in `world_book` natively).
- **Entry-level `priority` (`integer`):** V2/V3 token-budget eviction priority (SillyTavern uses `order` for both insertion order and budget priority).

### Present ONLY in `world_book`
- **Entry-level `addMemo` (`boolean`):** Toggles whether `comment` renders as the entry header in SillyTavern's UI.

---

## 4. Agent Parsing & Detection Heuristics

To programmatically distinguish between the two formats when ingesting an unknown lorebook JSON object `doc`:

1. **Check `doc.entries` type:**
   - `typeof doc.entries === "object" && !Array.isArray(doc.entries)` $\rightarrow$ **`world_book`**
   - `Array.isArray(doc.entries)` $\rightarrow$ **`character_book`**
2. **Check nested card wrapper:**
   - If `doc.data?.character_book` exists $\rightarrow$ Extract `doc.data.character_book` as **`character_book`**.
3. **Check entry key signature (if inspecting an isolated entry object):**
   - Has `"key"` or `"disable"` or `"uid"` $\rightarrow$ **`world_book` entry**
   - Has `"keys"` or `"enabled"` or `"insertion_order"` $\rightarrow$ **`character_book` entry**
