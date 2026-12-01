// Pre-weld geometry check ("OCT Detect") on top of the detect crate.
//
// The browser builds a synthetic lateral height profile (hairpin end over a
// sheet, a gap between the weld partners, a tilt, noise) and sends it to the
// WASM build of crates/detect as [[x_um, z_um], ...]. Everything the page
// shows as a measurement comes back from wasm.detect_result_json; nothing is
// recomputed in JS.

// Geometry of the synthetic scan (um). The nominal values mirror
// DetectConfig::default() in crates/detect: 800 um step, 300 um gap.
const SCAN_LEN_UM = 3600;
const DX_UM = 10;
const SHEET_LEFT_UM = 500; // bare sheet before the hairpin end
const HAIRPIN_W_UM = 1000; // width of the hairpin end (upper level)
const PARTNER_W_UM = 1000; // width of the neighbouring weld partner
const EDGE_UM = 20;        // lateral smear of one edge (beam footprint)
const NOMINAL = { step: 800, gap: 300 };

const PARAM_IDS = ["step", "gap", "tilt", "noise"];
let wasm = null;
let seed = 7; // noise realisation; "rescan" advances it

const el = (id) => document.getElementById(id);
const clamp = (v, lo, hi) => Math.min(hi, Math.max(lo, v));

/// Deterministic uniform RNG (mulberry32) + Box-Muller Gaussian noise.
function mulberry32(a) {
  return () => {
    a |= 0;
    a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}
function gauss(rng) {
  const u1 = Math.max(1e-12, rng());
  const u2 = rng();
  return Math.sqrt(-2.0 * Math.log(u1)) * Math.cos(2.0 * Math.PI * u2);
}

/// Trapezoid: 0 before `start`, 1 between the edges, 0 after `end`.
function plateau(x, start, end) {
  const rise = clamp((x - start) / EDGE_UM + 0.5, 0, 1);
  const fall = clamp((end + 0.5 * EDGE_UM - x) / EDGE_UM, 0, 1);
  return Math.min(rise, fall);
}

function readParams() {
  const p = {};
  for (const id of PARAM_IDS) p[id] = parseFloat(el(id).value);
  return p;
}

/// The synthetic scan: (step, gap, tilt, noise) -> [[x_um, z_um], ...].
function buildProfile(p, noiseSeed, force = {}) {
  const q = { ...p, ...force };
  const rng = mulberry32(noiseSeed);
  const slope = Math.tan((q.tilt * Math.PI) / 180);
  const gapStart = SHEET_LEFT_UM + HAIRPIN_W_UM;
  const partnerStart = gapStart + q.gap;
  const points = [];
  for (let x = 0; x <= SCAN_LEN_UM; x += DX_UM) {
    const level =
      q.step *
      (plateau(x, SHEET_LEFT_UM, SHEET_LEFT_UM + HAIRPIN_W_UM) +
        plateau(x, partnerStart, partnerStart + PARTNER_W_UM));
    points.push([x, level + slope * x + q.noise * gauss(rng)]);
  }
  return points;
}

/// Ask the detect crate (WASM) for step / gap / tilt / focus + verdict.
function analyse(points) {
  return JSON.parse(wasm.detect_result_json(JSON.stringify(points)));
}

// ---------------------------------------------------------------- rendering

const INK = {
  plot: "#10151f",
  grid: "#1e2735",
  axis: "#39445c",
  text: "#8fa3c0",
  profile: "#3fb6ff",
  nominal: "#6b7a94",
  region: "#e879f9",
};

/// Round a tick spacing to 1 / 2 / 5 x 10^k.
function niceStep(span) {
  const pow = Math.pow(10, Math.floor(Math.log10(span)));
  for (const m of [1, 2, 5, 10]) if (m * pow >= span) return m * pow;
  return 10 * pow;
}

function draw(points, params) {
  const c = el("profile");
  const dpr = window.devicePixelRatio || 1;
  const cssW = c.clientWidth || 900;
  const cssH = c.clientHeight || 340;
  const w = (c.width = Math.max(1, Math.round(cssW * dpr)));
  const h = (c.height = Math.max(1, Math.round(cssH * dpr)));
  const ctx = c.getContext("2d");
  ctx.clearRect(0, 0, w, h);

  const mL = 62 * dpr, mR = 14 * dpr, mT = 20 * dpr, mB = 40 * dpr;
  const pw = w - mL - mR;
  const ph = h - mT - mB;
  const font = `${Math.round(11 * dpr)}px system-ui, sans-serif`;

  let zLo = Infinity, zHi = -Infinity;
  for (const [, z] of points) {
    if (z < zLo) zLo = z;
    if (z > zHi) zHi = z;
  }
  const pad = Math.max(80, (zHi - zLo) * 0.1);
  const zTick = niceStep((zHi + pad - (zLo - pad)) / 5);
  const z0 = Math.floor((zLo - pad) / zTick) * zTick;
  const z1 = Math.ceil((zHi + pad) / zTick) * zTick;

  const X = (x) => mL + (x / SCAN_LEN_UM) * pw;
  const Y = (z) => mT + ((z1 - z) / (z1 - z0)) * ph;
  const zAt = (x) => points[clamp(Math.round(x / DX_UM), 0, points.length - 1)][1];

  // plot area + grid + ticks (micrometres on both axes)
  ctx.fillStyle = INK.plot;
  ctx.fillRect(mL, mT, pw, ph);
  ctx.lineWidth = dpr;
  ctx.font = font;
  ctx.textAlign = "center";
  ctx.textBaseline = "middle";
  const xTick = 500;
  for (let x = 0; x <= SCAN_LEN_UM; x += xTick) {
    ctx.strokeStyle = x === 0 ? INK.axis : INK.grid;
    ctx.beginPath();
    ctx.moveTo(X(x), mT);
    ctx.lineTo(X(x), mT + ph);
    ctx.stroke();
    ctx.fillStyle = INK.text;
    ctx.fillText(String(x), X(x), mT + ph + 14 * dpr);
  }
  for (let z = z0; z <= z1 + 1e-9; z += zTick) {
    ctx.strokeStyle = Math.abs(z) < 1e-9 ? INK.axis : INK.grid;
    ctx.beginPath();
    ctx.moveTo(mL, Y(z));
    ctx.lineTo(mL + pw, Y(z));
    ctx.stroke();
    ctx.fillStyle = INK.text;
    ctx.textAlign = "right";
    ctx.fillText(String(Math.round(z)), mL - 8 * dpr, Y(z));
    ctx.textAlign = "center";
  }
  ctx.fillStyle = INK.text;
  ctx.fillText("x (µm)", mL + pw / 2, h - 10 * dpr);
  ctx.save();
  ctx.translate(14 * dpr, mT + ph / 2);
  ctx.rotate(-Math.PI / 2);
  ctx.fillText("z (µm)", 0, 0);
  ctx.restore();

  // programmed (nominal) geometry: dashed reference
  const nominal = buildProfile(params, seed, {
    step: NOMINAL.step,
    gap: NOMINAL.gap,
    tilt: 0,
    noise: 0,
  });
  ctx.strokeStyle = INK.nominal;
  ctx.setLineDash([5 * dpr, 4 * dpr]);
  ctx.lineWidth = dpr;
  ctx.beginPath();
  nominal.forEach(([x, z], i) =>
    i === 0 ? ctx.moveTo(X(x), Y(z)) : ctx.lineTo(X(x), Y(z)));
  ctx.stroke();
  ctx.setLineDash([]);

  // measured profile
  ctx.strokeStyle = INK.profile;
  ctx.lineWidth = 2 * dpr;
  ctx.beginPath();
  points.forEach(([x, z], i) =>
    i === 0 ? ctx.moveTo(X(x), Y(z)) : ctx.lineTo(X(x), Y(z)));
  ctx.stroke();

  // region names of the synthetic part (annotations of the input, not of the
  // measurement) + legend
  ctx.fillStyle = INK.region;
  ctx.textAlign = "center";
  const region = (label, x, up) => {
    if (x < 0 || x > SCAN_LEN_UM) return;
    ctx.fillText(label, X(x), Y(zAt(x)) + (up ? -13 : 15) * dpr);
  };
  region("sheet", SHEET_LEFT_UM / 2, false);
  region("hairpin end", SHEET_LEFT_UM + HAIRPIN_W_UM / 2, true);
  const gapStart = SHEET_LEFT_UM + HAIRPIN_W_UM;
  if (params.gap >= 40) region("gap", gapStart + params.gap / 2, false);
  region("next partner", gapStart + params.gap + PARTNER_W_UM / 2, true);
  ctx.fillStyle = INK.text;
  ctx.textAlign = "left";
  ctx.fillText("blue: measured profile · dashed: programmed geometry", mL + 8 * dpr, mT - 9 * dpr);
}

const SIGNED = (v, digits, unit) =>
  v == null || Number.isNaN(v) ? "—" : (v >= 0 ? "+" : "") + v.toFixed(digits) + unit;
const PLAIN = (v, digits, unit) =>
  v == null || Number.isNaN(v) ? "—" : v.toFixed(digits) + unit;

function render(res) {
  const chip = el("verdict");
  chip.textContent = res.verdict;
  chip.className = "chip " + res.verdict;
  el("step-value").textContent = PLAIN(res.step_um, 1, " µm");
  el("gap-value").textContent = PLAIN(res.gap_um, 1, " µm");
  el("tilt-value").textContent = SIGNED(res.tilt_deg, 2, "°");
  el("focus-value").textContent = SIGNED(res.focus_offset_um, 1, " µm");

  const focus = SIGNED(res.focus_offset_um, 1, " µm");
  el("explanation").textContent =
    res.verdict === "OK"
      ? "Step, gap and tilt are within tolerance: weld as programmed."
      : res.verdict === "ADJUST"
        ? `Part found, but the geometry is off: shift the scanner focus by ${focus}, then weld.`
        : "Part missing or geometry outside tolerance: do not weld.";

  const n = res.step_um == null ? "no step" : `${res.step_um.toFixed(0)} µm step`;
  const g = res.gap_um == null ? "no gap" : `${res.gap_um.toFixed(0)} µm gap`;
  el("status").textContent =
    `wasm.detect_result_json analysed the profile: ${n}, ${g}, ` +
    `${res.tilt_deg.toFixed(2)}° tilt -> ${res.verdict}`;
}

function update() {
  const params = readParams();
  for (const id of PARAM_IDS) {
    const v = params[id];
    el(id + "-label").textContent =
      id === "tilt" ? (v >= 0 ? "+" : "") + v.toFixed(1) : String(v);
  }
  const points = buildProfile(params, seed);
  const res = analyse(points);
  draw(points, params);
  render(res);
}

async function init() {
  const mod = await import("./wasm/pkg/webcore.js");
  await mod.default();
  wasm = mod;
  for (const id of PARAM_IDS) el(id).addEventListener("input", update);
  el("rescan").addEventListener("click", () => {
    seed = (seed * 1664525 + 1013904223) >>> 0;
    update();
  });
  window.addEventListener("resize", update);
  update();
}

await init();
