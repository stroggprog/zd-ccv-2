# AGENTS.md

Guidance for AI agents (and humans) working on zd-ccv-2.

## Project

zd-ccv-2 is a Rust + eframe/egui desktop application that views and
edits SillyTavern character cards (V1/V2/V3) and AICC cards ("Rin
Cards"). It is a rebuild of zd-ccv (v1 viewer) with the editing and
creation features of version 2 added on top.

## Documentation is the source of truth

Requirements live in the docs, not in memory or conversation. The
hierarchy is:

- `docs/PLAN.md` - the v1 viewer specification. Stable: it describes an
  existing, working program and is not expected to change. Do not edit
  it unless the user explicitly asks.
- `docs/PLAN2.md` - the v2 editing specification. Stable once agreed;
  changes only when the user asks. Where it extends or overrides
  PLAN.md, PLAN2.md wins for the editing features.
- `docs/IMPLEMENTATION.md` - the staged build order and **progress
  tracker**. This is the only living document: as stages are
  implemented, their status is updated there (not by rewriting the
  specs).
- `docs/aicc-card-format.md` (copy: `samples/rin/card-format.md`) - the
  AICC format reference used for both conversion mappings.

If a requirement is ambiguous or the specs appear to conflict, ask the
user before implementing; do not silently choose an interpretation.

## README

Do not mention files or directories that are excluded by `.gitignore`
(e.g. `install.sh`, `samples/`, `makezips`) in `README.md` - the
README documents what a fresh clone contains and can build. Exception:
the build output directory `target/` may be referenced so the README
can say where the built application binary is.

## Build and commit rules

- Every build increments the `build` field in `src/version.rs`
  (mirrored in `Cargo.toml`), as part of the same commit, so HEAD
  always matches the shipped binary's version (PLAN.md, Versioning).
- Commit **and push** after each build. Never leave finished work
  uncommitted or unpushed.
- `major` and `minor` change only when the user instructs it.
- Commit messages state what stage or part was built/changed.

## Testing rules

- `cargo test` must pass before every push.
- The card parser (`src/card.rs`) has no GUI dependencies and is unit
  tested against `samples/` (ccv2, mix, rin sets).
- The PNG writer and both conversion mappings get round-trip tests:
  parse -> save -> parse must preserve data; the documented lossless
  directions must be byte-stable on mapped fields.
- Never write test output files over the originals in `samples/`;
  write to a scratch directory.

## Implementation rules

- Follow `docs/IMPLEMENTATION.md` stage order; finish a stage
  (runnable, tested, committed) before starting the next, unless the
  user says otherwise.
- Keep the parser GUI-free per PLAN.md.
- When saving edited cards, never overwrite the original file
  (PLAN2.md, Saving).
