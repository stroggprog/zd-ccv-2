# zd-ccv-2

A cross-platform desktop viewer, editor and creator for SillyTavern
character cards (V1/V2/V3) and AICC cards (Rin Chat / "Rin Cards"),
both stored as JSON inside PNG files.

zd-ccv-2 is a rebuild of ''zd-ccv'' (no longer available) adding
editing and creation features on top. The specifications live in
`docs/PLAN.md` (viewer), `docs/PLAN2.md` (editing) and `docs/IMPLEMENTATION.md` (build order
and progress tracker). The source of truth for the current state of
the application is `docs/IMPLEMENTATION.md`.

Note: This is not a fork of zd-ccv. Some code was harvested from it,
but on the whole this was a rebuild using the same specification.

Take a look at [zd-lore](https://github.com/stroggprog/zd-lore) for a lorebook editor.

Disclaimer: this program was vibe coded.

## Info and Binaries

An article about this application can be found [here](https://philip-p-ide.uk/doku.php/blog/articles/software/zd-ccv)

Prebuilt binaries for Debian branch linux distros and Windows can be downloaded [here](https://philip-p-ide.uk/doku.php/blog/aardvaark/downloads#zd-ccv)

Note that in the 'About' menu option is a button to check this repository
to determine whether there is a more recent version.

SillyTavern Card with multiple definitions:\
<img src="images/zd-ccv2-image.png" alt="screenshot" width=600px>

Rin Chat (aicc) card:\
<img src="images/zd-ccv2-matilda.png" alt="screenshot" width=600px>

## Features

### Viewing

- Open any number of card PNGs from the command line, via
  File > Open Files... or a folder scan (File > Open Folder...);
  folders contribute their direct `.png` entries (subfolders are not
  traversed). With no arguments a folder picker opens at startup.
- Portrait panel: scaled to fit, mouse wheel zoom, drag to pan,
  double-click resets.
- Data panel: every field in a separate block, in spec order for
  SillyTavern cards (V1 normalised to the V2 field model) and in the
  AICC export order for AICC cards; empty fields show a stable
  "not set" block; warnings (undecodable chunks, no card data) are
  shown first.
- Files may carry several embedded card chunks (`chara`, `ccv3`); an
  "Embedded chunk" dropdown offers them all, defaulting to the one
  SillyTavern would use (`ccv3` first, then the first `chara`).
- Exports: Export Character (card JSON without the embedded
  lorebook), Export Lorebook (the embedded lorebook or AICC
  worldbook in its own character_book format), Export World Info
  (the same lorebook converted to a standalone SillyTavern World
  Info JSON for SillyTavern's World Info panel) and Export All (the
  complete payload) - written next to the image, status bar reports
  the path.
- Themes: System / Light / Dark, persisted across runs.
- About dialog with a repository link and a "Check 4 Update" button
  (compares the build against the repository's `Cargo.toml` on a
  background thread).
- Help menu linking the AICC format reference
  (`https://rin.chat/card-format/`) and the SillyTavern
  Character Card V3 spec.

### Editing (version 2)

- Edit Fields mode: the displayed chunk's fields become inline
  widgets - single-line fields, multiline boxes (vertically
  resizable, width fixed to the panel), ST lists as one box with
  blank-line separation, tags and AICC lists as per-item boxes with
  add/remove. Lorebook/worldbook entries and extensions are
  not editable.
- SillyTavern V1/V2 chunks upgrade to V3 when edited (all V3 fields
  available); the upgrade itself is an edit, so a V2 card can be
  upgraded and saved in one step.
- Save File: writes all edited chunks to a **new** file (the
  original is never overwritten) as `<name>.<type>.<digits>.png`
  next to the source, with the name editable in the save dialog and
  the digits incremented when files exist. Image data, metadata and
  untouched chunks are preserved byte-for-byte; an edited chunk is
  moved to the front so SillyTavern loads it. An ST card saves ST
  chunks only, an AICC card AICC chunks only.
- Load JSON: any card JSON (V1/V2/V3/AICC) replaces the displayed
  chunk; lorebook JSON (AICC world object, embedded character book,
  or standalone SillyTavern world info) fills the displayed chunk's
  own book. Invalid input is rejected with a modal.
- Load Image: replace the portrait with any PNG (its own card chunks
  are stripped); in-memory only until Save.
- Restore: undo all unsaved changes and return to the file on disk.
- Convert between formats: AICC -> ST (Rin Chat's fold: extra fields
  merged into the flat text fields under labels, lorebook to
  `character_book`, prompts and scripts via `extensions`) and
  ST -> AICC (flat reverse mapping; ST-only fields preserved under
  `extensions.zd_ccv` for a lossless round trip). Conversions are
  unsaved edits, ready for further editing or saving.
- New Character ST / AICC: pick a base PNG, start with a blank chunk
  or load character/lorebook JSON; the new card opens in Edit Fields
  mode immediately and is saved as a new file like any other.
- Unsaved changes: Save File / Restore buttons appear in the toolbar
  while a card is dirty; discarding actions (quitting, switching
  cards, loading files, replacing a chunk or image) ask for
  confirmation; an unsaved new card is discarded (after
  confirmation) when left, since it has no file on disk.
- Keyboard: ctrl+left / ctrl+right for previous/next card; tab moves
  between edit fields.

## Building

Requires Rust 1.85 or newer (edition 2024) and, on Linux, the GTK 3
development libraries (`libgtk-3-dev` on Debian/Ubuntu) for the file
dialogs.

```sh
cargo build --release
```

The application binary is `target/release/zd-ccv2`.

## Running

```sh
zd-ccv2                    # opens a folder picker
zd-ccv2 path/to/card.png   # open one card (multiple cards can be specified)
zd-ccv2 path/to/folder     # open all .png cards directly in the folder (multiple folders can be specified)

# it is possible to name folders and files on the command line
zd-ccv2 path/to/folder path/to/other/folder path/to/card.png path/to/other/card.png

# display information and quit
zd-ccv2 --version          # or -v
zd-ccv2 --help             # or -h
```

## Tests

```sh
cargo test
```

The card parser, PNG writer, conversions and edit models are
GUI-free modules (`src/card.rs`, `src/edit.rs`, `src/convert.rs`)
unit tested with synthetic PNG fixtures, and (when present on the
machine) with local card fixtures covering SillyTavern V2, AICC/rin
and a mixed set; the local-fixture tests skip silently if the
fixtures are absent.

## Layout

- `src/card.rs` - PNG chunk walking, card parsing, exports, the PNG
  writer and save naming (GUI-free).
- `src/edit.rs` - editable field model, Load JSON classification and
  lorebook conversion (GUI-free).
- `src/convert.rs` - SillyTavern <-> AICC conversions (GUI-free).
- `src/app.rs` - the egui application.
- `docs/` - the specifications (PLAN.md, PLAN2.md, the AICC format
  reference, IMPLEMENTATION.md).
