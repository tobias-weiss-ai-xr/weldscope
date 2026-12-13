use detect::{analyse, DetectConfig};

struct Noise(u64);
impl Noise {
    fn next(&mut self, amp: f32) -> f32 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let a = (self.0 >> 33) as f32 / u32::MAX as f32;
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let b = (self.0 >> 33) as f32 / u32::MAX as f32;
        (a + b - 1.0) * amp
    }
}

fn build(f: impl Fn(f32) -> f32, dx: f32, noise: f32, reverse: bool) -> Vec<(f32, f32)> {
    let mut rng = Noise(12345);
    let mut pts = Vec::new();
    let mut x = 0.0f32;
    while x <= 2000.0 {
        pts.push((x, f(x) + rng.next(noise)));
        x += dx;
    }
    if reverse {
        pts.reverse();
    }
    pts
}

#[test]
fn scratch() {
    let cfg = DetectConfig::default();
    let cases: Vec<(&str, Vec<(f32, f32)>)> = vec![
        (
            "hairpin: high 0-800, gap 800-1100 (floor -400), sheet 1100+",
            build(
                |x| {
                    if x < 800.0 {
                        800.0
                    } else if x < 1100.0 {
                        -400.0
                    } else {
                        0.0
                    }
                },
                10.0,
                10.0,
                false,
            ),
        ),
        (
            "busbars: high, gap 800-1100 at 0, high",
            build(
                |x| {
                    if x >= 800.0 && x < 1100.0 {
                        0.0
                    } else {
                        800.0
                    }
                },
                10.0,
                10.0,
                false,
            ),
        ),
        (
            "v-groove in low plateau (depth 300, top width 400) after a step",
            build(
                |x| {
                    let base = if x < 500.0 { 800.0 } else { 0.0 };
                    let g = (x - 1400.0).abs();
                    if g < 200.0 {
                        base - 300.0 * (1.0 - g / 200.0)
                    } else {
                        base
                    }
                },
                10.0,
                10.0,
                false,
            ),
        ),
        (
            "flat groove depth 200 width 300 in the low plateau",
            build(
                |x| {
                    let base = if x < 500.0 { 800.0 } else { 0.0 };
                    if x >= 1200.0 && x < 1500.0 {
                        base - 200.0
                    } else {
                        base
                    }
                },
                10.0,
                10.0,
                false,
            ),
        ),
        (
            "step 800 + tilt -1.2 + noise, coarse 25 um sampling, reversed order",
            build(
                |x| x * (-1.2f32).to_radians().tan() + if x < 900.0 { 800.0 } else { 0.0 },
                25.0,
                10.0,
                true,
            ),
        ),
        (
            "tilt only, 4 deg",
            build(|x| x * 4.0f32.to_radians().tan(), 10.0, 10.0, false),
        ),
        (
            "step 812 + gap 288 + tilt 1.4 (doc example)",
            build(
                |x| {
                    let base = x * 1.4f32.to_radians().tan();
                    if x >= 1000.0 && x < 1288.0 {
                        base - 812.0
                    } else {
                        base + 0.0
                    }
                },
                4.0,
                8.0,
                false,
            ),
        ),
        (
            "step of 60 um only (below threshold)",
            build(|x| if x < 1000.0 { 60.0 } else { 0.0 }, 10.0, 10.0, false),
        ),
        (
            "short scan: 40 points",
            build(|x| if x < 200.0 { 800.0 } else { 0.0 }, 10.0, 10.0, false),
        ),
    ];
    for (name, pts) in cases {
        let r = analyse(&pts, &cfg);
        println!("{name}\n   -> {r:?}");
    }
}

#[test]
fn scratch_edge_cases() {
    let cfg = DetectConfig::default();
    let cases: Vec<(&str, Vec<(f32, f32)>)> = vec![
        (
            "4 points, clear step",
            vec![(0.0, 800.0), (10.0, 795.0), (20.0, 5.0), (30.0, -5.0)],
        ),
        (
            "6 points, clear step",
            vec![
                (0.0, 800.0),
                (10.0, 795.0),
                (20.0, 805.0),
                (30.0, 5.0),
                (40.0, -5.0),
                (50.0, 0.0),
            ],
        ),
        (
            "same x everywhere",
            vec![(5.0, 800.0), (5.0, 0.0), (5.0, 800.0), (5.0, 0.0)],
        ),
        ("irregular sampling + shuffled", {
            let mut v: Vec<(f32, f32)> = Vec::new();
            let mut x = 0.0f32;
            let mut i = 0;
            while x < 1500.0 {
                let z = if x < 700.0 { 800.0 } else { 0.0 };
                v.push((x, z));
                x += if i % 3 == 0 { 7.0 } else { 13.0 };
                i += 1;
            }
            v.reverse();
            v
        }),
        ("one huge spike on the low plateau", {
            let mut v: Vec<(f32, f32)> = (0..200)
                .map(|i| {
                    let x = i as f32 * 10.0;
                    (x, if x < 900.0 { 800.0 } else { 0.0 })
                })
                .collect();
            v[150].1 = 5000.0;
            v
        }),
        (
            "step at the very edge (3 high points)",
            (0..200)
                .map(|i| {
                    let x = i as f32 * 10.0;
                    (x, if x < 30.0 { 800.0 } else { 0.0 })
                })
                .collect(),
        ),
        ("n=5000, 2 um sampling, step+gap+noise", {
            let mut rng = Noise(7);
            (0..5000)
                .map(|i| {
                    let x = i as f32 * 2.0;
                    let z = if (900.0..1200.0).contains(&x) {
                        x * 0.7f32.to_radians().tan() - 810.0
                    } else {
                        x * 0.7f32.to_radians().tan()
                    };
                    (x, z + rng.next(10.0))
                })
                .collect()
        }),
        (
            "coarse 100 um sampling, gap 300",
            (0..21)
                .map(|i| {
                    let x = i as f32 * 100.0;
                    (
                        x,
                        if (1000.0..1300.0).contains(&x) {
                            0.0
                        } else {
                            800.0
                        },
                    )
                })
                .collect(),
        ),
    ];
    for (name, pts) in cases {
        let start = std::time::Instant::now();
        let r = analyse(&pts, &cfg);
        println!("{name}\n   -> {r:?}  ({:?})", start.elapsed());
    }
}
