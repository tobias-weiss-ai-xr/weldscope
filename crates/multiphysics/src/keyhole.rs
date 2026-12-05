//! The optical observation of the modelled keyhole: a synthetic A-scan.
//!
//! **What this models.** The OCT beam is aimed down the vapour cavity the
//! thermal field opened, so the A-scan it returns is a depth-domain reflectivity
//! with three reflectors in it:
//!
//! ```text
//! R[b] = keyhole_amp * G(b - z)          <- the keyhole bottom, at depth z
//!      + surface_amp  * G(b)             <- the workpiece surface, at bin 0
//!      + secondary_amp * G(b - 2z)       <- the melt film / second surface
//! A[n] = R[n] + detector floor + detector noise      (both non-negative)
//! ```
//!
//! `z = depth_um / depth_bin_um` is the keyhole depth the thermal model just
//! reported, `G` a narrow Gaussian. The three amplitudes and the detector floor
//! are **model choices**: no paper in the corpus states how bright a surface or
//! a multiple reflection is next to the keyhole bottom, so none of them claims a
//! source. The secondary reflection sits at twice the depth because that is what
//! a second surface looks like to a depth-domain OCT, and it is dropped — not
//! aliased — once `2z` leaves the range a real-valued A-scan can image.
//!
//! **Why the A-scan is non-negative.** The rest of the workspace emits a signed
//! interferogram because an FFT chain wants one; this one is the *depth-domain
//! magnitude* the chain's peak search works on, plus a detector floor, so every
//! sample is finite and `>= 0` by construction. A dark scan is dark at the
//! keyhole and still carries the floor, which is what a real detector does.
//!
//! **Deterministic.** The detector noise comes from a hash of the A-scan index
//! and the sample index, so a run is reproducible without a random crate (the
//! workspace adds no dependency for this) and a test can assert finiteness
//! without seeding anything.
//!
//! **Model-level only:** this is a synthetic A-scan of a modelled cavity, not
//! real sensor data, and it measures nothing.

/// Deepest bin a real-valued A-scan of `bins` samples can image, as a fraction
/// of `bins`: the same ceiling `sim`'s depth profile uses.
pub const IMAGED_FRACTION: f64 = 0.45;

/// Default amplitude of the keyhole-bottom reflection (the dominant one).
pub const DEFAULT_KEYHOLE_AMP: f32 = 1.0;

/// Default amplitude of the surface reflection, under the keyhole bottom so a
/// peak search still returns the keyhole.
pub const DEFAULT_SURFACE_AMP: f32 = 0.6;

/// Default amplitude of the secondary (melt film / second surface) reflection.
pub const DEFAULT_SECONDARY_AMP: f32 = 0.25;

/// Default width of one reflector, in depth bins.
pub const DEFAULT_PEAK_WIDTH_BINS: f32 = 2.5;

/// Default detector floor: the non-negative offset a dark A-scan still has.
pub const DEFAULT_NOISE_FLOOR: f32 = 0.02;

/// Default detector noise amplitude, on top of the floor.
pub const DEFAULT_NOISE_AMP: f32 = 0.02;

/// The synthetic A-scan generator of the modelled optical keyhole.
#[derive(Clone, Debug, PartialEq)]
pub struct KeyholeOptics {
    bins: usize,
    depth_bin_um: f64,
    surface_amp: f32,
    keyhole_amp: f32,
    secondary_amp: f32,
    peak_width_bins: f32,
    noise_floor: f32,
    noise_amp: f32,
    frame: u64,
}

impl KeyholeOptics {
    /// A generator of `bins`-sample A-scans with `depth_bin_um` micrometres per
    /// depth bin and the default amplitudes.
    pub fn new(bins: usize, depth_bin_um: f64) -> KeyholeOptics {
        KeyholeOptics {
            bins,
            depth_bin_um,
            surface_amp: DEFAULT_SURFACE_AMP,
            keyhole_amp: DEFAULT_KEYHOLE_AMP,
            secondary_amp: DEFAULT_SECONDARY_AMP,
            peak_width_bins: DEFAULT_PEAK_WIDTH_BINS,
            noise_floor: DEFAULT_NOISE_FLOOR,
            noise_amp: DEFAULT_NOISE_AMP,
            frame: 0,
        }
    }

    /// Set the three reflector amplitudes.
    pub fn with_amplitutes(
        mut self,
        keyhole_amp: f32,
        surface_amp: f32,
        secondary_amp: f32,
    ) -> KeyholeOptics {
        self.keyhole_amp = keyhole_amp;
        self.surface_amp = surface_amp;
        self.secondary_amp = secondary_amp;
        self
    }

    /// Set the detector floor and noise amplitude.
    pub fn with_detector(mut self, noise_floor: f32, noise_amp: f32) -> KeyholeOptics {
        self.noise_floor = noise_floor;
        self.noise_amp = noise_amp;
        self
    }

    /// Number of samples of one A-scan.
    pub fn bins(&self) -> usize {
        self.bins
    }

    /// Micrometres per depth bin.
    pub fn depth_bin_um(&self) -> f64 {
        self.depth_bin_um
    }

    /// Deepest keyhole depth the A-scan can image, in µm.
    pub fn max_depth_um(&self) -> f64 {
        self.bins as f64 * IMAGED_FRACTION * self.depth_bin_um
    }

    /// How many A-scans the generator has emitted.
    pub fn frame(&self) -> u64 {
        self.frame
    }

    /// Start the noise sequence over, so two models of the same station emit the
    /// same A-scans.
    pub fn reset(&mut self) {
        self.frame = 0;
    }

    /// The depth bin a keyhole of `depth_um` appears at: clamped into the
    /// imaged range, because a deeper cavity has no bin to live in.
    pub fn depth_bin(&self, depth_um: f64) -> f64 {
        (depth_um / self.depth_bin_um).clamp(0.0, self.bins as f64 * IMAGED_FRACTION)
    }

    /// The noise-free depth-domain reflectivity of a keyhole at `depth_um`.
    ///
    /// Non-negative by construction, and with the keyhole bottom as its
    /// dominant peak. `2z` past the imaged range drops the secondary reflection
    /// instead of folding it back into the scan.
    pub fn reflectivity(&self, depth_um: f64) -> Vec<f32> {
        let z = self.depth_bin(depth_um);
        let mut out = vec![0.0f32; self.bins];
        let mut add = |centre: f64, amp: f32| {
            if amp <= 0.0 || !centre.is_finite() {
                return;
            }
            // A Gaussian of `peak_width_bins` sigma: only the few bins around
            // the reflector are touched, the rest of the scan stays clean.
            let span = (self.peak_width_bins as f64 * 4.0).ceil() as usize;
            let lo = (centre.floor() as i64 - span as i64).max(0) as usize;
            let hi = ((centre.ceil() as usize) + span).min(self.bins);
            for b in lo..hi {
                let d = (b as f64 - centre) / self.peak_width_bins as f64;
                out[b] += amp * (-0.5 * d * d).exp() as f32;
            }
        };
        add(z, self.keyhole_amp);
        add(0.0, self.surface_amp);
        let secondary = 2.0 * z;
        if secondary <= self.bins as f64 * IMAGED_FRACTION {
            add(secondary, self.secondary_amp);
        }
        out
    }

    /// The next synthetic A-scan: the reflectivity of a keyhole at `depth_um`
    /// plus the detector floor and noise.
    ///
    /// Always `bins` samples, every sample finite and non-negative. Panics when
    /// `depth_um` is not finite or is negative.
    pub fn scan(&mut self, depth_um: f64) -> Vec<f32> {
        assert!(
            depth_um.is_finite() && depth_um >= 0.0,
            "the keyhole depth must be finite and >= 0, got {depth_um}"
        );
        let frame = self.frame;
        self.frame += 1;
        self.reflectivity(depth_um)
            .into_iter()
            .enumerate()
            .map(|(b, r)| {
                let noise = hash01(frame, b as u64);
                // The floor is what a dark A-scan keeps; the noise rides on it.
                r + self.noise_floor + self.noise_amp * noise
            })
            .collect()
    }
}

/// A deterministic uniform `[0, 1)` from two integers: SplitMix64, so the
/// detector noise needs no random-number dependency and a run is repeatable.
fn hash01(a: u64, b: u64) -> f32 {
    let mut z = a.wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ b.wrapping_mul(0xBF58_476D_1CE4_E5B9)
        ^ 0x1656_6726_2D79_FFA3;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    (z >> 40) as f32 / (1u64 << 24) as f32
}

/// Whether an A-scan is one this model may emit: `bins` samples, every one
/// finite and non-negative.
pub fn is_valid_scan(scan: &[f32], bins: usize) -> bool {
    scan.len() == bins && scan.iter().all(|s| s.is_finite() && *s >= 0.0)
}

/// Index of the largest sample of `scan`, or `None` when it is empty.
pub fn peak_bin(scan: &[f32]) -> Option<usize> {
    let mut best = 0usize;
    for (i, s) in scan.iter().enumerate() {
        if s > &scan[best] {
            best = i;
        }
    }
    (!scan.is_empty()).then_some(best)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scan_is_finite_non_negative_and_has_a_surface_reflection() {
        let mut optics = KeyholeOptics::new(1024, 4.0);
        let scan = optics.scan(480.0);
        assert!(
            is_valid_scan(&scan, 1024),
            "the A-scan must be finite and >= 0"
        );
        assert_eq!(scan.len(), 1024);
        // The surface return is at bin 0 and stands clear of its neighbours.
        assert!(scan[0] > scan[6], "surface {} vs {}", scan[0], scan[6]);
        assert!(scan[0] > 0.5, "surface return {}", scan[0]);
        // The keyhole bottom is the dominant peak, at the depth asked for.
        let peak = peak_bin(&scan).expect("a peak");
        assert!((peak as f64 - 480.0 / 4.0).abs() <= 1.0, "peak at {peak}");
        assert!(
            scan[peak] > scan[0],
            "keyhole {} vs surface {}",
            scan[peak],
            scan[0]
        );
        // The detector floor is there even where nothing reflects.
        assert!(scan[900] >= DEFAULT_NOISE_FLOOR, "{}", scan[900]);
    }

    #[test]
    fn the_scan_follows_the_keyhole_and_saturates_at_the_imaged_range() {
        let mut optics = KeyholeOptics::new(1024, 4.0);
        let shallow = optics.scan(200.0);
        let deep = optics.scan(400.0);
        let p_shallow = peak_bin(&shallow).unwrap();
        let p_deep = peak_bin(&deep).unwrap();
        assert!(p_deep > p_shallow, "{p_shallow} -> {p_deep}");
        // A depth past the imaged range is clamped to the last bin it can live
        // in, not folded back into the scan.
        let max_um = 1024.0 * IMAGED_FRACTION * 4.0;
        let beyond = optics.scan(max_um * 1.5);
        let p_beyond = peak_bin(&beyond).unwrap();
        assert!(
            (p_beyond as f64 - max_um / 4.0).abs() <= 1.0,
            "peak at {p_beyond}"
        );
        assert!(is_valid_scan(&beyond, 1024));
        assert!((optics.depth_bin(max_um * 1.5) - max_um / 4.0).abs() < 1e-9);
    }

    #[test]
    fn the_secondary_reflection_is_at_twice_the_depth_and_never_aliased() {
        let optics = KeyholeOptics::new(1024, 4.0).with_detector(0.0, 0.0);
        let r = optics.reflectivity(300.0);
        let secondary = (600.0_f64 / 4.0) as usize;
        assert!(r[secondary] > 0.1, "secondary {}", r[secondary]);
        // Past the secondary reflection there is nothing but Gaussian tail.
        assert!(r[secondary + 12] < 1e-3, "tail: {}", r[secondary + 12]);
        // Past the imaged range the secondary reflection is dropped.
        let deep = optics.reflectivity(4.0 * 1024.0 * IMAGED_FRACTION * 0.75);
        let mut tail = 0.0f32;
        for (b, v) in deep.iter().enumerate() {
            if b > (1024.0 * IMAGED_FRACTION) as usize {
                tail += v;
            }
        }
        assert_eq!(tail, 0.0, "the secondary reflection aliased: {tail}");
    }

    #[test]
    fn the_noise_is_deterministic_and_stays_non_negative() {
        let mut a = KeyholeOptics::new(64, 4.0);
        let mut b = KeyholeOptics::new(64, 4.0);
        for depth in [0.0, 100.0, 250.0] {
            let sa = a.scan(depth);
            let sb = b.scan(depth);
            assert_eq!(sa, sb, "two identical generators must agree");
            assert!(is_valid_scan(&sa, 64));
        }
        // Zero floor and zero noise leaves a clean, still non-negative scan.
        let clean = KeyholeOptics::new(64, 4.0).with_detector(0.0, 0.0);
        let r = clean.reflectivity(0.0);
        assert!(r.iter().all(|v| v.is_finite() && *v >= 0.0));
        // All three reflectors land on bin 0: 1.0 + 0.6 + 0.25.
        assert!((r[0] - 1.85).abs() < 1e-3, "{}", r[0]);
        // A frame counter that advances, and resets.
        assert_eq!(a.frame(), 3);
        a.reset();
        assert_eq!(a.frame(), 0);
    }

    #[test]
    fn a_zero_depth_keyhole_is_a_surface_return_only() {
        let mut optics = KeyholeOptics::new(256, 4.0).with_detector(0.0, 0.0);
        let r = optics.scan(0.0);
        // Everything collapses onto bin 0: surface + keyhole at the same place.
        assert!(r[0] > 1.4, "{}", r[0]);
        assert!(r[40] < 1e-3, "{}", r[40]);
        assert!(is_valid_scan(&r, 256));
    }

    #[test]
    fn a_non_finite_depth_is_refused() {
        let mut optics = KeyholeOptics::new(64, 4.0);
        assert!(std::panic::catch_unwind(move || optics.scan(f64::NAN)).is_err());
        let mut optics = KeyholeOptics::new(64, 4.0);
        assert!(std::panic::catch_unwind(move || optics.scan(-1.0)).is_err());
    }

    #[test]
    fn the_hash_is_uniform_enough_and_in_range() {
        let mut sum = 0.0f64;
        let n = 4_000;
        for i in 0..n {
            let v = hash01(i as u64, (i * 7) as u64);
            assert!((0.0..1.0).contains(&v), "{v}");
            sum += v as f64;
        }
        let mean = sum / n as f64;
        assert!((mean - 0.5).abs() < 0.05, "mean {mean}");
        assert_eq!(peak_bin(&[]), None);
        assert_eq!(peak_bin(&[1.0, 3.0, 2.0]), Some(1));
        assert!((IMAGED_FRACTION - 0.45).abs() < 1e-12);
    }
}
