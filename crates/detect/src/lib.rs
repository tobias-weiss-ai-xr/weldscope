//! Pre-weld geometry check, the "OCT Detect" idea.
//!
//! Before the laser starts, a lateral OCT height profile of the part (for
//! example a hairpin end over a sheet, or two busbars) is reduced to the
//! numbers the machine needs: step height, gap, tilt and the resulting focus
//! offset. The wasm entry point and its JSON contract live in
//! `crates/webcore/src/detect_binding.rs`.

pub const SCHEMA_VERSION: u32 = 1;
