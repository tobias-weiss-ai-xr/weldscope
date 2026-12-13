# Station DES: the production-station KPIs as a discrete-event model

**Model name:** `station-des` (constant set v1)
**Code:** `crates/pipeline/examples/station_des.rs`
**Command:** `cargo run -q -p pipeline --example station_des`
**Gate:** `python scripts/gates/gate_t79_station_des.py`
**Tests:** 37 unit tests inside the example
(`cargo test -p pipeline --example station_des`), plus the 16 relations the model
asserts on its own output before it prints anything (§9)
**Dependencies added:** none — it composes the `pipeline` crate it lives in (for
`Scenario::load`, which reads four `config/scenarios` files, and for the
`DISCLAIMER` line), `std::collections::BinaryHeap` for the future event list and a
30-line SplitMix64 generator for the draws. No `rand`, no simulation framework, no
new crate.
**State:** synthetic, not calibrated, not measured factory data, no hardware
validation, no predicted weld penetration.

> **Synthetic arrivals on a model of a station. Not measured factory data. Not
> calibrated. No hardware validation. No predicted weld penetration.** Nothing on
> this page was timed on a line, counted off a conveyor, welded or measured with a
> sensor. The jobs arrive out of a seeded generator, the three stations are three
> single-server queues whose every service time is a **labelled assumption** — or,
> for the laser-on part of the weld, a scenario file's own duration — and every
> KPI below is **that model's own arithmetic on its own event trace**. A station's
> real throughput is set by its handling equipment, its uptime and its crew, none of
> which this repository models.

## 1. What this page adds, and what it reuses

`production_station` answers in *joints per hour* and gets there by dividing 3600 by
a cycle time: `3600 / (weld s + handling s)`. That is the **capacity** of a station
that never waits, never breaks and never reworks — a number with no queue in it. A
station is not that: jobs arrive when they arrive, they wait, a weld fails
mid-seam, a part comes back for rework, and the stage that limits the output is the
*busiest* one and not necessarily the one that looks slowest. So this page adds the
**time axis** and nothing else:

```text
  arrival (takt or Poisson, seeded)   weld station        inspect station       rework station
  ─────────────────────────────────► ┌────────────────┐  ┌────────────────┐  ┌────────────────┐
  infeed buffer: 8 jobs, FIFO;       │ clamp / index  │  │ post-weld OCT │  │ re-clamp,      │
  an arrival that finds it full      │ + laser on     │  │ verification  │  │ re-weld, then  │
  waits upstream (blocked, counted)  │ + unclamp      │  │ scan          │  │ back to the    │
                                     │ (in-process    │  │               │  │ inspection     │
                                     │  OCT rides on  │  │               │  │                │
                                     │  the weld)     │  │               │  │                │
                                     └───────┬────────┘  └───────┬────────┘  └───────┬────────┘
                                             │                   │ pass ──────────────┼──► good part
                                             │                   ├─ rework ──────────►│
                                             │                   └─ scrap ───────────────────────► scrap
                                             └─ downtime: MTBF 1800 s, MTTR 240 s (both ASSUMPTIONS);
                                                a weld interrupted by a failure is scrapped, not reworked
```

Nothing here re-decides anything the loop decided, because nothing here runs the
loop: the model reads four scenario files for their laser-on times and takes
everything else from the labelled constants of §3. `production_station` runs
`pipeline::run_closed_loop` for a verdict on a seam; this page **draws** an
inspection outcome, because a discrete-event model needs a rate and the loop's batch
is a *stimulus set*, not a frequency-weighted product mix. The two pages share one
number on purpose — the weld handling time — so they disagree about nothing.

## 2. Discrete-event definitions, as this file uses them

| Term | What it is here | Where |
|---|---|---|
| **entity** | a *job*: one joint with a seam, an arrival time, a timestamp per stage and one way out (good, or scrap with a reason) | `Job` |
| **state** | the clock, the three stations (their queues, the job in service, their down-until instant), the infeed buffer and the jobs held outside it | `Model` |
| **event** | one of six kinds: `arrival`, `weld done`, `inspect done`, `rework done`, `weld failed`, `weld repaired` | `Kind` |
| **future event list** | a binary heap ordered by `(time, sequence number)`. The sequence number breaks ties in scheduling order, which is what makes a replay **bit for bit** instead of merely statistically similar | `EventQueue` |
| **clock** | a single float, advanced to the next event's time. Nothing happens between two events, so every time-integral on this page is exact and not sampled | `Model::advance_to` |
| **queue discipline** | FIFO at every stage. A stage takes the head of its queue the instant it is free and up; a job is never served out of turn and never pre-empted | `Model::try_start` |
| **buffer** | the infeed buffer holds 8 jobs. An arrival that finds it full is **held** upstream in arrival order and enters when a slot frees: blocked, counted, never lost. The inspection and rework queues are unbounded — a part stays on its station — and the page says so wherever it prints them | `INFEED_CAP`, `Model::admit_held` |
| **service time** | deterministic per stage: the weld cycle is `handling + the seam's laser-on time`, the inspection and the rework visit are constants. **No service time varies** — see §10 | `Model::service_s` |
| **termination** | the arrival clock stops at the horizon, the model then drains, and the run stops at the **last exit**. A trailing repair would dilute every rate without a job in it, so the span of a run *is* its last exit and §9 asserts it | `Model::run` |
| **void event** | a failure aborts a weld and leaves its `weld done` event in the future. Nothing can be removed from the list, so that event checks whether its service is still live and does nothing if it is not — exactly one void event per interrupted weld | `Model::live` |
| **randomness** | one SplitMix64 generator, seeded once. Three draws: a unit (the inspection verdict), an exponential (inter-arrival, time to failure, time to repair). **No `rand` crate** and no cryptographic claim | `Rng` |
| **replication** | the seed is a labelled constant, so every case replays bit for bit. The run hashes its whole event trace into a digest and §9 compares two runs of it | `SEED`, `Report::digest` |

The two laws the arithmetic leans on, both asserted rather than assumed:

* **Little's law**, `L = λ · W`, on every queue. With an empty queue at both ends of
  a run, the time-integral of the queue length *is* the sum of the waiting times, so
  the check holds to floating point (`2e-13` here) and not to a confidence interval.
* **The bottleneck bound**: every completed job consumed the bottleneck's service
  time, so `completed / span ≤ (3600 / mean service) × availability`. It is an
  accounting identity, which is why the model can check it and not merely believe it.

## 3. Where every second comes from

Every time in the model carries one of three labels. **`MODEL`** is a number the
repository's own files state, **`ASSUMPTION`** is a choice this page makes and labels,
**`DERIVED`** is arithmetic on the two.

| Quantity | Value | Label | Note |
|---|---|---|---|
| laser on, per seam | 0.024 s (`spatter`, `power-drift`, `beam-offset`), 0.048 s (`gap`) | **MODEL** | `config/scenarios/*.json` `duration_s` = `seam_mm / speed_mm_s`. A model's own duration, not a measured weld |
| weld handling | 1.500 s | **ASSUMPTION** | clamp, index, laser on/off, unclamp. `production_station`'s `HANDLING_S`, so the two pages agree |
| weld cycle | 1.524–1.548 s | **DERIVED** | handling + that job's laser-on time |
| inspect scan | 0.800 s | **ASSUMPTION** | one post-weld OCT verification scan |
| rework visit | 2.500 s | **ASSUMPTION** | re-clamp + re-weld + re-inspect, one visit, then back to inspection |
| takt | 1.800 s | **ASSUMPTION** | mean time between two jobs; loads the weld station to 85 % *by construction*, because a station loaded to 40 % has no queue and this page exists to show one |
| infeed buffer | 8 jobs | **ASSUMPTION** | finite, FIFO; an arrival past it waits upstream |
| weld MTBF / MTTR | 1800 s / 240 s | **ASSUMPTION** | no paper in `docs/literature.md` and no entry of `config/sources.json` states either |
| first inspection | 0.90 pass / 0.06 rework / 0.04 scrap | **ASSUMPTION** | **a draw and not the loop's verdict**; the scrap share is derived so the three always sum to one |
| rework pass / cap | 0.70 / 2 visits | **ASSUMPTION** | a re-inspected joint passes with `p`; after the cap it is scrapped |
| arrival seed | `0x5eed2026` | **LABELLED** | one seed for every case, so the page replays |
| horizon | 14 400 s | **LABELLED** | one 4-hour shift of arrivals, then the model drains |

**The corpus is silent on every `ASSUMPTION` above.** No source in this repository
states a takt, a handling time, an inspection time, a buffer depth, an MTBF, an MTTR
or a scrap-and-rework split for a battery-tab welding station, so none is quoted and
each is labelled where it is used. §8 shows how much of each KPI is the assumption
and not the weld: the laser is on for 2 % of the weld cycle, so the cycle is the
handling assumption's and the throughput is the cycle's.

## 4. The KPI definitions

`span` = the clock at the end of a run, which §2 stops at the last exit.

| KPI | Definition | Unit | What it is **not** |
|---|---|---|---|
| **throughput** | completed joints / `span`, in joints per hour | joints / h | not a station's output: it moves with the handling assumption (§8) and with the arrival rate, and it was never measured |
| good joints / h | good exits / `span` | joints / h | not saleable output: no pack, no ship, no customer in this model |
| offered / h | arrivals / `span` (§8 prints the nominal `3600 / takt` where the span is stretched) | joints / h | not a demand forecast: the arrival stream is synthetic |
| scrap rate | scrapped / completed | fraction | not a quality record: the scrap is a draw from three probabilities |
| first-pass yield | good exits with no rework / completed | fraction | not a field yield: nothing was measured after the weld |
| scrap by cause | non-reworkable / rework exhausted / weld interrupted by downtime — they **partition** the scrap, one reason per joint | joints | not an attribution: the causes are the model's own three exit paths |
| **rework load** | three figures: rework visits per 100 good joints, rework-station seconds per 100 good joints, and the rework station's busy fraction | visits / s / fraction | not a labour figure: no crew, no cost and no rework physics here |
| queue high-water mark | the most jobs that ever **waited** at a stage at once, sampled at event boundaries | jobs | not a buffer sizing rule: it is the maximum of one sample path |
| mean queue length | `∫ queue length dt / span` | jobs | not a distribution: one mean per stage |
| mean wait | `Σ waiting time / jobs served` | s | not a lead time: it stops at the stage's door |
| blocked time | seconds an arrival waited **outside** the infeed buffer because it was full | s | not a loss: the job is held and served in order |
| utilisation | busy time / `span` | fraction | not an OEE: no quality, no performance and no schedule loss in it |
| nameplate capacity | `3600 / mean service time` | joints / h | not an achievable rate: it ignores availability and queues |
| **bottleneck** | the stage with the largest utilisation; ties go to the stage a job meets first | — | not a diagnosis: with these service times it is the weld station by construction |
| availability | `1 − down time / span`, weld station | fraction | not an uptime measurement: it is the failures the run happened to draw |
| cycle time | exit − arrival, per job, then the mean and the max | s | not a measured takt: it includes every queue the job met |

Two rules the arithmetic follows: **fractions are taken over what completed**, never
over what arrived (a job that has not left has no outcome), and **rates are taken
over the span**, which is the same instant as the last exit — so no rate is diluted
by a trailing repair and none is inflated by a drain.

## 5. The four cases, and what each one shows

One model, four arrival/availability cases, each one 4-hour shift:

| case | arrival stream | downtime | what it exists to show |
|---|---|---|---|
| `takt` | deterministic, every 1.800 s | none | the line's design point: no randomness in the arrival stream at all |
| `seeded` | Poisson, mean 1.800 s, seed `0x5eed2026` | none | the **same mean rate** with variability in it |
| `overload` | deterministic, every 1.400 s | none | an arrival rate **above** the bottleneck's capacity |
| `downtime` | Poisson, mean 1.800 s | MTBF 1800 s, MTTR 240 s | availability, and the queue a repair leaves behind |

```text
  case       arrivals               downtime            jobs    good/h  attempt/h      scrap  makespan
                                                     arrived                            rate         s
  takt       takt (deterministic) 1.80 s none injected       8001      1908       2000      0.046     14402
  seeded     Poisson (seeded) 1.80 s none injected       8046      1919       2011      0.045     14406
  overload   takt (deterministic) 1.40 s none injected      10286      2244       2353      0.046     15738
  downtime   Poisson (seeded) 1.80 s MTBF 1800 s         8004      1910       1999      0.045     14413
```

Three things that table says, and one it does not:

* The `takt` case completes **2000 joints/h**, which is `3600 / 1.8` exactly: at a takt
  slower than its cycle the station is never the constraint, so the throughput is the
  arrival rate's and nothing else.
* The `overload` case completes **2353 joints/h**, which is the weld station's
  nameplate capacity and not `3600 / 1.4 = 2571`: above capacity the output is the
  bottleneck's, and the difference (218 joints/h) piles up in front of the station —
  10 191 arrivals held outside the buffer, a high-water mark of 866 jobs.
* The `takt` case still scraps 0.046 and reworks 0.060 of its jobs with **no**
  randomness in its arrivals: the scrap and the rework are draws, not arrivals.
* It does not say any station on earth runs at 2000 joints/h. Every service time in
  it is an assumption (§3), and §8 shows the throughput moving with them.

## 6. Queue, buffer, rework load and bottleneck

```text
  case       stage     served     hwm  mean q     util    cap/h    wait s   block s
  takt       weld        8001       0    0.00    0.850     2353     0.000     0.000
  takt       inspect     8626       1    0.02    0.479     4500     0.032     0.000
  takt       rework       625       2    0.00    0.108     1440     0.093     0.000
  seeded     weld        8046       8    2.29    0.855     2353     4.092     0.517
  overload   weld      10286       8    7.96    1.000     2353    12.183   656.333
  downtime   weld        8004       8    2.82    0.850     2353     5.086     7.189
```

* **Queue high-water mark.** The takt case's weld queue never holds a job (0); the
  seeded case's holds 8 at once — the buffer's whole capacity — at the *same mean
  arrival rate*. That difference is the entire content of "variability queues", and
  it is a property of the assumptions, not of a line.
* **Buffer.** 660 arrivals in the seeded case and 1381 in the downtime case find the
  infeed buffer full and wait outside it (mean 0.52 s and 7.19 s per completed job).
  In the overload case the buffer is full for most of the shift and the mean blocked
  time per job is **656 s**: a finite buffer does not create capacity, it only moves
  the wait.
* **Rework load.** 0.060 of completed joints go to rework, 8.2 visits per 100 good
  joints, 20.5 rework-station seconds per 100 good joints, and the rework station is
  busy 11 % of the shift. The load is bounded by construction: after 2 visits a joint
  is scrapped (42–54 joints per case, `rework exhausted` in the scrap table).
* **Bottleneck.** The weld station, in every case, at utilisation 0.850–1.000 against
  the inspection's 0.48 and the rework's 0.11:

```text
  takt       bottleneck = weld     utilisation 0.850 (1.5300 s mean service, nameplate 2353/h);
                       so throughput <= nameplate x availability = 2353 x 1.000 = 2353 joints/h, and the model completed 2000/h
```

  Relieving the inspection or the rework station would change nothing until the weld
  station's handling time drops — which is the one statement on this page that
  survives a change of the assumptions, because it follows from the *ordering* of the
  service times and not from their values.

## 7. Downtime and rework injection

**Downtime** is a failure process on the weld station only: exponential time to
failure (MTBF), exponential time to repair (MTTR), both drawn from the seeded
generator. A failure **aborts the weld under the laser and scraps that joint** — an
interrupted weld is not a weld, and this repository has no re-weld-over-a-partial-weld
physics to rework it with — and the jobs behind it queue until the repair.

```text
  MTBF       failures   down s   expect    avail avail expect    good/h   cycle s      held     scrap
  none              0        0        0    1.000        1.000      1919      7.24        17     0.045
  3600 s            0        0        0    1.000        0.938      1922      7.27        17     0.046
  1800 s            3      252      720    0.982        0.882      1910     14.91       103     0.045
  600 s           16     2021     3840    0.865        0.714      1841    215.46       390     0.048
```

* At this load, downtime costs **availability and cycle time long before it costs
  output**: the weld station has 15 % of spare capacity, so the queue a repair leaves
  is absorbed after the repair and the joints still leave. MTBF 1800 s doubles the
  mean cycle time (7.2 s → 14.9 s) for 0.5 % of the good joints; MTBF 600 s takes the
  station down 14 % of the shift, pushes the mean cycle time to 3.6 minutes and costs
  4 % of the output.
* The drawn columns sit off the expected ones because **four hours draws a handful of
  failures and a handful of repairs, and neither is a rate**: the 3600 s row draws no
  failure at all and beats the no-downtime row by 0.2 %, which is the seed's noise and
  not a benefit of breaking the station.
* Downtime reaches the scrap rate too, but only through the interrupted welds: 2 of
  the downtime case's 358 scraps.

**Rework** is a loop, not a station: inspection sends 6 % of joints to rework, the
rework sends them back to *inspection* (nothing is claimed about a reworked joint
before it is re-inspected), and a joint that fails twice is scrapped. The rework
station's service time is one constant, which is the coarsest assumption on this page
— see §10.

## 8. The sensitivities: how much of each KPI is an assumption

**Takt** (no downtime, deterministic arrivals):

```text
  takt s   offered/h     good/h weld util   weld hwm   blocked   held hwm     scrap
           (nominal)
  1.40          2571       2244     1.000          8     10191        866     0.046
  1.80          2000       1908     0.850          0         0          0     0.046
  2.40          1500       1431     0.638          0         0          0     0.046
  3.00          1200       1145     0.510          0         0          0     0.046
```

Below the mean weld cycle (1.530 s) the takt case never queues and the output is the
arrival rate's; above it the buffer fills and the output is the bottleneck's. **That
cross-over is the whole content of this page's throughput claim**, and the cycle it
crosses at is 98 % handling assumption.

**Inspection sensitivity** (seeded case; the pass/rework split is a draw and not a yield):

```text
  pass     rework      scrap    good/h  attempt/h  scrap rate  rework/100
  0.70     0.20         0.10      1772      2010     0.118      29.1
  0.87     0.06         0.07      1869      2024     0.077       8.3
  0.90     0.06         0.04      1919      2011     0.045       8.2
  0.96     0.03         0.01      1978      2005     0.013       3.6
  0.99     0.005        0.005     1996      2007     0.006       0.9
```

The scrap rate moves from 0.006 to 0.118 across the five labelled splits while the
weld cycle stays the same. That is the point: the output is bounded by the weld
station, but the **good-part rate** is set by an inspection assumption this model
does not measure. **No row is a measured yield.** The 0.87 and 0.96 rows are published classifier accuracies from the oct-research snapshot (OCT + photodiode fusion and SWIR/audio gas tightness), used as decision bounds, not as station pass rates or calibration.

**Downtime**: §7's table. **Horizon**, which is the transient and not a property of a
station:

```text
  horizon      arrived makespan s  offered/h  attempt/h    good/h     scrap
  1.0             2027       3608       2022       2022      1928     0.047
  4.0             8046      14406       2011       2011      1919     0.045
  16.0           32134      57606       2008       2008      1918     0.045
```

A run starts empty and drains at the end, so its throughput is its own arrival
sample's rate over its own span; the three rows span 2008–2022 joints/h, under 1 %,
and that spread is the seed's sampling noise and the transient. **No row is calibrated
against a real shift.**

## 9. The relations the model asserts before it prints

`main` runs the 16 checks first and exits non-zero without printing a KPI if one
fails, because a number printed above a failing check at the bottom of a page is a
number nobody reads correctly. The full list, as the run prints it:

```text
  [pass] every arrival exits exactly once: 34337 arrived, 34337 completed, 0 stranded
  [pass] every run's span ends at its last exit: 0 case(s) whose span differs from its last exit
  [pass] every scrap names exactly one cause: 0 scrap without a cause, of 1569
  [pass] no station is more than busy and the infeed buffer never overflows
  [pass] the bottleneck bounds the throughput: 0 case(s) above nameplate x availability
  [pass] Little's law holds on every queue (L = lambda x W): worst relative gap 2.15e-13
  [pass] takt arrivals below the weld cycle leave no queue
  [pass] the same mean rate as a Poisson stream does queue
  [pass] an overloaded takt fills the infeed buffer and holds arrivals
  [pass] downtime costs availability and cycle time, and scraps the weld it interrupted
  [pass] every interrupted weld voids exactly one done-event: 2 interrupted, 2 void
  [pass] the rework load is counted per visit, and the cap holds
  [pass] yield, scrap and rework are fractions of the completed jobs
  [pass] the same seed replays bit for bit and another seed does not
  [pass] the inspection probabilities sum to one
  [pass] every service time is labelled, and the weld cycle contains its laser-on time
```

The 37 unit tests cover the generator (replay, ranges, the exponential's mean), the
event list (ordering, tie-break, no-job events), the service times, the station
mechanics (free/busy/down, the exact time-integrals, a held arrival's admission), the
verdict and the rework cap, and whole runs: conservation, Little's law, the buffer
cap, the void-event count, the bottleneck bound, the fractions, the replay digest, and
a case that runs one job and a case that runs none.

## 10. Caveats

**Synthetic. Not measured factory data. Not calibrated. No hardware validation. No
predicted weld penetration.**

1. **Nothing was measured.** Every arrival, every service time, every failure and
   every inspection outcome is generated. The only number the model reads out of the
   repository is a scenario file's laser-on duration, and that is itself a model's
   duration.
2. **The inspection outcome is a draw, not the loop's verdict.** `production_station`
   runs `pipeline::run_closed_loop` and reports what the loop decided; this page
   draws from three labelled probabilities, because a rate needs a frequency and no
   source in this repository states how often a line sees a gap or a spatter burst.
   Nothing here is a classifier, a calibration or a quality record.
3. **No predicted weld penetration**, in either direction: the model says nothing
   about how deep any weld goes. Its laser-on times are the scenario files' own, and
   its scrap is a probability and not a depth.
4. **No service-time variability.** Every stage's service time is deterministic. Real
   stations vary, and that variability queues too, so the queue statistics here are
   lower bounds on the variability of a real station with the same mean times.
5. **One weld head, one inspection station, one rework station, no crew, no shifts, no
   maintenance schedule, no upstream or downstream line.** The arrival stream is the
   only source of work, and the infeed buffer's far side is not modelled.
6. **The seam mix is a rotating stimulus set, not a product mix.** Job *i* takes
   `SEAMS[i % 4]`, so the four disturbance families appear equally often by
   construction and no frequency is claimed for any of them.
7. **Rework is one service time.** There is no re-weld-over-a-weld physics in this
   repository, so "rework" is a constant and a probability and not a seam.
8. **A finite horizon.** Every rate is measured over the span of one run that starts
   empty and drains at the end; §8's horizon table shows how much that is worth here
   (under 1 %), and it would be worth more on a shorter or a busier run.
9. **A sample path, not a distribution.** One seed per case, so every number is one
   sample path of a stochastic model. Change `SEED` and the numbers move by a few per
   cent — which is the honest size of the noise on this page and not a feature of any
   station.

## 11. What a reader must not take away

1. **The throughput is not a station's throughput.** It is `completed / span` for one
   synthetic arrival stream against three service times that are assumptions. Change
   `WELD_HANDLING_S` and every number on this page moves.
2. **The scrap and the rework are draws.** They are not a yield, not a quality record
   and not a claim about a weld.
3. **No queue here was ever observed.** High-water marks, mean waits and the
   bottleneck are properties of the assumptions in §3. The model is useful for *how a
   station answers a change* — a takt, a buffer depth, an MTBF — and for nothing
   absolute.

**How to change it:** every constant of §3 is a named `const` at the top of
`station_des.rs` with its label in its doc comment, the four cases are
`Config::cases()`, and the three sensitivity sweeps are
`TAKT_SENSITIVITY_S` / `DOWNTIME_SENSITIVITY_S` / `HORIZON_SENSITIVITY_S`. A reader
who wants a different station changes a constant and reads a different model; the
16 checks of §9 still have to hold before it prints.
