# zd-ccv-2 implementation plan

This file describes the staged build order for implementing PLAN.md (the
v1 viewer) and PLAN2.md (the v2 editing features). The application is
runnable at the end of every stage, and each stage is committed
separately so the build-bump convention (PLAN.md, Versioning) applies
per stage. The version starts at 2.0.0 with the first build.

The guiding principle: front-load the card model and the PNG writer,
and validate them against `samples/` before much UI exists. The parser
is the most testable part and the writer is the riskiest; both are
foundations that every later stage trusts.

## Progress tracking

This file is the living progress record; the specs (`PLAN.md`,
`PLAN2.md`) stay stable. Each stage heading gets a status line updated
as work proceeds:

    Status: planned | in progress | complete

followed, once work on the stage has started, by short notes of what
was built and any deviations from the specs (with the reason). A stage
is "complete" only when it builds, `cargo test` passes, and the work is
committed and pushed. Requirements themselves are never restated here -
refer to PLAN.md/PLAN2.md instead, so there is only ever one copy of a
requirement.

## Stage 1 - Skeleton and plumbing

Status: complete

- Cargo project with `eframe`/`egui`; window opens, closes cleanly.
- Menu bar (File: Open Files..., Open Folder..., Save File, About,
  Quit) and toolbar shell.
- Theme selector (System / Light / Dark) with persistence through
  eframe storage; `dark-light` detection for System mode.
- CLI argument handling: any number of files/folders; `.png`
  (case-insensitive) only; recursive folder scan; native folder picker
  when no arguments (`rfd`).
- `src/version.rs` with the `Version` struct (major.minor.build),
  mirrored in `Cargo.toml`, plus the
  `cargo_manifest_version_stays_in_sync` unit test.

Built notes: eframe 0.37 / egui 0.37 bring a new API surface
(`eframe::App::ui(&mut Ui)` instead of `update(&Context)`,
`egui::Panel` instead of `TopBottomPanel`, `persistence` now an
opt-in feature). `--version` uses the compile-time Cargo.toml version,
kept aligned with `version.rs` by the sync test. Dialogs run on a
background thread so the UI never blocks. Stage 1 shows the loaded
file list; portrait/data panels arrive in Stage 3. Built as 2.0.2.

Corrections after manual testing (user report): the original program
does **not** recurse into subfolders - folders contribute only their
direct `.png` entries; PLAN.md's "scanned recursively" wording was
wrong and has been corrected. A `folder_scan_is_not_recursive` test
guards it. System-theme fallback also matched to the original
(undetectable -> dark). The Stage 1 central file list is a placeholder
that Stage 3 replaces with the portrait/data panel layout; the
original `src/main.rs` (github.com/stroggprog/zd-ccv) will be ported
for the Stage 2 parser and Stage 3 viewer rather than reinvented.

## Stage 2 - Card model and parser (no GUI dependencies)

Status: complete

- `src/card.rs`: PNG signature check, chunk walk, `tEXt`/`iTXt`/`zTXt`
  collection for `chara`/`ccv3` keywords (case-insensitive), base64 +
  JSON decode, undecodable chunks kept as warnings.
- Spec detection: V1 (flat, normalized to the V2 model), V2, V3
  (ccv3 precedence), AICC (`spec: "aicc_card"`).
- Duplicate-chunk handling per PLAN.md parsing rules (first of the
  highest-precedence keyword is the default; all chunks selectable).
- Unit tests against `samples/` (ccv2, mix, rin sample sets),
  including a parse-serialize-compare harness for round-trip checking
  of card data. The Stage 4 PNG writer plugs into this harness.

Built notes: `src/card.rs` was ported verbatim from the original
zd-ccv (github.com/stroggprog/zd-ccv, 1450 lines) rather than
rewritten - it is the proven GUI-free parser with 22 unit tests
covering chunk walking, precedence, duplicates, V1 normalization,
zTXt inflation, AICC mapping, and all three export functions, plus
full sweeps over the sample folders. Added dependencies:
serde_json, base64, flate2. Wired into the binary with
`#[allow(dead_code)]` until the Stage 3 viewer starts using it.
All 27 tests pass (22 parser + 5 from Stage 1). Built as 2.0.3.

## Stage 3 - Viewer complete (v1 feature parity)

Status: complete

- Left panel: portrait scaled to fit, mouse wheel zoom, scroll when
  zoomed.
- Right panel: field blocks in spec order for SillyTavern cards
  (including V3-only fields) and AICC cards; "not set" blocks for
  empty/absent fields; warning blocks first; scroll pinning after
  card/chunk switches.
- Embedded chunk dropdown ("chara 1 of 2 (Character Card V2)") with
  SillyTavern-default selection.
- Export Character / Export Lorebook / Export All per PLAN.md
  (including AICC worldbook mapping and the lorebook name fallback),
  with the status bar.
- About dialog: version, description, repository hyperlink
  (`http://nas3:3000/phil/zd-ccv-2`), "Check 4 Update" fetching
  `http://nas3:3000/phil/zd-ccv-2/raw/branch/main/Cargo.toml` on a
  background thread (`ureq` + rustls, 10 s timeout, 64 KiB read
  limit), outcomes mirrored to the status bar.

Built notes: the viewer UI was ported from the original `src/main.rs`
(Viewer struct, menubar/toolbar/export bar/status bar, right data
panel with scroll pinning, central image panel with zoom/pan/double
click reset, About modal with hyperlink and background update check,
and its headless egui test harness). Adaptations for the fork: file
collection goes through `src/files.rs` (non-recursive scan); update
targets are `http://nas3:3000/phil/zd-ccv-2` (About link) and
`.../raw/branch/main/Cargo.toml` (manifest fetch, verified reachable);
version rendering uses `version.rs`. Keyboard navigation keeps the
original's plain left/right arrows until Stage 7 moves it to
ctrl+left/right (PLAN2.md). Added dependencies: image (png only),
ureq. The `#[ignore]`d network test was run manually and passed.
All 36 tests pass. Built as 2.0.4.

## Stage 4 - Edit model, Edit Fields, Save, Restore

Status: complete

- In-memory editable card state keyed by chunk; per-card dirty flag;
  all-chunks-committed-on-save semantics.
- Edit Fields mode: inline single-line fields and multiline boxes;
  V1/V2 chunks upgraded to V3 on first edit (an edit in itself);
  tags and lorebook/worldbook entries not editable; ST lists as one
  box with blank-line separation; AICC list items per AICC spec.
- PNG writer (the critical piece): preserve all non-text chunks
  byte-for-byte; strip/replace the edited `chara`/`ccv3` payload
  chunks; write `tEXt` before `IEND`; move an edited non-first chunk
  to the front; discard the original chunk after a V3 upgrade.
- Save File: `<name>_<type>_NN.png` next to the source (name editable
  by the user, existing files incremented); `<name>` filtered of any
  existing `<type>_<digits>` suffix; new files use a user-provided
  name. ST saves ST chunks only, AICC saves AICC chunks only; chunk
  order preserved (ST first).
- Restore: undo unsaved changes; destroyed by saving; for new cards
  returns to the just-created state.
- Toolbar Save File / Restore buttons with the PLAN2.md appearance and
  disappearance rules; unsaved-changes warnings (exit program, switch
  card, create new card, Load JSON, Load Image; not Restore itself).

Built notes: `card.rs` gained `ChunkEdit`, `CardPayload::edited_raw`
(envelope handling: fresh `chara_card_v3` envelope on upgrade, AICC
keeps its envelope and `id`), and `write_edited_png` - the writer
walks chunk spans, recovers each payload's file position via
`kind` + `chunk_index` (undecodable chunks are preserved as-is), and
inserts edited chunks as fresh `tEXt` chunks at the position of the
first character-data chunk so an edited non-first chunk ends up first;
untouched chunks and image data survive byte-for-byte; CRC-32 is
computed locally (no new dependency). Save naming helpers
(`save_base_name` filters an existing `<type>_<digits>` suffix;
`save_file_path` finds the first free NN) go through an rfd save
dialog the user can edit; saving to the original path falls back to
the default name (never overwrite the original). New `edit.rs`
(GUI-free) holds the editable field lists by JSON pointer - ST
edits the V3 field set, AICC its native structure - with
`get/set_string`, `get/set_list`, and ST blank-line list helpers.
`app.rs`: Edit menu (Edit Fields toggle; Load JSON/Image and New
Character disabled until Stages 5/7; Restore enabled when dirty),
Save File menu item, toolbar Save File/Restore buttons with
appearance rules, confirmation modal for discarding actions (quit,
card switch, open files/folder; Restore intentionally asks nothing),
and the Edit Fields panel (per-field widgets: single-line, multiline,
ST blank-line lists, AICC per-item lists with add/remove). Restore
and Save also leave Edit Fields mode. Tests: 48 passing (writer
round-trip, byte preservation, edited-chunk-first ordering, upgrade
discards original, AICC spec/keyword retention, naming slots,
edit.rs pointer/list helpers). Built as 2.0.6.

Corrections after manual testing (user report, built as 2.0.7):
the OS save dialog (rfd goes through the XDG desktop portal on Linux)
did not open in the source file's folder, so Save File now uses an
in-app egui dialog with the full default path (`<name>_<type>_NN.png`
next to the source) prefilled and editable - deterministic across
desktops; pointing it at the original or an existing file falls back
to the incremented default per PLAN2.md. The OS close button (X) is
now intercepted while the card is dirty via
`ViewportCommand::CancelClose` and routed into the same
unsaved-changes confirmation as the Quit menu item. Built as 2.0.7.

Save-naming change (user request, built as 2.0.8): the format is now
`<name>.<type>_NN.png` (dot separator) so AICC names stay in the
site's style - `Arisa.aicc.png` saves as `Arisa.aicc_00.png` instead
of the redundant `Arisa.aicc_aicc_00.png`. `<name>` strips an existing
`<type>_<digits>` suffix in either separator and, for AICC saves, the
site's trailing `.aicc` marker; the older `_`-separator form is still
stripped on re-save. PLAN2.md updated accordingly.

Naming revision (user request, built as 2.0.9): the format is now
`<name>.<type>.<digits>.png` - digits get their own dot segment, so
`Arisa.aicc.png` saves as `Arisa.aicc.00.png`. The `.aicc` infix stays
intact so other programs recognising AICC cards by it keep working.
Suffix stripping now tries `.` and `_` separators for both the tag
and the digits segment; no other compatibility concerns per the user
(test data only). PLAN2.md updated.

## Stage 5 - Load JSON, Load Image, lorebook loading

Status: complete

- Load JSON: auto-detect V1/V2/V3/AICC card JSON and lorebook JSON;
  card JSON replaces the displayed chunk; invalid JSON rejected with a
  modal warning.
- Lorebook loading: replaces the displayed chunk's book wholesale
  (`character_book` for ST chunks; `world.worldbook_name` +
  `worldbook_entries` for AICC chunks); all three on-disk shapes
  auto-detected; standalone ST world info entries (`key`,
  `keysecondary`) mapped to `keys`/`secondary_keys`; entry fields
  otherwise untouched.
- Load Image: any PNG; the replacement image's own chara chunks
  stripped; in-memory only until Save. Implemented via the PLAN2.md
  note's path: export the (edited) data, build a new card around the
  new image, import the exported JSON - the PNG writer only ever
  handles the "new image + JSON chunks" shape.

Built notes: `ChunkEdit` gained a `raw` override so a Load JSON card
replacement embeds the loaded file's own envelope (spec, AICC id,
...); `edited_keyword` now derives the chunk keyword from the spec
after the edit. `card.rs` added `write_card_onto_image` (strips the
replacement image's own chara/ccv3 chunks, preserves everything else
byte-for-byte, inserts the card's chunks as fresh tEXt before IEND)
and `is_png_bytes`. `edit.rs` added the GUI-free Load JSON layer:
`classify_loaded_json` (cards V1/V2/V3/AICC; the three lorebook
shapes - AICC world object, embedded character book, standalone ST
world info with `key`/`keysecondary` -> `keys`/`secondary_keys`
mapping; lorebook detection runs before the V1 flat-card heuristic so
a named book is not mistaken for a card), plus `apply_lorebook`
(character_book for ST chunks, world.worldbook_name/entries for
AICC). `app.rs`: Load JSON replaces the displayed chunk in memory
(payload mutated, edits entry with raw override) or loads a lorebook
into the displayed chunk's book (keeping the existing book name when
the file has none); Load Image stores the replacement PNG bytes,
shown as the portrait until Save; Restore now re-loads the card from
disk (payloads can be mutated) while keeping the chunk selection;
the confirm modal gained per-action semantics (Load JSON only
discards the displayed chunk's edits, Load Image only a previous
replacement, everything else the full in-memory state); saves around
a replacement image go through `write_card_onto_image` with all
chunks (edits applied) embedded. Built as 2.0.10.

## Stage 6 - Conversions

Status: complete

- AICC -> ST: fold per `samples/rin/card-format.md` (labeled sections;
  `world` -> `character_book`; depth prompt to
  `extensions.depth_prompt`; `group_only_greetings` and
  `char_ui_name` dropped).
- ST -> AICC: the flat reverse mapping (PLAN2.md table), no unfolding
  of labeled sections; ST-only fields under `extensions.zd_ccv`
  (named sub-keys; round-trip restorable); envelope per AICC spec
  (fresh UUID `id`, blank-not-null fields, `personality` always an
  object).
- Round-trip tests: ST->AICC->ST must be lossless on the mapped
  fields; AICC->ST->AICC must match the documented merge behaviour.
- Conversions are unsaved edits, ready for further editing.

Built notes: new GUI-free `src/convert.rs` with `aicc_to_st` (the
Rin-style fold: labeled `Appearance:` / `Behavior rules:` /
`Speech style:` / `Background:` sections skipped when empty,
greetings -> first_mes + alternates, dialogue examples -> mes_example
with `<START>` blocks, metadata -> creator fields, world ->
character_book, depth prompt -> `extensions.depth_prompt`
(text->prompt), regex scripts -> `extensions.regex_scripts`, AICC
extras (features, persona_sheet, doc_styles, chat_style, site id)
kept under `extensions.aicc`, group-only greetings / display name /
generators / image prefixes dropped, `extensions.zd_ccv` restored)
and `st_to_aicc` (blank-not-null AICC structure with fresh UUID
`id`, flat reverse mapping, `mes_example` split on `<START>`,
ST-only keys and leftover extension keys under
`extensions.zd_ccv`; nickname maps to `char_ui_name` AND travels
under `extensions.zd_ccv` since the fold drops `char_ui_name`, which
keeps ST->AICC->ST lossless while honouring the drop). New
dependency: uuid (v4) for the AICC envelope id. Menu: Edit >
Convert to AICC / Convert to ST, enabled per the displayed chunk's
format (PLAN2.md's menu list updated); conversion operates on the
chunk's current state (edits included) and replaces it as a raw
override edit. Round-trip tests cover both directions plus the
documented AICC->ST->AICC merge. Built as 2.0.11.

Save-name fix (user report, built as 2.0.12): the base-name strip now
recognises suffixes and markers of *both* formats regardless of the
save type - converting 'Arisa.aicc.00.png' to ST offers
'Arisa.st.00.png' instead of 'Arisa.aicc.00.st.00.png'. Only the
plain basename survives; PLAN2.md updated.

## Stage 7 - New Character and polish

Status: complete

- New Character ST / AICC: PNG required (own chara chunks stripped);
  start from a blank STv3 chunk, a blank AICC chunk, or a JSON load;
  inserted directly after the current file, current file unloaded
  (edits lost; reload-from-disk on return), selection advances.
- Unrecoverable-data confirmation when discarding an unsaved new card.
- Disabled menu states when nothing to act on; status bar messages for
  every edit action; keyboard shortcuts (menu items per egui
  conventions, tab through fields, ctrl-left/ctrl-right card
  navigation).
- Final v2.0.0 build-bump commit.

Built notes: the card list became `Vec<CardSource>` (`File(path)` /
`New(NewCard)` carrying the in-memory card plus its base image and
the image's folder). New Character flow: menu item -> PNG picker
(validated) -> in-app modal "Blank or Load JSON?" -> blank
STv3/AICC chunk (blank builders in convert.rs) or a loaded card JSON
(replacing the blank chunk) or a lorebook JSON (filling the blank
chunk's book); the new card is inserted directly after the current
entry (replacing a discarded unsaved new card in its slot), the
selection advances, and the toolbar shows "<name> (unsaved)". The
new card is dirty immediately (Save File/Restore appear per
PLAN2.md); leaving it by any discarding action removes it from the
list after the confirmation (step targets shift accordingly);
saving it turns the entry into a file entry and reloads the saved
file. Save for new cards has no source file: the save is built
around the base image via write_card_onto_image; the filename
defaults to `<character name>.<type>.00.png` in the base image's
folder (empty name -> user types one). Restore of a new card returns
to the just-created state (the pristine card is kept in the list
entry). Keyboard: ctrl+left/ctrl-right card navigation per PLAN2.md
(field tabbing is egui's built-in focus order). Every edit action
reports to the status bar. Tests: blank builders, new-card
insertion/selection, discard-on-step in both directions, and
save-turns-into-file-entry end to end. Built as 2.0.13.

Quit fix (user report, built as 2.0.14): confirming "Discard
changes" on exit while an unsaved new card was current re-entered
the close interception (the new card kept the dirty flag), so the
program could not be exited. perform(Quit) now removes the unsaved
new card first, like stepping away does; a regression test pins the
no-re-confirmation-loop behaviour.

New-card flow fix (user report, built as 2.0.15): a freshly created
new card now opens in Edit Fields mode immediately (PLAN2.md updated:
"a blank card is invalid until edited"), and the previous card's
in-memory edits are discarded when the new card is actually created
(they used to leak into the new card's save via the shared edit map;
cancelling the flow still preserves them).

Dialog backend fix (user report, built as 2.0.16): the open dialogs
(Open Files/Folder, Load JSON/Image, New Character image/JSON) were
still going through rfd's default XDG desktop portal backend, which
ignores starting folders. rfd now uses its GTK3 backend
(`default-features = false, features = ["gtk3"]`), which honors
`set_directory` (the save dialog remains the in-app egui one). Every
open dialog starts in the last folder the user picked in, falling
back to the current card's folder; picks are remembered for the next
dialog.

Help menu and executable rename (user request, built as 2.0.17):
a Help menu with "AICC format" opens
`https://rin.chat/card-format/` in the system web browser
(PLAN.md's menu-bar description updated). The executable is renamed
to `zd-ccv2` via a `[[bin]]` entry (the crate/package name and
storage identity stay `zd-ccv`, so theme persistence survives);
install.sh updated.

Help menu extension (user request, built as 2.0.18): "STv3 format"
opens the SillyTavern Character Card V3 spec in the browser
(PLAN.md updated).

Resizable multiline fields (user request, built as 2.0.19): the
multiline edit boxes and the ST blank-line list box in Edit Fields
mode are wrapped in a vertically resizable egui::Resize container -
dragging the handle grows the box (persisted per field); before the
first drag it auto-sizes to the content.

Resize-box fixes (user report, built as 2.0.20): the resizable
boxes no longer overshoot the field size - the default height
matches the plain three-row edit box - and the width is pinned to
the current right-panel width via min==max clamps, so horizontal
dragging does nothing and the boxes track the panel when it is
resized.

Resize-box height fix (user report, built as 2.0.21): the stored
sizes from 2.0.19 persisted in egui's saved state and the computed
default overshot; the container now starts at one row and
auto-expands to the edit box's exact natural height, and the
container id is versioned so stale persisted sizes are discarded.

Tags editable (user request, built as 2.0.23): tags were excluded
from editing by an early PLAN2.md line ("tags are not editable");
both formats define tags as a plain string list, so they are now
editable as per-item lists (ST `/tags` and AICC `metadata.tags`)
- one box per tag with add/remove, which suits short labels better
than the blank-line box used for alternate greetings. PLAN2.md and
README updated.

CLI version flag (user request, built as 2.0.24): the lowercase
`-v` is the short version flag (clap's built-in `-V` disabled) for
consistency with `-h`.

Save-after-conversion fix (user report, built as 2.0.25): saving a
card after Convert to ST/AICC produced a byte-copy of the original
file with the edit silently dropped. Root cause: `write_edited_png`
matched file chunks against payloads via the payload's *current*
`kind`, which conversions and Load JSON mutate (chara -> ccv3); the
original `chara` chunk then matched nothing and was preserved
verbatim. `CardPayload` gained `file_kind` (the kind as loaded, set
at parse time, never mutated) which the writer matches against. The
rin-sample sweep now tolerates the user's working files (the AICC
assertion keys on the `.aicc.` filename marker). Regression test:
convert AICC -> ST -> save must write the converted chunk.

Window title (user report, built as 2.0.26): the window title, About
heading and clap command name now say `zd-ccv2`; the eframe storage
identity is pinned via `ViewportBuilder::with_app_id("zd-ccv")` so
persisted state (theme) survives the rename.

About moved to the Help menu (user request, built as 2.0.27):
separated from the two format links by a separator; File menu now
goes Open Files..., Open Folder..., Save File, Quit. PLAN.md updated.

Lorebook export/import rewritten against the format docs (user
report: lorebooks exported from the app did not work when attached
to cards in SillyTavern; docs/book_character.md, docs/book_world.md,
docs/book_differences.md). Export Lorebook now converts the embedded
`character_book` (and the AICC `world` book, whose entries share the
book schema) to a genuine standalone World Info file: entries
dictionary keyed by the stringified id with `uid`, `key`/
`keysecondary`, `order` (from `insertion_order`), `disable`
(inverted from `enabled`), `comment` (falling back to `name`),
the integer position (extensions.position wins, root
"after_char"/"before_char" falls back), `addMemo: true`, and the
SillyTavern extension fields moved flat with camelCase names
(`exclude_recursion` -> `excludeRecursion` and friends;
`caseSensitive` falls back to the entry-root `case_sensitive`);
`use_regex` and `priority` are dropped (World Info evaluates regex
natively and uses `order` for budget priority); book-level metadata
has no World Info home and is dropped - the lorebook's `name` lives
on only in the exported file's name. Import (Load JSON) does the
full reverse conversion: `uid` -> `id` (falling back to the
dictionary key), `key`/`keysecondary` -> `keys`/`secondary_keys`,
`order` -> `insertion_order`, `disable` inverted into `enabled`,
position integer -> string-form root plus `extensions.position`,
flat fields -> `extensions` with snake_case names, nulls dropped,
`addMemo`/`uid` dropped, and the required book fields filled with
spec defaults (`keys`, `content`, `enabled`, `insertion_order`,
`use_regex`, root `position`). Tests: docs-example conversions in
both directions, a World Info -> book -> World Info round trip, and
defaults/fallback coverage; the export tests now assert the World
Info shape. PLAN.md, PLAN2.md and README updated.

Export Lorebook / Export World Info split (user report: exporting a
character_book produced a world_book; built as 2.0.29): the two
formats are now exported separately and correctly - Export Lorebook
writes the embedded book (or the AICC worldbook) in its own
character_book format, verbatim, with the character name filling an
unnamed book's `name` per the original spec; the new Export World
Info button writes the World Info conversion (the v2.0.28
converter). Both use the same `<lorebook name>.json` file name.
Export bar: four buttons (Export Character, Export Lorebook, Export
World Info, Export All). PLAN.md and README updated; tests cover
both buttons and both formats.

Public repository (user announcement, built as 2.0.30): the About
dialog's link and update check now use the public address
`https://github.com/stroggprog/zd-ccv-2` and the GitHub raw manifest
`https://raw.githubusercontent.com/stroggprog/zd-ccv-2/main/Cargo.toml`
(replacing the temporary nas3 Forgejo URLs). PLAN2.md updated; the
live network test verified the manifest fetch.
