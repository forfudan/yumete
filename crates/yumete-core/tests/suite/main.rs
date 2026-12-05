//! **The crate's integration tests, one module per file, linked as one binary.**
//!
//! A test binary links the whole crate and its dependencies, so a file per
//! binary costs a link and a copy of all that code each, and cargo runs the
//! binaries one after another. Here they share one link and run side by side.
//!
//! Warning: **a test that sets process-wide state stays out.** Here it would set
//! it under its neighbours, so it keeps a binary of its own at `tests/<name>.rs`,
//! and its own file says which global it is.

mod site;

mod byte_fidelity;
mod case_expansion;
mod code_span_pipe;
mod csv_quoting;
mod documented_keys;
mod grapheme_replace;
mod jukugo_ruby;
mod keymap_independence;
mod manual_register;
mod messages;
mod one_line_one_lookup;
mod one_wall;
mod open;
mod outline_corpus;
mod tab_stops;
mod wrap_carried;
