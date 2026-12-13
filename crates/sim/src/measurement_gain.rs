//! **The measurement gain**: how much keyhole light comes back when the OCT
//! spot moves off the keyhole.
//!
//! ```text
//! measurement_gain(offset) = max(0, 1 - (offset_um / spot_um)^2)
//! ```
//!
//! **A model choice, not a measured reflectivity-versus-offset curve.** No paper
//! in the corpus states how the OCT return falls off as the measuring spot
//! leaves the keyhole. What the corpus does state is the spot itself
//! (`sensor.oct_spot_um` = 34 µm, Dib et al. 2026,
//! doi:10.1016/j.jajp.2026.100396) and that a spot which misses the keyhole
//! returns nothing usable (Sokolov et al. 2020, doi:10.2351/7.0000336, want the
//! measuring error below 0.15 mm for a "distinct" OCT signal — the opposite
//! regime). The parabola is the simplest law with the two properties the model
//! needs: **full return at zero offset**, **exactly dark at one spot diameter**,
//! and monotone in between. It replaces an earlier linear `1 - offset / spot`,
//! which went dark in the same place but gave away the return far too cheaply:
//! at half a spot the line keeps 50 % where the parabola keeps 75 %, and at a
//! quarter of a spot 75 % against 94 %. A small misalignment is survivable in a
//! real seam; only a full spot diameter is not.
//!
//! **Model-level only: not silicon, not a measurement, and no predicted weld
//! penetration.**

/// The fraction of the returning keyhole light that survives a beam offset:
/// `max(0, 1 - (offset_um / spot_um)^2)`.
///
/// A negative offset is the same miss as its absolute value, and an offset of one
/// spot diameter or more is exactly dark.
///
/// ```
/// let spot = 34.0;
/// assert!((sim::spot_overlap(0.0, spot) - 1.0).abs() < 1e-6);
/// assert!(sim::spot_overlap(spot, spot).abs() < 1e-6); // one spot diameter: dark
/// assert!((f64::from(sim::spot_overlap(spot / 2.0, spot)) - 0.75).abs() < 1e-6);
/// ```
pub fn spot_overlap(offset_um: f64, spot_um: f64) -> f32 {
    assert!(
        spot_um.is_finite() && spot_um > 0.0,
        "the OCT spot must be a finite, positive diameter in um: {spot_um}"
    );
    assert!(
        offset_um.is_finite(),
        "the beam offset must be finite: {offset_um}"
    );
    let r = offset_um.abs() / spot_um;
    (1.0 - r * r).max(0.0) as f32
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_spot_diameter_is_exactly_dark() {
        let spot = 34.0;
        assert!(
            (f64::from(spot_overlap(0.0, spot)) - 1.0).abs() < 1e-6,
            "on the keyhole"
        );
        assert_eq!(
            f64::from(spot_overlap(spot, spot)),
            0.0,
            "one spot diameter"
        );
        assert_eq!(
            f64::from(spot_overlap(2.0 * spot, spot)),
            0.0,
            "past it: still dark"
        );
        assert!(
            (f64::from(spot_overlap(spot / 2.0, spot)) - 0.75).abs() < 1e-6,
            "half a spot"
        );
    }

    #[test]
    fn the_law_is_monotone_and_symmetric() {
        let spot = 34.0;
        let mut last = f64::MAX;
        for k in 0..=8 {
            let g = f64::from(spot_overlap(spot * k as f64 / 8.0, spot));
            assert!(
                g <= last,
                "the return must fall with the offset: {g} after {last}"
            );
            last = g;
        }
        assert_eq!(spot_overlap(-17.0, spot), spot_overlap(17.0, spot));
        // ... and it keeps *more* return than the linear law it replaced at
        // every offset short of a full spot diameter (they agree only at 0 and
        // at 1 spot, where both are exactly dark).
        for k in 1..8 {
            let offset = spot * k as f64 / 8.0;
            let g = f64::from(spot_overlap(offset, spot));
            assert!(
                g > 1.0 - offset / spot,
                "at {offset} um the parabola must keep more than the line: {g}"
            );
        }
    }

    #[test]
    fn an_unusable_spot_is_refused() {
        for bad in [0.0, -1.0, f64::NAN] {
            assert!(
                std::panic::catch_unwind(|| spot_overlap(1.0, bad)).is_err(),
                "{bad}"
            );
        }
        assert!(std::panic::catch_unwind(|| spot_overlap(f64::NAN, 34.0)).is_err());
    }
}
