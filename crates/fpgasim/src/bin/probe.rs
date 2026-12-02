use fpgasim::*;
fn main() {
    let s = sample_spectrum(0x5EED_2048);
    for v in 0..4 {
        let r = simulate(std::slice::from_ref(&s), v);
        let mut per_tile = [0usize; 16];
        for id in 0..r.tasks.len() { per_tile[r.exec_tile[id]] += 1; }
        let mut first = [u64::MAX; 11];
        let mut last = [0u64; 11];
        for (id, t) in r.tasks.iter().enumerate() {
            first[t.stage] = first[t.stage].min(r.start[id]);
            last[t.stage] = last[t.stage].max(r.finish[id]);
        }
        println!("v{v}: clocks {} stolen {} idle {} remote {} spread {} util {:.2}% latency_us {:.3} thr {:.0}",
            r.clocks, r.stolen, r.idle, r.remote_reads, r.max_stage_spread,
            r.utilization()*100.0, r.clocks as f64/250.0, 250.0e6/r.clocks as f64);
        println!("   per_tile {:?}", &per_tile[..]);
        println!("   stage first {:?}", &first[..]);
        println!("   stage last  {:?}", &last[..]);
    }
    // stage concurrency histogram for baseline
    let r = simulate(std::slice::from_ref(&s), 0);
    let mut hist = vec![0u64; 12];
    let mut clocks = 0u64;
    // recompute: count tasks retired per clock, and distinct stages per clock
    let mut per_clock: std::collections::BTreeMap<u64, (usize, u32)> = Default::default();
    for (id, t) in r.tasks.iter().enumerate() {
        let e = per_clock.entry(r.finish[id]).or_insert((0, 0));
        e.0 += 1; e.1 |= 1 << t.stage;
    }
    clocks = *per_clock.keys().next_back().unwrap() + 1;
    for (c, (n, m)) in &per_clock { let _ = c; hist[m.count_ones() as usize] += 1; let _ = n; }
    println!("baseline: {} clocks, stage-spread histogram {:?}", clocks, &hist[..]);
    println!("idle tile-clocks {} = {:.1} clocks of 16 tiles", r.idle, r.idle as f64/16.0);
    println!("cross-tile reads {} of {} butterfly inputs", r.remote_reads, 2*BUTTERFLIES);
    // batch
    let batch: Vec<Vec<f64>> = (0..8).map(|_| s.clone()).collect();
    let b = simulate(&batch, 0);
    println!("batch 8: total {} per-frame {:.2} stolen {}", b.clocks, b.clocks as f64/8.0, b.stolen);
}
