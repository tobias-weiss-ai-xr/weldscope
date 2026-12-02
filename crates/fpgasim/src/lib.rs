//! # fpgasim â€” a Frostbite-style tile-mesh model of the WeldScope 2048-pt FFT
//!
//! **This is a model, not silicon.** Nothing here is synthesized, placed,
//! routed or measured: every number the crate reports is counted inside a
//! deterministic discrete-event simulation of an *architectural cartoon* of a
//! 4Ã—4 tile mesh. The crate exists to answer one question honestly â€” *can a
//! 16-tile mesh with local queues, work stealing and spatial pipelining
//! execute the 2048-point real FFT that `crates/core` needs inside the OCT
//! rate envelope, using a resource estimate that stays inside a plausible
//! FPGA budget?* â€” and to answer it with a contract that a reader can check:
//! the mesh output must agree with `realfft`'s R2C golden, and the result must
//! not depend on how the mesh happened to schedule the work.
//!
//! ## What is modelled
//!
//! * **Task graph.** An 11-stage radix-2 DIT FFT over 2048 real samples is
//!   `11 Ã— 1024 = 11 264` butterflies ([`BUTTERFLIES`]). Every butterfly is a
//!   task with two explicit dependencies: the tasks (or raw samples) that last
//!   wrote its two input elements. A task can only be issued when both inputs
//!   are ready, so the graph â€” not a global schedule â€” is what limits
//!   parallelism ([`task_graph`]).
//! * **Tile mesh.** 16 tiles in a 4Ã—4 grid ([`TILES`], [`TILE_GRID`]). Each
//!   tile owns a slice of the sample memory ([`TILE_MEM`] = 128 complex words)
//!   and its own [`VecDeque`] work queue. There is **no central scheduler**:
//!   [`TileMesh`] only advances the clock; every tile decides for itself
//!   whether to run its own ready task, steal from a neighbour with spare
//!   capacity, or park.
//! * **Spatial pipelining.** Nothing in the model serialises stages. A stage-1
//!   butterfly runs as soon as *its* two parents are done, so butterflies of
//!   many different stages are in flight in the same clock
//!   ([`RunStats::max_stage_spread`]).
//! * **Confluence.** Each element is written exactly once per frame and every
//!   butterfly computes `a Â± wÂ·b` from fixed inputs, so the numeric result is
//!   independent of the execution order. [`report`] verifies that by running
//!   the same FFT under [`SCHEDULE_VARIANTS`] different tile-assignment and
//!   steal-order seeds and requiring bit-identical output.
//! * **Golden contract.** The mesh output is compared against `realfft`'s R2C
//!   of the same 2048 samples; [`MAX_ABS_ERROR`] is the acceptance bound.
//! * **Timing.** One butterfly per tile per clock (4 real multiplies â‡’
//!   [`DSP_PER_TILE`] = 4 DSP48 per tile, [`DSP_TOTAL`] = 64). Clocks are
//!   counted, never assumed: `throughput = CLOCK_HZ / clocks`,
//!   `latency = latency_clocks / CLOCK_HZ`.
//!
//! ## What is *not* modelled (kept honest)
//!
//! * Arithmetic is `f64`. A real implementation would be fixed-point; the
//!   f64 model checks the *algorithm and the schedule*, not quantization.
//! * Network contention, BRAM ports, routing and clock gating are not
//!   simulated. Cross-tile reads are counted
//!   ([`RunStats::remote_reads`]) but cost no extra clock beyond the butterfly.
//! * `clocks` is a steady-state amortised figure (a batch of A-scans run
//!   back-to-back) and `latency_clocks` is measured on a single isolated
//!   A-scan; neither is a measured hardware latency.
//!
//! Reproducibility: the input samples come from a fixed LCG
//!   ([`sample_spectrum`]) and the schedule from a fixed variant index, so the
//!   same binary always prints the same JSON numbers.

#![forbid(unsafe_code)]

use std::collections::VecDeque;

use num_complex::Complex64;
use realfft::{RealFftPlanner, RealToComplex};

// ---------------------------------------------------------------------------
// Contract constants
// ---------------------------------------------------------------------------

/// Transform length. Mirrors `crates/core::SPEC_BINS` (and `PAD_LEN`).
pub const N: usize = 2048;
/// log2 of the transform length.
pub const LOG2_N: u32 = 11;
/// Radix-2 stages: 11.
pub const STAGES: usize = LOG2_N as usize;
/// Butterflies per stage: 1024.
pub const BINS: usize = N / 2;
/// Total butterflies per A-scan: 11 Ã— 1024 = 11 264 (Â§8.1 of the design doc).
pub const BUTTERFLIES: usize = STAGES * BINS;
/// Tiles in the mesh: 16, arranged as a 4Ã—4 grid.
pub const TILES: usize = 16;
/// Side length of the tile grid.
pub const TILE_GRID: usize = 4;
/// Complex words of local sample memory per tile (2048 / 16).
pub const TILE_MEM: usize = N / TILES;
/// Modelled clock: 250 MHz.
pub const CLOCK_HZ: f64 = 250.0e6;
/// Real multipliers per tile: one complex multiply = 4 real mults, so a tile
/// retires one butterfly per clock.
pub const DSP_PER_TILE: usize = 4;
/// Total DSP48 estimate for the mesh: 16 Ã— 4 = 64.
pub const DSP_TOTAL: usize = DSP_PER_TILE * TILES;
/// Largest allowed |mesh âˆ’ realfft| over the 1025 R2C outputs.
pub const MAX_ABS_ERROR: f64 = 1e-4;
/// 250 kHz A-scan preset (`config/presets/coaxial-oct-250khz.json`), 4 Âµs.
pub const RATE_PRESET_HZ: f64 = 250_000.0;
/// 312 kHz inline coherent imaging line rate (Webster et al. 2014), 3.2 Âµs.
pub const RATE_ICI_HZ: f64 = 312_000.0;
/// Both rate anchors that the report must satisfy.
pub const RATES_HZ: [f64; 2] = [RATE_PRESET_HZ, RATE_ICI_HZ];
/// A-scans run back-to-back for the steady-state throughput measurement.
pub const STEADY_STATE_FRAMES: usize = 8;
/// Number of tile-assignment / steal-order seeds compared for confluence.
pub const SCHEDULE_VARIANTS: usize = 4;
/// Sentinel for "no dependency" (input sample, ready at t = 0).
pub const NONE: u32 = u32::MAX;
/// Variant reported by [`report`] (fixed, so the numbers are reproducible).
pub const BASELINE_VARIANT: usize = 0;

// ---------------------------------------------------------------------------
// Task graph
// ---------------------------------------------------------------------------

/// One radix-2 butterfly of the 2048-point FFT.
///
/// `lo` and `hi` are element indices in the (natural-order) output array;
/// the butterfly computes `x[lo] Â± wÂ·x[hi]` in place, with
/// `w = exp(-2Ï€iÂ·twiddle / 2^(stage+1))`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Butterfly {
    /// Stage 0..11 (0 = first, operates on the bit-reversed input).
    pub stage: usize,
    /// Element index of the `a` input/output.
    pub lo: usize,
    /// Element index of the `b` input/output (`lo + 2^stage`).
    pub hi: usize,
    /// Twiddle index within the stage.
    pub twiddle: usize,
    /// Tasks that produced `lo` and `hi`; [`NONE`] means "raw input sample".
    pub deps: [u32; 2],
}

/// Bit-reverse an `n`-bit index.
pub fn bit_reverse(mut i: usize, bits: u32) -> usize {
    let mut r = 0usize;
    for _ in 0..bits {
        r = (r << 1) | (i & 1);
        i >>= 1;
    }
    r
}

/// Build the 11 264-butterfly task graph of one 2048-point radix-2 DIT FFT.
///
/// Elements are addressed in natural output order; the input is loaded
/// bit-reversed ([`bit_reverse`]), so stage `s` pairs `lo` and `lo + 2^s`
/// inside aligned blocks of size `2^(s+1)`. Each element is written by exactly
/// one butterfly per stage, so `deps` is exact and the graph is a DAG.
pub fn task_graph() -> Vec<Butterfly> {
    let mut writer = vec![NONE; N];
    let mut tasks = Vec::with_capacity(BUTTERFLIES);
    for stage in 0..STAGES {
        let m = 1usize << stage;
        let mut start = 0usize;
        while start < N {
            for twiddle in 0..m {
                let lo = start + twiddle;
                let hi = lo + m;
                let id = tasks.len() as u32;
                let deps = [writer[lo], writer[hi]];
                writer[lo] = id;
                writer[hi] = id;
                tasks.push(Butterfly {
                    stage,
                    lo,
                    hi,
                    twiddle,
                    deps,
                });
            }
            start += 2 * m;
        }
    }
    debug_assert_eq!(tasks.len(), BUTTERFLIES);
    tasks
}

/// Per-stage twiddle tables: `twiddles[s][j] = exp(-2Ï€iÂ·j / 2^(s+1))`.
///
/// Precomputing them once per stage (not per task) is what makes the result
/// independent of the execution order: every butterfly multiplies by exactly
/// the same `f64` pair whichever tile runs it.
pub fn twiddle_tables() -> Vec<Vec<Complex64>> {
    (0..STAGES)
        .map(|stage| {
            let m = 1usize << stage;
            (0..m)
                .map(|j| {
                    Complex64::from_polar(1.0, -std::f64::consts::PI * j as f64 / m as f64)
                })
                .collect()
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Tile mesh
// ---------------------------------------------------------------------------

/// Which tile owns element `e`: contiguous 128-word slices of local memory.
pub fn tile_of(element: usize) -> usize {
    element / TILE_MEM
}

/// Which slot of its tile's local memory holds element `e`.
pub fn slot_of(element: usize) -> usize {
    element % TILE_MEM
}

/// Manhattan neighbours of a tile in the 4Ã—4 grid (edges are not wrapped:
/// a corner tile has two neighbours, an edge tile three).
pub fn neighbours(tile: usize) -> Vec<usize> {
    let (row, col) = (tile / TILE_GRID, tile % TILE_GRID);
    let mut n = Vec::with_capacity(4);
    if row > 0 {
        n.push(tile - TILE_GRID);
    }
    if row + 1 < TILE_GRID {
        n.push(tile + TILE_GRID);
    }
    if col > 0 {
        n.push(tile - 1);
    }
    if col + 1 < TILE_GRID {
        n.push(tile + 1);
    }
    n
}

/// A butterfly instantiated for one A-scan frame, with its home tile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Task {
    /// Which A-scan this butterfly belongs to.
    pub frame: usize,
    /// FFT stage.
    pub stage: usize,
    /// Element index of the `a` input/output.
    pub lo: usize,
    /// Element index of the `b` input/output.
    pub hi: usize,
    /// Twiddle index within the stage.
    pub twiddle: usize,
    /// Tile whose local queue the task is pushed to when it becomes ready.
    pub home: usize,
    /// Global task ids of the two producers ([`NONE`] = raw sample).
    pub deps: [u32; 2],
}

/// Butterflies per placement block: one tile's worth of work (128 = the
/// number of butterflies a tile can hold in local memory).
pub const PLACEMENT_BLOCK: usize = TILE_MEM;

/// Home-tile assignment for a butterfly, i.e. the "tile assignment seed".
///
/// A butterfly of a cross-tile stage writes one output into the tile that owns
/// `lo` and one into the tile that owns `hi`, so either tile is a legal home.
/// Where it is homed is the only placement freedom the model has.
///
/// * `0` - **blocked alternation** (reported baseline): butterflies are dealt
///   in blocks of [`PLACEMENT_BLOCK`] alternately to the lower-output and the
///   upper-output tile. The cross-tile stages are balanced over the whole mesh
///   (no tile is structurally overloaded) but *bursty* in time, which is what
///   makes the steal path do real work and puts several stages in flight at
///   once. Intra-tile stages (`lo` and `hi` on the same tile) are data-local.
/// * `1` - **data-local**: always the lower element's tile, i.e. "compute
///   where the data is". Structurally overloaded on the tiles that own the
///   low half of the array at the late stages; stealing recovers most of it.
/// * `2` - data-local on the upper element's tile (the mirror image).
/// * `3` - **scattered**: a fixed hash of `(stage, twiddle)`. Every read
///   crosses the mesh, so it maximizes network traffic - a deliberately bad
///   placement that exercises the scheduler.
///
/// All four produce byte-identical output ([`report`] asserts it); only the
/// timing, the steal count and the cross-tile traffic differ.
pub fn home_tile(stage: usize, lo: usize, hi: usize, twiddle: usize, variant: usize) -> usize {
    let (t_lo, t_hi) = (tile_of(lo), tile_of(hi));
    match variant % SCHEDULE_VARIANTS {
        0 => {
            if (twiddle / PLACEMENT_BLOCK) % 2 == 0 {
                t_lo
            } else {
                t_hi
            }
        }
        1 => t_lo,
        2 => t_hi,
        _ => (stage.wrapping_mul(2_654_435_761) ^ twiddle.wrapping_mul(40_503)) % TILES,
    }
}

/// Steal-order seed: each tile scans its neighbours in a rotated (and, for odd
/// variants, reversed) order. Different seeds give different steal decisions
/// and hence different schedules â€” the confluence test rests on that.
fn steal_order(tile: usize, variant: usize) -> Vec<usize> {
    let mut n = neighbours(tile);
    if n.is_empty() {
        return n;
    }
    if variant % 2 == 1 {
        n.reverse();
    }
    let rot = (tile + variant * 3) % n.len();
    n.rotate_left(rot);
    n
}

/// Order in which tiles are given their clock slot within a tick.
fn tile_order(variant: usize) -> Vec<usize> {
    let mut order: Vec<usize> = (0..TILES).collect();
    order.rotate_left((variant * 5) % TILES);
    order
}

/// Everything the simulation counted for one mesh run.
#[derive(Clone, Debug)]
pub struct RunStats {
    /// Clocks until the last task of the batch retired. For a single-frame
    /// run this *is* the A-scan latency in clocks.
    pub clocks: u64,
    /// Tasks retired by a tile other than their home tile.
    pub stolen: u64,
    /// Tile-clocks in which a tile had no own work and could not steal.
    pub idle: u64,
    /// Cross-tile input reads (an input living in another tile's memory).
    pub remote_reads: u64,
    /// Butterflies actually executed (== tasks in the graph).
    pub executed: usize,
    /// Largest number of *different* FFT stages retired in the same clock.
    pub max_stage_spread: usize,
    /// Retired butterflies per stage.
    pub per_stage: Vec<usize>,
    /// Issue clock of every task (global id order).
    pub start: Vec<u64>,
    /// Retire clock of every task (global id order).
    pub finish: Vec<u64>,
    /// Tile that actually executed every task (home tile unless stolen).
    pub exec_tile: Vec<usize>,
    /// The task instances that were run.
    pub tasks: Vec<Task>,
    /// Mesh output: one vector of 1025 complex bins per frame.
    pub bins: Vec<Vec<Complex64>>,
}

impl RunStats {
    /// Fraction of tile-clocks that retired a butterfly.
    pub fn utilization(&self) -> f64 {
        let slots = self.clocks as f64 * TILES as f64;
        if slots == 0.0 {
            0.0
        } else {
            self.executed as f64 / slots
        }
    }

    /// Verify the dependency contract of the recorded schedule: every task
    /// must have been issued *strictly after* both of its producers retired,
    /// and no task may run twice. Returns the first violation as a string.
    pub fn check_dependencies(&self) -> Result<(), String> {
        let mut seen = vec![false; self.tasks.len()];
        for (id, task) in self.tasks.iter().enumerate() {
            let id = id as u32;
            if self.start[id as usize] > self.finish[id as usize] {
                return Err(format!("task {id} started after it finished"));
            }
            if seen[id as usize] {
                return Err(format!("task {id} executed twice"));
            }
            seen[id as usize] = true;
            for dep in task.deps {
                if dep == NONE {
                    continue;
                }
                if self.start[id as usize] <= self.finish[dep as usize] {
                    return Err(format!(
                        "task {id} (stage {}) issued at clock {} but producer {dep} \
                         retired at clock {}",
                        task.stage, self.start[id as usize], self.finish[dep as usize]
                    ));
                }
            }
        }
        Ok(())
    }

    /// Work stealing is neighbour-only: every task runs on its home tile or on
    /// a tile adjacent to it in the 4x4 grid. No remote "any tile" pool.
    pub fn check_steal_locality(&self) -> Result<(), String> {
        for (id, task) in self.tasks.iter().enumerate() {
            let ran_on = self.exec_tile[id];
            if ran_on == task.home {
                continue;
            }
            if !neighbours(task.home).contains(&ran_on) {
                return Err(format!(
                    "task {id} homed on tile {} ran on non-neighbour tile {ran_on}",
                    task.home
                ));
            }
        }
        Ok(())
    }

    /// A tile retires at most one butterfly per clock (4 DSP48 per tile).
    pub fn check_tile_serialisation(&self) -> Result<(), String> {
        let mut per_tick = std::collections::HashMap::new();
        for (id, _task) in self.tasks.iter().enumerate() {
            let key = (self.exec_tile[id], self.finish[id]);
            *per_tick.entry(key).or_insert(0usize) += 1;
        }
        for ((tile, clock), count) in per_tick {
            if count > 1 {
                return Err(format!("tile {tile} retired {count} tasks in clock {clock}"));
            }
        }
        Ok(())
    }
}

/// The mesh itself: 16 tiles, each with a local queue and local memory.
///
/// There is deliberately no scheduler object here. [`TileMesh::tick`] only
/// advances the clock; every tile makes its own decision in
/// [`TileMesh::step`].
pub struct TileMesh {
    tasks: Vec<Task>,
    succ: Vec<u32>,
    succ_off: Vec<u32>,
    remaining: Vec<u32>,
    queues: Vec<VecDeque<u32>>,
    /// Local sample memory: `[frame][tile][slot]`.
    mem: Vec<Vec<Vec<Complex64>>>,
    twiddles: Vec<Vec<Complex64>>,
    tile_order: Vec<usize>,
    nbr_order: Vec<Vec<usize>>,
    start: Vec<u64>,
    finish: Vec<u64>,
    exec_tile: Vec<usize>,
    stolen: u64,
    idle: u64,
    remote_reads: u64,
    max_stage_spread: usize,
    per_stage: Vec<usize>,
}

impl TileMesh {
    /// Instantiate the mesh for `frames` A-scans (all samples available at
    /// clock 0) under tile-assignment / steal-order seed `variant`.
    pub fn new(frames: &[Vec<f64>], variant: usize) -> Self {
        assert!(
            frames.iter().all(|f| f.len() == N),
            "every frame must hold {N} real samples"
        );
        let template = task_graph();
        let ntasks = template.len() * frames.len();

        // Successor lists in CSR form.
        let mut remaining = vec![0u32; ntasks];
        let mut tasks = Vec::with_capacity(ntasks);
        let mut mem = Vec::with_capacity(frames.len());
        for (f, samples) in frames.iter().enumerate() {
            let base = f * template.len();
            for b in &template {
                let id = tasks.len() as u32;
                let deps = [
                    if b.deps[0] == NONE { NONE } else { b.deps[0] + base as u32 },
                    if b.deps[1] == NONE { NONE } else { b.deps[1] + base as u32 },
                ];
                for d in deps {
                    if d != NONE {
                        remaining[id as usize] += 1;
                    }
                }
                tasks.push(Task {
                    frame: f,
                    stage: b.stage,
                    lo: b.lo,
                    hi: b.hi,
                    twiddle: b.twiddle,
                    home: home_tile(b.stage, b.lo, b.hi, b.twiddle, variant),
                    deps,
                });
            }
            // Local memory, loaded bit-reversed so that stage 0 reads samples.
            let mut tile_mem = vec![vec![Complex64::new(0.0, 0.0); TILE_MEM]; TILES];
            for e in 0..N {
                let v = samples[bit_reverse(e, LOG2_N)];
                tile_mem[tile_of(e)][slot_of(e)] = Complex64::new(v, 0.0);
            }
            mem.push(tile_mem);
        }
        // Successor CSR: succ_off[d]..succ_off[d+1] lists the tasks that wait
        // on producer d. This is the only "global" structure in the model and
        // it is static data, not a scheduler.
        let mut succ_off = vec![0u32; ntasks + 1];
        for t in &tasks {
            for d in t.deps {
                if d != NONE {
                    succ_off[d as usize + 1] += 1;
                }
            }
        }
        for i in 0..ntasks {
            succ_off[i + 1] += succ_off[i];
        }
        let mut succ = vec![NONE; succ_off[ntasks] as usize];
        let mut fill = succ_off.clone();
        for (id, t) in tasks.iter().enumerate() {
            for d in t.deps {
                if d != NONE {
                    succ[fill[d as usize] as usize] = id as u32;
                    fill[d as usize] += 1;
                }
            }
        }

        // Every task with no producer is ready at clock 0.
        let mut queues: Vec<VecDeque<u32>> = (0..TILES).map(|_| VecDeque::new()).collect();
        for (id, t) in tasks.iter().enumerate() {
            if remaining[id] == 0 {
                queues[t.home].push_back(id as u32);
            }
        }

        Self {
            tasks,
            succ,
            succ_off,
            remaining,
            queues,
            mem,
            twiddles: twiddle_tables(),
            tile_order: tile_order(variant),
            nbr_order: (0..TILES).map(|t| steal_order(t, variant)).collect(),
            start: vec![0; ntasks],
            finish: vec![0; ntasks],
            exec_tile: vec![usize::MAX; ntasks],
            stolen: 0,
            idle: 0,
            remote_reads: 0,
            max_stage_spread: 0,
            per_stage: vec![0; STAGES],
        }
    }

    /// One tile's decision for this clock: own ready work, else steal, else
    /// park. This is the whole scheduling policy â€” there is no global view.
    /// Returns the stage that was retired, if any.
    fn step(&mut self, tile: usize, clock: u64, newly_ready: &mut Vec<u32>) -> Option<usize> {
        if let Some(id) = self.queues[tile].pop_front() {
            return Some(self.execute(tile, id, clock, newly_ready));
        }
        let n = self.nbr_order[tile].len();
        for i in 0..n {
            let victim = self.nbr_order[tile][i];
            // "Spare capacity": the victim keeps one task for itself.
            if self.queues[victim].len() > 1 {
                if let Some(id) = self.queues[victim].pop_back() {
                    self.stolen += 1;
                    return Some(self.execute(tile, id, clock, newly_ready));
                }
            }
        }
        self.idle += 1;
        None
    }

    /// Retire one butterfly on `tile`. Outputs are visible to dependants only
    /// from the *next* clock (a butterfly takes one clock).
    fn execute(&mut self, tile: usize, id: u32, clock: u64, newly_ready: &mut Vec<u32>) -> usize {
        let task = self.tasks[id as usize];
        let w = self.twiddles[task.stage][task.twiddle];
        let (t_lo, s_lo) = (tile_of(task.lo), slot_of(task.lo));
        let (t_hi, s_hi) = (tile_of(task.hi), slot_of(task.hi));
        if t_lo != tile {
            self.remote_reads += 1;
        }
        if t_hi != tile {
            self.remote_reads += 1;
        }
        let frame = &mut self.mem[task.frame];
        let a = frame[t_lo][s_lo];
        let b = frame[t_hi][s_hi];
        frame[t_lo][s_lo] = a + w * b;
        frame[t_hi][s_hi] = a - w * b;

        self.start[id as usize] = clock;
        self.finish[id as usize] = clock;
        self.exec_tile[id as usize] = tile;
        self.per_stage[task.stage] += 1;
        let (lo, hi) = (self.succ_off[id as usize], self.succ_off[id as usize + 1]);
        for s in &self.succ[lo as usize..hi as usize] {
            let r = &mut self.remaining[*s as usize];
            *r -= 1;
            if *r == 0 {
                newly_ready.push(*s);
            }
        }
        task.stage
    }

    /// Advance the mesh by one clock. Returns how many tiles retired work and
    /// the bitmask of FFT stages that were active in this clock.
    fn tick(&mut self, clock: u64, newly_ready: &mut Vec<u32>) -> (usize, u32) {
        newly_ready.clear();
        let mut mask = 0u32;
        let mut retired = 0usize;
        let order = std::mem::take(&mut self.tile_order);
        for tile in &order {
            if let Some(stage) = self.step(*tile, clock, newly_ready) {
                retired += 1;
                mask |= 1 << stage;
            }
        }
        self.tile_order = order;
        // Newly ready tasks enter their *home* tile's queue at the clock edge.
        for id in newly_ready.iter() {
            let home = self.tasks[*id as usize].home;
            self.queues[home].push_back(*id);
        }
        (retired, mask)
    }

    /// Run to completion and return everything that was counted.
    pub fn run(mut self) -> RunStats {
        let total = self.tasks.len();
        let mut newly_ready: Vec<u32> = Vec::with_capacity(64);
        let mut clock = 0u64;
        let mut done = 0usize;
        while done < total {
            let (retired, mask) = self.tick(clock, &mut newly_ready);
            self.max_stage_spread = self.max_stage_spread.max(mask.count_ones() as usize);
            done += retired;
            clock += 1;
        }
        let bins = self
            .mem
            .iter()
            .map(|frame_mem| {
                (0..=BINS)
                    .map(|e| frame_mem[tile_of(e)][slot_of(e)])
                    .collect::<Vec<Complex64>>()
            })
            .collect();
        RunStats {
            clocks: clock,
            stolen: self.stolen,
            idle: self.idle,
            remote_reads: self.remote_reads,
            executed: done,
            max_stage_spread: self.max_stage_spread,
            per_stage: self.per_stage.clone(),
            start: self.start,
            finish: self.finish,
            exec_tile: self.exec_tile,
            tasks: self.tasks,
            bins,
        }
    }
}

/// Simulate `frames` A-scans on the 4Ã—4 mesh under schedule seed `variant`.
pub fn simulate(frames: &[Vec<f64>], variant: usize) -> RunStats {
    TileMesh::new(frames, variant).run()
}

// ---------------------------------------------------------------------------
// Stimulus and golden
// ---------------------------------------------------------------------------

/// Deterministic synthetic OCT-like spectrum (2048 real samples, peak |x| = 1).
///
/// A keyhole-like cosine at bin 300, a weaker second interface at bin 700 and
/// a low-frequency term, Hann-windowed and with a little LCG noise â€” the same
/// shape `crates/core`'s tests use. The generator is a fixed LCG, so the
/// samples (and therefore every reported number) are reproducible.
pub fn sample_spectrum(seed: u64) -> Vec<f64> {
    let mut state = seed ^ 0x9E37_79B9_7F4A_7C15;
    let mut lcg = move || {
        state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        ((state >> 11) as f64 / (1u64 << 53) as f64) * 2.0 - 1.0
    };
    let two_pi = std::f64::consts::TAU;
    let mut out = vec![0.0f64; N];
    for i in 0..N {
        let t = i as f64 / N as f64;
        let hann = 0.5 * (1.0 - (two_pi * i as f64 / N as f64).cos());
        let v = (two_pi * 300.0 * t).cos()
            + 0.45 * (two_pi * 700.0 * t).cos()
            + 0.25 * (two_pi * 45.0 * t).cos()
            + 0.02 * lcg();
        out[i] = v * hann;
    }
    let peak = out.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    for v in &mut out {
        *v /= peak;
    }
    out
}

/// `realfft` R2C golden for the same 2048 real samples: 1025 complex bins
/// (1024 complex bins plus the real Nyquist bin).
pub fn golden_r2c(samples: &[f64]) -> Vec<Complex64> {
    assert_eq!(samples.len(), N, "golden needs {N} samples");
    let mut planner = RealFftPlanner::<f64>::new();
    let plan: std::sync::Arc<dyn RealToComplex<f64>> = planner.plan_fft_forward(N);
    let mut input = samples.to_vec();
    let mut output = vec![Complex64::new(0.0, 0.0); plan.complex_len()];
    plan.process(&mut input, &mut output)
        .expect("realfft R2C on a length-2048 input");
    output
}

/// Largest absolute difference between two complex spectra.
pub fn max_abs_error(a: &[Complex64], b: &[Complex64]) -> f64 {
    a.iter()
        .zip(b.iter())
        .map(|(x, y)| (x - y).norm())
        .fold(0.0f64, f64::max)
}

/// Bit-for-bit equality of two complex spectra (the confluence check).
pub fn bit_identical(a: &[Complex64], b: &[Complex64]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b.iter()).all(|(x, y)| {
            x.re.to_bits() == y.re.to_bits() && x.im.to_bits() == y.im.to_bits()
        })
}

// ---------------------------------------------------------------------------
// Report
// ---------------------------------------------------------------------------

/// One row of the `rates` array: what the mesh does at one A-scan rate.
pub fn rate_row(rate_hz: f64, clocks: u64, latency_clocks: u64) -> serde_json::Value {
    serde_json::json!({
        "rate_hz": rate_hz as u64,
        "frame_us": 1.0e6 / rate_hz,
        "clocks_per_ascan": clocks,
        "throughput_ascans_per_s": CLOCK_HZ / clocks as f64,
        "latency_clocks": latency_clocks,
        "latency_us": latency_clocks as f64 / CLOCK_HZ * 1.0e6,
        "meets_rate": CLOCK_HZ / clocks as f64 >= rate_hz
            && latency_clocks as f64 / CLOCK_HZ * 1.0e6 <= 1.0e6 / rate_hz,
    })
}

/// Run the whole contract and return the report as a JSON object.
///
/// * `clocks` is the **steady-state** cost: a batch of
///   [`STEADY_STATE_FRAMES`] A-scans is run back-to-back and the makespan is
///   divided by the batch size.
/// * `latency_clocks` is measured on a **single isolated A-scan** (first
///   sample available at clock 0 â†’ last bin written).
/// * `deterministic` compares all [`SCHEDULE_VARIANTS`] schedules bit-for-bit.
pub fn report() -> serde_json::Value {
    let samples = sample_spectrum(0x5EED_2048);
    let golden = golden_r2c(&samples);

    // Latency: one A-scan alone on the mesh.
    let single = simulate(std::slice::from_ref(&samples), BASELINE_VARIANT);
    let latency_clocks = single.clocks;

    // Throughput: STEADY_STATE_FRAMES A-scans back-to-back.
    let batch: Vec<Vec<f64>> = (0..STEADY_STATE_FRAMES).map(|_| samples.clone()).collect();
    let steady = simulate(&batch, BASELINE_VARIANT);
    let clocks = (steady.clocks as f64 / STEADY_STATE_FRAMES as f64).ceil() as u64;

    // Confluence: the same FFT under different tile/steal seeds.
    let variants: Vec<RunStats> = (0..SCHEDULE_VARIANTS)
        .map(|v| simulate(std::slice::from_ref(&samples), v))
        .collect();
    let deterministic = variants
        .iter()
        .all(|r| bit_identical(&r.bins[0], &single.bins[0]));

    let max_abs_error = max_abs_error(&single.bins[0], &golden);
    // Steals of the reported (baseline) single-A-scan run.
    let stolen = single.stolen;

    serde_json::json!({
        "butterflies": BUTTERFLIES,
        "tiles": TILES,
        "stolen": stolen,
        "clocks": clocks,
        "latency_clocks": latency_clocks,
        "dsp": DSP_TOTAL,
        "deterministic": deterministic,
        "max_abs_error": max_abs_error,
        "schedule_variants": SCHEDULE_VARIANTS,
        "rates": RATES_HZ
            .iter()
            .map(|r| rate_row(*r, clocks, latency_clocks))
            .collect::<Vec<_>>(),
    })
}

/// [`report`] as a compact single-line string (what `--report` prints).
pub fn report_string() -> String {
    report().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn samples() -> Vec<f64> {
        sample_spectrum(0x5EED_2048)
    }

    /// 11 stages Ã— 1024 butterflies, 16 tiles â€” the shape the design doc
    /// (Â§8.1) derives from `crates/core`.
    #[test]
    fn graph_has_11264_butterflies_on_16_tiles() {
        let g = task_graph();
        assert_eq!(g.len(), BUTTERFLIES);
        assert_eq!(BUTTERFLIES, 11_264);
        assert_eq!(STAGES * BINS, 11_264);
        for stage in 0..STAGES {
            assert_eq!(
                g.iter().filter(|b| b.stage == stage).count(),
                BINS,
                "stage {stage} must hold 1024 butterflies"
            );
        }
        assert_eq!(TILES, 16);
        assert_eq!(TILE_GRID * TILE_GRID, TILES);
        assert_eq!(TILE_MEM * TILES, N);
        assert_eq!(DSP_TOTAL, 64);
        // Every element is written exactly once per stage.
        let mut writes = vec![0usize; N];
        for b in &g {
            writes[b.lo] += 1;
            writes[b.hi] += 1;
        }
        assert!(writes.iter().all(|&w| w == STAGES));
    }

    /// The mesh reproduces realfft's R2C golden well inside 1e-4.
    #[test]
    fn agrees_with_realfft_golden() {
        let s = samples();
        let mesh = simulate(std::slice::from_ref(&s), BASELINE_VARIANT);
        let golden = golden_r2c(&s);
        assert_eq!(mesh.bins[0].len(), BINS + 1);
        assert_eq!(golden.len(), BINS + 1);
        let err = max_abs_error(&mesh.bins[0], &golden);
        assert!(err <= MAX_ABS_ERROR, "max abs error {err:e} > {MAX_ABS_ERROR}");
        // Sanity: the synthetic keyhole peak lands in bin 300.
        let peak = mesh.bins[0]
            .iter()
            .enumerate()
            .take(BINS)
            .max_by(|a, b| a.1.norm().partial_cmp(&b.1.norm()).unwrap())
            .unwrap();
        assert!((peak.0 as i32 - 300).abs() <= 1, "peak at bin {}", peak.0);
    }

    /// Confluence: different tile assignments and steal orders must give
    /// byte-identical output, not merely the same value within a tolerance.
    #[test]
    fn deterministic_across_schedules() {
        let s = samples();
        let runs: Vec<RunStats> = (0..SCHEDULE_VARIANTS)
            .map(|v| simulate(std::slice::from_ref(&s), v))
            .collect();
        assert!(SCHEDULE_VARIANTS >= 3);
        for (i, r) in runs.iter().enumerate() {
            for (j, other) in runs.iter().enumerate().skip(i + 1) {
                assert!(
                    bit_identical(&r.bins[0], &other.bins[0]),
                    "variants {i} and {j} disagree"
                );
            }
        }
        // The schedules really are different: the steal counts differ.
        let mut counts: Vec<u64> = runs.iter().map(|r| r.stolen).collect();
        counts.sort_unstable();
        counts.dedup();
        assert!(counts.len() >= 2, "variants produced identical schedules");
    }

    /// No butterfly may run before both of its inputs are ready.
    #[test]
    fn respects_dependencies() {
        let s = samples();
        let run = simulate(std::slice::from_ref(&s), BASELINE_VARIANT);
        run.check_dependencies().expect("dependency violation");
        run.check_tile_serialisation().expect("tile retired two tasks in one clock");
        run.check_steal_locality().expect("a steal left the neighbourhood");
        assert_eq!(run.executed, BUTTERFLIES);
        // Stage s cannot start before stage s-1 produced something.
        let mut first_start = vec![u64::MAX; STAGES];
        for (id, t) in run.tasks.iter().enumerate() {
            first_start[t.stage] = first_start[t.stage].min(run.start[id]);
        }
        for s in 1..STAGES {
            assert!(first_start[s] >= 1, "stage {s} started at clock 0");
        }
        assert!(first_start[STAGES - 1] > first_start[0]);
    }

    /// Spatial pipelining: many stages are genuinely in flight at once, and
    /// the tiles do real work (steals happen, nothing deadlocks).
    #[test]
    fn spatially_pipelined() {
        let s = samples();
        let run = simulate(std::slice::from_ref(&s), BASELINE_VARIANT);
        assert!(
            run.max_stage_spread >= 3,
            "only {} stages overlapped",
            run.max_stage_spread
        );
        assert!(run.stolen > 0, "no work stealing happened");
        assert!(run.remote_reads > 0, "no cross-tile reads happened");
        assert!(run.utilization() > 0.8, "utilization {}", run.utilization());
    }

    /// Timing and resource limits at 250 kHz and 312 kHz.
    #[test]
    fn timing_inside_rate_envelope() {
        let s = samples();
        let single = simulate(std::slice::from_ref(&s), BASELINE_VARIANT);
        let batch: Vec<Vec<f64>> = (0..STEADY_STATE_FRAMES).map(|_| s.clone()).collect();
        let steady = simulate(&batch, BASELINE_VARIANT);
        let clocks = (steady.clocks as f64 / STEADY_STATE_FRAMES as f64).ceil() as u64;
        let latency_clocks = single.clocks;

        assert_eq!(DSP_TOTAL, 64);
        assert!(DSP_TOTAL <= 900, "DSP48 estimate above the 900 budget");
        for rate in RATES_HZ {
            let frame_us = 1.0e6 / rate;
            let throughput = CLOCK_HZ / clocks as f64;
            let latency_us = latency_clocks as f64 / CLOCK_HZ * 1.0e6;
            assert!(
                throughput >= rate,
                "throughput {throughput:.0} < {rate} A-scans/s"
            );
            assert!(
                latency_us <= frame_us,
                "latency {latency_us:.3} us > frame {frame_us:.3} us at {rate} Hz"
            );
        }
        // The work floor: 11 264 butterflies / 16 tiles = 704 clocks.
        assert!(clocks >= 704, "clocks below the resource floor");
    }

    /// The published report satisfies the same limits and is reproducible.
    #[test]
    fn report_is_reproducible_and_bounded() {
        let a = report();
        let b = report();
        assert_eq!(a, b, "report is not reproducible");
        assert_eq!(a["butterflies"], BUTTERFLIES);
        assert_eq!(a["tiles"], TILES);
        assert_eq!(a["dsp"], DSP_TOTAL);
        assert_eq!(a["deterministic"], true);
        assert!(a["max_abs_error"].as_f64().unwrap() <= MAX_ABS_ERROR);
        assert!(a["schedule_variants"].as_u64().unwrap() >= 3);
        let rates = a["rates"].as_array().unwrap();
        assert_eq!(rates.len(), 2);
        for row in rates {
            let rate = row["rate_hz"].as_f64().unwrap();
            assert!(row["throughput_ascans_per_s"].as_f64().unwrap() >= rate);
            assert!(row["latency_us"].as_f64().unwrap() <= 1.0e6 / rate);
        }
    }

    /// An impulse in, a flat spectrum out: a transform-independent check that
    /// the bit-reversed load, the twiddle tables and the graph are consistent.
    #[test]
    fn impulse_transforms_to_flat_spectrum() {
        let mut s = vec![0.0; N];
        s[0] = 1.0;
        let mesh = simulate(std::slice::from_ref(&s), BASELINE_VARIANT);
        for (k, bin) in mesh.bins[0].iter().enumerate() {
            assert!(
                (*bin - Complex64::new(1.0, 0.0)).norm() < 1e-9,
                "bin {k} = {bin}, expected 1+0i"
            );
        }
    }

    /// A batch of A-scans is independent: every frame reproduces the
    /// single-A-scan result bit-for-bit.
    #[test]
    fn batch_frames_are_independent() {
        let s = sample_spectrum(0xC0FF_EE01);
        let single = simulate(std::slice::from_ref(&s), BASELINE_VARIANT);
        let batch: Vec<Vec<f64>> = (0..4).map(|_| s.clone()).collect();
        let multi = simulate(&batch, BASELINE_VARIANT);
        assert_eq!(multi.bins.len(), 4);
        assert_eq!(multi.executed, 4 * BUTTERFLIES);
        for (f, bins) in multi.bins.iter().enumerate() {
            assert!(bit_identical(bins, &single.bins[0]), "frame {f} differs");
        }
        // Amortised over the batch, an A-scan never costs more clocks than on
        // an empty mesh.
        assert!(multi.clocks as f64 / 4.0 <= single.clocks as f64 + 1.0);
    }

    /// Placement is a real design knob: the data-local placement is measurably
    /// slower than the blocked one, and both are correct. This is the finding
    /// that §10 of the design doc reports.
    #[test]
    fn placement_changes_timing_not_the_answer() {
        let s = sample_spectrum(0x5EED_2048);
        let blocked = simulate(std::slice::from_ref(&s), 0);
        let local = simulate(std::slice::from_ref(&s), 1);
        let scattered = simulate(std::slice::from_ref(&s), 3);
        assert!(bit_identical(&blocked.bins[0], &local.bins[0]));
        assert!(bit_identical(&blocked.bins[0], &scattered.bins[0]));
        assert!(local.clocks > blocked.clocks);
        assert!(scattered.clocks > blocked.clocks);
        assert!(scattered.remote_reads > local.remote_reads);
    }

    /// The golden generator itself is deterministic and normalised.
    #[test]
    fn samples_are_reproducible() {
        let a = sample_spectrum(7);
        let b = sample_spectrum(7);
        assert_eq!(a.len(), N);
        assert!(a.iter().zip(b.iter()).all(|(x, y)| x.to_bits() == y.to_bits()));
        assert!(!(a == sample_spectrum(8)), "different seeds must differ");
        let peak = a.iter().fold(0.0f64, |m, v| m.max(v.abs()));
        assert!((peak - 1.0).abs() < 1e-12, "peak {peak}");
    }
}
