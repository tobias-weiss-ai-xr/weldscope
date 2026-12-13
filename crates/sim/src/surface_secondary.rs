//! The two **extra reflectors** of a reactive A-scan: the workpiece surface at
//! depth bin 0, and a second-surface return at twice the keyhole depth.
//!
//! **Both amplitudes are model choices, not measurements.** No paper in the
//! corpus states how bright the surface is next to the keyhole bottom in a
//! coaxial OCT A-scan, and the corpus's only statement about multiple
//! reflections is that they exist — Fleming et al. 2023
//! (doi:10.1016/j.addma.2023.103798) report that inline coherent imaging throws
//! outliers "from multiple reflections". Nothing here is fitted, nothing here
//! is silicon, and the keyhole stays the dominant peak so §11's argmax still
//! returns the keyhole.
//!
//! ```text
//! R[b] = peak_amp * ( 1.00 * G(b - z)                <- keyhole bottom
//!                   + surface_amp   * G(b)           <- workpiece surface
//!                   + secondary_amp * G(b - 2z) )    <- second surface
//! ```
//!
//! **Model-level only: this is not a weld recipe, not a sensor and not real
//! data, and it predicts no weld penetration.**

/// Amplitude of the **surface reflection** at depth bin 0, as a fraction of
/// `peak_amp` (`SimConfig::surface_amp`).
///
/// **A model choice, not a measurement**: 0.25 keeps the surface clearly
/// visible and clearly *below* the keyhole, which is what the chain's
/// dominant-peak search needs. The corpus states no such ratio.
pub const DEFAULT_SURFACE_AMP: f32 = 0.25;

/// Amplitude of the **secondary reflection** at twice the keyhole depth, as a
/// fraction of `peak_amp` (`SimConfig::secondary_amp`).
///
/// **A model choice**: 0.15 sits under the keyhole (1.0) and under the surface
/// (0.25). Fleming et al. 2023 (doi:10.1016/j.addma.2023.103798) report that
/// such multiple-reflection outliers exist; the amplitude is not stated.
pub const DEFAULT_SECONDARY_AMP: f32 = 0.15;

pub(crate) fn default_surface_amp() -> f32 {
    DEFAULT_SURFACE_AMP
}

pub(crate) fn default_secondary_amp() -> f32 {
    DEFAULT_SECONDARY_AMP
}

/// The three reflectors of one reactive A-scan, in the depth domain: the
/// keyhole bottom at `keyhole_bin` (amplitude 1.0, dominant), the workpiece
/// surface at bin 0 and a second-surface return at `2 x keyhole_bin`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reflectors {
    /// Depth bin of the keyhole bottom.
    pub keyhole_bin: f32,
    /// Surface amplitude as a fraction of the keyhole's.
    pub surface_amp: f32,
    /// Secondary amplitude as a fraction of the keyhole's.
    pub secondary_amp: f32,
}

impl Reflectors {
    /// The reflectors of a keyhole at `keyhole_bin`.
    pub fn new(keyhole_bin: f32, surface_amp: f32, secondary_amp: f32) -> Self {
        Self {
            keyhole_bin,
            surface_amp,
            secondary_amp,
        }
    }

    /// The depth-domain amplitude at bin `b`, in units of the keyhole's peak:
    /// the sum of the three reflectors, each a Hermitian-symmetric Gaussian pair
    /// of width `width_bins` so the inverse transform stays real-valued.
    ///
    /// **A reflector deeper than the profile extends is not imaged**: the
    /// real-valued A-scan carries only `bins / 2` independent depth bins, so the
    /// secondary return is dropped once `2z` leaves them — out of the measuring
    /// range, not aliased back into it as a ghost peak.
    pub fn at(&self, b: usize, bins: usize, width_bins: f32) -> f32 {
        let nf = bins as f32;
        let bf = b as f32;
        let w = width_bins;
        let half = nf * 0.5;
        let mut g = 0.0f32;
        for (pos, amp) in [
            (self.keyhole_bin, 1.0f32),
            (0.0, self.surface_amp),
            (2.0 * self.keyhole_bin, self.secondary_amp),
        ] {
            if amp <= 0.0 || !pos.is_finite() || pos >= half {
                continue;
            }
            let d1 = (bf - pos) / w;
            let d2 = (nf - bf - pos) / w;
            g += amp * ((-0.5 * d1 * d1).exp() + (-0.5 * d2 * d2).exp());
        }
        g
    }

    /// Whether the secondary return is inside the profile at all.
    pub fn images_secondary(&self, bins: usize) -> bool {
        self.secondary_amp > 0.0 && (2.0 * self.keyhole_bin) < bins as f32 * 0.5
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keyhole_is_always_the_dominant_reflector() {
        let r = Reflectors::new(80.0, DEFAULT_SURFACE_AMP, DEFAULT_SECONDARY_AMP);
        let keyhole = r.at(80, 512, 5.333);
        assert!(
            (keyhole - 1.0).abs() < 1e-3,
            "normalised to the keyhole: {keyhole}"
        );
        // The surface is a quarter of it, the secondary a sixth, and both are
        // real peaks in their own right rather than shoulders of the keyhole.
        let surface = r.at(0, 512, 5.333);
        let secondary = r.at(160, 512, 5.333);
        assert!(
            (surface / keyhole - DEFAULT_SURFACE_AMP).abs() < 1e-3,
            "{surface}"
        );
        assert!(
            (secondary / keyhole - DEFAULT_SECONDARY_AMP).abs() < 1e-3,
            "{secondary}"
        );
        assert!(keyhole > surface && surface > secondary);
        assert!(surface > r.at(1, 512, 5.333) && surface > r.at(20, 512, 5.333));
        assert!(secondary > r.at(159, 512, 5.333) && secondary > r.at(161, 512, 5.333));
    }

    #[test]
    fn an_out_of_range_secondary_is_dropped_not_aliased() {
        // 128 depth bins: a keyhole at bin 80 puts 2z = 160 out of range.
        let r = Reflectors::new(80.0, 0.0, DEFAULT_SECONDARY_AMP);
        assert!(!r.images_secondary(256), "2z must be out of range");
        // So nothing stands above the keyhole's own width anywhere past it.
        for b in (110..128).step_by(3) {
            assert!(r.at(b, 256, 5.333) < 1e-3, "a ghost at bin {b}");
        }
        // Inside the range the same reflector *is* imaged.
        let wide = Reflectors::new(80.0, 0.0, DEFAULT_SECONDARY_AMP);
        assert!(wide.images_secondary(512));
        assert!((wide.at(160, 512, 5.333) / wide.at(80, 512, 5.333) - 0.15).abs() < 1e-3);
    }

    #[test]
    fn a_zero_amplitude_reflector_contributes_nothing() {
        let r = Reflectors::new(80.0, 0.0, 0.0);
        assert_eq!(r.at(0, 512, 5.333), 0.0, "no surface return was asked for");
        assert!(!r.images_secondary(512));
        // ... and the keyhole reflection alone is the old single-reflector one.
        let only = Reflectors::new(80.0, 0.0, 0.0);
        let d1: f32 = (80.0 - 80.0) / 5.333;
        let d2: f32 = (512.0 - 80.0 - 80.0) / 5.333;
        let expected = (-0.5 * d1 * d1).exp() + (-0.5 * d2 * d2).exp();
        assert!((only.at(80, 512, 5.333) - expected).abs() < 1e-5);
    }
}
