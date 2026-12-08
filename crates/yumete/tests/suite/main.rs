//! **The crate's integration tests, one module per file, linked as one binary.**
//!
//! A test binary links the whole crate and its dependencies, so a file per
//! binary costs a link and a copy of all that code each, and cargo runs the
//! binaries one after another. Here they share one link and run side by side.
//!
//! Warning: **a test that sets process-wide state stays out.** Here it would set
//! it under its neighbours, so it keeps a binary of its own at `tests/<name>.rs`,
//! and its own file says which global it is.

mod docgen_language;
mod docgen_screens;
mod export_cli;
mod flag_reasons;
mod genda_frames;
mod grep_paths;
mod help_crib;
mod import_opens;
mod import_signals;
mod inert_notice;
mod open_at_place;
mod own_output;
mod pager_stdin;
mod paging_long_paragraphs;
mod preview_heading;
mod shot_ansi;
mod shot_drafts;
mod shot_readings;
mod word_cli;
