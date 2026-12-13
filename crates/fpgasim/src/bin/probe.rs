//! Scratch pad for mesh experiments: per-tile load, stage occupancy, steal
//! traffic and batch amortisation for every schedule variant.
use fpgasim::*;

fn main() {
    let config = SimConfig::default();
    let geom = config.geometry();
    let s = config.samples();
    for v in 0..config.schedule_variants {
        let r = run_mesh(&config, std::slice::from_ref(&s), v);
        let mut per_tile = vec![0usize; geom.tiles];
        for id in 0..r.tasks.len() {
            per_tile[r.exec_tile[id]] += 1;
        }
        let mut first = vec![u64::MAX; geom.stages];
        let mut last = vec![0u64; geom.stages];
        for (id, t) in r.tasks.iter().enumerate() {
            first[t.stage] = first[t.stage].min(r.start[id]);
            last[t.stage] = last[t.stage].max(r.finish[id]);
        }
        println!("v{v}: clocks {} stolen {} idle {} remote {} spread {} util {:.2}% latency_us {:.3} thr {:.0}",
            r.clocks, r.stolen, r.idle, r.remote_reads, r.max_stage_spread,
            r.utilization()*100.0, r.clocks as f64 / (config.clock_hz / 1.0e6),
            config.clock_hz / r.clocks as f64);
        println!("   per_tile {:?}", &per_tile[..]);
        println!("   stage first {:?}", &first[..]);
        println!("   stage last  {:?}", &last[..]);
    }
    // stage concurrency histogram for baseline
    let r = run_mesh(&config, std::slice::from_ref(&s), BASELINE_VARIANT);
    let mut hist = vec![0u64; geom.stages + 1];
    // recompute: count tasks retired per clock, and distinct stages per clock
    let mut per_clock: std::collections::BTreeMap<u64, (usize, u64)> = Default::default();
    for (id, t) in r.tasks.iter().enumerate() {
        let e = per_clock.entry(r.finish[id]).or_insert((0, 0));
        e.0 += 1;
        e.1 |= 1 << t.stage;
    }
    let clocks = *per_clock.keys().next_back().unwrap() + 1;
    for (_c, (_n, m)) in &per_clock {
        hist[m.count_ones() as usize] += 1;
    }
    println!(
        "baseline: {} clocks, stage-spread histogram {:?}",
        clocks,
        &hist[..]
    );
    println!(
        "idle tile-clocks {} = {:.1} clocks of {} tiles",
        r.idle,
        r.idle as f64 / geom.tiles as f64,
        geom.tiles
    );
    println!(
        "cross-tile reads {} of {} butterfly inputs",
        r.remote_reads,
        2 * geom.butterflies
    );
    // batch
    let batch: Vec<Vec<f64>> = (0..8).map(|_| s.clone()).collect();
    let b = run_mesh(&config, &batch, BASELINE_VARIANT);
    println!(
        "batch 8: total {} per-frame {:.2} stolen {}",
        b.clocks,
        b.clocks as f64 / 8.0,
        b.stolen
    );
    // the same experiment on a different mesh, without touching the model
    let small = SimConfig {
        n: 1024,
        tiles: 8,
        ..Default::default()
    };
    let rs = run_mesh(
        &small,
        std::slice::from_ref(&small.samples()),
        BASELINE_VARIANT,
    );
    println!(
        "1024/8: {} butterflies, {} clocks, {} stolen, util {:.2}%",
        small.geometry().butterflies,
        rs.clocks,
        rs.stolen,
        rs.utilization() * 100.0
    );
}
