//! The plant the closed loop answers through: the empirical map (the
//! default), the reduced-order 1-D physical model behind `--physical`, or the
//! reduced-order **axisymmetric 2-D** model behind `--physical2d`.
//!
//! ```text
//!          --physical / --physical2d  (default: off, i.e. the map)
//!                                     |
//!      +-----------------------------+------------------------------+
//!      |                             |                              |
//!  PlantKind::Map            PlantKind::Physical          PlantKind::Physical2D
//!  sim::KeyholeModel         multiphysics::StationModel   multiphysics::StationModel2D
//!  d_ss(P, v) = k P^1/4      rho cp dT/dt = d/dz(k dT/dz) rho cp dT/dt = (1/r) d/dr(k r dT/dr)
//!    * (v/v_a)^-1               + q(z) - rho cp (v/L)(T-T_amb)   + d/dz(k dT/dz) + q(r,z)
//!      |                          | melt front, keyhole =        | k(T), cp(T), recoil, Marangoni, plume
//!      |                          | the boiling isotherm         | pool depth/width, keyhole depth/radius
//!      |            one depth in um                             |
//!      +-----------------------------+------------------------------+
//!                                    v
//!              sim::Reflectors -> depth-domain reflectivity
//!              -> real inverse transform -> signed interferogram
//!              -> fpgasim mesh -> chain -> control::step -> sim::Actuator
//! ```
//!
//! # What changes in the physical mode, and what does not
//!
//! **Exactly one thing changes: where the depth comes from.** The chain, the
//! controller, the actuator, the window logic, the acceptance window, the KPI
//! definitions and the A-scan's own radiometry are the same code the default
//! mode runs. The A-scan is built with the *same* three-reflector recipe the
//! empirical plant emits (`sim::Reflectors`, the recipe's amplitudes and
//! reflector width, the recipe's sample and detector noise), on the loop's own
//! depth grid, so the two modes differ in the depth and in nothing else. That is
//! what makes them comparable at all — and even then only *qualitatively*, see
//! below.
//!
//! `StationModel::scan()` (1024 bins at 4 µm, with its own detector floor) is
//! the model's standalone A-scan. The loop does **not** run the chain on it: the
//! chain runs on the loop's mesh and the loop's length scale, and the station is
//! asked only for the depth its energy balance produced.
//!
//! # Two physical models, one plant body
//!
//! `--physical2d` adds a third plant, [`PlantKind::Physical2D`], and **no new
//! loop**: the 2-D axisymmetric station
//! (`multiphysics::StationModel2D`, `docs/design-fpga-ai.md` §23) offers the
//! same plant API as the 1-D column, so the trait [`ReducedOrderStation`] is
//! all [`PhysicalPlant`] needs and one plant body serves both. The two physical
//! modes differ in the model that produces the depth — a 1-D column against a
//! depth x radius field with `k(T)`, `cp(T)`, recoil, Marangoni spread and plume
//! attenuation — and in nothing else: same chain, same controller, same
//! actuator, same window logic, same A-scan recipe, same KPI definitions. The
//! 2-D mode is therefore a **second comparison beside `--physical`**, not an
//! upgrade of it and not a step towards validation: adding a dimension added
//! labelled assumptions, not evidence.
//!
//! # Why the station is pre-heated, and why the step is the A-scan period
//!
//! `sim::KeyholeModel::advance_with_input` begins *mid-seam*: its first call
//! sets the depth to the steady state of the power it was handed, because a seam
//! is a piece of a longer weld and not a cold start. The physical mode makes the
//! same choice explicitly: the station is advanced at the delivered power and
//! the seam's speed, on a coarse step, until it has had [`PREHEAT_S`] to reach
//! its quasi-steady state, and *then* the control step is set to the seam's
//! A-scan period so one call advances exactly one A-scan. Without it the first
//! several milliseconds of every seam would be a cold keyhole and the KPIs would
//! measure the warm-up rather than the controller.
//!
//! # What this may and may not say
//!
//! It may say that the loop closes through the physical model and stays finite,
//! that more power deepens the modelled keyhole, and how the seam KPIs come out
//! *on this model*. It may **not** say that the physical mode predicts a weld
//! penetration, that its depths are measured or calibrated against a
//! cross-section, that its KPIs are comparable with the empirical map's, or that
//! anything here validates hardware. The model's keyhole depth is anchored on no
//! measured penetration at all (the ledger's 0.68 mm at 800 W is a published
//! figure the model is *not* fitted to), which is the whole reason the default
//! remains the empirical map: `docs/design-fpga-ai.md` §22. All of that holds
//! for `--physical2d` as well, and one more thing does: **the 2-D model is not
//! validated against anything either** (`docs/design-fpga-ai.md` §24).

use multiphysics::{
    ConstantLabel, Material, Station2DConfig, StationConfig, StationModel, StationModel2D,
    StationStatus, StationStatus2D, MODEL_NAME, MODEL_NAME_2D,
};
use sim::Sources;

use crate::closed_loop::{LoopConfig, LOOP_MODEL};

/// How long the physical station is pre-heated before the seam starts, in
/// seconds.
///
/// **A labelled model choice.** The field's own refresh time constant is
/// `L_adv / v` = 320 µm / 175 mm/s ≈ 1.8 ms and the keyhole's growth time
/// constant `d / v*` is sub-millisecond at these depths, so 25 ms is more than
/// ten time constants: the keyhole the seam starts on is the quasi-steady one
/// and not a transient of the pre-heat. It is the physical analogue of
/// `sim::KeyholeModel::advance_with_input` starting at `d_ss(P, v)`.
pub const PREHEAT_S: f64 = 0.025;

/// Control step the pre-heat runs on, in seconds: coarser than the seam's
/// A-scan period (the implicit field is stable at any step, and this is a
/// settling phase, not a seam), fine enough to resolve the phase change.
pub const PREHEAT_STEP_S: f64 = 1.0e-4;

/// Deepest depth bin a real-valued A-scan of `bins` samples can image, as a
/// fraction of `bins` — the same ceiling `sim`'s depth profile and the chain's
/// peak search live under.
pub const IMAGED_FRACTION: f32 = 0.45;

/// Disclaimer the physical mode's JSON report carries.
///
/// It keeps the two statements every report in this workspace carries — this is
/// a model and not a weld recipe, and every KPI is a *relative* statement
/// between controllers — and adds the one the physical model owes: it is
/// reduced-order, it is anchored on no measured cross-section, and it predicts
/// no penetration.
pub const PHYSICAL_DISCLAIMER: &str =
    "Model-level only, and a REDUCED-ORDER physical model: a 1-D \
                             thermal field with a melt front and an optical keyhole, not a \
                             validated CFD/FEA simulation, not a weld recipe, not silicon, not \
                             real sensor data, and NO PREDICTED WELD PENETRATION. The modelled \
                             keyhole depth is anchored on no measured cross-section, so its \
                             absolute value is the model's own; every seam KPI is a RELATIVE \
                             statement between controllers on this seam, and is not comparable \
                             with the empirical map's KPIs for the same seam.";

/// Disclaimer the 2-D physical mode's JSON report carries.
///
/// The same three statements every report carries (a model, not a weld recipe;
/// every KPI relative between controllers; no predicted penetration), plus the
/// ones the axisymmetric model owes: it is **reduced-order and one dimension
/// richer, not one step closer to validated** — its mesh is not converged, its
/// recoil pressure is a ratio and not a vapour-pressure law, its Marangoni term
/// is an inertial stress balance because the ledger carries no viscosity — and
/// its depths are anchored on no measured cross-section. Its KPIs are the
/// model's own and are comparable neither with the empirical map's nor with the
/// 1-D physical mode's.
pub const PHYSICAL2D_DISCLAIMER: &str = "Model-level only, and a REDUCED-ORDER 2-D \
                             axisymmetric physical model: a depth x radius field with labelled \
                             k(T), cp(T), recoil-pressure, Marangoni-spread and plume-attenuation \
                             terms, not a validated CFD/FEA simulation, not a weld recipe, not \
                             silicon, not real sensor data, and NO PREDICTED WELD PENETRATION. \
                             Its mesh is not converged and its depths are anchored on no measured \
                             cross-section, so their absolute values are the model's own; every \
                             seam KPI is a RELATIVE statement between controllers on this seam, \
                             and is comparable neither with the empirical map's KPIs nor with the \
                             1-D physical mode's for the same seam.";

/// Which plant the loop closes through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlantKind {
    /// [`sim::KeyholeModel`]: the three-anchor steady-depth map with a
    /// quarter-power shape. **The default**, so no existing gate or KPI changes.
    Map,
    /// [`multiphysics::StationModel`]: the reduced-order 1-D physical model
    /// (`e2e --physical`). A comparison, not a replacement.
    Physical,
    /// [`multiphysics::StationModel2D`]: the reduced-order 2-D axisymmetric
    /// physical model (`e2e --physical2d`). A **second comparison**, beside
    /// [`PlantKind::Physical`] — not a replacement of the map and not an
    /// upgrade of the 1-D mode: more labelled assumptions, no more evidence.
    Physical2D,
}

impl PlantKind {
    /// The name the CLI and the JSON report's `plant` field use.
    pub fn as_str(&self) -> &'static str {
        match self {
            PlantKind::Map => "empirical map",
            PlantKind::Physical => MODEL_NAME,
            PlantKind::Physical2D => MODEL_NAME_2D,
        }
    }

    /// Whether this is one of the two reduced-order physical models, i.e. not
    /// the empirical map. The flag the report's `physical` field carries: both
    /// physical modes lack a cell probe and both predict no penetration, so both
    /// are flagged; [`Self::model_name`] says which of the two it was.
    pub fn is_physical(&self) -> bool {
        matches!(self, PlantKind::Physical | PlantKind::Physical2D)
    }

    /// The `model` field of a report run on this plant: the standing
    /// "model, not silicon" tag for the map, and the physical crate's own name
    /// (`multiphysics`, `multiphysics2d`) so a physical report can never be
    /// mistaken for the map's — nor one physical model for the other.
    pub fn model_name(&self) -> &'static str {
        match self {
            PlantKind::Map => LOOP_MODEL,
            PlantKind::Physical => MODEL_NAME,
            PlantKind::Physical2D => MODEL_NAME_2D,
        }
    }

    /// The disclaimer a report run on this plant carries.
    pub fn disclaimer(&self) -> &'static str {
        match self {
            PlantKind::Map => crate::closed_loop::DISCLAIMER,
            PlantKind::Physical => PHYSICAL_DISCLAIMER,
            PlantKind::Physical2D => PHYSICAL2D_DISCLAIMER,
        }
    }

    /// What the report's `temp_criterion` field says, i.e. whether the seam's
    /// `T_crit` verdict was evaluated.
    ///
    /// The scenario's `tcrit_c` is the ledger's `cell.tcrit_c`: Kaufmann et
    /// al.'s 65 °C measured 20 mm from a weld, i.e. a **cell probe** figure. The
    /// empirical map has a labelled line for it (`PlantConstants::temp_ss_c`).
    /// Neither reduced-order model has a probe or a distance from the weld: the
    /// 1-D one solves a column of the workpiece and the 2-D one a disc around
    /// the beam, and both report the **melt pool's** peak temperature (thousands
    /// of °C). Comparing that to a cell limit would be a category error, so the
    /// physical modes do not evaluate the criterion and say so instead of
    /// reporting a verdict they cannot support.
    pub fn temp_criterion(&self) -> &'static str {
        match self {
            PlantKind::Map => {
                "evaluated: peak_temp_c is the map's labelled cell-probe line, compared \
                 against the scenario's tcrit_c"
            }
            PlantKind::Physical => {
                "NOT evaluated: the reduced-order model has no cell probe and no distance \
                 from the weld, and its peak_temp_c is the melt pool's (thousands of degC), \
                 so the scenario's cell.tcrit_c is not comparable with it"
            }
            PlantKind::Physical2D => {
                "NOT evaluated: the 2-D reduced-order model has no cell probe and no \
                 distance from the weld either (it solves a disc around the beam, and its \
                 peak_temp_c is the melt pool's, thousands of degC), so the scenario's \
                 cell.tcrit_c is not comparable with it"
            }
        }
    }
}

/// What the loop's physical plant needs from a reduced-order station.
///
/// [`multiphysics::StationModel`] (the 1-D column, `--physical`) and
/// [`multiphysics::StationModel2D`] (the axisymmetric field, `--physical2d`)
/// both offer exactly this, so [`PhysicalPlant`] is written once over the trait
/// and the two physical modes differ **in the model that produces the depth and
/// in nothing else**: same chain, controller, actuator, window logic, A-scan
/// recipe and KPI definitions. Every item below is the station's own method,
/// delegated — nothing here is a second implementation of a physical result, and
/// nothing here makes the 2-D model validated (§24 of the design note).
pub trait ReducedOrderStation: Sized {
    /// The station's own state snapshot, as a report prints it.
    type Status;

    /// Build the station **cold** over the Al/Cu lap joint `joint_um` (top sheet
    /// first), the ledger's two materials — the anchor joint's pair. A thickness
    /// step or a gap changes the geometry and nothing else, because the corpus
    /// carries thermal constants for no other partner.
    fn cold(joint_um: (f64, f64), sources: &Sources) -> Self;

    /// Set the station's control step, in seconds.
    fn set_step_s(&mut self, step_s: f64);

    /// Advance `seconds` at a fixed operating point and return the last A-scan:
    /// the way the plant reaches a quasi-steady keyhole before the seam starts.
    fn advance_for_s(&mut self, power_w: f64, speed_mm_s: f64, seconds: f64) -> Vec<f32>;

    /// Advance one control step and return the A-scan of the keyhole reached.
    fn advance_with_input(&mut self, power_w: f64, speed_mm_s: f64) -> Vec<f32>;

    /// The **optical keyhole** depth in µm: what the A-scan shows. Never the
    /// melt-pool depth and never a predicted penetration.
    fn depth_um(&self) -> f32;

    /// Whether the keyhole has left the joint (blow-through).
    fn blow_through(&self) -> bool;

    /// Peak temperature of the solved field in °C — the melt pool's.
    fn temperature_c(&self) -> f64;

    /// Weld a joint of a different thickness, carrying the thermal state across.
    fn set_joint_um(&mut self, top_um: f64, bottom_um: f64);

    /// Provenance labels of every ledger constant the station runs on.
    fn provenance_labels(&self, sources: &Sources) -> Vec<ConstantLabel>;

    /// The station's state, for the report.
    fn status(&self) -> Self::Status;
}

impl ReducedOrderStation for StationModel {
    type Status = StationStatus;

    fn cold(joint_um: (f64, f64), sources: &Sources) -> Self {
        StationModel::new(StationConfig::lap(
            Material::aluminium(sources),
            joint_um.0,
            Material::copper(sources),
            joint_um.1,
            sources,
        ))
    }

    fn set_step_s(&mut self, step_s: f64) {
        StationModel::set_step_s(self, step_s);
    }

    fn advance_for_s(&mut self, power_w: f64, speed_mm_s: f64, seconds: f64) -> Vec<f32> {
        StationModel::advance_for_s(self, power_w, speed_mm_s, seconds)
    }

    fn advance_with_input(&mut self, power_w: f64, speed_mm_s: f64) -> Vec<f32> {
        StationModel::advance_with_input(self, power_w, speed_mm_s)
    }

    fn depth_um(&self) -> f32 {
        StationModel::depth_um(self)
    }

    fn blow_through(&self) -> bool {
        StationModel::blow_through(self)
    }

    fn temperature_c(&self) -> f64 {
        StationModel::temperature_c(self)
    }

    fn set_joint_um(&mut self, top_um: f64, bottom_um: f64) {
        StationModel::set_joint_um(self, top_um, bottom_um);
    }

    fn provenance_labels(&self, sources: &Sources) -> Vec<ConstantLabel> {
        StationModel::provenance_labels(self, sources)
    }

    fn status(&self) -> StationStatus {
        StationModel::status(self)
    }
}

impl ReducedOrderStation for StationModel2D {
    type Status = StationStatus2D;

    fn cold(joint_um: (f64, f64), sources: &Sources) -> Self {
        StationModel2D::new(Station2DConfig::lap(
            Material::aluminium(sources),
            joint_um.0,
            Material::copper(sources),
            joint_um.1,
            sources,
        ))
    }

    fn set_step_s(&mut self, step_s: f64) {
        StationModel2D::set_step_s(self, step_s);
    }

    fn advance_for_s(&mut self, power_w: f64, speed_mm_s: f64, seconds: f64) -> Vec<f32> {
        StationModel2D::advance_for_s(self, power_w, speed_mm_s, seconds)
    }

    fn advance_with_input(&mut self, power_w: f64, speed_mm_s: f64) -> Vec<f32> {
        StationModel2D::advance_with_input(self, power_w, speed_mm_s)
    }

    fn depth_um(&self) -> f32 {
        StationModel2D::depth_um(self)
    }

    fn blow_through(&self) -> bool {
        StationModel2D::blow_through(self)
    }

    fn temperature_c(&self) -> f64 {
        StationModel2D::temperature_c(self)
    }

    fn set_joint_um(&mut self, top_um: f64, bottom_um: f64) {
        StationModel2D::set_joint_um(self, top_um, bottom_um);
    }

    fn provenance_labels(&self, sources: &Sources) -> Vec<ConstantLabel> {
        StationModel2D::provenance_labels(self, sources)
    }

    fn status(&self) -> StationStatus2D {
        StationModel2D::status(self)
    }
}

/// The plant the loop closes through: one depth in µm per A-scan, from any of
/// the three models, behind one API.
///
/// Every method is the analogue of `sim::KeyholeModel`'s, so the loop body in
/// `closed_loop::run_loop` is written once and the plant is chosen by
/// [`PlantKind`] in [`LoopConfig`].
pub enum Plant {
    /// The default: the empirical map.
    Map(sim::KeyholeModel),
    /// `--physical`: the reduced-order 1-D physical model. Boxed, because it
    /// carries an inverse-transform table the size of the mesh.
    Physical(Box<PhysicalPlant<StationModel>>),
    /// `--physical2d`: the reduced-order 2-D axisymmetric physical model. Same
    /// plant body as [`Plant::Physical`], a different station behind it.
    Physical2D(Box<PhysicalPlant<StationModel2D>>),
}

impl Plant {
    /// Build the plant `config` selects, welding `joint_um` and pre-heated (in
    /// the physical mode) at `preheat_w` and `speed_mm_s`.
    ///
    /// `preheat_w` is the power the laser is delivering when the seam starts —
    /// the actuator's, offset included — so the physical station settles at the
    /// operating point the seam actually begins on. It is unused by the map,
    /// which starts at its own steady state anyway.
    pub fn new(
        config: &LoopConfig,
        joint_um: (f64, f64),
        preheat_w: f64,
        speed_mm_s: f64,
        sources: &Sources,
    ) -> Plant {
        match config.plant {
            PlantKind::Map => {
                let mut map =
                    sim::KeyholeModel::reactive(config.recipe.clone(), sources, config.mesh.n);
                map.set_joint(joint_um.0, joint_um.1);
                Plant::Map(map)
            }
            PlantKind::Physical => Plant::Physical(Box::new(PhysicalPlant::new(
                config, joint_um, preheat_w, speed_mm_s, sources,
            ))),
            PlantKind::Physical2D => Plant::Physical2D(Box::new(PhysicalPlant::new(
                config, joint_um, preheat_w, speed_mm_s, sources,
            ))),
        }
    }

    /// Which model this is.
    pub fn kind(&self) -> PlantKind {
        match self {
            Plant::Map(_) => PlantKind::Map,
            Plant::Physical(_) => PlantKind::Physical,
            Plant::Physical2D(_) => PlantKind::Physical2D,
        }
    }

    /// The `model` field of a report run on this plant.
    pub fn model_name(&self) -> &'static str {
        self.kind().model_name()
    }

    /// Whether this is the reduced-order physical model.
    pub fn is_physical(&self) -> bool {
        self.kind().is_physical()
    }

    /// Generate the next A-scan **of a keyhole that answers the laser**, and
    /// advance simulated time by one A-scan. Same inputs and same return as
    /// `sim::KeyholeModel::advance_with_input`.
    pub fn advance_with_input(&mut self, power_w: f64, speed_mm_s: f64) -> Vec<f32> {
        match self {
            Plant::Map(m) => m.advance_with_input(power_w, speed_mm_s),
            Plant::Physical(p) => p.advance_with_input(power_w, speed_mm_s),
            Plant::Physical2D(p) => p.advance_with_input(power_w, speed_mm_s),
        }
    }

    /// The plant's **true** depth in µm: the depth the last emitted A-scan
    /// showed, including any scheduled spatter excursion.
    pub fn true_depth_um(&self) -> f64 {
        match self {
            Plant::Map(m) => m.true_depth_um(),
            Plant::Physical(p) => p.true_depth_um(),
            Plant::Physical2D(p) => p.true_depth_um(),
        }
    }

    /// Whether the keyhole has left the joint (blow-through).
    pub fn blow_through(&self) -> bool {
        match self {
            Plant::Map(m) => m.blow_through(),
            Plant::Physical(p) => p.blow_through(),
            Plant::Physical2D(p) => p.blow_through(),
        }
    }

    /// Peak temperature of the model, in °C.
    ///
    /// **Not the same quantity in the three modes** — the map's is its labelled
    /// cell-probe line, both physical models' is the melt pool's peak — which is
    /// why only the map evaluates the scenario's `T_crit`
    /// ([`PlantKind::temp_criterion`]).
    pub fn peak_temp_c(&self) -> f64 {
        match self {
            Plant::Map(m) => m.peak_temp_c(),
            Plant::Physical(p) => p.peak_temp_c(),
            Plant::Physical2D(p) => p.peak_temp_c(),
        }
    }

    /// Weld a joint of `joint_um = (top_um, bottom_um)`.
    pub fn set_joint(&mut self, joint_um: (f64, f64)) {
        match self {
            Plant::Map(m) => m.set_joint(joint_um.0, joint_um.1),
            Plant::Physical(p) => p.set_joint(joint_um),
            Plant::Physical2D(p) => p.set_joint(joint_um),
        }
    }

    /// Move the OCT spot `offset_um` off the keyhole and return the measurement
    /// gain that leaves (`sim::spot_overlap`, the ledger's own spot).
    pub fn set_beam_offset_um(&mut self, offset_um: f64) -> f32 {
        match self {
            Plant::Map(m) => m.set_beam_offset_um(offset_um),
            Plant::Physical(p) => p.set_beam_offset_um(offset_um),
            Plant::Physical2D(p) => p.set_beam_offset_um(offset_um),
        }
    }

    /// Defocus the OCT spot by `defocus_um`, broadening every depth reflector.
    pub fn set_defocus_um(&mut self, defocus_um: f64) -> f32 {
        match self {
            Plant::Map(m) => m.set_defocus_um(defocus_um),
            Plant::Physical(p) => p.set_defocus_um(defocus_um),
            Plant::Physical2D(p) => p.set_defocus_um(defocus_um),
        }
    }

    /// Schedule a deterministic spatter / keyhole-instability excursion of the
    /// reported depth (`amp_um = 0` clears it).
    pub fn set_spatter(&mut self, amp_um: f64, freq_hz: f64) {
        match self {
            Plant::Map(m) => m.set_spatter(amp_um, freq_hz),
            Plant::Physical(p) => p.set_spatter(amp_um, freq_hz),
            Plant::Physical2D(p) => p.set_spatter(amp_um, freq_hz),
        }
    }

    /// DOIs of every ledger entry this plant reads. The physical model cites the
    /// entries it actually runs on — its materials and beam constants — and
    /// never the map's anchors, which it does not use.
    pub fn dois(&self, sources: &Sources) -> Vec<String> {
        match self {
            Plant::Map(m) => m.plant().dois(sources),
            Plant::Physical(p) => p.dois(sources),
            Plant::Physical2D(p) => p.dois(sources),
        }
    }

    /// The physical model's own state snapshot, or `None` on the map: the two
    /// depths (keyhole and melt pool), the melt film between them, the solved
    /// peak temperature and whether the joint's clamp bound.
    pub fn status(&self) -> Option<StationStatus> {
        match self {
            Plant::Map(_) => None,
            Plant::Physical(p) => Some(p.status()),
            Plant::Physical2D(_) => None,
        }
    }

    /// The 2-D physical model's own state snapshot, or `None` on the map and on
    /// the 1-D mode: the four quantities the axisymmetric station keeps apart
    /// (keyhole depth, melt-pool depth, melt-pool width, keyhole radius), the
    /// solved peak temperature, the recoil pressure, the spatter proxy and
    /// whether the joint's clamp or the disc's rim bound.
    pub fn status_2d(&self) -> Option<StationStatus2D> {
        match self {
            Plant::Map(_) | Plant::Physical(_) => None,
            Plant::Physical2D(p) => Some(p.status()),
        }
    }
}

/// A reduced-order physical station as the loop's plant: `S` is
/// [`StationModel`] (`--physical`) or [`StationModel2D`] (`--physical2d`).
///
/// It holds the station, the A-scan radiometry the loop runs on (the recipe's,
/// so both physical modes and the map emit the same shape of A-scan), and the
/// scratch the inverse transform needs.
pub struct PhysicalPlant<S> {
    /// The model: thermal field, melt front, keyhole.
    station: S,
    /// The recipe's radiometry: reflector amplitudes, width, noise, seed.
    recipe: sim::SimConfig,
    /// Samples of one A-scan: the loop's mesh length.
    bins: usize,
    /// µm per depth bin of the loop's grid.
    depth_bin_um: f64,
    /// Seconds one call to [`PhysicalPlant::advance_with_input`] advances: the
    /// seam's A-scan period.
    dt_s: f64,
    /// How much keyhole light comes back after a beam offset.
    gain: f32,
    /// Extra reflector width from a focal offset, in bins.
    defocus_width_bins: f32,
    /// A scheduled spatter / instability excursion, if any.
    disturbance: Option<sim::DepthDisturbance>,
    /// The ledger's OCT spot, for the beam-offset overlap.
    oct_spot_um: f64,
    /// A-scans emitted so far.
    frame: u64,
    /// Simulated time, in seconds.
    time_s: f64,
    /// The depth the last A-scan showed, in µm.
    shown_um: f64,
    /// Scratch: the depth-domain reflectivity of the A-scan being built.
    reflectivity: Vec<f32>,
    /// Scratch: the signed interferogram the chain runs on.
    interferogram: Vec<f32>,
    /// `cos(2 pi b m / bins)` for `b` in `1 .. bins/2`, `m` in `0 .. bins`:
    /// the real inverse transform's table, built once.
    cosine: Vec<f32>,
}

impl<S: ReducedOrderStation> PhysicalPlant<S> {
    /// The Al/Cu lap joint of `joint_um` (top sheet first), pre-heated at
    /// `preheat_w` and `speed_mm_s`, with its control step set to the seam's
    /// A-scan period.
    ///
    /// The joint's *geometry* comes from the seam and its two materials are the
    /// ledger's aluminium and copper — the anchor joint's pair
    /// (`config/joints/alcu-foil.json`). **A thickness step or a gap changes the
    /// geometry and nothing else** ([`PhysicalPlant::set_joint`]): the corpus
    /// carries no thermal constants for any other partner, so the model keeps
    /// the pair it has instead of inventing a material it cannot source.
    pub fn new(
        config: &LoopConfig,
        joint_um: (f64, f64),
        preheat_w: f64,
        speed_mm_s: f64,
        sources: &Sources,
    ) -> PhysicalPlant<S> {
        let bins = config.mesh.n;
        assert!(
            bins.is_power_of_two() && bins >= 32,
            "the physical plant needs a power-of-two mesh >= 32 samples for its inverse \
             transform, got {bins}"
        );
        let mut station = S::cold(joint_um, sources);
        // Pre-heat on a coarse step, then run one A-scan per step: see the module
        // docs for why the seam must not start on a cold keyhole.
        station.set_step_s(PREHEAT_STEP_S);
        station.advance_for_s(preheat_w, speed_mm_s, PREHEAT_S);
        station.set_step_s(config.dt_s());

        let mut plant = PhysicalPlant {
            station,
            recipe: config.recipe.clone(),
            bins,
            depth_bin_um: config.depth_bin_um(),
            dt_s: config.dt_s(),
            gain: 1.0,
            defocus_width_bins: 0.0,
            disturbance: None,
            oct_spot_um: sources.value("sensor.oct_spot_um"),
            frame: 0,
            time_s: 0.0,
            shown_um: 0.0,
            reflectivity: vec![0.0; bins],
            interferogram: vec![0.0; bins],
            cosine: cosine_table(bins),
        };
        plant.shown_um = f64::from(plant.station.depth_um());
        plant
    }

    /// The reduced-order station, for a caller that wants the field or the
    /// depths.
    pub fn station(&self) -> &S {
        &self.station
    }

    /// Advance one A-scan and return it: the station solves one control step at
    /// the delivered power and the seam's speed, and the A-scan is the depth
    /// reflectivity of the keyhole it reached.
    ///
    /// The reported depth is the modelled keyhole plus any scheduled spatter
    /// excursion — the same rule the empirical plant applies to its own state,
    /// so a spatter scenario means the same thing in both modes.
    pub fn advance_with_input(&mut self, power_w: f64, speed_mm_s: f64) -> Vec<f32> {
        self.station.advance_with_input(power_w, speed_mm_s);
        self.time_s += self.dt_s;
        let excursion = self.disturbance_um();
        self.shown_um = (f64::from(self.station.depth_um()) + excursion).max(0.0);
        let scan = self.emit(self.shown_um);
        self.frame += 1;
        scan
    }

    /// The **optical keyhole** depth the last A-scan showed, in µm: the
    /// boiling isotherm of the solved field, plus any scheduled excursion. Not
    /// the melt-pool depth and not a predicted penetration.
    pub fn true_depth_um(&self) -> f64 {
        self.shown_um
    }

    /// Whether the keyhole has left the joint: the boiling isotherm reached the
    /// back face.
    pub fn blow_through(&self) -> bool {
        self.station.blow_through()
    }

    /// Peak temperature of the solved field, in °C — the melt pool's, which is
    /// thousands of degrees and is **not** the cell probe's.
    pub fn peak_temp_c(&self) -> f64 {
        self.station.temperature_c()
    }

    /// Weld a joint of `joint_um`: the field is rebuilt over the new layer
    /// stack and the thermal state is carried across by depth, so a thickness
    /// step does not throw the melt pool away.
    pub fn set_joint(&mut self, joint_um: (f64, f64)) {
        self.station.set_joint_um(joint_um.0, joint_um.1);
        let depth = f64::from(self.station.depth_um());
        self.shown_um = self.shown_um.min(depth);
    }

    /// Move the OCT spot off the keyhole: the returning light scales with the
    /// spot's overlap, exactly as it does on the empirical plant.
    pub fn set_beam_offset_um(&mut self, offset_um: f64) -> f32 {
        let gain = sim::spot_overlap(offset_um, self.oct_spot_um);
        self.gain = gain;
        gain
    }

    /// Broaden every depth reflector by `defocus_um / depth_bin_um` bins.
    pub fn set_defocus_um(&mut self, defocus_um: f64) -> f32 {
        assert!(
            defocus_um.is_finite() && defocus_um >= 0.0,
            "the focal offset must be finite and non-negative, got {defocus_um}"
        );
        let width = (defocus_um / self.depth_bin_um) as f32;
        self.defocus_width_bins = width;
        width
    }

    /// Schedule a deterministic spatter / instability excursion of the reported
    /// depth, or clear it at `amp_um = 0`.
    pub fn set_spatter(&mut self, amp_um: f64, freq_hz: f64) {
        assert!(
            amp_um.is_finite() && amp_um >= 0.0,
            "the spatter amplitude must be finite and non-negative, got {amp_um}"
        );
        assert!(
            freq_hz.is_finite() && freq_hz > 0.0,
            "the spatter frequency must be finite and positive, got {freq_hz}"
        );
        self.disturbance = (amp_um > 0.0).then_some(sim::DepthDisturbance { amp_um, freq_hz });
    }

    /// The station's own state, for the report.
    pub fn status(&self) -> S::Status {
        self.station.status()
    }

    /// The DOIs of every ledger entry the station runs on: its two materials,
    /// the two beam constants and the two keyhole time constants. Nothing from
    /// the empirical map's anchor set, because the model does not read it.
    pub fn dois(&self, sources: &Sources) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let push = |out: &mut Vec<String>, key: &str| {
            if let Some(doi) = sources.doi(key) {
                if !doi.is_empty() && !out.iter().any(|d| d == doi) {
                    out.push(doi.to_string());
                }
            }
        };
        for label in self.station.provenance_labels(sources) {
            if !label.key.is_empty() {
                push(&mut out, &label.key);
            }
        }
        for key in [
            "joint.alcu.top_um",
            "joint.alcu.bottom_um",
            "sensor.laser_spot_multimode_um",
            "keyhole.growth_speed_min_m_s",
            "keyhole.collapse_time_s",
        ] {
            push(&mut out, key);
        }
        out
    }

    /// The depth excursion a scheduled spatter / instability disturbance adds at
    /// this A-scan, in µm (0 when none is scheduled): half a tone at `freq_hz`
    /// and half a per-frame jitter, the rule `sim::KeyholeModel::disturbance_um`
    /// applies. **A model choice** — no paper states either figure.
    fn disturbance_um(&self) -> f64 {
        match self.disturbance {
            None => 0.0,
            Some(d) if d.amp_um <= 0.0 => 0.0,
            Some(d) => {
                let tone = (2.0 * std::f64::consts::PI * d.freq_hz * self.time_s).sin();
                let jitter = uniform01(self.frame, 0, STREAM_JITTER) * 2.0 - 1.0;
                d.amp_um * (0.5 * tone + 0.5 * jitter)
            }
        }
    }

    /// The A-scan of a keyhole at `depth_um`: the recipe's three reflectors in
    /// the depth domain, inverse-transformed into one signed interferogram, with
    /// the recipe's noise.
    ///
    /// ```text
    /// R[b]  = peak_amp * ( 1.00 * G(b - z) + surface_amp * G(b) + secondary_amp * G(b - 2z) )
    /// x[m]  = sum_b R[b] cos(2 pi b m / n)      <- the spectrum is Hermitian-symmetric
    /// A[m]  = (x[m] + noise_amp * n1) * gain + detector_noise_amp * n2
    /// ```
    ///
    /// The transform is the **unnormalised** inverse, exactly as
    /// `sim::KeyholeModel::emit_reactive` builds its interferogram, so the
    /// chain's unnormalised forward transform gives `n * R[b]` back and the
    /// loop's minimum-detectable-depth rule means the same thing in both modes.
    fn emit(&mut self, depth_um: f64) -> Vec<f32> {
        let n = self.bins;
        let half = n / 2;
        let z =
            (depth_um / self.depth_bin_um).clamp(1.0, n as f64 * f64::from(IMAGED_FRACTION)) as f32;
        let width = self.recipe.peak_width_bins + self.defocus_width_bins;
        let reflectors =
            sim::Reflectors::new(z, self.recipe.surface_amp, self.recipe.secondary_amp);
        for (b, slot) in self.reflectivity.iter_mut().enumerate() {
            *slot = self.recipe.peak_amp * reflectors.at(b, n, width);
        }

        // x[m] = R[0] + 2 * sum_{b=1}^{n/2-1} R[b] cos(2 pi b m / n) + R[n/2] cos(pi m):
        // the mirrored half of the spectrum contributes the same cosine, so only
        // half of it has to be walked.
        let r0 = self.reflectivity[0];
        let acc = &mut self.interferogram;
        acc.iter_mut().for_each(|v| *v = r0);
        for b in 1..half {
            let r = 2.0 * self.reflectivity[b];
            if r == 0.0 {
                continue;
            }
            let row = &self.cosine[(b - 1) * n..b * n];
            for (v, c) in acc.iter_mut().zip(row.iter()) {
                *v += r * c;
            }
        }
        let r_half = self.reflectivity[half];
        if r_half != 0.0 {
            for (m, v) in acc.iter_mut().enumerate() {
                *v += if m % 2 == 0 { r_half } else { -r_half };
            }
        }

        // The recipe's noise: sample noise on the returning light, scaled by the
        // measurement gain, and detector noise added after it — a dark A-scan is
        // dark at the keyhole and still carries the detector floor.
        let frame = self.frame;
        let (noise_amp, detector_amp, gain) = (
            self.recipe.noise_amp,
            self.recipe.detector_noise_amp,
            self.gain,
        );
        for (m, v) in acc.iter_mut().enumerate() {
            let noise = if noise_amp > 0.0 {
                noise_amp * gaussian01(frame, m as u64, STREAM_SAMPLE_NOISE)
            } else {
                0.0
            };
            let returned = (*v + noise) * gain;
            *v = returned + detector_amp * gaussian01(frame, m as u64, STREAM_DETECTOR_NOISE);
        }
        acc.clone()
    }
}

/// The three deterministic noise streams of one A-scan: the sample noise, the
/// detector noise and the spatter jitter. Separate so two of them are never the
/// same sequence.
const STREAM_SAMPLE_NOISE: u64 = 1;
const STREAM_DETECTOR_NOISE: u64 = 2;
const STREAM_JITTER: u64 = 3;

/// A deterministic uniform `[0, 1)` from three integers: SplitMix64, so the
/// physical mode's noise needs no random-number dependency and a run repeats
/// exactly. The same construction `multiphysics::keyhole` uses for its detector.
fn uniform01(a: u64, b: u64, stream: u64) -> f64 {
    let mut z = a.wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ b.wrapping_mul(0xBF58_476D_1CE4_E5B9)
        ^ stream.wrapping_mul(0x94D0_49BB_1331_11EB)
        ^ 0x1656_6726_2D79_FFA3;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    (z >> 11) as f64 / (1u64 << 53) as f64
}

/// A unit-variance, roughly bell-shaped sample from three uniforms (an
/// Irwin–Hall triple scaled to variance 1): the physical mode's stand-in for the
/// `N(0, 1)` the empirical plant draws from `rand`.
///
/// **A labelled difference between the modes, and a deliberate one:** adding
/// `rand` to this crate for one noise draw would break the workspace's
/// no-new-dependency rule, three uniforms have the same variance and the same
/// zero mean, and the loop's minimum-detectable-depth rule cares about the
/// *scale* of the floor and not its exact shape. The tails are lighter than a
/// Gaussian's, so the physical mode's floor is, if anything, slightly kinder.
fn gaussian01(a: u64, b: u64, stream: u64) -> f32 {
    let sum = uniform01(a, b, stream)
        + uniform01(a, b, stream.wrapping_add(0x9E37_79B9))
        + uniform01(a, b, stream.wrapping_add(0x7F4A_7C15));
    // Var(sum of 3 uniforms) = 3 / 12 = 0.25, so x2 gives unit variance.
    (2.0 * (sum - 1.5)) as f32
}

/// `cos(2 pi b m / bins)` for `b` in `1 .. bins/2` and `m` in `0 .. bins`, row
/// major: the real inverse transform of a Hermitian-symmetric spectrum, as one
/// table. Built once per plant (`bins/2 x bins` samples: 127 x 256 on the default
/// mesh).
fn cosine_table(bins: usize) -> Vec<f32> {
    let rows = bins / 2 - 1;
    let mut table = Vec::with_capacity(rows * bins);
    for b in 1..=rows {
        for m in 0..bins {
            table.push(
                (2.0 * std::f64::consts::PI * b as f64 * m as f64 / bins as f64).cos() as f32,
            );
        }
    }
    table
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scenario::Scenario;
    use crate::{run_pipeline, LoopConfig};

    fn root() -> &'static std::path::Path {
        std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
    }

    fn config(plant: PlantKind) -> LoopConfig {
        let mut config = LoopConfig::new(crate::reference_recipe());
        config.plant = plant;
        config
    }

    fn joint_um() -> (f64, f64) {
        let joint = sim::Joint::load("alcu-foil", root());
        (joint.top_um, joint.bottom_um)
    }

    /// A physical plant at the anchor's operating point, with the seam's speed.
    fn physical(power_w: f64) -> PhysicalPlant<StationModel> {
        PhysicalPlant::new(
            &config(PlantKind::Physical),
            joint_um(),
            power_w,
            175.0,
            sim::Sources::load(),
        )
    }

    /// A 2-D physical plant at the same operating point, with the seam's speed.
    fn physical2d(power_w: f64) -> PhysicalPlant<StationModel2D> {
        PhysicalPlant::new(
            &config(PlantKind::Physical2D),
            joint_um(),
            power_w,
            175.0,
            sim::Sources::load(),
        )
    }

    /// The 1-D and the 2-D mode are two different models and two different
    /// reports; neither may be mistaken for the map or for the other.
    #[test]
    fn the_physical2d_plant_is_identifiable_and_never_the_default() {
        // Opt-in: nothing that does not ask for the 2-D model gets it, and the
        // map is still the default.
        assert_eq!(
            LoopConfig::new(crate::reference_recipe()).plant,
            PlantKind::Map
        );
        assert_eq!(
            PlantKind::Physical2D.model_name(),
            multiphysics::MODEL_NAME_2D
        );
        assert_eq!(PlantKind::Physical2D.as_str(), multiphysics::MODEL_NAME_2D);
        assert_ne!(
            PlantKind::Physical2D.model_name(),
            PlantKind::Physical.model_name()
        );
        assert_ne!(
            PlantKind::Physical2D.model_name(),
            crate::closed_loop::LOOP_MODEL
        );
        // It is a physical model, so the report flags it as one and it owes the
        // physical disclaimers — and it owes the 2-D ones on top.
        assert!(PlantKind::Physical2D.is_physical());
        assert!(PlantKind::Physical2D
            .temp_criterion()
            .contains("NOT evaluated"));
        for owed in [
            "not a weld recipe",
            "RELATIVE",
            "NO PREDICTED WELD PENETRATION",
            "not a validated CFD/FEA simulation",
        ] {
            assert!(
                PlantKind::Physical2D.disclaimer().contains(owed),
                "the 2-D disclaimer must carry '{owed}'"
            );
        }
        assert!(PlantKind::Physical2D
            .disclaimer()
            .contains("mesh is not converged"));
        // The two physical disclaimers are not each other's: a 2-D report can
        // never be read as a 1-D one.
        assert_ne!(
            PlantKind::Physical2D.disclaimer(),
            PlantKind::Physical.disclaimer()
        );
    }

    /// The chain measures the depth the 2-D model produced, and the 2-D plant
    /// answers the loop's plant API with finite numbers.
    #[test]
    fn the_physical2d_ascan_is_the_recipe_shape_and_lands_on_the_modelled_depth() {
        let config = config(PlantKind::Physical2D);
        let mut plant = physical2d(650.0);
        let mut scans = Vec::new();
        let mut depths = Vec::new();
        for _ in 0..8 {
            let scan = plant.advance_with_input(650.0, 175.0);
            assert_eq!(scan.len(), config.mesh.n);
            assert!(scan.iter().all(|s| s.is_finite()));
            depths.push(plant.true_depth_um());
            scans.push(scan.iter().map(|v| f64::from(*v)).collect::<Vec<_>>());
        }
        let report = run_pipeline(
            &config.mesh,
            &scans,
            0,
            config.rate_hz(),
            config.api_latency_us,
            config.queue_cap,
        );
        let depth_bin_um = config.depth_bin_um();
        for (step, depth) in report.steps.iter().zip(depths) {
            assert!(depth.is_finite() && depth >= 0.0);
            let measured = step.peak_bin as f64 * depth_bin_um;
            assert!(
                (measured - depth).abs() <= 2.0 * depth_bin_um,
                "the chain measured {measured} um where the 2-D model put {depth} um"
            );
        }
        // The four quantities the 2-D model keeps apart, and the two the 1-D
        // column cannot produce at all: the pool's width and the keyhole radius.
        let status = plant.status();
        assert_eq!(status.model, multiphysics::MODEL_NAME_2D);
        assert!(status.melt_pool_depth_um >= status.keyhole_depth_um);
        assert!(status.melt_pool_width_um >= 2.0 * status.keyhole_radius_um);
        assert!(status.melt_pool_width_um.is_finite() && status.melt_pool_width_um > 0.0);
        assert!(status.keyhole_radius_um.is_finite());
        assert!(status.recoil_pressure_pa.is_finite() && status.recoil_pressure_pa >= 0.0);
        assert!((0.0..=1.0).contains(&status.spatter_rate));
        assert!(plant.peak_temp_c().is_finite());
        assert!(!plant.blow_through());
        // And it answers the disturbances the loop applies, exactly as the 1-D
        // plant does: a thickness step keeps the pool, the depth stays clamped.
        plant.set_joint((400.0, 225.0));
        assert_eq!(plant.station().joint_um().1, 225.0);
        assert!(f64::from(plant.station().depth_um()) <= 625.0);
        assert!(f64::from(plant.set_beam_offset_um(17.0)) > 0.7);
        assert!(f64::from(plant.set_beam_offset_um(1000.0)) < 1e-9);
        // Its DOIs are the ledger's own, so the report's sources stay checkable.
        let sources = sim::Sources::load();
        let dois = plant.dois(&sources);
        assert!(
            !dois.is_empty(),
            "the 2-D model must cite its ledger entries"
        );
        for doi in &dois {
            assert!(
                sources.keys().any(|k| sources.doi(k) == Some(doi.as_str())),
                "{doi} is not a DOI in config/sources.json"
            );
        }
    }

    /// More power deepens and widens the modelled pool and keyhole, and the
    /// fields stay finite — the shape of the energy balance, not a calibration.
    #[test]
    fn more_power_deepens_and_widens_the_physical2d_keyhole() {
        let mut last_depth = 0.0f64;
        let mut last_width = 0.0f64;
        for power in [650.0, 1000.0, 1600.0] {
            let mut plant = physical2d(power);
            for _ in 0..32 {
                plant.advance_with_input(power, 175.0);
            }
            let status = plant.status();
            assert!(status.keyhole_depth_um.is_finite() && status.keyhole_depth_um >= 0.0);
            assert!(status.melt_pool_depth_um.is_finite());
            assert!(status.melt_pool_width_um.is_finite());
            assert!(
                status.keyhole_depth_um > last_depth,
                "{power} W: {} um did not deepen past {last_depth} um",
                status.keyhole_depth_um
            );
            assert!(
                status.melt_pool_width_um >= last_width,
                "{power} W: {} um is narrower than {last_width} um",
                status.melt_pool_width_um
            );
            assert!(plant.peak_temp_c().is_finite());
            assert!(
                !plant.blow_through(),
                "the anchor joint has headroom at {power} W"
            );
            last_depth = status.keyhole_depth_um;
            last_width = status.melt_pool_width_um;
        }
    }

    #[test]
    fn the_map_is_the_default_plant() {
        // The invariant the whole task hangs on: nothing that does not ask for
        // the physical model gets it.
        assert_eq!(
            LoopConfig::new(crate::reference_recipe()).plant,
            PlantKind::Map
        );
        assert_eq!(PlantKind::Map.model_name(), crate::closed_loop::LOOP_MODEL);
        assert!(!PlantKind::Map.is_physical());
        assert_eq!(PlantKind::Physical.model_name(), multiphysics::MODEL_NAME);
        assert!(PlantKind::Physical.is_physical());
        // And the physical report is identifiable as one, by name and by flag.
        assert!(PlantKind::Physical
            .disclaimer()
            .contains("not a weld recipe"));
        assert!(PlantKind::Physical.disclaimer().contains("RELATIVE"));
        assert!(PlantKind::Physical
            .disclaimer()
            .contains("NO PREDICTED WELD PENETRATION"));
        assert!(PlantKind::Physical
            .temp_criterion()
            .contains("NOT evaluated"));
        assert!(PlantKind::Map.temp_criterion().contains("evaluated"));
    }

    #[test]
    fn the_physical_ascan_is_the_recipe_shape_and_lands_on_the_modelled_depth() {
        // The chain must measure the depth the physical model produced: the
        // interferogram is the inverse transform of the recipe's own reflectors,
        // so the mesh's peak search has to find the keyhole bin.
        let config = config(PlantKind::Physical);
        let mut plant = physical(620.0);
        let mut scans = Vec::new();
        let mut depths = Vec::new();
        for _ in 0..8 {
            let scan = plant.advance_with_input(620.0, 175.0);
            assert_eq!(scan.len(), config.mesh.n);
            assert!(scan.iter().all(|s| s.is_finite()));
            depths.push(plant.true_depth_um());
            scans.push(scan.iter().map(|v| f64::from(*v)).collect::<Vec<_>>());
        }
        let report = run_pipeline(
            &config.mesh,
            &scans,
            0,
            config.rate_hz(),
            config.api_latency_us,
            config.queue_cap,
        );
        assert_eq!(report.steps.len(), scans.len());
        let depth_bin_um = config.depth_bin_um();
        for (step, depth) in report.steps.iter().zip(depths) {
            let measured = step.peak_bin as f64 * depth_bin_um;
            assert!(
                (measured - depth).abs() <= 2.0 * depth_bin_um,
                "the chain measured {measured} um where the model put {depth} um"
            );
            // And the return clears the loop's minimum detectable depth, i.e.
            // the physical A-scan is at the same radiometric scale as the map's.
            let min_measurable = crate::closed_loop::MIN_MEASURABLE_FRACTION
                * f64::from(config.recipe.peak_amp)
                * config.mesh.n as f64;
            assert!(
                step.peak_amp > min_measurable,
                "peak {} did not clear the floor {}",
                step.peak_amp,
                min_measurable
            );
        }
    }

    #[test]
    fn more_power_deepens_the_physical_keyhole_and_the_fields_stay_finite() {
        let mut last = 0.0f64;
        for power in [520.0, 620.0, 780.0] {
            let mut plant = physical(power);
            for _ in 0..64 {
                plant.advance_with_input(power, 175.0);
            }
            let depth = plant.true_depth_um();
            assert!(depth.is_finite() && depth >= 0.0);
            assert!(
                depth > last,
                "{power} W: {depth} um did not deepen past {last} um"
            );
            assert!(plant.peak_temp_c().is_finite());
            assert!(
                !plant.blow_through(),
                "the anchor joint has headroom at {power} W"
            );
            let status = plant.status();
            assert_eq!(status.model, multiphysics::MODEL_NAME);
            assert!(status.melt_pool_depth_um >= status.keyhole_depth_um);
            last = depth;
        }
        // The joint's clamp, and the blow-through it reports rather than a depth.
        let mut blown = physical(1200.0);
        for _ in 0..512 {
            blown.advance_with_input(1200.0, 175.0);
        }
        assert!(
            f64::from(blown.station().depth_um()) <= 750.0,
            "the depth left the joint: {}",
            blown.station().depth_um()
        );
    }

    #[test]
    fn the_physical_plant_answers_the_disturbances_the_loop_applies() {
        let mut plant = physical(620.0);
        plant.advance_with_input(620.0, 175.0);
        let full = plant.true_depth_um();
        // A spot a diameter off loses the keyhole return, and half a spot keeps
        // most of it: the ledger's own overlap, the same as the map's.
        assert_eq!(f64::from(plant.set_beam_offset_um(0.0)), 1.0);
        assert!(f64::from(plant.set_beam_offset_um(1000.0)) < 1e-9);
        assert!(f64::from(plant.set_beam_offset_um(17.0)) > 0.7);
        plant.set_beam_offset_um(0.0);
        // A focal offset broadens the reflectors by defocus_um / depth_bin_um.
        let width = f64::from(plant.set_defocus_um(20.0));
        assert!((width - 20.0 / plant.depth_bin_um).abs() < 1e-6);
        plant.set_defocus_um(0.0);
        // A spatter excursion moves the reported depth and is cleared at zero.
        plant.set_spatter(60.0, 1200.0);
        let mut moved = false;
        for _ in 0..64 {
            plant.advance_with_input(620.0, 175.0);
            moved |= (plant.true_depth_um() - full).abs() > 1.0;
        }
        assert!(moved, "the excursion never moved the reported depth");
        plant.set_spatter(0.0, 1200.0);
        // A thickness step keeps the melt pool (multiphysics' own test checks the
        // field; here that the loop's plant hands it through).
        plant.set_joint((400.0, 225.0));
        assert_eq!(plant.station().joint_um().1, 225.0);
        assert!(f64::from(plant.station().depth_um()) <= 625.0);
        assert!(plant.true_depth_um() <= 625.0);
        assert!(plant.peak_temp_c() > sim::AMBIENT_C);
        for bad in [-1.0f64, f64::NAN, f64::INFINITY] {
            assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let mut p = physical(620.0);
                p.set_defocus_um(bad);
            }))
            .is_err());
        }
    }

    #[test]
    fn the_physical_plant_cites_the_ledger_entries_it_runs_on() {
        let plant = physical(620.0);
        let sources = sim::Sources::load();
        let dois = plant.dois(sources);
        assert!(
            !dois.is_empty(),
            "the physical model must cite its ledger entries"
        );
        // Every DOI is the ledger's own: the e2e gate checks a report's sources
        // against config/sources.json, so an invented citation would fail it.
        for doi in &dois {
            assert!(
                sources.keys().any(|k| sources.doi(k) == Some(doi.as_str())),
                "{doi} is not a DOI in config/sources.json"
            );
        }
        // The beam geometry and the two keyhole time constants are the model's
        // own inputs, so their papers are the ones it cites; the material set is
        // `assumption` and carries no DOI at all, which is why it is not here.
        for key in [
            "sensor.laser_spot_multimode_um",
            "keyhole.growth_speed_min_m_s",
            "keyhole.collapse_time_s",
        ] {
            let doi = sources.doi(key).expect("the key has a paper");
            assert!(dois.iter().any(|d| d == doi), "{key} ({doi}) is not cited");
        }
    }

    #[test]
    fn the_noise_and_the_inverse_transform_are_deterministic() {
        // Two identical plants emit identical A-scans: no RNG state, no clock.
        let a = {
            let mut p = physical(620.0);
            p.advance_with_input(620.0, 175.0)
        };
        let b = {
            let mut p = physical(620.0);
            p.advance_with_input(620.0, 175.0)
        };
        assert_eq!(a, b);
        // The transform is its own inverse up to the unnormalised scale: running
        // the chain's own golden forward transform over the interferogram puts
        // the peak back on the modelled depth bin.
        let config = config(PlantKind::Physical);
        let mut plant = physical(620.0);
        plant.advance_with_input(620.0, 175.0);
        let scan = plant.advance_with_input(620.0, 175.0);
        let spectrum = fpgasim::golden_r2c(&scan.iter().map(|v| f64::from(*v)).collect::<Vec<_>>());
        let depth_bin = (plant.true_depth_um() / config.depth_bin_um()).round() as usize;
        let peak = spectrum
            .iter()
            .enumerate()
            .take(config.mesh.n / 2)
            .max_by(|(_, a), (_, b)| a.norm_sqr().total_cmp(&b.norm_sqr()))
            .map(|(i, _)| i)
            .expect("a peak");
        assert!(
            peak.abs_diff(depth_bin) <= 1,
            "the transform put the peak at {peak}, the model at {depth_bin}"
        );
    }

    #[test]
    fn a_seam_on_the_physical_plant_reports_finite_kpis() {
        // The acceptance test of the mode: one seam, closed loop, the same KPI
        // shape as the map's, and every number finite.
        let scenario = Scenario::load("thickness-step", root());
        let joint = sim::Joint::load("alcu-foil", root());
        let r = crate::run_closed_loop(
            &config(PlantKind::Physical),
            &joint,
            &scenario,
            crate::Controller::P,
            crate::FPGA_LOOP_LATENCY_US,
        );
        assert!(r.is_physical());
        assert_eq!(r.model_name(), multiphysics::MODEL_NAME);
        let json = r.to_json();
        assert_eq!(json["plant"], multiphysics::MODEL_NAME);
        assert_eq!(json["model"], multiphysics::MODEL_NAME);
        assert_eq!(json["physical"], true);
        assert!(json["disclaimer"].as_str().unwrap().contains("RELATIVE"));
        assert!(json["station"]["melt_pool_depth_um"].is_number());
        for field in [
            "samples",
            "windows",
            "in_tolerance_frac",
            "mean_abs_error_um",
            "saturation_frac",
            "peak_temp_c",
            "mean_confidence",
            "dark_frac",
        ] {
            let v = json["kpis"][field]
                .as_f64()
                .unwrap_or_else(|| panic!("{field} is not a number: {}", json["kpis"][field]));
            assert!(v.is_finite(), "{field} is not finite: {v}");
        }
        assert_eq!(r.samples, r.windows * r.window_frames);
        assert!(r.samples > 0);
        assert!((0.0..=1.0).contains(&r.in_tolerance_frac));
        assert!((0.0..=1.0).contains(&r.saturation_frac));
        assert!((0.0..=1.0).contains(&r.dark_frac));
        assert!((0.0..=1.0).contains(&r.mean_confidence));
        // The criterion the physical model cannot evaluate is not evaluated, and
        // the report says which.
        assert!(!r.temp_exceeded);
        assert!(json["temp_criterion"]
            .as_str()
            .unwrap()
            .contains("NOT evaluated"));
        // Every DOI it cites is in the ledger.
        let sources = sim::Sources::load();
        for doi in &r.sources {
            assert!(
                sources.keys().any(|k| sources.doi(k) == Some(doi.as_str())),
                "{doi}"
            );
        }
    }
}
