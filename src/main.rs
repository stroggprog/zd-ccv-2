// The tests build deeply nested `json!` literals (the lorebook
// fixtures); the default recursion limit is too tight for them.
#![recursion_limit = "512"]

mod app;
mod card;
mod convert;
mod edit;
mod files;
mod update;
mod version;

fn main() -> eframe::Result {
    app::run()
}
