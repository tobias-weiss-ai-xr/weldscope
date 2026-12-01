"""Gate DETECT-CRATE: pre-weld height-profile analysis (step, gap, tilt, focus offset)."""
from _common import *

files = rs_files("crates/detect")
need(files, "crates/detect has no Rust sources")
need(count(r"#\[test\]", *files) >= 6, "crates/detect needs at least 6 #[test] functions")
binding = read("crates/webcore/src/detect_binding.rs")
need("detect::" in binding, "crates/webcore/src/detect_binding.rs must call the detect crate")
need('"null".to_string()' not in binding, "crates/webcore/src/detect_binding.rs is still the stub")

cargo("test", "-p", "detect")
cargo("build", "-p", "webcore")
print("GATE PASS: DETECT-CRATE")
