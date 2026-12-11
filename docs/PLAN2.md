# zd-ccv-2

These are additional specifications for adding new functionality

- add a new menu item to the File menu: 'Save File'
- add a new menu 'Edit' with suboptions 'Edit Fields', 'Load JSON', 'Load Image', 'Restore', 'Convert to AICC', 'Convert to ST', 'New Character ST', 'New Character AICC'
- add the ability to edit individual fields (initiated by) 'Edit/Edit Fields'
- add ability to save edits 'File/Save File' to a new file (never overwrite original)
- add ability to load character JSON data from disk JSON file, 'Edit/Load JSON' (replaces currently displayed character data)
- add ability to replace image with image from disk 'Edit/Load Image'
- add ability to revert changes before saving 'Edit/Restore'
- add ability to create a new SillyTavern formatted card (select image, add blank ccv3 fields ready for editing)
- add ability to create a new AICC formatted card (select image, add blank AICC fields ready for editing)
- add ability to convert ST card to AICC format (unsaved, ready for editing)
- add ability to convert AICC card to ST format (unsaved, ready for editing)

## Editing
- Currently, the user selects the chunk that is displayed from a drop-down. Only the displayed chunk can be edited, but after editing a chunk, the user can switch to another chunk and edit that before saving, and when saving will commit all edited chunks.
- Editing is performed when 'Edit Fields' is selected from the menu. Displayed fields will be replaced with inline edit fields and multiline edit boxes.
- SillyTavern V1 and V2 card chunks are upgraded to V3 when editing so all v3 fields are available (this upgrade effectively constitutes an edit so can be saved immediately allowing the user a simple way to upgrade cards)
- tags are editable as per-item lists in both formats
- lorebook/worldbook entries are not editable
- AICC editable items containing a list (e.g. mes_example) follow AICC specification
- ST editable items containing a list (e.g. alternate_greetings) are a single box with items separated by blank lines
- Whenever a file is edited (or when a new one is created), 'Save File' and 'Restore' buttons should appear in the toolbar
  - the 'Save File' should disappear after saving or switching to a new file or after restoring (i.e. when there is nothing to save)
  - the 'Restore button should disappear after saving or switching to a new file or after restoring (restore data dumped)
  - If there are unsaved changes, the user should be warned if they attempt to perform an action that will discard the data (exit program, switch to new card, create new card, Load JSON, Load image) but not if they restore the card's original data (dump changes)
  - the presence of the 'Save File' and 'Restore' buttons serve to remind the user data has been edited

## Load JSON
- Acceptance criteria: any card JSON (V1/V2/V3/AICC/Lorebook) auto-detected.
- Loading a JSON will replace only the currently displayed chunk.
- Loading a **lorebook** JSON replaces the displayed chunk's own book:
  the `character_book` object for ST chunks (its `name` and `entries`
  replaced wholesale), `world.worldbook_name` + `world.worldbook_entries`
  for AICC chunks. All three on-disk shapes are auto-detected, and
  entries are converted to the embedded book schema per
  docs/book_differences.md (`key`/`keysecondary` -> `keys`/
  `secondary_keys`, `order` -> `insertion_order`, `disable` inverted
  into `enabled`, `uid` -> `id`, the position integer moved into
  `extensions.position` with the string-form root position, and the
  flat World Info fields moved into `extensions` with snake_case
  names; `addMemo` and `uid` are dropped):
  - AICC world object: `{"worldbook_name": ..., "worldbook_entries": [...]}`
    (entries already in the book schema, carried over as-is)
  - Embedded character book: `{"name": ..., "entries": [...]}` (V2/V3 list form)
  - Standalone SillyTavern world info: `{"entries": {...}}` (object keyed by entry id)
- Restore is possible until the edit is saved, at which time the original data saved in memory can be discarded.
- If the JSON is not a valid v1/v2/v3/aicc/lorebook JSON, reject with a warning in a modal dialogue

## Load Image when editing an existing card
- Any PNG accepted. If it is a valid card, it's chara chunks should be stripped.
- image replacement is in-memory only until Save
(semantics: replacing an image for an existing card is done by exporting the data, then creating a new card with a blank image and importing the exported json)

## Saving
When saving an edited JSON chunk, keep all image chunks, metadata, and character data, replacing only the edited portion.
- If the data is in SillyTavern format:
  - save as a SillyTavern card
  - offer to also save as AICC card via modal dialogue, and if yes:
    - add blank missing fields as per AICC spec and save as separate AICC card as per file save specs below
  - The order of the JSON objects should be preserved. This ensures that SillyTavern will be able to load the correct data, as it always loads the first chunk.
  - if the chunk was upgraded to v3, the original chunk is discarded
- If the data is in AICC format:
  - save as an AICC card
  - offer to also save as a SillyTavern, and if so, create an STv3 chunk and copy the data to it, folding the data into the correct fields as per the spec below.
- An edited file should be saved with <name>.<type>.<digits>.png where <name> is the base name of the file, <type> is either 'st' for SillyTavern format cards or 'aicc' for AICC format cards, and the final digits are incremented if the file already exists. The user should be given the option to edit the filename. The default location should be in the same folder as the original. The '.' separators keep AICC names in the site's style: the site appends '.aicc.png', so 'Arisa.aicc.png' saves as 'Arisa.aicc.00.png' - the '.aicc' infix stays intact so other programs that recognise AICC cards by it keep working.
  - <name> is the plain basename: any existing <type><sep><digits> suffix of *either* format ('st' or 'aicc', with '.' or '_' separators) and any trailing format marker ('.aicc', '_aicc', '.st', '_st') is removed, so 'Arisa.aicc.00.png' converted to ST saves as 'Arisa.st.00.png'
- New files should be named in the format <name>.<type>.<digits>.png where digits start at '00' and incremented as appropriate, and the name is provided by the user.
- An ST card should only have ST chunks in it
- An AICC should only have AICC chunks in it
- If the user created an alternate chunk (i.e. card was ST and user created AICC chunk or vice versa) they can save both chunks to a JSON file when exporting the character JSON data (give them the choice, ST, AICC, Both)
- if a non-first chunk is edited, it will be moved to be the first chunk on save, other chunks are preserved.

## Restore semantics
- Restoring will undo unsaved changes.
- Saving will destroy 'restore' data (cannot restore after saving)
- Restoring a new card returns to the just-created blank/loaded state

## New Character ST / AICC
- When creating a new character, the user will be given the choice of whether to create STv3 or AICC chunks.
  - creating a new card inserts it into the card list at the position
    directly after the current file; the current file is unloaded from
    memory (its unsaved edits are lost - going back to it reloads the
    original file from disk - which is why the unsaved-changes warning
    also fires when creating a new card), the selection advances, and the
    new card becomes the currently displayed card
  - a new card that has not been saved yet has no file on disk: if it is
    unloaded by creating another new card (or by any other action that
    discards it), its data is unrecoverable. In that case the user must be
    asked to confirm (e.g. "Discard unsaved data and create a new file?")
- Creating a new character requires a PNG.
  - Any PNG accepted. If it is a valid card, it's chara chunks should be stripped.
  - the user can choose whether to start with a blank STv3 chunk, a blank AICC chunk, or load a JSON from disk
  - the new card opens in Edit Fields mode immediately (a blank card is invalid until edited)


## Folding AICC fields into STv3 mapping
- for complete data interchange between ST and AICC, look at samples/rin/card-format.md
- Unused AICC fields are blank (not null).
- ST-Only fields are kept in an extensions block 'extensions.zd_ccv' with named sub-keys
  - a round-trip ST->AICC->ST should restore the extensions
- group_only_greetings and char_ui_name are dropped

### ST to AICC (reverse mapping, flat)
Conversion is flat, matching how Rin Chat imports SillyTavern cards:
text is placed in the mapped field as-is; the labeled sections produced
by an AICC->ST fold (`Appearance:`, `Behavior rules:`, `Speech style:`,
`Background:`) are **not** unfolded back into separate fields - they stay
inside the text of the mapped field, and the AICC-specific fields
(`appearance`, `behavior_rules`, `speech_style`, `background_history`)
remain blank. Round-trip behaviour differs by direction: ST->AICC->ST is
lossless (the AICC-only fields are blank on the way back, so the fold
reproduces the original text). AICC->ST->AICC merges each grouped pair
into one field (`background_history` ends up inside
`world_setting_context`, and so on), matching Rin Chat's one-way folding.

| ST (ccv3) field | AICC field |
| --- | --- |
| `name` | `name` |
| `description` | `general_description` |
| `personality` | `personality.core` |
| `scenario` | `world_setting_context` |
| `first_mes` | `dialogue.greetings[0]` |
| `alternate_greetings` | `dialogue.greetings[1..]` |
| `mes_example` | `dialogue.dialogue_examples` (split on `<START>`) |
| `system_prompt` | `prompts.system_prompt` |
| `post_history_instructions` | `prompts.post_history_instructions` |
| `creator_notes` | `metadata.notes` |
| `creator` | `metadata.creator` |
| `character_version` | `metadata.version` |
| `tags` | `metadata.tags` |
| `nickname` | `metadata.char_ui_name` |
| `character_book` | `world.worldbook_name` + `world.worldbook_entries` |
| `extensions.depth_prompt` | `prompts.depth_prompt` |
| `extensions.regex_scripts` | `regex_scripts` (top level; same ST shape) |

Fields with no mapping above (`source`, `creator_notes_multilingual`,
creation/modification dates, and any other ST-only data) are stored as
named sub-keys under `extensions.zd_ccv`. Envelope fields are written as
per the AICC spec: `spec: "aicc_card"`, `spec_version: "1.0"`, a freshly
generated random UUID `id`, `personality` always an object (with `core`),
never `null`, and `metadata.card_format: "AICC-Chat"`.

## State model / UX plumbing
- per-card dirty flag
- Menu items disabled when nothing to act on
- Unsaved-changes warning when switching cards or loading new files
- Status bar messages for each edit action
- keyboard shortcuts for:
  - all menu items
    - leave to implementation
  - navigation through fields (tab)
  - next/previous card (ctrl-left, ctrl-right)

## Export interplay
Export Character/Lorebook/All operate on the edited data

## Fork Bookkeeping
PLAN.md has the version.rs build-bump convention and the repo URL for update checks.
This project keeps the same versioning scheme and is public at
`https://github.com/stroggprog/zd-ccv-2`; the About dialog links there
and its update check fetches
`https://raw.githubusercontent.com/stroggprog/zd-ccv-2/main/Cargo.toml`.
PLAN2 gets a version bump (v2.0.0)
The About dialogue's Github link should change to this address.
