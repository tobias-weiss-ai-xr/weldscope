//! Per-seam quality record, the "quality data storage / traceability" idea.
//!
//! One immutable document per simulated seam: depth statistics in physical
//! units, the defect events with their time windows, a verdict and a stable
//! record hash. The crate is independent of the simulator: it consumes a
//! depth trace plus the recipe's expected defect windows. The wasm entry
//! point and its JSON contract live in `crates/webcore/src/report_binding.rs`
//! and the document schema is specified in `docs/seam-report.md`.
//!
//! Design rules:
//! * depth statistics are **percentiles by nearest rank**, not just means —
//!   the robust estimator the OCT-welding literature validates (Boley et al.
//!   2019, doi:10.1016/j.optlaseng.2019.03.014; Xie et al. 2023,
//!   doi:10.3390/s23115223; both in `docs/literature.md`);
//! * `build` is a pure function of its input: the same recipe (and seed)
//!   always yields the same document and the same `record_hash`, which is
//!   what makes the record reproducible and auditable;
//! * the hash is a 64-bit FNV-1a over the canonical JSON of the record
//!   *without* the hash field. It is a stability/corruption check for the
//!   stored artefact, not a cryptographic signature;
//! * a depth sample that is not finite (the simulator clamps its depths, so
//!   this cannot happen in a real run) is read as `0.0` — "no keyhole seen".

use serde::{Deserialize, Serialize};

/// Schema version of the seam report document (`docs/seam-report.md`).
pub const SCHEMA_VERSION: u32 = 1;

/// FNV-1a 64-bit offset basis and prime (inline, no dependency).
pub const FNV_OFFSET_BASIS: u64 = 14_695_981_039_346_656_037;
pub const FNV_PRIME: u64 = 10_995_116_282_11;

/// How many preceding A-scans form the local depth reference.
pub const REFERENCE_WINDOW: usize = 32;

/// A scan more than 30 percent below its local reference median is an
/// incomplete-penetration event: `depth < INCOMPLETE_RATIO * median`.
pub const INCOMPLETE_RATIO: f32 = 0.70;

/// Everything one seam needs to be judged (borrowed, no copying).
pub struct SeamInput<'a> {
    /// Identifying recipe document (JSON text in the browser binding).
    pub recipe: &'a str,
    /// A-scan rate in Hz; defines every millisecond value of the record.
    pub ascan_rate_hz: f32,
    /// One keyhole depth per A-scan, in micrometres (bins without physics).
    pub depth_um: &'a [f32],
    /// The recipe's defect windows: `(start_s, end_s, kind)`.
    pub expected: &'a [(f64, f64, String)],
    /// UNIX seconds when the seam started (0 = "browser clock applies").
    pub started_unix_s: u64,
}

/// Robust depth statistics over one seam (micrometres, or bins without a
/// physics block). `p05`/`p95` are nearest-rank percentiles.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct DepthStats {
    pub min: f32,
    pub p05: f32,
    pub median: f32,
    pub mean: f32,
    pub p95: f32,
    pub max: f32,
}

/// One defect, either expected from the recipe or detected in the trace.
/// Windows are milliseconds from the seam start; a detected event spans
/// `[first_scan, last_scan + 1)` so a single bad A-scan has a width.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DefectEvent {
    pub kind: String,
    pub start_ms: f64,
    pub end_ms: f64,
    pub expected: bool,
}

/// `ok` / `nok`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VerdictValue {
    Ok,
    Nok,
}

/// The seam judgement: the value plus a human-readable reason.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Verdict {
    pub value: VerdictValue,
    pub reason: String,
}

/// The immutable per-seam quality record (see `docs/seam-report.md`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SeamReport {
    pub schema_version: u32,
    pub seam_id: String,
    pub recipe: String,
    pub started_unix_s: u64,
    pub ascan_rate_hz: f32,
    pub n_ascans: usize,
    pub duration_ms: f64,
    pub depth_um: DepthStats,
    pub defects: Vec<DefectEvent>,
    pub verdict: Verdict,
    pub record_hash: String,
}

impl SeamReport {
    /// Pretty JSON document, hash included — what the demo downloads.
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("SeamReport serializes")
    }

    /// The canonical JSON text the record hash is formed over: the document
    /// without `record_hash`, object keys sorted, no whitespace.
    pub fn canonical_json(&self) -> String {
        let mut value = serde_json::to_value(self).expect("SeamReport serializes");
        if let Some(obj) = value.as_object_mut() {
            obj.remove("record_hash");
        }
        canonical_json(&value)
    }
}

/// Build the record for one seam. Deterministic: same input, same document.
pub fn build(seam_id: &str, input: &SeamInput) -> SeamReport {
    let n = input.depth_um.len();
    let rate = input.ascan_rate_hz;
    // A-scan index -> milliseconds from the seam start. A non-positive rate
    // has no physical meaning; report 0 instead of inf (serde_json refuses to
    // write non-finite floats).
    let ms_of = |scans: usize| -> f64 {
        if rate > 0.0 {
            scans as f64 / f64::from(rate) * 1000.0
        } else {
            0.0
        }
    };

    // 1) expected windows (seconds -> milliseconds, recipe order)
    let mut defects: Vec<DefectEvent> = input
        .expected
        .iter()
        .map(|&(start_s, end_s, ref kind)| DefectEvent {
            kind: kind.clone(),
            start_ms: start_s * 1000.0,
            end_ms: end_s * 1000.0,
            expected: true,
        })
        .collect();

    // 2) detected incomplete-penetration events (chronological)
    defects.extend(detected_events(input.depth_um, &ms_of));

    // 3) verdict
    let verdict = verdict_from(&defects);

    let mut report = SeamReport {
        schema_version: SCHEMA_VERSION,
        seam_id: seam_id.to_string(),
        recipe: input.recipe.to_string(),
        started_unix_s: input.started_unix_s,
        ascan_rate_hz: rate,
        n_ascans: n,
        duration_ms: ms_of(n),
        depth_um: depth_stats(input.depth_um),
        defects,
        verdict,
        record_hash: String::new(),
    };
    report.record_hash = fnv1a64_hex(report.canonical_json().as_bytes());
    report
}

/// Nearest-rank percentile of a **sorted** slice: the `ceil(p/100 * n)`-th
/// smallest value (1-based rank), clamped to the available samples.
///
/// ```
/// let sorted = [1.0, 2.0, 3.0];
/// assert_eq!(report::nearest_rank(&sorted, 50.0), 2.0);
/// ```
pub fn nearest_rank(sorted: &[f32], p: f64) -> f32 {
    if sorted.is_empty() {
        return 0.0;
    }
    let n = sorted.len() as f64;
    let rank = ((p / 100.0) * n).ceil().max(1.0) as usize;
    sorted[(rank - 1).min(sorted.len() - 1)]
}

/// Percentile statistics of a depth trace (order-independent, NaN-safe).
pub fn depth_stats(trace: &[f32]) -> DepthStats {
    if trace.is_empty() {
        return DepthStats {
            min: 0.0,
            p05: 0.0,
            median: 0.0,
            mean: 0.0,
            p95: 0.0,
            max: 0.0,
        };
    }
    let sorted = sorted_trace(trace);
    let mean = (sorted.iter().map(|&v| f64::from(v)).sum::<f64>() / sorted.len() as f64) as f32;
    DepthStats {
        min: sorted[0],
        p05: nearest_rank(&sorted, 5.0),
        median: nearest_rank(&sorted, 50.0),
        mean,
        p95: nearest_rank(&sorted, 95.0),
        max: sorted[sorted.len() - 1],
    }
}

/// The trace sorted ascending, non-finite samples read as 0.
fn sorted_trace(trace: &[f32]) -> Vec<f32> {
    let mut sorted: Vec<f32> = trace
        .iter()
        .map(|&v| if v.is_finite() { v } else { 0.0 })
        .collect();
    sorted.sort_by(|a, b| a.total_cmp(b));
    sorted
}

/// Detect incomplete penetration: an A-scan whose depth is more than 30
/// percent below the median of the preceding up to [`REFERENCE_WINDOW`] scans.
/// Consecutive bad scans merge into a single event.
pub fn detected_events(trace: &[f32], ms_of: &dyn Fn(usize) -> f64) -> Vec<DefectEvent> {
    let mut events = Vec::new();
    let mut run: Option<(usize, usize)> = None; // inclusive first..last
    for i in 0..trace.len() {
        let depth = if trace[i].is_finite() { trace[i] } else { 0.0 };
        // the first scan has no predecessor to compare against
        let flagged = i > 0 && {
            let window = sorted_trace(&trace[i.saturating_sub(REFERENCE_WINDOW)..i]);
            depth < INCOMPLETE_RATIO * nearest_rank(&window, 50.0)
        };
        if flagged {
            match &mut run {
                Some((_, last)) => *last = i,
                None => run = Some((i, i)),
            }
        } else if let Some((first, last)) = run.take() {
            events.push(detected_event(first, last, ms_of));
        }
    }
    if let Some((first, last)) = run.take() {
        events.push(detected_event(first, last, ms_of));
    }
    events
}

fn detected_event(first: usize, last: usize, ms_of: &dyn Fn(usize) -> f64) -> DefectEvent {
    DefectEvent {
        kind: "incomplete".to_string(),
        start_ms: ms_of(first),
        end_ms: ms_of(last + 1),
        expected: false,
    }
}

/// `nok` when at least one defect event exists (expected or detected);
/// the reason names the kinds found, or states that the seam is defect free.
fn verdict_from(defects: &[DefectEvent]) -> Verdict {
    if defects.is_empty() {
        return Verdict {
            value: VerdictValue::Ok,
            reason: "seam is defect free".to_string(),
        };
    }
    let mut kinds: Vec<&str> = Vec::new();
    for d in defects {
        if !kinds.contains(&d.kind.as_str()) {
            kinds.push(d.kind.as_str());
        }
    }
    Verdict {
        value: VerdictValue::Nok,
        reason: format!("defects found: {}", kinds.join(", ")),
    }
}

/// Stable record hash: 64-bit FNV-1a over the canonical JSON of the record
/// without the `record_hash` field, as 16 lowercase hex digits.
pub fn record_hash(report: &SeamReport) -> String {
    fnv1a64_hex(report.canonical_json().as_bytes())
}

/// `fnv1a64` printed as 16 lowercase hex digits.
pub fn fnv1a64_hex(bytes: &[u8]) -> String {
    format!("{:016x}", fnv1a64(bytes))
}

/// 64-bit FNV-1a, implemented inline (no dependency).
pub fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash = FNV_OFFSET_BASIS;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    hash
}

/// Canonical JSON: object keys sorted, no whitespace. Written by hand so the
/// hash does not depend on serde_json's map ordering (the `preserve_order`
/// feature would otherwise change it).
pub fn canonical_json(value: &serde_json::Value) -> String {
    use serde_json::Value;
    fn write(out: &mut String, value: &Value) {
        match value {
            Value::Null => out.push_str("null"),
            Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Value::Number(n) => out.push_str(&n.to_string()),
            Value::String(s) => out.push_str(&serde_json::to_string(s).expect("string serializes")),
            Value::Array(items) => {
                out.push('[');
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    write(out, item);
                }
                out.push(']');
            }
            Value::Object(map) => {
                let mut keys: Vec<&str> = map.keys().map(String::as_str).collect();
                keys.sort_unstable();
                out.push('{');
                for (i, key) in keys.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    out.push_str(&serde_json::to_string(key).expect("key serializes"));
                    out.push(':');
                    write(out, &map[*key]);
                }
                out.push('}');
            }
        }
    }
    let mut out = String::new();
    write(&mut out, value);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f32 = 1000.0; // 1 A-scan per millisecond: readable windows

    fn input<'a>(depth: &'a [f32], expected: &'a [(f64, f64, String)]) -> SeamInput<'a> {
        SeamInput {
            recipe: "{\"seed\":7}",
            ascan_rate_hz: RATE,
            depth_um: depth,
            expected,
            started_unix_s: 1_800_000_000,
        }
    }

    fn flat(n: usize, v: f32) -> Vec<f32> {
        vec![v; n]
    }

    #[test]
    fn exact_statistics_on_a_known_trace() {
        // 8 ascending values: every statistic is exact in f32/f64.
        let trace = [10.0, 20.0, 30.0, 40.0, 50.0, 60.0, 70.0, 80.0];
        let s = depth_stats(&trace);
        assert_eq!(s.min, 10.0);
        // nearest rank: ceil(0.05*8)=1 -> 10, ceil(0.5*8)=4 -> 40,
        // ceil(0.95*8)=8 -> 80
        assert_eq!(s.p05, 10.0);
        assert_eq!(s.median, 40.0);
        assert_eq!(s.p95, 80.0);
        assert_eq!(s.max, 80.0);
        assert_eq!(s.mean, 45.0);
        // the statistics do not depend on the scan order
        let mut shuffled = trace;
        shuffled.reverse();
        assert_eq!(depth_stats(&shuffled), s);
        // the report carries them unchanged
        let r = build("seam-1", &input(&trace, &[]));
        assert_eq!(r.depth_um, s);
        assert_eq!(r.n_ascans, 8);
        assert_eq!(r.duration_ms, 8.0); // 8 / 1000 Hz * 1000
        assert_eq!(r.schema_version, 1);
        assert_eq!(r.recipe, "{\"seed\":7}");
        assert_eq!(r.started_unix_s, 1_800_000_000);
    }

    #[test]
    fn nearest_rank_percentile_edge_cases() {
        // a single sample: every percentile collapses onto it
        let one = [7.5];
        assert_eq!(nearest_rank(&one, 0.0), 7.5);
        assert_eq!(nearest_rank(&one, 50.0), 7.5);
        assert_eq!(nearest_rank(&one, 100.0), 7.5);
        // p=0 is the minimum, p=100 the maximum
        let two = [2.0, 9.0];
        assert_eq!(nearest_rank(&two, 0.0), 2.0);
        assert_eq!(nearest_rank(&two, 100.0), 9.0);
        // n=2: ceil(0.5*2)=1 -> the lower sample (nearest rank, no averaging)
        assert_eq!(nearest_rank(&two, 50.0), 2.0);
        // n=3: ceil(0.5*3)=2 -> the middle sample
        assert_eq!(nearest_rank(&[1.0, 2.0, 3.0], 50.0), 2.0);
        // n=100: p05 -> 5th value, p50 -> 50th value, p95 -> 95th value
        let hundred: Vec<f32> = (1..=100).map(|v| v as f32).collect();
        assert_eq!(nearest_rank(&hundred, 5.0), 5.0);
        assert_eq!(nearest_rank(&hundred, 50.0), 50.0);
        assert_eq!(nearest_rank(&hundred, 95.0), 95.0);
        // p beyond the range still clamps into the sample
        assert_eq!(nearest_rank(&hundred, 99.9), 100.0);
        // empty input must not panic
        assert_eq!(nearest_rank(&[], 50.0), 0.0);
        // duplicates are kept: the median of [1, 5, 5, 9] is 5
        assert_eq!(nearest_rank(&[1.0, 5.0, 5.0, 9.0], 50.0), 5.0);
    }

    #[test]
    fn consecutive_bad_scans_merge_into_one_event() {
        // 200 scans at 100 um; scans 50..=54 drop to 50 um (50 % below the
        // local median) and scan 150 drops to 10 um -> two events.
        let mut trace = flat(200, 100.0);
        for d in &mut trace[50..55] {
            *d = 50.0;
        }
        trace[150] = 10.0;
        let r = build("seam-2", &input(&trace, &[]));
        assert_eq!(r.defects.len(), 2, "events: {:?}", r.defects);
        let first = &r.defects[0];
        assert_eq!(first.kind, "incomplete");
        assert!(!first.expected);
        assert_eq!(first.start_ms, 50.0);
        assert_eq!(first.end_ms, 55.0); // last scan + 1 -> non-zero width
        let second = &r.defects[1];
        assert_eq!(second.start_ms, 150.0);
        assert_eq!(second.end_ms, 151.0);
        assert_eq!(second.kind, "incomplete");
    }

    #[test]
    fn a_small_dip_stays_below_the_detection_threshold() {
        // 20 % below the local median (0.8x) is not "more than 30 % below":
        // no event, verdict ok.
        let mut trace = flat(64, 100.0);
        for d in &mut trace[30..40] {
            *d = 80.0;
        }
        let r = build("seam-3", &input(&trace, &[]));
        assert!(r.defects.is_empty(), "events: {:?}", r.defects);
        assert_eq!(r.verdict.value, VerdictValue::Ok);
        // the statistics still see the dip
        assert_eq!(r.depth_um.min, 80.0);
        assert_eq!(r.depth_um.p95, 100.0);
        // exactly 30 % below is not "more than 30 % below" either
        let mut edge = flat(64, 100.0);
        for d in &mut edge[30..40] {
            *d = 70.0;
        }
        assert!(build("seam-3b", &input(&edge, &[])).defects.is_empty());
    }

    #[test]
    fn expected_windows_are_converted_to_milliseconds() {
        let expected = vec![
            (0.008, 0.014, "spatter".to_string()),
            (0.018, 0.030, "incomplete".to_string()),
        ];
        let trace = flat(64, 100.0);
        let r = build("seam-4", &input(&trace, &expected));
        assert_eq!(r.defects.len(), 2);
        assert_eq!(r.defects[0].kind, "spatter");
        assert_eq!(r.defects[0].start_ms, 8.0);
        assert_eq!(r.defects[0].end_ms, 14.0);
        assert!(r.defects[0].expected);
        assert_eq!(r.defects[1].kind, "incomplete");
        assert_eq!(r.defects[1].start_ms, 18.0);
        assert_eq!(r.defects[1].end_ms, 30.0);
    }

    #[test]
    fn verdict_reason_names_the_kinds_found() {
        // expected spatter + detected incomplete -> both kinds named
        let mut trace = flat(64, 100.0);
        trace[40] = 10.0;
        let expected = vec![(0.0, 0.01, "spatter".to_string())];
        let r = build("seam-5", &input(&trace, &expected));
        assert_eq!(r.verdict.value, VerdictValue::Nok);
        assert!(r.verdict.reason.contains("spatter"), "{}", r.verdict.reason);
        assert!(
            r.verdict.reason.contains("incomplete"),
            "{}",
            r.verdict.reason
        );
        // defect free -> ok with an explicit statement
        let clean = build("seam-6", &input(&flat(64, 100.0), &[]));
        assert_eq!(clean.verdict.value, VerdictValue::Ok);
        assert_eq!(clean.verdict.reason, "seam is defect free");
        // one expected window alone is enough for nok
        let only_expected = build("seam-7", &input(&flat(64, 100.0), &expected));
        assert_eq!(only_expected.verdict.value, VerdictValue::Nok);
        assert_eq!(only_expected.verdict.reason, "defects found: spatter");
        // a detected event alone is nok too
        let mut one = flat(64, 100.0);
        one[10] = 1.0;
        let detected = build("seam-7b", &input(&one, &[]));
        assert_eq!(detected.verdict.value, VerdictValue::Nok);
        assert_eq!(detected.verdict.reason, "defects found: incomplete");
    }

    #[test]
    fn hash_is_stable_across_runs_and_changes_with_the_data() {
        let trace = flat(64, 100.0);
        let a = build("seam-8", &input(&trace, &[]));
        let b = build("seam-8", &input(&trace, &[]));
        assert_eq!(a.record_hash, b.record_hash);
        // 16 lowercase hex digits
        assert_eq!(a.record_hash.len(), 16);
        assert!(
            a.record_hash
                .chars()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()),
            "hash {} must be 16 lowercase hex digits",
            a.record_hash
        );
        // a single changed depth value changes the hash
        let mut changed = trace.clone();
        changed[63] = 101.0;
        let c = build("seam-8", &input(&changed, &[]));
        assert_ne!(a.record_hash, c.record_hash);
        // the same change with a different seam id changes it too
        let d = build("seam-9", &input(&changed, &[]));
        assert_ne!(c.record_hash, d.record_hash);
        // ... and so does a changed verdict (expected window added)
        let e = build("seam-8", &input(&trace, &[(0.0, 0.01, "pore".to_string())]));
        assert_ne!(a.record_hash, e.record_hash);
    }

    #[test]
    fn hash_covers_the_record_but_not_itself() {
        let trace = flat(16, 100.0);
        let r = build("seam-10", &input(&trace, &[]));
        // recomputing from the *stored* document (hash field ignored) must
        // reproduce the stored hash: the record is self-verifying.
        let parsed: SeamReport = serde_json::from_str(&r.to_json()).expect("round trip");
        assert_eq!(record_hash(&parsed), r.record_hash);
        // the canonical form is compact and its keys sorted (spaces inside
        // string values, e.g. the verdict reason, are of course kept)
        let canonical = r.canonical_json();
        assert!(!canonical.contains('\n'));
        assert!(!canonical.contains(": ") && !canonical.contains(", "));
        assert!(canonical.starts_with("{\"ascan_rate_hz\":"));
        assert!(
            canonical.contains("\"verdict\":{\"reason\":\"seam is defect free\",\"value\":\"ok\"}")
        );
        assert!(!canonical.contains("record_hash"));
        // the hash is exactly FNV-1a over that text
        assert_eq!(
            r.record_hash,
            format!("{:016x}", fnv1a64(canonical.as_bytes()))
        );
    }

    #[test]
    fn fnv1a64_matches_the_reference_vectors() {
        // published FNV-1a 64 test vectors (offset basis, "a", "b", "foobar")
        assert_eq!(fnv1a64(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a64(b""), FNV_OFFSET_BASIS);
        assert_eq!(fnv1a64(b"a"), 0xaf63_dc4c_8601_ec8c);
        assert_eq!(fnv1a64(b"b"), 0xaf63_df4c_8601_f1a5);
        assert_eq!(fnv1a64(b"foobar"), 0x8594_4171_f739_67e8);
        assert_eq!(fnv1a64_hex(b"foobar"), "85944171f73967e8");
    }

    #[test]
    fn canonical_json_sorts_keys_and_drops_whitespace() {
        let v: serde_json::Value = serde_json::from_str(
            "{\"b\": {\"z\": 1, \"a\": [true, null, \"x y\"]}, \"a\": \"s, : \\\"\"}",
        )
        .unwrap();
        assert_eq!(
            canonical_json(&v),
            "{\"a\":\"s, : \\\"\",\"b\":{\"a\":[true,null,\"x y\"],\"z\":1}}"
        );
    }

    #[test]
    fn canonical_json_widens_f32_fields_as_documented() {
        // docs/seam-report.md promises the hashed text: 32-bit fields are
        // widened to 64 bit before serde_json prints them in shortest
        // round-trip form (616.1245f32 -> 616.12451171875).
        let trace = [0.1f32, 616.1245f32];
        let r = build("seam-15", &input(&trace, &[]));
        let canonical = r.canonical_json();
        assert!(
            canonical.contains("\"min\":0.10000000149011612"),
            "{canonical}"
        );
        assert!(canonical.contains("\"max\":616.12451171875"), "{canonical}");
        assert!(
            canonical.contains("\"ascan_rate_hz\":1000.0"),
            "{canonical}"
        );
        // the pretty document keeps the 32-bit spelling; both round-trip
        let json = r.to_json();
        assert!(json.contains("\"max\": 616.1245"), "{json}");
        let back: SeamReport = serde_json::from_str(&json).unwrap();
        assert_eq!(back, r);
        assert_eq!(record_hash(&back), r.record_hash);
    }

    #[test]
    fn json_round_trip_into_seam_report() {
        let mut trace = flat(80, 120.0);
        for d in &mut trace[20..26] {
            *d = 40.0;
        }
        let expected = vec![(0.02, 0.03, "incomplete".to_string())];
        let r = build("seam-11", &input(&trace, &expected));
        let json = r.to_json();
        // pretty document, hash included
        assert!(json.contains("\"record_hash\""));
        assert!(json.contains("\n  \""));
        let back: SeamReport = serde_json::from_str(&json).expect("valid json");
        assert_eq!(back, r);
        assert_eq!(back.verdict.value, VerdictValue::Nok);
        assert_eq!(back.n_ascans, 80);
        // the expected window and the detected one are both present
        assert_eq!(back.defects.len(), 2);
        assert!(back
            .defects
            .iter()
            .any(|d| d.expected && d.kind == "incomplete"));
        assert!(back
            .defects
            .iter()
            .any(|d| !d.expected && d.start_ms == 20.0 && d.end_ms == 26.0));
        // snake_case field names, as the schema promises
        for name in [
            "\"schema_version\"",
            "\"seam_id\"",
            "\"recipe\"",
            "\"started_unix_s\"",
            "\"ascan_rate_hz\"",
            "\"n_ascans\"",
            "\"duration_ms\"",
            "\"depth_um\"",
            "\"p05\"",
            "\"p95\"",
            "\"defects\"",
            "\"start_ms\"",
            "\"end_ms\"",
            "\"expected\"",
            "\"verdict\"",
            "\"value\"",
            "\"reason\"",
            "\"record_hash\"",
        ] {
            assert!(json.contains(name), "{name} missing from\n{json}");
        }
        assert!(json.contains("\"value\": \"nok\""));
        let back2: SeamReport = serde_json::from_str(&back.to_json()).unwrap();
        assert_eq!(back2, back);
        assert_eq!(record_hash(&back2), r.record_hash);
    }

    #[test]
    fn empty_and_degenerate_traces_do_not_panic() {
        let r = build("seam-12", &input(&[], &[]));
        assert_eq!(r.n_ascans, 0);
        assert_eq!(r.duration_ms, 0.0);
        assert_eq!(
            r.depth_um,
            DepthStats {
                min: 0.0,
                p05: 0.0,
                median: 0.0,
                mean: 0.0,
                p95: 0.0,
                max: 0.0
            }
        );
        assert_eq!(r.verdict.value, VerdictValue::Ok);
        assert!(r.record_hash.len() == 16);
        // a single scan has no predecessor: never a detected event
        let one = build("seam-12b", &input(&[0.0], &[]));
        assert!(one.defects.is_empty());
        // a non-positive rate yields zeros instead of inf/NaN
        let four = flat(4, 10.0);
        let mut bad = input(&four, &[]);
        bad.ascan_rate_hz = 0.0;
        let r0 = build("seam-13", &bad);
        assert_eq!(r0.duration_ms, 0.0);
        assert!(serde_json::to_string(&r0).is_ok());
        // non-finite depths read as 0 (no keyhole) and stay serializable
        let weird = [f32::NAN, 100.0, f32::INFINITY];
        let rw = build("seam-14", &input(&weird, &[]));
        assert_eq!(rw.depth_um.max, 100.0);
        assert_eq!(rw.depth_um.min, 0.0);
        assert!(serde_json::to_string(&rw).is_ok());
        assert!(serde_json::to_string(&rw)
            .unwrap()
            .contains("\"record_hash\""));
    }
}
