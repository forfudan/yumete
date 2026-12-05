//! **The crate's integration tests, one module per file, linked as one binary.**
//!
//! A test binary links the whole crate and its dependencies, so a file per
//! binary costs a link and a copy of all that code each, and cargo runs the
//! binaries one after another. Here they share one link and run side by side.
//!
//! Warning: **a test that sets process-wide state stays out.** Here it would set
//! it under its neighbours, so it keeps a binary of its own at `tests/<name>.rs`,
//! and its own file says which global it is.

mod declared_ranges;
mod page_names;
mod real_server;
mod typo_real_data;
