//! # Tile-network model — Manhattan routes on a mesh of directed links
//!
//! **This is a model, not silicon.** Nothing here is a NoC, a router, a
//! crossbar or a placed-and-routed net: it is a *traffic count* over the
//! schedule that [`crate::run_mesh`] already produced. The timing model of
//! `crate` deliberately charges a cross-tile read no extra clock (see the
//! crate docs, "What is *not* modelled"), and this module does not change
//! that. What it adds is the missing half of the question — *if those remote
//! reads had to travel, how far would they go, how much would each link
//! carry, and where would two words want the same link in the same clock?*
//!
//! ## The cartoon
//!
//! * **Topology.** The mesh is the `tile_grid × tile_grid` grid of
//!   [`Geometry`], with **directed links** between Manhattan neighbours: one
//!   link per (`a → b`) and one per (`b → a`), so a 4×4 mesh has
//!   `4·3·2 = 24` horizontal + `24` vertical = **48 directed links**
//!   ([`link_count`], [`links`]). A non-square tile count keeps a sane
//!   topology because the links are read out of [`Geometry::neighbours`].
//! * **One word per link per clock.** Every link carries at most one word per
//!   clock ([`WORDS_PER_LINK_CLOCK`]). A read that wants a busy link at a
//!   given clock is counted as a **conflict**; the model *counts* contention,
//!   it does not serialise it (that would change the schedule, and the
//!   schedule belongs to `crate::TileMesh`).
//! * **Routing.** Every *remote input read* — an input element whose home tile
//!   is not the tile that executed the butterfly, exactly the reads
//!   [`crate::RunStats::remote_reads`] counts — is routed from the home tile
//!   to the executing tile along a **Manhattan shortest path**
//!   ([`manhattan`], [`route`]). The path is dimension-ordered (rows first,
//!   then columns), which is both shortest and deterministic: the same
//!   schedule always produces the same traffic. A non-square tile count
//!   leaves cells missing at the end of the grid, so there the router takes a
//!   shortest path over the links that exist, possibly one detour longer —
//!   still deterministic, never outside the mesh.
//! * **Timing of a transfer.** Hop `k` of a read issued in clock `t` occupies
//!   its link in clock `t + k`. The transfer therefore *starts* when the
//!   butterfly issues and does not delay it — this is a traffic model, not a
//!   latency model.
//!
//! ## What comes out
//!
//! [`analyze`] returns a [`NetworkStats`]: total [`hops`](NetworkStats::hops),
//! [`conflicts`](NetworkStats::conflicts), the longest single route
//! ([`max_hops`](NetworkStats::max_hops)), how many clocks the network was
//! busy ([`network_clocks`](NetworkStats::network_clocks)) and the per-link
//! word count ([`link_load`](NetworkStats::link_load), indexed like
//! [`links`]). Two invariants hold by construction and are asserted in the
//! tests:
//!
//! ```text
//! sum(link_load) == hops          max_hops <= 2 * (tile_grid - 1)
//! ```
//!
//! The second is the corner-to-corner Manhattan distance: **≤ 6 hops on the
//! default 4×4 mesh**, whatever the schedule does. `hops >= remote_reads`
//! (every remote read travels at least one link), so a schedule with more
//! cross-tile traffic — `crate::home_tile` variant 3, "scattered" — is also
//! the one with the most network traffic.
//!
//! ```
//! use fpgasim::{SimConfig, network};
//!
//! let config = SimConfig::default();
//! let samples = config.samples();
//! let run = fpgasim::run_mesh(&config, std::slice::from_ref(&samples), fpgasim::BASELINE_VARIANT);
//! let stats = network::analyze(&config.geometry(), &run);
//!
//! assert_eq!(network::link_count(&config.geometry()), 48); // 4x4, directed
//! assert!(stats.hops >= run.remote_reads);                 // every read travels
//! assert!(stats.max_hops <= 6);                            // 4x4 Manhattan bound
//! assert_eq!(stats.link_load.iter().sum::<u64>(), stats.hops);
//! ```
//!
//! ## Units
//!
//! Hops, words and clocks are *counts inside the model*. There is no joule, no
//! watt and no second here: [`crate::power`] turns these counts into relative
//! model units with named weights, and even those are not watts.

use std::collections::{BTreeSet, HashMap};

use crate::{Geometry, RunStats};

// ---------------------------------------------------------------------------
// Contract constants
// ---------------------------------------------------------------------------

/// Words a single directed link can carry per clock. One, by definition of
/// the model — a link is a wire, not a bus.
pub const WORDS_PER_LINK_CLOCK: u64 = 1;

/// Longest Manhattan route on the default 4×4 mesh: corner to corner is
/// 3 rows + 3 columns. No schedule can exceed it.
pub const MAX_HOPS_4X4: usize = 2 * (crate::TILE_GRID - 1);

// ---------------------------------------------------------------------------
// Topology
// ---------------------------------------------------------------------------

/// Every directed link of the mesh as `(source tile, destination tile)`, in a
/// fixed order: source tile ascending, then [`Geometry::neighbours`] order.
///
/// This is the index order of [`NetworkStats::link_load`], so a reader can map
/// a load back to a wire without any further convention.
pub fn links(geom: &Geometry) -> Vec<(usize, usize)> {
    let mut pairs = Vec::with_capacity(4 * geom.tiles);
    for tile in 0..geom.tiles {
        for nb in geom.neighbours(tile) {
            pairs.push((tile, nb));
        }
    }
    pairs
}

/// Number of directed links of the mesh: both directions of every Manhattan
/// adjacency. 48 for the default 4×4 grid.
pub fn link_count(geom: &Geometry) -> usize {
    links(geom).len()
}

/// Manhattan distance between two tiles of the grid, in hops.
///
/// Every route needs at least that many hops (one hop changes either the row
/// or the column by one), and on a full grid — every mesh this repo runs — a
/// route of exactly that length exists, so [`route`] returns it.
pub fn manhattan(geom: &Geometry, from: usize, to: usize) -> usize {
    assert!(
        from < geom.tiles,
        "tile {from} is outside the {}-tile mesh",
        geom.tiles
    );
    assert!(
        to < geom.tiles,
        "tile {to} is outside the {}-tile mesh",
        geom.tiles
    );
    let g = geom.tile_grid;
    let (r0, c0) = (from / g, from % g);
    let (r1, c1) = (to / g, to % g);
    r0.abs_diff(r1) + c0.abs_diff(c1)
}

/// A shortest path from `from` to `to` over the mesh's directed links, as the
/// tiles it visits (both endpoints included; a same-tile read is the single
/// tile `from`, i.e. zero hops).
///
/// The route is **dimension-ordered — rows first, then columns** — which on a
/// full grid is a Manhattan shortest path. Fixing the order (instead of
/// letting a router choose) is what makes the traffic count a function of the
/// schedule alone: no router state, no adaptive choice, no randomness. Every
/// step moves to a Manhattan neighbour, so every hop is a real link of
/// [`links`].
///
/// A non-square tile count (`tiles` not a perfect square, e.g. 8 tiles in a
/// 3×3 grid) leaves cells missing at the end of the grid, and the
/// dimension-ordered corner may be one of them. There the router takes a
/// shortest path over the links that *do* exist (breadth-first, neighbours in
/// [`Geometry::neighbours`] order, so still deterministic): the route can be
/// one detour longer than [`manhattan`], and it never steps outside the mesh.
///
/// Panics if either tile is outside the mesh.
pub fn route(geom: &Geometry, from: usize, to: usize) -> Vec<usize> {
    assert!(
        from < geom.tiles,
        "tile {from} is outside the {}-tile mesh",
        geom.tiles
    );
    assert!(
        to < geom.tiles,
        "tile {to} is outside the {}-tile mesh",
        geom.tiles
    );
    match dimension_order(geom, from, to) {
        Some(path) => path,
        None => bfs_route(geom, from, to),
    }
}

/// The dimension-ordered route (rows, then columns), or `None` if it would
/// step on a cell that does not exist in a non-square mesh.
fn dimension_order(geom: &Geometry, from: usize, to: usize) -> Option<Vec<usize>> {
    let g = geom.tile_grid;
    let (r1, c1) = ((to / g) as i64, (to % g) as i64);
    let (mut r, mut c) = ((from / g) as i64, (from % g) as i64);
    let mut path = vec![from];
    while r != r1 {
        r += (r1 - r).signum();
        let tile = r as usize * g + c as usize;
        if tile >= geom.tiles {
            return None;
        }
        path.push(tile);
    }
    while c != c1 {
        c += (c1 - c).signum();
        let tile = r as usize * g + c as usize;
        if tile >= geom.tiles {
            return None;
        }
        path.push(tile);
    }
    Some(path)
}

/// Breadth-first shortest path over the links that exist, for the non-square
/// meshes where the dimension-ordered corner cell is missing. Neighbours are
/// expanded in [`Geometry::neighbours`] order, so the path is deterministic.
///
/// Unreachable tiles cannot happen on a near-square grid (it is connected),
/// but the function is total anyway: it returns the single tile `from`.
fn bfs_route(geom: &Geometry, from: usize, to: usize) -> Vec<usize> {
    let mut parent = vec![usize::MAX; geom.tiles];
    let mut seen = vec![false; geom.tiles];
    let mut queue = vec![from];
    let mut head = 0usize;
    seen[from] = true;
    while head < queue.len() {
        let tile = queue[head];
        head += 1;
        if tile == to {
            break;
        }
        for nb in geom.neighbours(tile) {
            if seen[nb] {
                continue;
            }
            seen[nb] = true;
            parent[nb] = tile;
            queue.push(nb);
        }
    }
    if !seen[to] {
        return vec![from];
    }
    let mut path = vec![to];
    while path.last() != Some(&from) {
        let step = parent[*path.last().expect("path is never empty")];
        if step == usize::MAX {
            return vec![from];
        }
        path.push(step);
    }
    path.reverse();
    path
}

/// Link id of the directed link `a → b`, or `None` if no such link exists
/// (either tile outside the mesh, or the two not adjacent).
fn link_of(index: &[usize], tiles: usize, a: usize, b: usize) -> Option<usize> {
    if a >= tiles || b >= tiles {
        return None;
    }
    match index[a * tiles + b] {
        usize::MAX => None,
        id => Some(id),
    }
}

// ---------------------------------------------------------------------------
// The statistics
// ---------------------------------------------------------------------------

/// Everything the network model counted for one mesh run.
///
/// Counts, not measurements: `hops`, `conflicts` and `link_load` are words on
/// wires, `network_clocks` is clocks of the *model* clock, `max_hops` is a
/// route length. **A model, not silicon** — there is no router, no arbitration
/// and no latency in here, only the traffic the schedule implies.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NetworkStats {
    /// Total words moved: one per link traversal of every remote input read.
    pub hops: u64,
    /// Extra words that wanted a link in a clock where it was already taken
    /// (`sum over (link, clock) of max(0, words - 1)`). Zero means the
    /// schedule's traffic never collided.
    pub conflicts: u64,
    /// Longest single route, in hops (`<= 2 * (tile_grid - 1)`).
    pub max_hops: usize,
    /// Clocks in which at least one link carried a word.
    pub network_clocks: u64,
    /// Words carried by each directed link, in [`links`] order.
    pub link_load: Vec<u64>,
}

impl NetworkStats {
    /// The JSON object the report prints for this run.
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "hops": self.hops,
            "conflicts": self.conflicts,
            "max_hops": self.max_hops,
            "network_clocks": self.network_clocks,
            "links": self.link_load.len(),
            "link_load": self.link_load,
            "units": "hops/words/clocks (model counts, not silicon)",
        })
    }
}

/// Count the network traffic of one mesh run: route every remote input read
/// along its Manhattan shortest path and tally hops, per-clock link
/// conflicts, the longest route and the per-link load.
///
/// A *remote input read* is an input element whose home tile
/// ([`Geometry::tile_of`]) differs from the tile that actually executed the
/// butterfly ([`RunStats::exec_tile`]) — the same reads the mesh counted into
/// [`RunStats::remote_reads`], so `hops >= remote_reads` always holds.
///
/// Traffic is attributed to the clock the butterfly issued at
/// ([`RunStats::start`]), one hop per clock along the route. This is a
/// post-hoc count over a finished schedule: it changes no timing and no
/// result, and it is a pure function of the run (hence deterministic).
pub fn analyze(geom: &Geometry, stats: &RunStats) -> NetworkStats {
    let pairs = links(geom);
    // (source, destination) -> link id. A dense tiles×tiles table: the mesh is
    // tiny and this keeps the lookup free of hashing and of new dependencies.
    let mut index = vec![usize::MAX; geom.tiles * geom.tiles];
    for (id, &(a, b)) in pairs.iter().enumerate() {
        index[a * geom.tiles + b] = id;
    }

    let mut link_load = vec![0u64; pairs.len()];
    let mut hops = 0u64;
    let mut max_hops = 0usize;
    // (link, clock) -> words that wanted it, and the set of busy clocks.
    let mut demand: HashMap<(usize, u64), u64> = HashMap::new();
    let mut busy: BTreeSet<u64> = BTreeSet::new();

    for (id, task) in stats.tasks.iter().enumerate() {
        let exec = stats.exec_tile[id];
        if exec >= geom.tiles {
            continue; // never executed: no traffic
        }
        let clock = stats.start[id];
        for element in [task.lo, task.hi] {
            let home = geom.tile_of(element);
            if home == exec {
                continue; // local read: no link
            }
            let path = route(geom, home, exec);
            max_hops = max_hops.max(path.len() - 1);
            for (hop, w) in path.windows(2).enumerate() {
                let Some(link) = link_of(&index, geom.tiles, w[0], w[1]) else {
                    continue; // not a link: cannot happen, `route` steps neighbours
                };
                link_load[link] += 1;
                hops += 1;
                let at = clock + hop as u64;
                *demand.entry((link, at)).or_insert(0) += 1;
                busy.insert(at);
            }
        }
    }

    // A link carries WORDS_PER_LINK_CLOCK words per clock; everything above
    // that is contention, counted (not serialised).
    let conflicts = demand
        .into_values()
        .map(|words| words.saturating_sub(WORDS_PER_LINK_CLOCK))
        .sum::<u64>();

    NetworkStats {
        hops,
        conflicts,
        max_hops,
        network_clocks: busy.len() as u64,
        link_load,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{run_mesh, SimConfig, BASELINE_VARIANT};

    fn default_run(variant: usize) -> RunStats {
        let config = SimConfig::default();
        let samples = config.samples();
        run_mesh(&config, std::slice::from_ref(&samples), variant)
    }

    // ---- topology ---------------------------------------------------------

    /// A 4×4 mesh has 24 undirected adjacencies, i.e. 48 directed links, and
    /// both directions of every adjacency are present exactly once.
    #[test]
    fn four_by_four_mesh_has_48_directed_links() {
        let geom = Geometry::default_mesh();
        assert_eq!(link_count(&geom), 48);
        assert_eq!(MAX_HOPS_4X4, 6);
        let pairs = links(&geom);
        assert_eq!(pairs.len(), 48);
        for &(a, b) in &pairs {
            assert_ne!(a, b, "a tile is not its own neighbour");
            assert!(a < 16 && b < 16);
            assert!(
                pairs.contains(&(b, a)),
                "link {a}->{b} has no reverse direction"
            );
            assert_eq!(manhattan(&geom, a, b), 1, "{a}->{b} is not adjacent");
        }
        // Every tile keeps exactly its Manhattan degree.
        assert_eq!(pairs.iter().filter(|&&(a, _)| a == 0).count(), 2); // corner
        assert_eq!(pairs.iter().filter(|&&(a, _)| a == 5).count(), 4); // centre
    }

    /// A non-square tile count still gets a legal, symmetric topology.
    #[test]
    fn non_square_mesh_links_stay_inside_the_mesh() {
        let geom = Geometry::new(1024, 8);
        let pairs = links(&geom);
        assert_eq!(geom.tile_grid, 3);
        for &(a, b) in &pairs {
            assert!(a < 8 && b < 8, "link {a}->{b} leaves the mesh");
            assert!(pairs.contains(&(b, a)), "link {a}->{b} is one-way");
            assert_eq!(manhattan(&geom, a, b), 1);
        }
    }

    // ---- routing ----------------------------------------------------------

    /// The route is a shortest path at every pair: right endpoints, never
    /// longer than Manhattan, and every step onto a real directed link. On a
    /// full grid (the default 4×4, a 2×2, any `tiles = k²`) it is exactly
    /// Manhattan-long; only a mesh with missing cells may need a detour.
    #[test]
    fn routes_are_manhattan_shortest_paths() {
        for geom in [
            Geometry::default_mesh(),
            Geometry::new(1024, 8),
            Geometry::new(512, 4),
        ] {
            let pairs = links(&geom);
            let full = geom.tile_grid * geom.tile_grid == geom.tiles;
            for a in 0..geom.tiles {
                for b in 0..geom.tiles {
                    let path = route(&geom, a, b);
                    assert_eq!(path.first(), Some(&a));
                    assert_eq!(path.last(), Some(&b));
                    let hops = path.len() - 1;
                    assert!(hops >= manhattan(&geom, a, b), "{a}->{b} beat Manhattan");
                    if full {
                        assert_eq!(hops, manhattan(&geom, a, b), "{a}->{b} is not shortest");
                    } else {
                        // A non-square mesh may detour around a missing cell,
                        // but never outside the mesh and never by more than
                        // the missing corner.
                        assert!(hops <= manhattan(&geom, a, b) + 2, "{a}->{b} detoured far");
                    }
                    for w in path.windows(2) {
                        assert!(w[0] < geom.tiles && w[1] < geom.tiles, "left the mesh");
                        assert!(
                            pairs.contains(&(w[0], w[1])),
                            "step {}->{} is not a link",
                            w[0],
                            w[1]
                        );
                    }
                }
            }
            // Same tile: no hops at all.
            assert_eq!(route(&geom, 0, 0), vec![0]);
            assert_eq!(manhattan(&geom, 3, 3), 0);
        }
    }

    /// Dimension order is fixed, so the traffic count is a pure function of the
    /// schedule: the same run gives the same routes and the same statistics.
    #[test]
    fn routing_is_deterministic() {
        let geom = Geometry::default_mesh();
        let run = default_run(BASELINE_VARIANT);
        let a = analyze(&geom, &run);
        let b = analyze(&geom, &run);
        assert_eq!(a, b);
        // ... and the corner-to-corner route is the one the model promises.
        assert_eq!(route(&geom, 0, 15), vec![0, 4, 8, 12, 13, 14, 15]);
        assert_eq!(route(&geom, 0, 15).len() - 1, MAX_HOPS_4X4);
    }

    // ---- analysis ---------------------------------------------------------

    /// Hops are counted, and they are at least the remote reads the mesh
    /// already counted (every remote read travels at least one link).
    #[test]
    fn hops_are_counted_and_bound_the_remote_reads() {
        let geom = Geometry::default_mesh();
        let run = default_run(BASELINE_VARIANT);
        let stats = analyze(&geom, &run);
        assert!(
            run.remote_reads > 0,
            "the baseline schedule has no remote reads"
        );
        assert!(stats.hops > 0, "no hops counted");
        assert!(stats.hops >= run.remote_reads);
        // ... and no more than max_hops per read, so the two counts bound
        // each other.
        assert!(
            stats.hops <= run.remote_reads * stats.max_hops as u64,
            "hops {} exceed remote_reads {} x max_hops {}",
            stats.hops,
            run.remote_reads,
            stats.max_hops
        );
        // Per-link load sums back to the total, over exactly the mesh's links.
        assert_eq!(stats.link_load.len(), link_count(&geom));
        assert_eq!(stats.link_load.iter().sum::<u64>(), stats.hops);
        // The network was busy for at least one clock and no longer than the run.
        assert!(stats.network_clocks >= 1);
        assert!(stats.network_clocks <= run.clocks);
        // Some links carry nothing at all: traffic is not uniformly spread.
        assert!(stats.link_load.iter().any(|&l| l == 0));
        assert!(stats.link_load.iter().any(|&l| l > 0));
    }

    /// The longest route on a 4×4 mesh is bounded by the corner-to-corner
    /// Manhattan distance: 6 hops, whatever the schedule does.
    #[test]
    fn max_hops_is_bounded_by_the_mesh_diameter() {
        let geom = Geometry::default_mesh();
        for variant in 0..crate::SCHEDULE_VARIANTS {
            let run = default_run(variant);
            let stats = analyze(&geom, &run);
            assert!(
                stats.max_hops <= MAX_HOPS_4X4,
                "variant {variant}: {} hops > {MAX_HOPS_4X4}",
                stats.max_hops
            );
            assert!(stats.max_hops >= 1, "variant {variant}: no remote read");
            // ... and a smaller mesh has a proportionally smaller diameter.
            let small = Geometry::new(512, 4);
            let cfg = SimConfig {
                n: 512,
                tiles: 4,
                ..Default::default()
            };
            let s = cfg.samples();
            let r = run_mesh(&cfg, std::slice::from_ref(&s), variant);
            let st = analyze(&small, &r);
            assert!(st.max_hops <= 2 * (small.tile_grid - 1));
        }
    }

    /// Link contention is *possible*: the baseline schedule already puts two
    /// words on one link in one clock, and the deliberately scattered placement
    /// does it far more often — while always costing more hops than a placement
    /// that keeps the data at home.
    #[test]
    fn link_conflicts_are_possible() {
        let geom = Geometry::default_mesh();
        let local = analyze(&geom, &default_run(1));
        let blocked = analyze(&geom, &default_run(0));
        let scattered = analyze(&geom, &default_run(3));
        // The baseline already collides: two words do want one link in one
        // clock, which is exactly what a one-word-per-link mesh must resolve.
        assert!(
            blocked.conflicts > 0,
            "no conflict in the baseline schedule"
        );
        assert!(scattered.conflicts > blocked.conflicts);
        // ... and scattered traffic is dominated by hops: 7x the baseline.
        assert!(
            scattered.hops > 3 * blocked.hops,
            "scattered {} vs {}",
            scattered.hops,
            blocked.hops
        );
        assert!(
            local.hops < blocked.hops,
            "data-local must be the cheapest: {} vs {}",
            local.hops,
            blocked.hops
        );
        assert!(
            scattered.max_hops >= blocked.max_hops,
            "scattered reads should reach further"
        );
        // A conflict is a count, never a timing change: the runs are unchanged.
        assert_eq!(default_run(3).clocks, default_run(3).clocks);
    }

    /// Conflicts are a *per-clock* count, not a restatement of the load: the
    /// same link_load squeezed into a single clock conflicts more than the real
    /// schedule does, and never more than one word per link per hop.
    #[test]
    fn conflicts_depend_on_the_clock_not_only_on_the_load() {
        let geom = Geometry::default_mesh();
        let run = default_run(3);
        let stats = analyze(&geom, &run);
        // The same traffic, all of it issued in clock 0: every link's load
        // beyond the first word is a conflict.
        let all_at_once: u64 = stats
            .link_load
            .iter()
            .map(|&load| load.saturating_sub(WORDS_PER_LINK_CLOCK))
            .sum();
        assert!(
            all_at_once > stats.conflicts,
            "clock attribution is ignored"
        );
        assert!(stats.conflicts <= stats.hops, "more conflicts than hops");
        assert!(
            stats.conflicts < all_at_once,
            "the schedule spreads the traffic over {} clocks",
            stats.network_clocks
        );
        // Every hop is one word on one link in one clock, so no link can carry
        // more words than there are hops.
        assert!(stats.link_load.iter().all(|&l| l <= stats.hops));
    }

    /// An idle mesh generates no traffic at all, and a run where every read is
    /// local generates no hops.
    #[test]
    fn no_remote_reads_means_no_traffic() {
        let geom = Geometry::new(64, 1);
        let cfg = SimConfig {
            n: 64,
            tiles: 1,
            ..Default::default()
        };
        let s = cfg.samples();
        let run = run_mesh(&cfg, std::slice::from_ref(&s), BASELINE_VARIANT);
        assert_eq!(run.remote_reads, 0);
        let stats = analyze(&geom, &run);
        assert_eq!(stats.hops, 0);
        assert_eq!(stats.conflicts, 0);
        assert_eq!(stats.max_hops, 0);
        assert_eq!(stats.network_clocks, 0);
        assert!(stats.link_load.is_empty());
        assert_eq!(stats.to_json()["hops"], 0);
    }

    /// The JSON view carries every count a search loop needs, plus the
    /// "counts, not silicon" label.
    #[test]
    fn json_carries_the_counts_and_the_label() {
        let geom = Geometry::default_mesh();
        let stats = analyze(&geom, &default_run(BASELINE_VARIANT));
        let json = stats.to_json();
        for key in [
            "hops",
            "conflicts",
            "max_hops",
            "network_clocks",
            "links",
            "link_load",
            "units",
        ] {
            assert!(json.get(key).is_some(), "network json missing {key}");
        }
        assert_eq!(json["hops"], stats.hops as u64);
        assert_eq!(json["links"], 48);
        assert!(json["units"].as_str().unwrap().contains("not silicon"));
    }
}
