//! STATION DES — the production-station example as a **discrete-event model**.
//!
//! ```text
//! cargo run -q -p pipeline --example station_des
//! ```
//!
//! **Synthetic arrivals on a model of a station. Not calibrated. Not measured
//! factory data. No hardware validation. No predicted weld penetration.**
//! Nothing below was timed on a line, counted off a conveyor or measured with a
//! sensor: the jobs arrive out of a seeded generator, the stations are three
//! single-server queues whose every service time is a **labelled assumption**
//! (or, for the laser-on part of the weld, a scenario file's own duration), and
//! every KPI below is **that model's own arithmetic on its own event trace**.
//!
//! # What this example adds, and what it reuses
//!
//! `production_station` answers in *joints per hour*, and gets there by
//! dividing 3600 by a cycle time: `3600 / (weld s + handling s)`. That is the
//! **capacity** of a station that never waits, never breaks and never reworks —
//! a number with no queue in it. A station is not that: jobs arrive when they
//! arrive, they wait, a weld breaks mid-seam, a part comes back for rework, and
//! the station that limits the output is the *busiest* one and not necessarily
//! the slowest-looking one. So this file adds the **time axis** and nothing
//! else:
//!
//! ```text
//!   arrival (takt or Poisson, seeded)      weld station      inspect station      rework station
//!   ────────────────────────────────►  ┌───────────────┐  ┌───────────────┐  ┌───────────────┐
//!   infeed buffer: 8 jobs, FIFO,       │ clamp/index + │  │ post-weld OCT │  │ re-clamp +    │
//!   an arrival that finds it full      │ laser on      │  │ verification  │  │ re-weld, then │
//!   waits upstream (blocked, counted)  │ + unclamp     │  │ scan          │  │ back to the   │
//!                                      │ (in-process   │  │               │  │ inspection    │
//!                                      │  OCT rides on │  │               │  │               │
//!                                      │  the weld)    │  │               │  │               │
//!                                      └───────┬───────┘  └───────┬───────┘  └───────┬───────┘
//!                                              │                  │ pass ───────────────┼──► good part
//!                                              │                  ├─ rework ───────────►│
//!                                              │                  └─ scrap ────────────────────────► scrap
//!                                              └─ downtime: MTBF 1800 s, MTTR 240 s (both ASSUMPTIONS);
//!                                                 a weld interrupted by a failure is scrapped, not reworked
//! ```
//!
//! # The three things a reader must not take away
//!
//! 1. **The throughput is not a station's throughput.** It is `completed /
//!    makespan` (the span of one run) for one synthetic arrival stream against
//!    three service times that are assumptions (§1 of the printout). Change
//!    [`WELD_HANDLING_S`] and every number on this page moves; §6 and §7 of the
//!    printout show how much.
//! 2. **The scrap and the rework are draws, not verdicts.** `production_station`
//!    gets a verdict by running `pipeline::run_closed_loop` on a seam; this file
//!    draws one out of three probabilities ([`P_PASS_FIRST`], [`P_REWORK_FIRST`],
//!    [`P_SCRAP_FIRST`]) because a discrete-event model needs a rate and the
//!    loop's batch is a *stimulus set*, not a frequency-weighted product mix. The
//!    loop decides a seam; nobody has measured how often a line produces one.
//! 3. **No queue here was ever observed.** Queue high-water marks, mean waits
//!    and the bottleneck are properties of the assumptions in §1 of the
//!    printout. The model is useful for *how a station answers a change* — a
//!    takt, a buffer, an MTBF — and for nothing absolute.

use std::collections::{BinaryHeap, VecDeque};
use std::path::Path;
use std::time::Instant;

use pipeline::Scenario;

// ---------------------------------------------------------------------------
// The time assumptions (labelled: model, derived, or assumption)
// ---------------------------------------------------------------------------

/// Seconds per hour, spelled once so no KPI hides a unit conversion.
const SECONDS_PER_HOUR: f64 = 3600.0;

/// The four seams a job can carry, and the only thing this model reads out of
/// `config/scenarios`: the **laser-on time** of the weld (`duration_s`, which the
/// scenario file derives from `seam_mm / speed_mm_s`). A job takes them in
/// rotation, `job i -> SEAMS[i % 4]` — deterministic, no RNG, and **a rotating
/// stimulus set and not a product mix**: no source states how often a line sees
/// an air gap.
const SEAMS: [&str; 4] = ["spatter", "power-drift", "beam-offset", "gap"];

/// Mean time between two jobs reaching the station, in seconds: the **takt**.
///
/// **A LABELLED ASSUMPTION.** No paper in `docs/literature.md` and no entry of
/// `config/sources.json` states a takt for a battery-tab welding station, so
/// none is quoted. It is chosen *relative to the model's own weld cycle* —
/// [`WELD_HANDLING_S`] + the laser-on time is 1.52–1.55 s, so 1.8 s loads the
/// weld station to about 85 % — because a station loaded to 40 % has no queue
/// and this page exists to show a queue. [`TAKT_SENSITIVITY_S`] sweeps it.
const TAKT_S: f64 = 1.8;

/// The takt of the overloaded case: shorter than the weld cycle, so the arrival
/// rate is above the bottleneck's capacity and the infeed buffer fills.
const OVERLOAD_TAKT_S: f64 = 1.4;

/// Non-weld time of the **weld cycle**, in seconds: clamp, index, laser on/off,
/// unclamp.
///
/// **A LABELLED ASSUMPTION**, and the same value `production_station` uses, so
/// the two pages disagree about nothing. It owns the weld cycle: the laser is on
/// for 24–48 ms of it. Nothing here is measured factory data.
const WELD_HANDLING_S: f64 = 1.5;

/// Service time of the **inspection** station, in seconds: one post-weld OCT
/// verification scan of the seam.
///
/// **A LABELLED ASSUMPTION.** The product's OCT is *in-process* — it rides on
/// the weld and adds no time of its own, which is why the weld station's service
/// time does not grow by it. A separate verification scan is a statement about a
/// station layout, not about the sensor, and no source in this repo times one.
const INSPECT_S: f64 = 0.8;

/// Service time of the **rework** station, in seconds: re-clamp, re-weld,
/// re-inspect — one visit, then the joint goes back to the inspection queue.
///
/// **A LABELLED ASSUMPTION**, and the coarsest one on this page: the repo has no
/// re-weld-over-a-weld physics, so "rework" is one service time and not a seam.
const REWORK_S: f64 = 2.5;

/// Jobs the **infeed buffer** holds, in FIFO order. An arrival that finds it full
/// is not lost: it waits upstream (a conveyor, a rack), is counted as a blocked
/// arrival, and enters the buffer in its turn when a slot frees.
///
/// **A LABELLED ASSUMPTION.** The inspection and rework queues are unbounded —
/// a part stays on its station — and the page says so wherever it prints them.
const INFEED_CAP: usize = 8;

/// Mean calendar time between two failures of the **weld station**, in seconds.
///
/// **A LABELLED ASSUMPTION**: 1800 s = one failure per half hour. No source in
/// `docs/literature.md` or `config/sources.json` states an MTBF for a welding
/// station. [`DOWNTIME_SENSITIVITY_S`] sweeps it, including "never fails".
const WELD_MTBF_S: f64 = 1800.0;

/// Mean time to repair the weld station, in seconds.
///
/// **A LABELLED ASSUMPTION**, and the most expensive one on this page: at
/// [`WELD_MTBF_S`] = 1800 s it costs 12 % of the station's availability, which
/// is 12 % of its output and, while it lasts, a queue.
const WELD_MTTR_S: f64 = 240.0;

/// Fraction of first inspections that pass the joint.
///
/// **A LABELLED ASSUMPTION, and a draw and not a verdict.** `production_station`
/// runs `pipeline::run_closed_loop` for a verdict; this model needs a *rate*,
/// and the loop's batch is a stimulus set with no frequencies attached, so none
/// of its yields can be used as one. 0.90 is a choice.
const P_PASS_FIRST: f64 = 0.90;

/// Fraction of first inspections that send the joint to **rework**.
///
/// **A LABELLED ASSUMPTION.** With [`P_PASS_FIRST`] it leaves
/// `1 - 0.90 - 0.06 = 0.04` for the non-reworkable scrap ([`P_SCRAP_FIRST`],
/// derived, not a third choice).
const P_REWORK_FIRST: f64 = 0.06;
/// Four inspection splits used by the §4b sensitivity block. Each keeps
/// pass + rework <= 1; scrap is the remainder.
const INSPECTION_SENSITIVITY: [(f64, f64); 5] = [
    (0.70, 0.20),
    // The 0.87 row is the published OCT + photodiode classifier accuracy
    // (10.2351/7.0000803); it is a decision bound, not a station yield.
    (0.87, 0.06),
    (0.90, 0.06),
    // The 0.96 row is the published SWIR/audio gas-tightness accuracy
    // (10.1016/j.optlastec.2025.113441); again a classifier accuracy, not a yield.
    (0.96, 0.03),
    (0.99, 0.005),
];

/// Fraction of first inspections that **scrap** the joint outright: a defect the
/// model has no rework for. Derived, so the three outcomes always sum to 1.
const P_SCRAP_FIRST: f64 = 1.0 - P_PASS_FIRST - P_REWORK_FIRST;

/// Fraction of re-inspections after a rework that pass the joint.
///
/// **A LABELLED ASSUMPTION.** Nothing was reworked here; this is the parameter
/// that decides how much of the rework load comes back as good parts.
const REWORK_PASS: f64 = 0.70;

/// Rework visits a joint may have before it is scrapped.
///
/// **A LABELLED ASSUMPTION**: after two re-welds the joint is scrapped rather
/// than reworked a third time.
const MAX_REWORK: usize = 2;

/// Seed of the synthetic arrival stream and of every inspection draw: **one
/// number, so every case on this page replays bit for bit** — the checks the run
/// makes on itself assert it.
/// Change it and you get a different line, not a different model.
const SEED: u64 = 0x5EED_2026;

/// Simulated time each case runs before arrivals stop, in seconds: one 4-hour
/// shift. The model then drains, and the throughput is measured over the
/// **makespan** (last exit), so it carries the ramp-up and the drain. The
/// horizon sensitivity in §8 shows how much.
const HORIZON_S: f64 = 4.0 * SECONDS_PER_HOUR;

/// The takts §7 sweeps, in seconds: [`OVERLOAD_TAKT_S`] (above capacity),
/// [`TAKT_S`] (this page's case) and two that unload the weld station.
const TAKT_SENSITIVITY_S: [f64; 4] = [OVERLOAD_TAKT_S, TAKT_S, 2.4, 3.0];

/// The MTBFs §6 sweeps, in seconds: `None` = no downtime injection, then three
/// failure rates. [`WELD_MTTR_S`] is held fixed so only the rate moves.
const DOWNTIME_SENSITIVITY_S: [Option<f64>; 4] =
    [None, Some(3600.0), Some(WELD_MTBF_S), Some(600.0)];

/// The horizons §8 sweeps, in seconds.
const HORIZON_SENSITIVITY_S: [f64; 3] = [3600.0, HORIZON_S, 4.0 * HORIZON_S];

/// The state of everything below, printed once at the top of the run and again
/// at the bottom: what this page is, and the four things it is not.
const STATE: &str = "synthetic arrivals on a model of a station — not calibrated, not measured \
                     factory data, no hardware validation, no predicted weld penetration";

fn repo_root() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

// ---------------------------------------------------------------------------
// The random source (no dependency: a splitmix64 generator, seeded once)
// ---------------------------------------------------------------------------

/// The model's only source of randomness: SplitMix64, seeded once.
///
/// **No `rand` crate**: a discrete-event model needs three draws (a unit, an
/// exponential, a Bernoulli) and a 64-bit mixer gives them reproducibly, which
/// is the property this page wants — a replay that does not reproduce is not a
/// replay. Not a cryptographic generator and not presented as one.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Rng {
    state: u64,
}

impl Rng {
    fn new(seed: u64) -> Rng {
        Rng { state: seed }
    }

    /// The next 64 bits of the stream (SplitMix64's output function).
    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniform in `[0, 1)`, with 53 bits of resolution.
    fn unit(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }

    /// Exponential with mean `mean_s` — the inter-arrival time of a Poisson
    /// process, and the time to the next failure / repair.
    fn exp(&mut self, mean_s: f64) -> f64 {
        // `1 - unit()` lies in (0, 1], so the logarithm never sees a zero.
        // `MIN_POSITIVE` and not `0.0`: a zero inter-arrival time would put two
        // events on the same instant forever, and no run may fail to terminate.
        (-mean_s * (1.0 - self.unit()).ln()).max(f64::MIN_POSITIVE)
    }
}

// ---------------------------------------------------------------------------
// The event list (no dependency: a binary heap with a sequence tie-break)
// ---------------------------------------------------------------------------

/// Every event kind, in the order the page lists them.
const EVENT_KINDS: [Kind; 6] = [
    Kind::Arrival,
    Kind::WeldDone,
    Kind::InspectDone,
    Kind::ReworkDone,
    Kind::WeldFailed,
    Kind::WeldRepaired,
];

/// A job id for an event that belongs to a station and not to a job.
const NO_JOB: usize = usize::MAX;

/// What the clock says when it wakes the model. Six kinds, and nothing else ever
/// happens on this page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// A job reaches the infeed buffer.
    Arrival,
    /// The weld station finished a job (clamp to unclamp).
    WeldDone,
    /// The inspection station finished a scan: pass, rework or scrap.
    InspectDone,
    /// The rework station finished a re-weld: the joint goes back to inspection.
    ReworkDone,
    /// The weld station failed; a job in service is scrapped.
    WeldFailed,
    /// The weld station is repaired and takes the next job.
    WeldRepaired,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Arrival => "arrival",
            Kind::WeldDone => "weld done",
            Kind::InspectDone => "inspect done",
            Kind::ReworkDone => "rework done",
            Kind::WeldFailed => "weld failed",
            Kind::WeldRepaired => "weld repaired",
        }
    }
}

/// One event: when, what and which job.
#[derive(Clone, Copy, Debug)]
struct Event {
    t: f64,
    /// Insertion order: two events at the same instant fire in the order the
    /// model scheduled them, which is what makes a replay bit for bit instead of
    /// merely statistically similar.
    seq: u64,
    kind: Kind,
    job: usize,
}

impl PartialEq for Event {
    fn eq(&self, other: &Self) -> bool {
        self.t == other.t && self.seq == other.seq
    }
}

impl Eq for Event {}

impl PartialOrd for Event {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Event {
    /// **Reversed** on purpose: `BinaryHeap` is a max-heap and this model needs
    /// the earliest event next.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.t
            .partial_cmp(&other.t)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| self.seq.cmp(&other.seq))
            .reverse()
    }
}

/// The future: every event the model has scheduled and not yet processed, soonest
/// first.
#[derive(Debug, Default)]
struct EventQueue {
    heap: BinaryHeap<Event>,
    seq: u64,
}

impl EventQueue {
    fn new() -> EventQueue {
        EventQueue {
            heap: BinaryHeap::new(),
            seq: 0,
        }
    }

    /// Schedule `kind` for `job` at `t`.
    fn push(&mut self, t: f64, kind: Kind, job: usize) {
        let seq = self.seq;
        self.seq += 1;
        self.heap.push(Event { t, seq, kind, job });
    }

    /// The earliest scheduled event, or `None` when the model has nothing left to
    /// do — which is how a run ends.
    fn pop(&mut self) -> Option<Event> {
        self.heap.pop()
    }
}

// ---------------------------------------------------------------------------
// The three stations, the jobs and the buffers
// ---------------------------------------------------------------------------

/// The three single-server stages of the station, in the order a job meets them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    /// Clamp, index, laser on (in-process OCT rides on it), unclamp.
    Weld,
    /// Post-weld OCT verification scan.
    Inspect,
    /// Re-clamp, re-weld, re-inspect; then back to [`Stage::Inspect`].
    Rework,
}

const STAGES: [Stage; 3] = [Stage::Weld, Stage::Inspect, Stage::Rework];

impl Stage {
    fn name(self) -> &'static str {
        match self {
            Stage::Weld => "weld",
            Stage::Inspect => "inspect",
            Stage::Rework => "rework",
        }
    }

    /// The event that ends a job's service at this stage.
    fn done(self) -> Kind {
        match self {
            Stage::Weld => Kind::WeldDone,
            Stage::Inspect => Kind::InspectDone,
            Stage::Rework => Kind::ReworkDone,
        }
    }
}

/// One seam as this model needs it: a name to print and a laser-on time.
#[derive(Clone, Debug, PartialEq)]
struct Seam {
    name: String,
    joint: String,
    /// Seconds the laser is on the seam (`scenario.duration_s`).
    laser_on_s: f64,
}

/// Read the four seams' laser-on times off `config/scenarios`: **the only number
/// on this page that is not an assumption**, and it is a model's own duration,
/// not a measured weld.
fn load_seams(root: &Path) -> Vec<Seam> {
    SEAMS
        .iter()
        .map(|name| {
            let s = Scenario::load(name, root);
            Seam {
                name: s.name.clone(),
                joint: s.joint.clone(),
                laser_on_s: s.duration_s,
            }
        })
        .collect()
}

/// How a joint left the station.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Outcome {
    /// Still in the model (only ever seen mid-run).
    #[default]
    InFlight,
    /// Passed an inspection and left as a good part.
    Good,
    /// Left as scrap, with a reason.
    Scrap,
}

/// Why a joint was scrapped. Three reasons, and every scrap names one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reason {
    /// The first inspection found a defect the model has no rework for.
    NonReworkable,
    /// The joint used up [`MAX_REWORK`] visits and still did not pass.
    ReworkExhausted,
    /// The weld station failed while the joint was under the laser: an
    /// interrupted weld is **scrapped and not reworked**, because this repo has
    /// no re-weld-over-a-partial-weld physics to rework it with.
    Interrupted,
}

impl Reason {
    fn name(self) -> &'static str {
        match self {
            Reason::NonReworkable => "inspection: non-reworkable",
            Reason::ReworkExhausted => "rework exhausted",
            Reason::Interrupted => "weld interrupted by downtime",
        }
    }

    /// Every reason, in the order the report prints them.
    const ALL: [Reason; 3] = [
        Reason::NonReworkable,
        Reason::ReworkExhausted,
        Reason::Interrupted,
    ];
}

/// One joint: when it arrived, when each stage took it, and how it left.
#[derive(Clone, Debug)]
struct Job {
    /// Index into the model's seams.
    seam: usize,
    arrival_t: f64,
    /// When the job entered each stage's queue ([Stage] as index).
    enqueued_t: [f64; 3],
    /// When each stage took the job into service.
    started_t: [Option<f64>; 3],
    /// Seconds spent waiting **outside** the infeed buffer, because the buffer
    /// was full: the blocked time a finite buffer costs.
    blocked_s: f64,
    reworks: usize,
    inspections: usize,
    outcome: Outcome,
    reason: Option<Reason>,
    exit_t: Option<f64>,
}

impl Job {
    fn new(seam: usize, arrival_t: f64) -> Job {
        Job {
            seam,
            arrival_t,
            enqueued_t: [arrival_t; 3],
            started_t: [None; 3],
            blocked_s: 0.0,
            reworks: 0,
            inspections: 0,
            outcome: Outcome::InFlight,
            reason: None,
            exit_t: None,
        }
    }

    /// Seconds from arrival to exit, `0.0` for a job that has not left.
    fn cycle_s(&self) -> f64 {
        self.exit_t.map_or(0.0, |t| t - self.arrival_t)
    }
}

/// One single-server stage: a FIFO queue, the job in service, and the
/// time-integrals the KPIs are made of.
#[derive(Clone, Debug)]
struct Station {
    stage: Stage,
    /// Jobs waiting, oldest first.
    queue: VecDeque<usize>,
    /// The job in service, if any.
    in_service: Option<usize>,
    /// When the station comes back up, if it is down.
    down_until: Option<f64>,
    served: usize,
    /// Seconds with a job in service (`Σ service times`).
    busy_s: f64,
    /// `∫ queue length dt` over the run — the time-average queue length's
    /// numerator, and by Little's law exactly `Σ waiting time` once every job
    /// has left the queue.
    queue_area: f64,
    /// `Σ waiting time` of the jobs this station took.
    wait_s: f64,
    /// High-water mark of the queue: the most jobs that ever waited at once.
    queue_hwm: usize,
    /// Seconds spent down (only the weld station is ever down).
    down_s: f64,
}

impl Station {
    fn new(stage: Stage) -> Station {
        Station {
            stage,
            queue: VecDeque::new(),
            in_service: None,
            down_until: None,
            served: 0,
            busy_s: 0.0,
            queue_area: 0.0,
            wait_s: 0.0,
            queue_hwm: 0,
            down_s: 0.0,
        }
    }

    fn is_down(&self) -> bool {
        self.down_until.is_some()
    }
}

// ---------------------------------------------------------------------------
// The arrival process and the case a run is configured with
// ---------------------------------------------------------------------------

/// How jobs reach the station. Two processes, one mean rate.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Arrivals {
    /// Every `interval_s`, to the microsecond: the line's design point, and the
    /// case with **no randomness in the arrival stream at all**.
    Takt { interval_s: f64 },
    /// Exponential inter-arrival times with mean `mean_interval_s` — a Poisson
    /// process, drawn from the seeded [`Rng`].
    Poisson { mean_interval_s: f64 },
}

impl Arrivals {
    fn name(self) -> &'static str {
        match self {
            Arrivals::Takt { .. } => "takt (deterministic)",
            Arrivals::Poisson { .. } => "Poisson (seeded)",
        }
    }

    fn mean_interval_s(self) -> f64 {
        match self {
            Arrivals::Takt { interval_s }
            | Arrivals::Poisson {
                mean_interval_s: interval_s,
            } => interval_s,
        }
    }
}

/// One case: an arrival process, a horizon, a downtime policy and a seed.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Config {
    name: &'static str,
    horizon_s: f64,
    arrivals: Arrivals,
    /// Mean time between weld-station failures, or `None` for a station that
    /// never fails — the "no downtime injection" case.
    mtbf_s: Option<f64>,
    mttr_s: f64,
    seed: u64,
    pass_first: f64,
    rework_first: f64,
    rework_pass: f64,
}

impl Config {
    /// The four cases the page reports, in the order it prints them.
    fn cases() -> Vec<Config> {
        vec![
            Config {
                name: "takt",
                horizon_s: HORIZON_S,
                arrivals: Arrivals::Takt { interval_s: TAKT_S },
                mtbf_s: None,
                mttr_s: WELD_MTTR_S,
                seed: SEED,
                pass_first: P_PASS_FIRST,
                rework_first: P_REWORK_FIRST,
                rework_pass: REWORK_PASS,
            },
            Config {
                name: "seeded",
                horizon_s: HORIZON_S,
                arrivals: Arrivals::Poisson {
                    mean_interval_s: TAKT_S,
                },
                mtbf_s: None,
                mttr_s: WELD_MTTR_S,
                seed: SEED,
                pass_first: P_PASS_FIRST,
                rework_first: P_REWORK_FIRST,
                rework_pass: REWORK_PASS,
            },
            Config {
                name: "overload",
                horizon_s: HORIZON_S,
                arrivals: Arrivals::Takt {
                    interval_s: OVERLOAD_TAKT_S,
                },
                mtbf_s: None,
                mttr_s: WELD_MTTR_S,
                seed: SEED,
                pass_first: P_PASS_FIRST,
                rework_first: P_REWORK_FIRST,
                rework_pass: REWORK_PASS,
            },
            Config {
                name: "downtime",
                horizon_s: HORIZON_S,
                arrivals: Arrivals::Poisson {
                    mean_interval_s: TAKT_S,
                },
                mtbf_s: Some(WELD_MTBF_S),
                mttr_s: WELD_MTTR_S,
                seed: SEED,
                pass_first: P_PASS_FIRST,
                rework_first: P_REWORK_FIRST,
                rework_pass: REWORK_PASS,
            },
        ]
    }

    /// The same case with a different takt (§7).
    fn with_arrivals(&self, arrivals: Arrivals) -> Config {
        Config { arrivals, ..*self }
    }

    /// The same case with a different MTBF (§6).
    fn with_mtbf(&self, mtbf_s: Option<f64>) -> Config {
        Config { mtbf_s, ..*self }
    }

    /// The same case with a different horizon (§8).
    fn with_horizon(&self, horizon_s: f64) -> Config {
        Config { horizon_s, ..*self }
    }

    /// The same case with a different first-inspection split. Scrap is the
    /// remainder; the call refuses a split that would make it negative.
    fn with_inspection(&self, pass_first: f64, rework_first: f64) -> Config {
        assert!(pass_first >= 0.0 && rework_first >= 0.0);
        assert!(
            pass_first + rework_first <= 1.0,
            "pass + rework must be <= 1"
        );
        Config {
            pass_first,
            rework_first,
            ..*self
        }
    }

    fn downtime(&self) -> &'static str {
        match self.mtbf_s {
            None => "none injected",
            Some(mtbf) if (mtbf - WELD_MTBF_S).abs() < 1e-9 => "MTBF 1800 s",
            Some(mtbf) if (mtbf - 600.0).abs() < 1e-9 => "MTBF 600 s",
            Some(mtbf) if (mtbf - 3600.0).abs() < 1e-9 => "MTBF 3600 s",
            Some(_) => "MTBF (see table)",
        }
    }
}

// ---------------------------------------------------------------------------
// The model
// ---------------------------------------------------------------------------

/// The state of one run: the clock, the future, the three stations, the jobs and
/// the one random source they all share.
struct Model {
    cfg: Config,
    seams: Vec<Seam>,
    now: f64,
    events: EventQueue,
    stations: [Station; 3],
    /// Arrivals that found the infeed buffer full: FIFO, upstream of the buffer.
    held: VecDeque<usize>,
    held_hwm: usize,
    buffer_full: usize,
    jobs: Vec<Job>,
    rng: Rng,
    failures: usize,
    /// Jobs scrapped because the weld station failed under them.
    interrupted: usize,
    /// Done-events that fired for a service a failure had already aborted. They
    /// must do nothing, and they must be exactly one per interrupted weld.
    voided: usize,
    /// A running hash of the event trace: two runs with the same seed must agree
    /// on it bit for bit, which is the replay check the run makes on itself.
    digest: u64,
    events_processed: usize,
}

impl Model {
    fn new(cfg: Config, seams: &[Seam]) -> Model {
        let mut m = Model {
            cfg,
            seams: seams.to_vec(),
            now: 0.0,
            events: EventQueue::new(),
            stations: std::array::from_fn(|i| Station::new(STAGES[i])),
            held: VecDeque::new(),
            held_hwm: 0,
            buffer_full: 0,
            jobs: Vec::new(),
            rng: Rng::new(cfg.seed),
            failures: 0,
            interrupted: 0,
            voided: 0,
            digest: cfg.seed,
            events_processed: 0,
        };
        // The first arrival, and — if the case injects downtime — the first
        // failure. Both clocks stop at the horizon, so every run terminates.
        let first = match cfg.arrivals {
            Arrivals::Takt { .. } => 0.0,
            Arrivals::Poisson { mean_interval_s } => m.rng.exp(mean_interval_s),
        };
        m.schedule_arrival(first);
        if let Some(mtbf) = cfg.mtbf_s {
            let t = m.rng.exp(mtbf);
            m.events.push(t, Kind::WeldFailed, NO_JOB);
        }
        m
    }

    // -- the clock ---------------------------------------------------------

    /// Advance the clock to `t`, integrating every queue length and busy flag
    /// over the interval. The integrals are **exact**: the state is piecewise
    /// constant between two events, and `advance_to` is called before each one.
    fn advance_to(&mut self, t: f64) {
        let dt = t - self.now;
        for st in &mut self.stations {
            if dt <= 0.0 {
                break;
            }
            let waiting = st.queue.len() as f64;
            st.queue_area += waiting * dt;
            if st.in_service.is_some() {
                st.busy_s += dt;
            }
            if st.down_until.is_some() {
                st.down_s += dt;
            }
        }
        // The high-water mark is sampled here, at every event boundary (a
        // simultaneous event included, so no peak is skipped), and never inside
        // `enqueue`: a job that is taken into service the instant it arrives
        // never *waits*, and a mark taken inside the arrival handler would count
        // it as if it had.
        for st in &mut self.stations {
            st.queue_hwm = st.queue_hwm.max(st.queue.len());
        }
        self.now = t;
    }

    fn schedule_arrival(&mut self, t: f64) {
        if t >= self.cfg.horizon_s {
            return; // the shift is over: no more jobs reach the station
        }
        let id = self.jobs.len();
        let seam = id % self.seams.len().max(1);
        self.jobs.push(Job::new(seam, t));
        self.events.push(t, Kind::Arrival, id);
    }

    /// The service time of one job at one stage. **Every second of it is either
    /// a labelled assumption or a scenario file's own duration.**
    fn service_s(&self, stage: Stage, job: usize) -> f64 {
        match stage {
            Stage::Weld => WELD_HANDLING_S + self.seams[self.jobs[job].seam].laser_on_s,
            Stage::Inspect => INSPECT_S,
            Stage::Rework => REWORK_S,
        }
    }

    // -- the queue and buffer mechanics ------------------------------------

    fn enqueue(&mut self, stage: Stage, job: usize) {
        let idx = stage as usize;
        self.jobs[job].enqueued_t[idx] = self.now;
        self.stations[idx].queue.push_back(job);
    }

    /// Take the next job into service if the stage is free and up. Called after
    /// every state change that could free a stage or feed one.
    fn try_start(&mut self, stage: Stage) {
        let idx = stage as usize;
        if self.stations[idx].in_service.is_some() || self.stations[idx].is_down() {
            return;
        }
        let Some(job) = self.stations[idx].queue.pop_front() else {
            return;
        };
        let waited = self.now - self.jobs[job].enqueued_t[idx];
        let dur = self.service_s(stage, job);
        self.jobs[job].started_t[idx] = Some(self.now);
        let st = &mut self.stations[idx];
        st.in_service = Some(job);
        st.served += 1;
        st.wait_s += waited;
        self.events.push(self.now + dur, stage.done(), job);
    }

    /// A slot freed in the infeed buffer: admit the arrival that has waited
    /// longest outside it.
    fn admit_held(&mut self) {
        if let Some(job) = self.held.pop_front() {
            self.jobs[job].blocked_s += self.now - self.jobs[job].arrival_t;
            self.enqueue(Stage::Weld, job);
        }
    }

    /// Whether a done-event is still live. **A failure can abort a weld and leave
    /// its done-event in the future**: nothing can be removed from the event
    /// list, so that event must do nothing when it fires. One void event per
    /// interrupted weld, and the checks the run makes on itself count it.
    fn live(&self, stage: Stage, job: usize) -> bool {
        self.stations[stage as usize].in_service == Some(job)
    }

    // -- the six events ----------------------------------------------------

    fn on_arrival(&mut self, job: usize) {
        if self.stations[Stage::Weld as usize].queue.len() < INFEED_CAP {
            self.enqueue(Stage::Weld, job);
        } else {
            // The buffer is full: the job is held upstream, in arrival order,
            // and counted. It is **not** lost and it is **not** served out of
            // turn.
            self.held.push_back(job);
            self.held_hwm = self.held_hwm.max(self.held.len());
            self.buffer_full += 1;
        }
        self.try_start(Stage::Weld);
        let next = self.now
            + match self.cfg.arrivals {
                Arrivals::Takt { interval_s } => interval_s,
                Arrivals::Poisson { mean_interval_s } => self.rng.exp(mean_interval_s),
            };
        self.schedule_arrival(next);
    }

    fn on_weld_done(&mut self, job: usize) {
        if !self.live(Stage::Weld, job) {
            self.voided += 1;
            return;
        }
        self.stations[Stage::Weld as usize].in_service = None;
        self.enqueue(Stage::Inspect, job);
        // The buffer's head is older than anything held outside it, so it goes
        // first; only then does a held arrival take the slot it frees. That
        // order is what keeps the buffer at or below its capacity.
        self.try_start(Stage::Weld);
        self.admit_held();
        self.try_start(Stage::Weld);
        self.try_start(Stage::Inspect);
    }

    fn on_inspect_done(&mut self, job: usize) {
        if !self.live(Stage::Inspect, job) {
            self.voided += 1;
            return;
        }
        self.stations[Stage::Inspect as usize].in_service = None;
        self.jobs[job].inspections += 1;
        match self.verdict(job) {
            Outcome::Good => self.exit(job, Outcome::Good, None),
            Outcome::Scrap => {}
            Outcome::InFlight => {
                // "InFlight" is the verdict's way of saying *rework*: the joint
                // stays in the model and goes round again.
                self.jobs[job].reworks += 1;
                self.enqueue(Stage::Rework, job);
            }
        }
        self.try_start(Stage::Rework);
        self.try_start(Stage::Inspect);
    }

    /// The inspection's verdict, drawn from the model's three probabilities.
    /// **A draw and not a verdict** — see [`P_PASS_FIRST`].
    fn verdict(&mut self, job: usize) -> Outcome {
        let first = self.jobs[job].reworks == 0;
        let u = self.rng.unit();
        if first {
            if u < self.cfg.pass_first {
                Outcome::Good
            } else if u < self.cfg.pass_first + self.cfg.rework_first {
                Outcome::InFlight
            } else {
                self.exit(job, Outcome::Scrap, Some(Reason::NonReworkable));
                Outcome::Scrap
            }
        } else if u < self.cfg.rework_pass {
            Outcome::Good
        } else if self.jobs[job].reworks < MAX_REWORK {
            Outcome::InFlight
        } else {
            self.exit(job, Outcome::Scrap, Some(Reason::ReworkExhausted));
            Outcome::Scrap
        }
    }

    fn on_rework_done(&mut self, job: usize) {
        if !self.live(Stage::Rework, job) {
            self.voided += 1;
            return;
        }
        self.stations[Stage::Rework as usize].in_service = None;
        // A reworked joint is re-inspected before anything is claimed about it.
        self.enqueue(Stage::Inspect, job);
        self.try_start(Stage::Rework);
        self.try_start(Stage::Inspect);
    }

    fn on_weld_failed(&mut self) {
        let mttr = self.rng.exp(self.cfg.mttr_s);
        self.failures += 1;
        let st = &mut self.stations[Stage::Weld as usize];
        st.down_until = Some(self.now + mttr);
        if let Some(job) = st.in_service.take() {
            // An interrupted weld is not a weld: scrapped, never reworked.
            self.interrupted += 1;
            self.exit(job, Outcome::Scrap, Some(Reason::Interrupted));
        }
        self.events
            .push(self.now + mttr, Kind::WeldRepaired, NO_JOB);
    }

    fn on_weld_repaired(&mut self) {
        self.stations[Stage::Weld as usize].down_until = None;
        // The failure clock stops with the arrival clock, so the run ends.
        if let Some(mtbf) = self.cfg.mtbf_s {
            if self.now < self.cfg.horizon_s {
                let t = self.rng.exp(mtbf);
                self.events.push(self.now + t, Kind::WeldFailed, NO_JOB);
            }
        }
        self.try_start(Stage::Weld);
        self.admit_held();
        self.try_start(Stage::Weld);
    }

    fn exit(&mut self, job: usize, outcome: Outcome, reason: Option<Reason>) {
        self.jobs[job].outcome = outcome;
        self.jobs[job].reason = reason;
        self.jobs[job].exit_t = Some(self.now);
    }

    // -- the loop and the report -------------------------------------------

    /// Whether anything is still inside the model: a job waiting, in service or
    /// held outside the buffer.
    fn anything_in_flight(&self) -> bool {
        !self.held.is_empty()
            || self
                .stations
                .iter()
                .any(|s| !s.queue.is_empty() || s.in_service.is_some())
    }

    /// Run the case to the end of its event list and add up what happened.
    ///
    /// The run stops at the **last exit**: once the arrival clock has stopped and
    /// nothing is in flight, the only events left are repairs, and a trailing
    /// repair would dilute every rate on this page without a job in it. So the
    /// span of a run (`makespan_s`) is the same instant as its last exit, which
    /// the bottleneck bound and Little's law both rely on.
    fn run(mut self) -> Report {
        while let Some(ev) = self.events.pop() {
            self.advance_to(ev.t);
            self.digest = self.digest.rotate_left(11)
                ^ ev.t.to_bits()
                ^ ((ev.job as u64) << 8)
                ^ (ev.kind as u64);
            self.events_processed += 1;
            match ev.kind {
                Kind::Arrival => self.on_arrival(ev.job),
                Kind::WeldDone => self.on_weld_done(ev.job),
                Kind::InspectDone => self.on_inspect_done(ev.job),
                Kind::ReworkDone => self.on_rework_done(ev.job),
                Kind::WeldFailed => self.on_weld_failed(),
                Kind::WeldRepaired => self.on_weld_repaired(),
            }
            if self.now >= self.cfg.horizon_s && !self.anything_in_flight() {
                break; // the shift is over and the station is empty
            }
        }
        self.finish()
    }

    /// The report of a finished run: the event trace added up into KPIs.
    fn finish(self) -> Report {
        // A slot that freed after the last job left would strand a held arrival;
        // it cannot happen (a held job enters the buffer before the weld station
        // goes idle), and the check below says so rather than assuming it.
        let last_exit_s = self
            .jobs
            .iter()
            .filter_map(|j| j.exit_t)
            .fold(0.0_f64, f64::max);
        let makespan_s = self.now;
        let stranded = self.held.len()
            + self
                .stations
                .iter()
                .map(|s| s.queue.len() + usize::from(s.in_service.is_some()))
                .sum::<usize>();
        let mut r = Report {
            cfg: self.cfg,
            arrivals: self.jobs.len(),
            completed: 0,
            good: 0,
            good_first_pass: 0,
            scrap: 0,
            scrap_by_reason: Reason::ALL.iter().map(|r| (*r, 0usize)).collect(),
            rework_jobs: 0,
            rework_visits: 0,
            interrupted: self.interrupted,
            voided: self.voided,
            mean_cycle_s: 0.0,
            max_cycle_s: 0.0,
            mean_blocked_s: 0.0,
            makespan_s,
            last_exit_s,
            held_hwm: self.held_hwm,
            buffer_full: self.buffer_full,
            failures: self.failures,
            down_s: self.stations[Stage::Weld as usize].down_s,
            stranded,
            digest: self.digest,
            events_processed: self.events_processed,
            stations: self.stations.iter().map(|s| s.kpi(makespan_s)).collect(),
        };
        for j in &self.jobs {
            if j.exit_t.is_none() {
                continue;
            }
            r.completed += 1;
            match j.outcome {
                Outcome::Good => {
                    r.good += 1;
                    if j.reworks == 0 {
                        r.good_first_pass += 1;
                    }
                }
                Outcome::Scrap => {
                    r.scrap += 1;
                    if let Some(reason) = j.reason {
                        if let Some(slot) = r.scrap_by_reason.iter_mut().find(|(k, _)| *k == reason)
                        {
                            slot.1 += 1;
                        }
                    }
                }
                Outcome::InFlight => {}
            }
            if j.reworks > 0 {
                r.rework_jobs += 1;
                r.rework_visits += j.reworks;
            }
            r.mean_cycle_s += j.cycle_s();
            r.max_cycle_s = r.max_cycle_s.max(j.cycle_s());
            r.mean_blocked_s += j.blocked_s;
        }
        if r.completed > 0 {
            r.mean_cycle_s /= r.completed as f64;
            r.mean_blocked_s /= r.completed as f64;
        }
        // The digest covers the trace *and* its consequences, so two runs that
        // schedule the same events and land on different KPIs still differ.
        r.digest ^= self
            .jobs
            .iter()
            .map(|j| j.exit_t.map_or(0u64, f64::to_bits))
            .fold(0u64, |a, b| (a.rotate_left(3)) ^ b);
        r
    }
}

impl Station {
    /// One station's KPIs, read off its own counters.
    fn kpi(&self, makespan_s: f64) -> StationKpi {
        let mean_service_s = per(self.busy_s, self.served);
        StationKpi {
            stage: self.stage,
            served: self.served,
            busy_s: self.busy_s,
            utilisation: frac_f(self.busy_s, makespan_s),
            queue_hwm: self.queue_hwm,
            queue_mean: frac_f(self.queue_area, makespan_s),
            wait_mean_s: per(self.wait_s, self.served),
            down_s: self.down_s,
            mean_service_s,
            capacity_per_h: per_hour(1.0, mean_service_s),
        }
    }
}

// ---------------------------------------------------------------------------
// The report and its KPIs
// ---------------------------------------------------------------------------

/// One station's KPIs.
#[derive(Clone, Debug, PartialEq)]
struct StationKpi {
    stage: Stage,
    served: usize,
    busy_s: f64,
    /// Busy time over makespan: the fraction of the run the station had a job in
    /// service. **The bottleneck is the largest of the three.**
    utilisation: f64,
    queue_hwm: usize,
    /// Time-average queue length `∫ queue dt / makespan`.
    queue_mean: f64,
    /// Mean time a job spent waiting at this station.
    wait_mean_s: f64,
    down_s: f64,
    mean_service_s: f64,
    /// `3600 / mean service time`: the station's **nameplate** capacity, before
    /// availability and before any queue.
    capacity_per_h: f64,
}

/// Everything one case produced.
#[derive(Clone, Debug)]
struct Report {
    cfg: Config,
    arrivals: usize,
    /// Jobs that left the model: `good + scrap`.
    completed: usize,
    good: usize,
    /// Good parts that needed no rework.
    good_first_pass: usize,
    scrap: usize,
    scrap_by_reason: Vec<(Reason, usize)>,
    /// Jobs that went to rework at least once.
    rework_jobs: usize,
    /// Rework-station visits: a joint can go more than once.
    rework_visits: usize,
    interrupted: usize,
    /// Done-events that fired after a failure had aborted their service.
    voided: usize,
    mean_cycle_s: f64,
    max_cycle_s: f64,
    /// Mean seconds a completed job spent waiting **outside** the infeed buffer.
    mean_blocked_s: f64,
    /// The span every rate on this page is measured over: the clock at the end
    /// of the run, which the loop stops at the last exit.
    makespan_s: f64,
    /// When the last job left. Must equal [`Self::makespan_s`].
    last_exit_s: f64,
    held_hwm: usize,
    buffer_full: usize,
    failures: usize,
    down_s: f64,
    /// Jobs still inside the model when its event list ran out. Must be 0.
    stranded: usize,
    digest: u64,
    events_processed: usize,
    stations: Vec<StationKpi>,
}

impl Report {
    fn station(&self, stage: Stage) -> &StationKpi {
        &self.stations[stage as usize]
    }

    /// Attempted joints per hour over the makespan: **the throughput**.
    fn attempted_per_h(&self) -> f64 {
        per_hour(self.completed as f64, self.makespan_s)
    }

    /// Good joints per hour: the throughput at the model's own scrap rate.
    fn good_per_h(&self) -> f64 {
        per_hour(self.good as f64, self.makespan_s)
    }

    /// Jobs per hour the arrival stream offered.
    fn offered_per_h(&self) -> f64 {
        per_hour(self.arrivals as f64, self.makespan_s)
    }

    /// Scrapped joints over completed joints.
    fn scrap_rate(&self) -> f64 {
        frac(self.scrap, self.completed)
    }

    /// Good joints with no rework over completed joints.
    fn first_pass_yield(&self) -> f64 {
        frac(self.good_first_pass, self.completed)
    }

    /// Joints that needed rework over completed joints.
    fn rework_fraction(&self) -> f64 {
        frac(self.rework_jobs, self.completed)
    }

    /// Rework visits per 100 good joints: the rework load in the units a station
    /// tracks it.
    fn rework_per_100_good(&self) -> f64 {
        if self.good == 0 {
            0.0
        } else {
            100.0 * self.rework_visits as f64 / self.good as f64
        }
    }

    /// Rework-station seconds per 100 good joints.
    fn rework_s_per_100_good(&self) -> f64 {
        self.rework_per_100_good() * REWORK_S
    }

    /// The weld station's availability: `1 - down s / makespan s`.
    fn availability(&self) -> f64 {
        1.0 - frac_f(self.down_s, self.makespan_s)
    }

    /// The busiest station. **The bottleneck** — the station whose service time
    /// limits the output, and the one a faster handling or a second head would
    /// have to relieve.
    fn bottleneck(&self) -> &StationKpi {
        // Strictly greater, so equal busy fractions keep the stage a job meets
        // first (and an empty run reports the weld station, not the last one).
        let mut best = &self.stations[0];
        for k in &self.stations[1..] {
            if k.utilisation > best.utilisation {
                best = k;
            }
        }
        best
    }
}

/// `n / d`, and `0.0` when `d` is 0 — never a NaN and never a division by zero,
/// so a case that ran nothing still prints.
fn frac(n: usize, d: usize) -> f64 {
    if d == 0 {
        0.0
    } else {
        n as f64 / d as f64
    }
}

fn frac_f(n: f64, d: f64) -> f64 {
    if d == 0.0 {
        0.0
    } else {
        n / d
    }
}

/// `total / count` as a mean, and `0.0` for nothing counted.
fn per(total: f64, count: usize) -> f64 {
    if count == 0 {
        0.0
    } else {
        total / count as f64
    }
}

/// `count` events over `over_s` seconds, as events per hour.
fn per_hour(count: f64, over_s: f64) -> f64 {
    if over_s == 0.0 {
        0.0
    } else {
        count * SECONDS_PER_HOUR / over_s
    }
}

/// Run one case.
fn run(cfg: Config, seams: &[Seam]) -> Report {
    Model::new(cfg, seams).run()
}

// ---------------------------------------------------------------------------
// main
// ---------------------------------------------------------------------------

fn main() {
    let started = Instant::now();
    let root = repo_root();
    let seams = load_seams(root);

    let cases = Config::cases();
    let reports: Vec<Report> = cases.iter().map(|c| run(*c, &seams)).collect();

    // The relations first, the numbers after: a station whose own arithmetic
    // does not hold refuses to print its KPIs rather than printing them with a
    // failing check at the bottom where nobody reads it.
    let replay = run(cases[1], &seams);
    let checks = check_all(&reports, &replay, &seams);
    let broken = checks.iter().filter(|(_, ok, _)| !ok).count();
    if broken > 0 {
        println!("REFUSING TO PRINT: {broken} of the model's own relations do not hold.");
        print_checks(&checks);
        std::process::exit(1);
    }

    print_header(&seams, &reports);
    print_assumptions(&seams);
    print_cases(&reports);
    print_queues(&reports);
    print_rework(&reports);
    print_bottleneck(&reports);
    print_downtime_sensitivity(&seams);
    print_takt_sensitivity(&seams);
    print_inspection_sensitivity(&seams);
    print_horizon_sensitivity(&seams);
    print_checks(&checks);
    print_cost(started, &reports);

    println!("STATE: {STATE}");
    println!();
    println!("  {}", pipeline::DISCLAIMER);
}

// ---------------------------------------------------------------------------
// What it prints
// ---------------------------------------------------------------------------

fn print_header(seams: &[Seam], reports: &[Report]) {
    let total: usize = reports.iter().map(|r| r.arrivals).sum();
    println!("WeldScope STATION DES — the production-station example as a discrete-event model");
    println!();
    println!("  STATE     : {STATE}");
    println!();
    println!(
        "  model     : discrete-event simulation — an event list, a clock, three single-server"
    );
    println!(
        "              stations (weld, inspect, rework), a finite infeed buffer and one seeded"
    );
    println!(
        "              random source. Six event kinds: {}.",
        EVENT_KINDS
            .iter()
            .map(|k| k.name())
            .collect::<Vec<_>>()
            .join(", ")
    );
    println!(
        "  cases     : {} ({}), {} s of arrivals each, then the model drains",
        reports.len(),
        reports
            .iter()
            .map(|r| r.cfg.name)
            .collect::<Vec<_>>()
            .join(", "),
        HORIZON_S
    );
    println!(
        "  jobs      : {total} arrivals over all cases; {} events processed",
        reports.iter().map(|r| r.events_processed).sum::<usize>()
    );
    println!(
        "  seams     : {} — a rotating stimulus set, not a product mix; the laser-on time",
        SEAMS.join(", ")
    );
    println!(
        "              is the scenario files' own duration_s ({}), the rest is assumed",
        seams
            .iter()
            .map(|s| format!("{} {:.3} s", s.name, s.laser_on_s))
            .collect::<Vec<_>>()
            .join(", ")
    );
    println!();
    println!("  In-process OCT rides on the weld and adds no time; 'inspect' is a post-weld");
    println!("  verification scan — a station layout, not a claim about the sensor.");
    println!();
}

/// §1 of the printout: every second of the model, with its label.
fn print_assumptions(seams: &[Seam]) {
    println!("1. WHERE EVERY SECOND COMES FROM (labelled: model / assumption / derived)");
    println!();
    println!("  quantity                value          unit   label");
    let laser: f64 = seams.iter().map(|s| s.laser_on_s).sum::<f64>() / seams.len() as f64;
    println!(
        "  {:<24} {:<14} {:<6} {}",
        "laser on (seam)",
        format!("{laser:.4}"),
        "s",
        "MODEL: config/scenarios duration_s = seam_mm / speed_mm_s"
    );
    println!(
        "  {:<24} {:<14} {:<6} {}",
        "weld handling",
        format!("{WELD_HANDLING_S:.3}"),
        "s",
        "ASSUMPTION: clamp, index, laser on/off, unclamp (production_station's value)"
    );
    println!(
        "  {:<24} {:<14} {:<6} {}",
        "weld cycle",
        format!("{:.4}", WELD_HANDLING_S + laser),
        "s",
        "DERIVED: handling + mean laser-on time"
    );
    println!(
        "  {:<24} {:<14} {:<6} {}",
        "inspect scan",
        format!("{INSPECT_S:.3}"),
        "s",
        "ASSUMPTION: one post-weld OCT verification scan"
    );
    println!(
        "  {:<24} {:<14} {:<6} {}",
        "rework visit",
        format!("{REWORK_S:.3}"),
        "s",
        "ASSUMPTION: re-clamp + re-weld + re-inspect, one visit"
    );
    println!(
        "  {:<24} {:<14} {:<6} {}",
        "takt",
        format!("{TAKT_S:.3}"),
        "s",
        "ASSUMPTION: mean time between two jobs, 85 % weld load by construction"
    );
    println!(
        "  {:<24} {:<14} {:<6} {}",
        "infeed buffer",
        format!("{INFEED_CAP}"),
        "jobs",
        "ASSUMPTION: an arrival that finds it full waits upstream (counted, not lost)"
    );
    println!(
        "  {:<24} {:<14} {:<6} {}",
        "weld MTBF / MTTR",
        format!("{WELD_MTBF_S:.0} / {WELD_MTTR_S:.0}"),
        "s",
        "ASSUMPTION: no source in the repo states either"
    );
    println!(
        "  {:<24} {:<14} {:<6} {}",
        "first inspection",
        format!("{P_PASS_FIRST:.2}/{P_REWORK_FIRST:.2}/{P_SCRAP_FIRST:.2}"),
        "p",
        "ASSUMPTION: pass / rework / scrap — a draw, not the loop's verdict"
    );
    println!(
        "  {:<24} {:<14} {:<6} {}",
        "rework pass / cap",
        format!("{REWORK_PASS:.2}/{MAX_REWORK}"),
        "p/n",
        "ASSUMPTION: a re-inspected joint passes with p, at most n visits"
    );
    println!(
        "  {:<24} {:<14} {:<6} {}",
        "arrival seed",
        format!("{SEED:#x}"),
        "-",
        "LABELLED: one seed, so every case replays bit for bit"
    );
    println!();
    println!("  No service time varies and no station is crewed, fed or maintained on a");
    println!("  schedule: the only variability on this page is the arrival stream, the");
    println!("  inspection draws and the downtime. Nothing in this table is measured");
    println!("  factory data, and nothing here is a predicted weld penetration.");
    println!();
}

/// §2 of the printout: the four cases.
fn print_cases(reports: &[Report]) {
    println!("2. THE CASES — one model, four arrival/availability cases");
    println!();
    println!(
        "  {:<10} {:<22} {:<15} {:>8} {:>9} {:>10} {:>10} {:>9}",
        "case", "arrivals", "downtime", "jobs", "good/h", "attempt/h", "scrap", "makespan"
    );
    println!(
        "  {:<10} {:<22} {:<15} {:>8} {:>9} {:>10} {:>10} {:>9}",
        "", "", "", "arrived", "", "", "rate", "s"
    );
    for r in reports {
        println!(
            "  {:<10} {:<22} {:<15} {:>8} {:>9.0} {:>10.0} {:>10.3} {:>9.0}",
            r.cfg.name,
            format!(
                "{} {:.2} s",
                r.cfg.arrivals.name(),
                r.cfg.arrivals.mean_interval_s()
            ),
            r.cfg.downtime(),
            r.arrivals,
            r.good_per_h(),
            r.attempted_per_h(),
            r.scrap_rate(),
            r.makespan_s
        );
    }
    println!();
    println!("  throughput = completed joints / makespan; good/h is the same at the");
    println!("  model's own scrap rate. The takt case has no randomness in its arrival");
    println!("  stream and still scraps and reworks: those are draws, not arrivals.");
    println!();
}

/// §3 of the printout: queues, buffer and waits.
fn print_queues(reports: &[Report]) {
    println!("3. QUEUE AND BUFFER — the high-water marks, and what waiting cost");
    println!();
    println!(
        "  {:<10} {:<8} {:>7} {:>7} {:>7} {:>8} {:>8} {:>9} {:>9}",
        "case", "stage", "served", "hwm", "mean q", "util", "cap/h", "wait s", "block s"
    );
    for r in reports {
        for k in &r.stations {
            println!(
                "  {:<10} {:<8} {:>7} {:>7} {:>7.2} {:>8.3} {:>8.0} {:>9.3} {:>9.3}",
                r.cfg.name,
                k.stage.name(),
                k.served,
                k.queue_hwm,
                k.queue_mean,
                k.utilisation,
                k.capacity_per_h,
                k.wait_mean_s,
                if k.stage == Stage::Weld {
                    r.mean_blocked_s
                } else {
                    0.0
                }
            );
        }
        println!(
            "  {:<10} infeed buffer: {} job(s) high-water mark of {INFEED_CAP}, {} arrival(s) held upstream \
             (held hwm {}), mean blocked {:.3} s per completed job",
            "",
            r.station(Stage::Weld).queue_hwm,
            r.buffer_full,
            r.held_hwm,
            r.mean_blocked_s
        );
        println!();
    }
    println!("  queue high-water mark = the most jobs that ever waited at a stage at once;");
    println!("  mean q = time-average queue length; cap/h = 3600 / mean service time (nameplate,");
    println!("  before availability). The inspect and rework queues are unbounded; the infeed");
    println!("  buffer is not, and a full one shows up as a blocked arrival rather than a queue.");
    println!();
}

/// §4 of the printout: rework load.
fn print_rework(reports: &[Report]) {
    println!("4. REWORK LOAD — how much of the station's time the rework loop takes");
    println!();
    println!(
        "  {:<10} {:>8} {:>8} {:>8} {:>9} {:>11} {:>10} {:>9}",
        "case", "rework", "visits", "of compl", "per 100", "rework s/100", "rework util", "good/h"
    );
    println!(
        "  {:<10} {:>8} {:>8} {:>8} {:>9} {:>11} {:>10} {:>9}",
        "", "jobs", "", "", "good", "good", "", ""
    );
    for r in reports {
        println!(
            "  {:<10} {:>8} {:>8} {:>8.3} {:>9.1} {:>11.1} {:>10.3} {:>9.0}",
            r.cfg.name,
            r.rework_jobs,
            r.rework_visits,
            r.rework_fraction(),
            r.rework_per_100_good(),
            r.rework_s_per_100_good(),
            r.station(Stage::Rework).utilisation,
            r.good_per_h()
        );
    }
    println!();
    for r in reports {
        let causes: Vec<String> = r
            .scrap_by_reason
            .iter()
            .map(|(reason, n)| format!("{} {}", n, reason.name()))
            .collect();
        println!(
            "  {:<10} scrap by cause (they partition the scrap): {}",
            r.cfg.name,
            causes.join(", ")
        );
    }
    println!();
    println!("  rework load = visits per 100 good joints, and the rework station's busy");
    println!("  fraction. A joint that went twice is one rework job and two visits; after");
    println!("  {MAX_REWORK} visits it is scrapped, so the load is bounded by construction.");
    println!();
}

/// §5 of the printout: the bottleneck.
fn print_bottleneck(reports: &[Report]) {
    println!("5. THE BOTTLENECK — the busiest stage, and the bound it puts on the output");
    println!();
    for r in reports {
        let b = r.bottleneck();
        let bound = b.capacity_per_h * r.availability();
        println!(
            "  {:<10} bottleneck = {:<8} utilisation {:.3} ({:.4} s mean service, nameplate {:.0}/h);",
            r.cfg.name,
            b.stage.name(),
            b.utilisation,
            b.mean_service_s,
            b.capacity_per_h
        );
        println!(
            "  {:<10}           so throughput <= nameplate x availability = {:.0} x {:.3} = {:.0} joints/h, \
             and the model completed {:.0}/h",
            "",
            b.capacity_per_h,
            r.availability(),
            bound,
            r.attempted_per_h()
        );
    }
    println!();
    println!("  The bottleneck is the station with the largest busy fraction, and it is");
    println!("  the weld station in every case here because the weld cycle (handling +");
    println!("  laser on) is the longest service time. Relieving the inspection or the rework");
    println!("  station would change nothing until the weld station's handling time drops.");
    println!();
}

/// §6 of the printout: downtime sensitivity.
fn print_downtime_sensitivity(seams: &[Seam]) {
    println!("6. DOWNTIME INJECTION — the same seeded line at four failure rates (MTTR {WELD_MTTR_S:.0} s)");
    println!();
    println!(
        "  {:<10} {:>8} {:>8} {:>8} {:>8} {:>12} {:>9} {:>9} {:>9} {:>9}",
        "MTBF",
        "failures",
        "down s",
        "expect",
        "avail",
        "avail expect",
        "good/h",
        "cycle s",
        "held",
        "scrap"
    );
    let base = Config::cases()[1];
    for mtbf in DOWNTIME_SENSITIVITY_S {
        let r = run(base.with_mtbf(mtbf), seams);
        // MTBF / (MTBF + MTTR) is what an infinite run would give; a four-hour
        // run draws a handful of failures and lands wherever it lands.
        let expected = mtbf.map_or(1.0, |m| m / (m + WELD_MTTR_S));
        println!(
            "  {:<10} {:>8} {:>8.0} {:>8.0} {:>8.3} {:>12.3} {:>9.0} {:>9.2} {:>9} {:>9.3}",
            match mtbf {
                None => "none".to_string(),
                Some(s) => format!("{s:.0} s"),
            },
            r.failures,
            r.down_s,
            r.failures as f64 * WELD_MTTR_S,
            r.availability(),
            expected,
            r.good_per_h(),
            r.mean_cycle_s,
            r.held_hwm,
            r.scrap_rate()
        );
    }
    println!();
    println!("  Downtime at this load costs availability and cycle time long before it costs");
    println!("  output: the weld station has 15 % of spare capacity, so a repair's queue is");
    println!("  absorbed after the repair and the joints still leave — 14.9 s of mean cycle");
    println!("  time against 7.2 s, for 0.5 % of the good joints. At MTBF 600 s the station is");
    println!("  down 14 % of the shift, the cycle time is 3.6 minutes and the output falls 4 %.");
    println!("  'expect' is failures x MTTR and 'avail expect' is MTBF / (MTBF + MTTR), both over");
    println!(
        "  an infinite run. The drawn columns sit off them because four hours draws a handful"
    );
    println!(
        "  of failures and a handful of repairs and neither is a rate: the 3600 s row draws no"
    );
    println!(
        "  failure at all and beats the no-downtime row by 0.2 %, which is the seed's noise and"
    );
    println!("  not a benefit of breaking the station.");
    println!("  A weld interrupted by a failure is scrapped, never reworked (the repo has no");
    println!("  re-weld-over-a-partial-weld physics), so downtime shows up in the scrap too.");
    println!();
}

/// §7 of the printout: takt sensitivity.
fn print_takt_sensitivity(seams: &[Seam]) {
    println!("7. TAKT SENSITIVITY — the same model at four arrival rates (no downtime)");
    println!();
    println!(
        "  {:<8} {:>9} {:>10} {:>9} {:>10} {:>9} {:>10} {:>9}",
        "takt s", "offered/h", "good/h", "weld util", "weld hwm", "blocked", "held hwm", "scrap"
    );
    println!(
        "  {:<8} {:>9} {:>10} {:>9} {:>10} {:>9} {:>10} {:>9}",
        "", "(nominal)", "", "", "", "", "", ""
    );
    let base = Config::cases()[0];
    for takt in TAKT_SENSITIVITY_S {
        let r = run(
            base.with_arrivals(Arrivals::Takt { interval_s: takt }),
            seams,
        );
        println!(
            "  {:<8.2} {:>9.0} {:>10.0} {:>9.3} {:>10} {:>9} {:>10} {:>9.3}",
            takt,
            SECONDS_PER_HOUR / takt,
            r.good_per_h(),
            r.station(Stage::Weld).utilisation,
            r.station(Stage::Weld).queue_hwm,
            r.buffer_full,
            r.held_hwm,
            r.scrap_rate()
        );
    }
    println!();
    println!("  'offered/h' is the nominal 3600 / takt: the makespan stretches when the station");
    println!("  cannot keep up, so arrivals-per-makespan would understate what was asked of it.");
    println!(
        "  Below the mean weld cycle ({:.3} s) the takt case never queues and the output is",
        WELD_HANDLING_S + seams.iter().map(|s| s.laser_on_s).sum::<f64>() / seams.len() as f64
    );
    println!("  the arrival rate's. Above it the infeed buffer fills, arrivals are held");
    println!("  upstream and the output is the bottleneck's: a station cannot weld faster");
    println!("  than its cycle, and no buffer makes it. That is the whole content of this");
    println!("  page's throughput claim, and every number in it is an assumption.");
    println!();
}

/// §4b of the printout: inspection-split sensitivity.
fn print_inspection_sensitivity(seams: &[Seam]) {
    println!("4b. INSPECTION SENSITIVITY — the same seeded line at five pass/rework splits");
    println!();
    println!(
        "  {:<8} {:<8} {:>8} {:>9} {:>9} {:>9} {:>9}",
        "pass", "rework", "scrap", "good/h", "attempt/h", "scrap rate", "rework/100"
    );
    let base = Config::cases()[1];
    for (pass, rework) in INSPECTION_SENSITIVITY {
        let r = run(base.with_inspection(pass, rework), seams);
        println!(
            "  {:<8.2} {:<8.2} {:>8.2} {:>9.0} {:>9.0} {:>9.3} {:>9.1}",
            pass,
            rework,
            1.0 - pass - rework,
            r.good_per_h(),
            r.attempted_per_h(),
            r.scrap_rate(),
            r.rework_per_100_good()
        );
    }
    println!();
    println!("  These are five labelled inspection splits, not five measured yields.");
    println!("  0.87 and 0.96 are published classifier accuracies from oct-research;");
    println!("  they are decision bounds, not station yields and not calibration.");
    println!("  The scrap rate moves with the split; the weld cycle does not.");
    println!();
}

/// §8 of the printout: the horizon, i.e. how much of the throughput is the transient.
fn print_horizon_sensitivity(seams: &[Seam]) {
    println!("8. THE HORIZON — how much of the throughput is ramp-up and drain");
    println!();
    println!(
        "  {:<10} {:>9} {:>10} {:>10} {:>10} {:>9} {:>9}",
        "horizon", "arrived", "makespan s", "offered/h", "attempt/h", "good/h", "scrap"
    );
    let base = Config::cases()[1];
    let mut lo = f64::MAX;
    let mut hi = f64::MIN;
    for h in HORIZON_SENSITIVITY_S {
        let r = run(base.with_horizon(h), seams);
        lo = lo.min(r.attempted_per_h());
        hi = hi.max(r.attempted_per_h());
        println!(
            "  {:<10.1} {:>9} {:>10.0} {:>10.0} {:>10.0} {:>9.0} {:>9.3}",
            h / SECONDS_PER_HOUR,
            r.arrivals,
            r.makespan_s,
            r.offered_per_h(),
            r.attempted_per_h(),
            r.good_per_h(),
            r.scrap_rate()
        );
    }
    println!();
    println!("  A run starts empty and drains at the end, so its throughput is its own arrival");
    println!("  sample's rate over its own makespan: 'offered/h' and 'attempt/h'");
    println!("  agree to the drain, and the three rows span {lo:.0}-{hi:.0} joints/h, under");
    println!("  1 %. That spread is the seed's sampling noise and the transient, not a");
    println!("  property of a station, and no row is calibrated against one.");
    println!();
}

fn print_checks(checks: &[(&'static str, bool, String)]) {
    println!("CHECKS (asserted by this model before it printed any of the above):");
    for (what, ok, detail) in checks {
        println!("  [{}] {what}: {detail}", if *ok { "pass" } else { "FAIL" });
    }
    println!();
}

fn print_cost(started: Instant, reports: &[Report]) {
    let jobs: usize = reports.iter().map(|r| r.arrivals).sum();
    let events: usize = reports.iter().map(|r| r.events_processed).sum();
    println!("COST");
    println!();
    println!(
        "  {} arrivals and {} events over {} cases in {:.1} s of wall time: a discrete-event",
        jobs,
        events,
        reports.len(),
        started.elapsed().as_secs_f64()
    );
    println!("  model of three stations costs nothing to run — the sensitivity blocks above");
    println!("  are nine more whole shifts — and none of that time bought a measurement.");
    println!();
}

// ---------------------------------------------------------------------------
// The relations the model asserts on its own output
// ---------------------------------------------------------------------------

fn check_all(
    reports: &[Report],
    replay: &Report,
    seams: &[Seam],
) -> Vec<(&'static str, bool, String)> {
    let mut out: Vec<(&'static str, bool, String)> = Vec::new();
    let by = |name: &str| {
        reports
            .iter()
            .find(|r| r.cfg.name == name)
            .expect("case exists")
    };

    // 1. Every arrival leaves exactly once: good and scrap partition the
    //    arrivals, and nothing is stranded inside the model.
    let (arrived, completed, stranded) = reports.iter().fold((0, 0, 0), |a, r| {
        (a.0 + r.arrivals, a.1 + r.completed, a.2 + r.stranded)
    });
    out.push((
        "every arrival exits exactly once",
        arrived == completed && stranded == 0,
        format!("{arrived} arrived, {completed} completed, {stranded} stranded"),
    ));

    // 1b. The span is the last exit: a run does not end on a trailing repair,
    //     so no rate is diluted by time no job was in.
    let spans_off = reports
        .iter()
        .filter(|r| (r.makespan_s - r.last_exit_s).abs() > 1e-9)
        .count();
    out.push((
        "every run's span ends at its last exit",
        spans_off == 0,
        format!(
            "{spans_off} case(s) whose span differs from its last exit; spans {} s",
            reports
                .iter()
                .map(|r| format!("{:.0}", r.makespan_s))
                .collect::<Vec<_>>()
                .join(" / ")
        ),
    ));

    // 2. The scrap by cause partitions the scrap: a scrap names one reason.
    let unexplained: usize = reports
        .iter()
        .map(|r| r.scrap - r.scrap_by_reason.iter().map(|(_, n)| n).sum::<usize>())
        .sum();
    out.push((
        "every scrap names exactly one cause",
        unexplained == 0,
        format!(
            "{unexplained} scrap without a cause, of {}",
            reports.iter().map(|r| r.scrap).sum::<usize>()
        ),
    ));

    // 3. No station is more than busy, and the infeed buffer never overflows:
    //    a job waiting outside it is held, not queued.
    let over = reports
        .iter()
        .flat_map(|r| r.stations.iter())
        .filter(|k| k.utilisation > 1.0 + 1e-9)
        .count();
    let overflow = reports
        .iter()
        .filter(|r| r.station(Stage::Weld).queue_hwm > INFEED_CAP)
        .count();
    out.push((
        "no station is more than busy and the infeed buffer never overflows",
        over == 0 && overflow == 0,
        format!("{over} station(s) over 100 % busy, {overflow} case(s) past the buffer cap of {INFEED_CAP}"),
    ));

    // 4. The bottleneck bounds the throughput: completed jobs each consumed the
    //    bottleneck's service time, so their rate cannot exceed its nameplate
    //    capacity scaled by the availability it actually had.
    let mut bound_broken = 0;
    let mut worst = 0.0_f64;
    for r in reports {
        let b = r.bottleneck();
        let bound = b.capacity_per_h * r.availability();
        let got = r.attempted_per_h();
        if got > bound * (1.0 + 1e-6) {
            bound_broken += 1;
        }
        worst = worst.max(got / bound.max(1e-9));
    }
    out.push((
        "the bottleneck bounds the throughput",
        bound_broken == 0,
        format!("{bound_broken} case(s) above nameplate x availability, worst ratio {worst:.6}"),
    ));

    // 5. Little's law on every queue: with an empty queue at both ends of the
    //    run, the time-integral of the queue length IS the sum of the waiting
    //    times, so L = lambda x W holds to floating point and not to a
    //    confidence interval.
    let mut worst_l = 0.0_f64;
    for r in reports {
        for k in &r.stations {
            let area = k.queue_mean * r.makespan_s;
            let wait = k.wait_mean_s * k.served as f64;
            let rel = if area > 0.0 {
                (area - wait).abs() / area
            } else {
                0.0
            };
            worst_l = worst_l.max(rel);
        }
    }
    out.push((
        "Little's law holds on every queue (L = lambda x W)",
        worst_l < 1e-9,
        format!(
            "worst relative gap {worst_l:.2e} over {} station queues",
            reports.len() * 3
        ),
    ));

    // 6. The takt case is the design point: deterministic arrivals slower than
    //    the weld cycle leave no queue at all.
    let takt = by("takt");
    out.push((
        "takt arrivals below the weld cycle leave no queue",
        takt.station(Stage::Weld).queue_hwm == 0,
        format!(
            "takt {TAKT_S:.2} s against a {:.3}-{:.3} s weld cycle: weld queue high-water mark {}",
            WELD_HANDLING_S + seams.iter().map(|s| s.laser_on_s).fold(f64::MAX, f64::min),
            WELD_HANDLING_S + seams.iter().map(|s| s.laser_on_s).fold(f64::MIN, f64::max),
            takt.station(Stage::Weld).queue_hwm
        ),
    ));

    // 7. The same mean rate, randomized, does queue: the number a takt hides.
    let seeded = by("seeded");
    out.push((
        "the same mean rate as a Poisson stream does queue",
        seeded.station(Stage::Weld).queue_hwm > takt.station(Stage::Weld).queue_hwm,
        format!(
            "weld queue high-water mark {} (seeded) against {} (takt) at the same {TAKT_S:.2} s mean",
            seeded.station(Stage::Weld).queue_hwm,
            takt.station(Stage::Weld).queue_hwm
        ),
    ));

    // 8. An arrival rate above the bottleneck's capacity fills the buffer and
    //    holds arrivals, and loses none of them.
    let overload = by("overload");
    out.push((
        "an overloaded takt fills the infeed buffer and holds arrivals",
        overload.buffer_full > 0 && overload.held_hwm > 0 && overload.stranded == 0,
        format!(
            "{} arrival(s) held upstream, held high-water mark {}, {} stranded",
            overload.buffer_full, overload.held_hwm, overload.stranded
        ),
    ));

    // 9. Downtime costs availability and output, and scraps the weld it
    //    interrupted.
    let downtime = by("downtime");
    out.push((
        "downtime costs availability and cycle time, and scraps the weld it interrupted",
        downtime.availability() < 1.0
            && downtime.mean_cycle_s > seeded.mean_cycle_s
            && downtime.interrupted > 0
            && downtime.down_s > 0.0,
        format!(
            "availability {:.3}, mean cycle {:.1} s against {:.1} s, {:.0} good/h against {:.0}, \
             {} weld(s) interrupted",
            downtime.availability(),
            downtime.mean_cycle_s,
            seeded.mean_cycle_s,
            downtime.good_per_h(),
            seeded.good_per_h(),
            downtime.interrupted
        ),
    ));

    // 9b. Every aborted weld left exactly one void done-event behind it: the
    //     event list cannot be edited, so the count is the proof that the
    //     aborted service was not also completed, queued or counted twice.
    let voided: usize = reports.iter().map(|r| r.voided).sum();
    let interrupted: usize = reports.iter().map(|r| r.interrupted).sum();
    out.push((
        "every interrupted weld voids exactly one done-event",
        voided == interrupted && interrupted > 0,
        format!("{interrupted} interrupted weld(s), {voided} void done-event(s)"),
    ));

    // 10. The rework load is counted per visit and per joint, and the cap holds.
    let over_cap = reports.iter().map(|r| r.rework_visits).sum::<usize>();
    let cap_ok = reports
        .iter()
        .all(|r| r.rework_visits <= r.rework_jobs * MAX_REWORK);
    let busy_ok = reports.iter().all(|r| {
        (r.station(Stage::Rework).busy_s - r.rework_visits as f64 * REWORK_S).abs()
            < 1e-6 * (1.0 + r.rework_visits as f64)
    });
    out.push((
        "the rework load is counted per visit, and the cap holds",
        cap_ok && busy_ok && over_cap > 0,
        format!(
            "{} visits over {} rework jobs (<= {MAX_REWORK} each), rework busy s == visits x {REWORK_S:.1} s",
            over_cap,
            reports.iter().map(|r| r.rework_jobs).sum::<usize>()
        ),
    ));

    // 11. Scrap rate and first-pass yield are fractions of what completed, and
    //     the rework recovered the difference.
    let fractions_ok = reports.iter().all(|r| {
        (0.0..=1.0).contains(&r.scrap_rate())
            && (0.0..=1.0).contains(&r.first_pass_yield())
            && r.good + r.scrap == r.completed
            && r.first_pass_yield() + r.rework_fraction() <= 1.0 + 1e-9
    });
    out.push((
        "yield, scrap and rework are fractions of the completed jobs",
        fractions_ok,
        format!(
            "first-pass yield {:.3}..{:.3}, scrap {:.3}..{:.3} over the cases",
            reports
                .iter()
                .map(|r| r.first_pass_yield())
                .fold(f64::MAX, f64::min),
            reports
                .iter()
                .map(|r| r.first_pass_yield())
                .fold(f64::MIN, f64::max),
            reports
                .iter()
                .map(|r| r.scrap_rate())
                .fold(f64::MAX, f64::min),
            reports
                .iter()
                .map(|r| r.scrap_rate())
                .fold(f64::MIN, f64::max),
        ),
    ));

    // 12. The model replays: the same seed is the same event trace, and a
    //     different seed is a different line.
    let again = by("seeded");
    let other = run(
        Config {
            seed: SEED + 1,
            ..Config::cases()[1]
        },
        seams,
    );
    out.push((
        "the same seed replays bit for bit and another seed does not",
        replay.digest == again.digest && other.digest != again.digest,
        format!(
            "digest {:#x} twice, {:#x} at seed {:#x}",
            again.digest,
            other.digest,
            SEED + 1
        ),
    ));

    // 13. The three inspection outcomes sum to one, so the draws cannot invent
    //     or lose a joint.
    let p_sum = P_PASS_FIRST + P_REWORK_FIRST + P_SCRAP_FIRST;
    out.push((
        "the inspection probabilities sum to one",
        (p_sum - 1.0).abs() < 1e-12
            && P_PASS_FIRST > 0.0
            && P_REWORK_FIRST > 0.0
            && P_SCRAP_FIRST > 0.0,
        format!("{P_PASS_FIRST:.2} + {P_REWORK_FIRST:.2} + {P_SCRAP_FIRST:.2} = {p_sum:.6}"),
    ));

    // 14. Every service time is a labelled assumption or a scenario's own
    //     duration, and the weld cycle is longer than the laser-on time it
    //     contains.
    let laser: Vec<f64> = seams.iter().map(|s| s.laser_on_s).collect();
    let weld_ok = laser.iter().all(|l| *l > 0.0 && *l < WELD_HANDLING_S + l);
    out.push((
        "every service time is labelled, and the weld cycle contains its laser-on time",
        weld_ok && INSPECT_S > 0.0 && REWORK_S > WELD_HANDLING_S,
        format!(
            "weld {:.3}..{:.3} s (handling {WELD_HANDLING_S:.2} + laser on), inspect {INSPECT_S:.2} s, rework {REWORK_S:.2} s",
            WELD_HANDLING_S + laser.iter().cloned().fold(f64::MAX, f64::min),
            WELD_HANDLING_S + laser.iter().cloned().fold(f64::MIN, f64::max)
        ),
    ));

    out
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    /// Four seams with the repo's own laser-on times, so a test need not read
    /// `config/` to run the model.
    fn seams() -> Vec<Seam> {
        [0.024, 0.024, 0.024, 0.048]
            .iter()
            .enumerate()
            .map(|(i, d)| Seam {
                name: SEAMS[i].to_string(),
                joint: "alcu-foil".to_string(),
                laser_on_s: *d,
            })
            .collect()
    }

    /// A short case: the same model, one tenth of the horizon.
    fn short(c: Config) -> Config {
        c.with_horizon(600.0)
    }

    // ---- the random source -----------------------------------------------

    #[test]
    fn the_rng_replays_from_its_seed_and_the_next_seed_is_a_different_stream() {
        let mut a = Rng::new(SEED);
        let mut b = Rng::new(SEED);
        let mut c = Rng::new(SEED + 1);
        for _ in 0..64 {
            assert_eq!(a.next_u64(), b.next_u64());
        }
        assert_ne!(Rng::new(SEED).next_u64(), c.next_u64());
    }

    #[test]
    fn the_rng_draws_a_unit_and_an_exponential_with_the_asked_mean() {
        let mut r = Rng::new(SEED);
        let n = 20_000;
        let mut mean_e = 0.0;
        for _ in 0..n {
            let u = r.unit();
            assert!((0.0..1.0).contains(&u));
            let e = r.exp(2.5);
            assert!(e >= 0.0);
            mean_e += e;
        }
        mean_e /= n as f64;
        assert!((mean_e - 2.5).abs() < 0.1, "exponential mean {mean_e}");
    }

    // ---- the event list ---------------------------------------------------

    #[test]
    fn the_event_queue_pops_in_time_order_and_breaks_ties_by_sequence() {
        let mut q = EventQueue::new();
        q.push(3.0, Kind::WeldDone, 1);
        q.push(1.0, Kind::Arrival, 0);
        q.push(2.0, Kind::InspectDone, 2);
        q.push(2.0, Kind::ReworkDone, 3);
        let mut got = Vec::new();
        while let Some(ev) = q.pop() {
            got.push(ev);
        }
        assert_eq!(
            got.len(),
            4,
            "every scheduled event comes back exactly once"
        );
        let order: Vec<(f64, Kind, usize)> = got.iter().map(|e| (e.t, e.kind, e.job)).collect();
        assert_eq!(
            order,
            vec![
                (1.0, Kind::Arrival, 0),
                (2.0, Kind::InspectDone, 2),
                (2.0, Kind::ReworkDone, 3),
                (3.0, Kind::WeldDone, 1),
            ]
        );
        assert!(q.pop().is_none());
    }

    #[test]
    fn an_event_for_a_station_carries_no_job() {
        let mut q = EventQueue::new();
        q.push(1.0, Kind::WeldFailed, NO_JOB);
        let ev = q.pop().expect("an event");
        assert_eq!(ev.job, NO_JOB);
        assert_eq!(Kind::WeldFailed.name(), "weld failed");
    }

    #[test]
    fn every_stage_names_its_own_done_event() {
        assert_eq!(Stage::Weld.done(), Kind::WeldDone);
        assert_eq!(Stage::Inspect.done(), Kind::InspectDone);
        assert_eq!(Stage::Rework.done(), Kind::ReworkDone);
        assert_eq!(STAGES.map(|s| s.name()), ["weld", "inspect", "rework"]);
    }

    // ---- the service times ------------------------------------------------

    #[test]
    fn a_service_time_is_handling_plus_the_seam_or_a_labelled_constant() {
        let mut m = Model::new(short(Config::cases()[0]), &seams());
        for i in 1..4 {
            m.schedule_arrival(i as f64); // jobs 0..3, one per seam
        }
        assert_eq!(m.jobs.len(), 4);
        assert!((m.service_s(Stage::Weld, 0) - (WELD_HANDLING_S + 0.024)).abs() < 1e-12);
        assert!((m.service_s(Stage::Weld, 3) - (WELD_HANDLING_S + 0.048)).abs() < 1e-12);
        assert_eq!(m.service_s(Stage::Inspect, 0), INSPECT_S);
        assert_eq!(m.service_s(Stage::Rework, 0), REWORK_S);
    }

    #[test]
    fn the_seam_mix_rotates_so_no_rng_is_spent_on_it() {
        let m = Model::new(short(Config::cases()[0]), &seams());
        // Job i takes SEAMS[i % 4]: the first job's seam is index 0 and the
        // fifth is index 0 again.
        let mut jobs = Model::new(short(Config::cases()[0]), &seams());
        for i in 0..5 {
            jobs.schedule_arrival(i as f64);
            assert_eq!(jobs.jobs[i].seam, i % 4);
        }
        assert_eq!(m.jobs.len(), 1, "Model::new schedules the first arrival");
    }

    #[test]
    fn no_arrival_is_scheduled_past_the_horizon() {
        let mut m = Model::new(Config::cases()[0].with_horizon(10.0), &seams());
        m.schedule_arrival(5.0);
        m.schedule_arrival(10.0);
        m.schedule_arrival(11.0);
        // `Model::new` has already scheduled the first arrival at t = 0.
        assert_eq!(m.jobs.len(), 2);
        assert_eq!(m.jobs[0].arrival_t, 0.0);
        assert_eq!(m.jobs[1].arrival_t, 5.0);
    }

    // ---- the station mechanics -------------------------------------------

    #[test]
    fn a_free_station_takes_the_next_job_and_a_busy_one_queues_it() {
        let mut m = Model::new(short(Config::cases()[0]), &seams());
        for _ in 0..3 {
            let id = m.jobs.len();
            m.jobs.push(Job::new(id % 4, 0.0));
        }
        m.enqueue(Stage::Weld, 0);
        m.enqueue(Stage::Weld, 1);
        m.advance_to(m.now); // the mark is sampled at an event boundary
        assert_eq!(m.stations[Stage::Weld as usize].queue_hwm, 2);
        m.try_start(Stage::Weld);
        assert_eq!(m.stations[Stage::Weld as usize].in_service, Some(0));
        m.try_start(Stage::Weld);
        assert_eq!(
            m.stations[Stage::Weld as usize].in_service,
            Some(0),
            "still busy"
        );
        assert_eq!(m.stations[Stage::Weld as usize].served, 1);
        assert_eq!(m.stations[Stage::Weld as usize].queue.len(), 1);
    }

    #[test]
    fn a_down_station_starts_nothing() {
        let mut m = Model::new(short(Config::cases()[0]), &seams());
        m.jobs.push(Job::new(0, 0.0));
        m.enqueue(Stage::Weld, 0);
        m.stations[Stage::Weld as usize].down_until = Some(100.0);
        m.try_start(Stage::Weld);
        assert_eq!(m.stations[Stage::Weld as usize].in_service, None);
        assert_eq!(m.stations[Stage::Weld as usize].served, 0);
    }

    #[test]
    fn the_clock_integrates_the_queue_length_and_the_busy_time_exactly() {
        let mut m = Model::new(short(Config::cases()[0]), &seams());
        m.jobs.push(Job::new(0, 0.0));
        for _ in 0..3 {
            m.enqueue(Stage::Weld, 0); // three jobs waiting, the id does not matter here
        }
        m.advance_to(0.0);
        assert_eq!(m.stations[Stage::Weld as usize].queue_hwm, 3);
        m.try_start(Stage::Weld);
        m.advance_to(10.0);
        let st = &m.stations[Stage::Weld as usize];
        assert!(
            (st.busy_s - 10.0).abs() < 1e-12,
            "one job in service for 10 s"
        );
        assert!(
            (st.queue_area - 20.0).abs() < 1e-12,
            "two jobs waited for 10 s"
        );
        assert_eq!(st.queue_hwm, 3);
        // The integrals do not move when the clock does not.
        m.advance_to(10.0);
        assert!((m.stations[Stage::Weld as usize].busy_s - 10.0).abs() < 1e-12);
    }

    #[test]
    fn a_held_arrival_enters_the_buffer_when_a_slot_frees() {
        let mut m = Model::new(short(Config::cases()[0]), &seams());
        m.jobs.push(Job::new(0, 0.0));
        m.now = 5.0;
        m.held.push_back(0);
        m.held_hwm = 1;
        m.admit_held();
        assert!(m.held.is_empty());
        assert_eq!(m.stations[Stage::Weld as usize].queue.len(), 1);
        assert!((m.jobs[0].blocked_s - 5.0).abs() < 1e-12);
    }

    // ---- the verdict and the rework cap ----------------------------------

    #[test]
    fn the_inspection_probabilities_sum_to_one() {
        assert!((P_PASS_FIRST + P_REWORK_FIRST + P_SCRAP_FIRST - 1.0).abs() < 1e-12);
        assert!(P_SCRAP_FIRST > 0.0 && P_REWORK_FIRST > 0.0 && P_PASS_FIRST > 0.0);
    }

    #[test]
    fn the_rework_cap_holds_and_an_exhausted_joint_is_scrapped_with_its_reason() {
        let mut m = Model::new(short(Config::cases()[0]), &seams());
        m.jobs.push(Job::new(0, 0.0));
        // Push the joint to the cap by hand: MAX_REWORK visits already used.
        m.jobs[0].reworks = MAX_REWORK;
        let mut exhausted = 0;
        let mut passed = 0;
        for _ in 0..2000 {
            m.jobs[0].outcome = Outcome::InFlight;
            m.jobs[0].reason = None;
            match m.verdict(0) {
                Outcome::Scrap => {
                    assert_eq!(m.jobs[0].reason, Some(Reason::ReworkExhausted));
                    exhausted += 1;
                }
                Outcome::Good => passed += 1,
                Outcome::InFlight => panic!("a joint at the cap must not be reworked again"),
            }
        }
        assert!(exhausted > 0 && passed > 0);
        assert!(m.jobs[0].reworks == MAX_REWORK);
    }

    #[test]
    fn a_first_inspection_scraps_names_the_non_reworkable_reason() {
        let mut m = Model::new(short(Config::cases()[0]), &seams());
        m.jobs.push(Job::new(0, 0.0));
        let mut scraps = 0;
        for _ in 0..5000 {
            m.jobs[0].outcome = Outcome::InFlight;
            m.jobs[0].reason = None;
            if m.verdict(0) == Outcome::Scrap {
                assert_eq!(m.jobs[0].reason, Some(Reason::NonReworkable));
                scraps += 1;
            }
        }
        // p = 0.04 over 5000 draws: the count is near 200 and never 0.
        assert!(
            (100..300).contains(&scraps),
            "{scraps} scraps in 5000 draws"
        );
    }

    // ---- whole runs -------------------------------------------------------

    #[test]
    fn every_arrival_exits_exactly_once_in_every_case() {
        for c in Config::cases() {
            let r = run(short(c), &seams());
            assert_eq!(r.arrivals, r.completed, "{}: {}", c.name, r.stranded);
            assert_eq!(r.good + r.scrap, r.completed, "{}", c.name);
            assert_eq!(r.stranded, 0, "{}", c.name);
        }
    }

    #[test]
    fn a_run_ends_at_its_last_exit_so_no_rate_is_diluted_by_a_trailing_repair() {
        for c in Config::cases() {
            let r = run(short(c), &seams());
            assert!(
                (r.makespan_s - r.last_exit_s).abs() < 1e-9,
                "{}: span {} against last exit {}",
                c.name,
                r.makespan_s,
                r.last_exit_s
            );
            assert!(r.makespan_s <= c.horizon_s + r.max_cycle_s + WELD_MTTR_S + 1.0);
        }
    }

    #[test]
    fn nothing_is_reported_in_flight_once_the_run_has_drained() {
        let mut m = Model::new(short(Config::cases()[3]), &seams());
        // The first arrival is still in the future, so nothing is inside yet.
        assert!(!m.anything_in_flight());
        let ev = m.events.pop().expect("the first arrival");
        m.advance_to(ev.t);
        m.on_arrival(ev.job);
        assert!(
            m.anything_in_flight(),
            "the first job is in the buffer or in service"
        );
        let r = m.run();
        assert_eq!(r.stranded, 0);
        assert_eq!(r.arrivals, r.completed);
    }

    #[test]
    fn littles_law_holds_on_every_queue_of_every_case() {
        for c in Config::cases() {
            let r = run(short(c), &seams());
            for k in &r.stations {
                let area = k.queue_mean * r.makespan_s;
                let wait = k.wait_mean_s * k.served as f64;
                let rel = if area > 0.0 {
                    (area - wait).abs() / area
                } else {
                    0.0
                };
                assert!(
                    rel < 1e-9,
                    "{} {}: L {area} against W {wait}",
                    c.name,
                    k.stage.name()
                );
            }
        }
    }

    #[test]
    fn no_station_is_more_than_busy_and_the_buffer_never_overflows() {
        for c in Config::cases() {
            let r = run(short(c), &seams());
            for k in &r.stations {
                assert!(k.utilisation <= 1.0 + 1e-9, "{} {}", c.name, k.stage.name());
            }
            assert!(r.station(Stage::Weld).queue_hwm <= INFEED_CAP, "{}", c.name);
        }
    }

    #[test]
    fn takt_arrivals_below_the_weld_cycle_leave_no_queue() {
        let r = run(short(Config::cases()[0]), &seams());
        assert_eq!(r.station(Stage::Weld).queue_hwm, 0);
        assert_eq!(r.buffer_full, 0);
        // The inspection queue is not empty: a reworked joint comes back to it
        // and can find it busy. The weld queue is the one the takt empties.
        assert!(r.station(Stage::Inspect).queue_hwm <= 1);
    }

    #[test]
    fn the_same_mean_rate_as_a_poisson_stream_does_queue() {
        let r = run(short(Config::cases()[1]), &seams());
        assert!(r.station(Stage::Weld).queue_hwm > 0);
        assert!(r.station(Stage::Weld).queue_mean > 0.0);
        assert!(r.station(Stage::Weld).wait_mean_s > 0.0);
    }

    #[test]
    fn an_overloaded_takt_fills_the_infeed_buffer_and_holds_arrivals() {
        let r = run(short(Config::cases()[2]), &seams());
        assert_eq!(r.station(Stage::Weld).queue_hwm, INFEED_CAP);
        assert!(r.buffer_full > 0);
        assert!(r.held_hwm > 0);
        assert!(r.mean_blocked_s > 0.0);
        assert_eq!(r.stranded, 0);
        // The output is the bottleneck's, not the arrival rate's.
        assert!(r.attempted_per_h() <= r.bottleneck().capacity_per_h * (1.0 + 1e-6));
    }

    #[test]
    fn downtime_costs_availability_output_and_the_weld_it_interrupted() {
        // A full shift: a 600 s run draws no failure at MTBF 1800 s, and this
        // test is about what a failure does.
        let base = run(Config::cases()[1], &seams());
        let down = run(Config::cases()[3], &seams());
        assert!(down.availability() < 1.0);
        assert!(base.availability() == 1.0);
        assert!(down.good_per_h() < base.good_per_h());
        assert!(down.failures > 0);
        assert!(down.interrupted > 0);
        assert!(down
            .scrap_by_reason
            .iter()
            .any(|(r, n)| *r == Reason::Interrupted && *n > 0));
    }

    #[test]
    fn a_repair_admits_a_held_arrival_and_starts_the_next_job() {
        let mut m = Model::new(short(Config::cases()[3]), &seams());
        m.jobs.push(Job::new(0, 0.0));
        m.now = 1.0;
        m.held.push_back(0);
        m.stations[Stage::Weld as usize].down_until = Some(1.0);
        m.on_weld_repaired();
        assert!(!m.stations[Stage::Weld as usize].is_down());
        assert!(m.held.is_empty());
        assert_eq!(m.stations[Stage::Weld as usize].in_service, Some(0));
    }

    #[test]
    fn the_failure_clock_stops_with_the_arrival_clock_so_a_run_terminates() {
        // A case with downtime and a horizon of one second: the event list must
        // run dry, which it only does if no failure is scheduled past it.
        let r = run(Config::cases()[3].with_horizon(1.0), &seams());
        assert!(r.arrivals <= 1);
        assert_eq!(r.stranded, 0);
    }

    #[test]
    fn the_rework_load_is_counted_per_visit_and_per_joint() {
        let r = run(short(Config::cases()[1]), &seams());
        assert!(r.rework_visits >= r.rework_jobs);
        assert!(r.rework_jobs > 0);
        assert!(r.rework_visits <= r.rework_jobs * MAX_REWORK);
        let busy = r.station(Stage::Rework).busy_s;
        assert!((busy - r.rework_visits as f64 * REWORK_S).abs() < 1e-6);
        assert!(r.rework_per_100_good() > 0.0);
        assert!((r.rework_s_per_100_good() - r.rework_per_100_good() * REWORK_S).abs() < 1e-9);
    }

    #[test]
    fn the_bottleneck_is_the_busiest_station_and_it_bounds_the_output() {
        for c in Config::cases() {
            let r = run(short(c), &seams());
            let b = r.bottleneck();
            for k in &r.stations {
                assert!(b.utilisation >= k.utilisation - 1e-12, "{}", c.name);
            }
            let bound = b.capacity_per_h * r.availability();
            assert!(
                r.attempted_per_h() <= bound * (1.0 + 1e-6),
                "{}: {} {} attempted/h against a bound of {} (capacity {} x availability {})",
                c.name,
                r.attempted_per_h(),
                b.stage.name(),
                bound,
                b.capacity_per_h,
                r.availability()
            );
            assert_eq!(
                b.stage,
                Stage::Weld,
                "the weld cycle is the longest service time"
            );
        }
    }

    #[test]
    fn yield_scrap_and_rework_are_fractions_of_what_completed() {
        for c in Config::cases() {
            let r = run(short(c), &seams());
            assert!((0.0..=1.0).contains(&r.scrap_rate()), "{}", c.name);
            assert!((0.0..=1.0).contains(&r.first_pass_yield()), "{}", c.name);
            assert!((0.0..=1.0).contains(&r.rework_fraction()), "{}", c.name);
            assert!(r.first_pass_yield() + r.rework_fraction() <= 1.0 + 1e-9);
            assert!(r.good_per_h() <= r.attempted_per_h() + 1e-9);
        }
    }

    #[test]
    fn the_same_seed_replays_bit_for_bit_and_another_seed_does_not() {
        let a = run(short(Config::cases()[1]), &seams());
        let b = run(short(Config::cases()[1]), &seams());
        assert_eq!(a.digest, b.digest);
        assert_eq!(a.good, b.good);
        assert_eq!(a.scrap_by_reason, b.scrap_by_reason);
        assert_eq!(a.makespan_s, b.makespan_s);
        let mut other = Config::cases()[1];
        other.seed = SEED + 1;
        let c = run(short(other), &seams());
        assert_ne!(a.digest, c.digest);
    }

    #[test]
    fn a_case_that_runs_one_job_still_prints_finite_kpis() {
        let mut c = Config::cases()[0];
        c.horizon_s = 0.5; // one arrival at t = 0, none at 1.8 s
        let r = run(c, &seams());
        assert_eq!(r.arrivals, 1);
        assert_eq!(r.completed, 1);
        assert!(r.attempted_per_h().is_finite() && r.attempted_per_h() > 0.0);
        assert!(r.scrap_rate().is_finite());
        assert!(
            r.station(Stage::Rework).capacity_per_h > 0.0 || r.station(Stage::Rework).served == 0
        );
    }

    #[test]
    fn an_empty_run_never_divides_by_nothing() {
        let r = run(Config::cases()[0].with_horizon(0.0), &seams());
        assert_eq!(r.arrivals, 0);
        assert_eq!(r.completed, 0);
        assert_eq!(r.makespan_s, 0.0);
        for k in &r.stations {
            assert_eq!(k.utilisation, 0.0);
            assert_eq!(k.queue_mean, 0.0);
            assert_eq!(k.wait_mean_s, 0.0);
        }
        assert_eq!(r.attempted_per_h(), 0.0);
        assert_eq!(r.scrap_rate(), 0.0);
        assert_eq!(r.first_pass_yield(), 0.0);
        assert_eq!(r.rework_per_100_good(), 0.0);
        assert_eq!(r.availability(), 1.0);
        assert_eq!(r.bottleneck().stage, Stage::Weld);
    }

    #[test]
    fn a_scrap_names_exactly_one_reason_and_they_partition_the_scrap() {
        for c in Config::cases() {
            let r = run(short(c), &seams());
            let named: usize = r.scrap_by_reason.iter().map(|(_, n)| n).sum();
            assert_eq!(named, r.scrap, "{}", c.name);
        }
    }

    #[test]
    fn every_case_of_the_page_is_distinct_in_what_it_shows() {
        let cases = Config::cases();
        assert_eq!(cases.len(), 4);
        let names: Vec<&str> = cases.iter().map(|c| c.name).collect();
        assert_eq!(names, ["takt", "seeded", "overload", "downtime"]);
        assert_eq!(cases[0].arrivals, Arrivals::Takt { interval_s: TAKT_S });
        assert_eq!(
            cases[1].arrivals,
            Arrivals::Poisson {
                mean_interval_s: TAKT_S
            }
        );
        assert_eq!(cases[2].arrivals.mean_interval_s(), OVERLOAD_TAKT_S);
        assert_eq!(cases[3].mtbf_s, Some(WELD_MTBF_S));
        assert!(cases[0].mtbf_s.is_none());
    }

    #[test]
    fn the_kpi_helpers_never_return_a_nan() {
        assert_eq!(frac(3, 0), 0.0);
        assert_eq!(frac_f(1.0, 0.0), 0.0);
        assert_eq!(per(1.0, 0), 0.0);
        assert_eq!(per_hour(1.0, 0.0), 0.0);
        assert_eq!(per_hour(2.0, 1.0), 2.0 * SECONDS_PER_HOUR);
    }

    #[test]
    fn the_takt_and_overload_cases_differ_only_in_their_arrival_rate() {
        let a = Config::cases()[0];
        let b = Config::cases()[2];
        assert_eq!(a.horizon_s, b.horizon_s);
        assert_eq!(a.mtbf_s, b.mtbf_s);
        assert_eq!(a.seed, b.seed);
        assert_ne!(a.arrivals, b.arrivals);
    }

    #[test]
    fn a_job_that_has_not_left_has_no_cycle_time() {
        let j = Job::new(0, 2.0);
        assert_eq!(j.cycle_s(), 0.0);
        assert_eq!(j.outcome, Outcome::InFlight);
        let mut k = Job::new(0, 2.0);
        k.exit_t = Some(5.5);
        assert!((k.cycle_s() - 3.5).abs() < 1e-12);
    }
}
