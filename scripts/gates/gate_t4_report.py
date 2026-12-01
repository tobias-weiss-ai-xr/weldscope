"""Gate REPORT-CRATE: per-seam quality record with a stable hash."""
from _common import *

files = rs_files("crates/report")
need(files, "crates/report has no Rust sources")
need(count(r"#\[test\]", *files) >= 6, "crates/report needs at least 6 #[test] functions")
binding = read("crates/webcore/src/report_binding.rs")
need("report::" in binding, "crates/webcore/src/report_binding.rs must call the report crate")
need('"null".to_string()' not in binding, "crates/webcore/src/report_binding.rs is still the stub")

doc = read("docs/seam-report.md")
need(len(doc) >= 1500, "docs/seam-report.md is too short to document the schema")
for word in ("traceab", "hash", "percentile", "verdict"):
    need(word in doc.lower(), f"docs/seam-report.md must mention '{word}'")

cargo("test", "-p", "report")
cargo("build", "-p", "webcore")
print("GATE PASS: REPORT-CRATE")
