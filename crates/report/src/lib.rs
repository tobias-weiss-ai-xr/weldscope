//! Per-seam quality record, the "quality data storage / traceability" idea.
//!
//! One immutable document per simulated seam: depth statistics in physical
//! units, the defect events with their time windows, a verdict and a stable
//! record hash. The crate is independent of the simulator: it consumes a
//! depth trace and the expected defect windows. The wasm entry point and its
//! JSON contract live in `crates/webcore/src/report_binding.rs`.

pub const SCHEMA_VERSION: u32 = 1;
