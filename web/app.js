import * as THREE from "three";

const state = {
  n: 256,           // A-scans
  spec: null,       // Float32Array n*2048 (spectra)
  depth: null,      // Float32Array n*2048 (profiles)
  profiles: null,   // 2D array for plotting
  wasm: null,
  frame: 0,
  recipeJson: null, // active recipe (JSON text) — what the WASM core runs
  recipeLabel: "custom", // entry name of the active recipe ("custom" = inline)
  baseSeed: 7,      // seed of the chosen recipe; Play runs baseSeed + run
  physics: null,    // parsed physics block of the active recipe, or null
  entries: [],      // builtin presets/scenarios from wasm.builtin_presets_json()
  report: null,     // parsed seam report document of the last run
  reportRaw: null,  // the same document, verbatim, as the WASM core wrote it
};

// Recipe matches config/sim.json's serde schema: defects are
// (start_s, end_s, kind) tuples; 256 frames at 80 kHz = 3.2 ms, so defect
// windows are scaled into that span to stay visible in the demo run.
// seed is parameterised so each Play click generates a NEW weld run.
function makeSim(seed) {
  return JSON.stringify({
    seed: seed, noise_amp: 4.0, dc_level: 50.0, peak_amp: 120.0,
    peak_width_bins: 4.0, depth0_bins: 300.0, osc_amp_bins: 14.0,
    osc_hz: 120.0,
    defects: [
      [0.0004, 0.0009, "spatter"],
      [0.0014, 0.0022, "incomplete"],
      [0.0024, 0.0031, "humping"]
    ]
  });
}
const CUSTOM_LABEL = "custom";
const CUSTOM_SEED = 7;
let run = 0; // play-run counter; each click reseeds for a fresh run

// defect kinds -> band colours on the trace (legend in web/index.html)
const DEFECT_COLORS = {
  spatter: "#ef4444", incomplete: "#f59e0b", humping: "#facc15",
  pore: "#a855f7", unknown: "#94a3b8",
};

// Defect windows of the ACTIVE recipe as [startFrame, endFrame, kind],
// time-scaled onto the n-frame demo run. Frames = seconds * ascan_rate_hz;
// without a physics block the legacy 80 kHz base rate holds.
function defectBands() {
  let recipe = {};
  try { recipe = JSON.parse(state.recipeJson || "{}"); } catch (err) { recipe = {}; }
  const rate = state.physics ? state.physics.ascan_rate_hz : 80000;
  const list = Array.isArray(recipe.defects) ? recipe.defects : [];
  return list.map((d) => ({
    start: Number(d[0]) * rate,
    end: Number(d[1]) * rate,
    kind: String(d[2]).toLowerCase(),
  })).filter((d) => isFinite(d.start) && isFinite(d.end));
}

function defectKindAt(frame) {
  for (const d of defectBands()) if (frame >= d.start && frame < d.end) return d.kind;
  return null;
}

// DEPTH_BINS is derived from the wasm buffer at init (SdOct depth_bins =
// SPEC_BINS/2 = 1024 today; deriving keeps the two in lockstep).
let DEPTH_BINS = 2048;

async function init() {
  const wasm = await import("./wasm/pkg/webcore.js");
  await wasm.default();
  state.wasm = wasm;
  loadEntries();
  fillSelects();
  activateRecipe(CUSTOM_LABEL, makeSim(CUSTOM_SEED));
  build3d();
  document.getElementById("status").textContent = "ready (WASM fft computed " +
    state.n + " ascans)";
}

// ---- recipes: builtin presets/scenarios and their physics block ----------

function loadEntries() {
  // One JSON array: {"name","kind":"preset"|"scenario","json"} per entry,
  // embedded in the WASM binary, so the demo needs no network fetch.
  let parsed;
  try {
    parsed = JSON.parse(state.wasm.builtin_presets_json());
  } catch (err) {
    parsed = [];
  }
  state.entries = Array.isArray(parsed)
    ? parsed.filter((e) => e && typeof e.name === "string" && typeof e.json === "string")
    : [];
}

function fillSelects() {
  for (const kind of ["preset", "scenario"]) {
    const select = document.getElementById(kind);
    select.textContent = "";
    const custom = document.createElement("option");
    custom.value = CUSTOM_LABEL;
    custom.textContent = "custom (inline recipe)";
    select.appendChild(custom);
    for (const entry of state.entries.filter((e) => e.kind === kind)) {
      const option = document.createElement("option");
      option.value = entry.name;
      option.textContent = optionLabel(entry);
      select.appendChild(option);
    }
  }
}

// "coaxial-oct-250khz — 250 kHz" / "hairpin — copper"
function optionLabel(entry) {
  try {
    const recipe = JSON.parse(entry.json);
    if (entry.kind === "scenario" && recipe.material) {
      return entry.name + " — " + recipe.material;
    }
    const physics = physicsOf(recipe);
    if (physics) return entry.name + " — " + fmtKHz(physics.ascan_rate_hz) + " kHz";
  } catch (err) { /* fall through to the bare name */ }
  return entry.name;
}

// The optional physics block is what turns bins/frames into µm/ms.
function physicsOf(recipe) {
  const block = recipe && recipe.physics;
  if (!block || typeof block !== "object") return null;
  const rate = Number(block.ascan_rate_hz);
  const bin = Number(block.depth_bin_um);
  if (!isFinite(rate) || rate <= 0 || !isFinite(bin) || bin <= 0) return null;
  return {
    name: String(block.name || ""),
    ascan_rate_hz: rate,
    depth_bin_um: bin,
    axial_resolution_um: Number(block.axial_resolution_um) || 0,
  };
}

// "Coaxial OCT weld-depth sensor, representative …" -> "Coaxial OCT weld-depth sensor"
function shortSensorName(physics) {
  const head = String(physics.name || "").split(/[:(]/)[0].trim();
  if (!head) return "sensor";
  return head.length > 44 ? head.slice(0, 43).replace(/\s+\S*$/, "") + "…" : head;
}

function traceCaption(physics) {
  if (!physics) {
    return "bins × frames — this recipe carries no physics block";
  }
  const axial = physics.axial_resolution_um > 0
    ? fmtUm(physics.axial_resolution_um) + " µm axial"
    : "axial resolution not stated";
  return shortSensorName(physics) + " figures — " +
    fmtKHz(physics.ascan_rate_hz) + " kHz — " + axial + " — synthetic data";
}

// ---- the pipeline (identical code path at init, on Play and on a pick) ----

// Activate a recipe: regenerate spectra + depth from the same WASM entry
// points as init, redraw both canvases, swap the 3D cloud and re-render the
// seam record. `label` is the select entry name (for the status/report only).
function activateRecipe(label, recipeJson) {
  let recipe;
  try {
    recipe = JSON.parse(recipeJson);
  } catch (err) {
    document.getElementById("status").textContent = "invalid recipe: " + err;
    return;
  }
  state.recipeLabel = label;
  state.recipeJson = recipeJson;
  state.baseSeed = Number(recipe.seed) || 0;
  state.physics = physicsOf(recipe);
  run = 0; // run counts runs of the *active* recipe
  document.getElementById("trace-caption").textContent = traceCaption(state.physics);
  computeRun(recipeJson);
}

function computeRun(recipeJson) {
  // spectra + depth: the same wasm calls init used, so a selected preset
  // behaves exactly like the inline recipe.
  state.spec = new Float32Array(state.wasm.generate_spectra(recipeJson, state.n));
  state.depth = new Float32Array(state.wasm.process_run(recipeJson, state.n));
  DEPTH_BINS = state.depth.length / state.n; // true profile width per A-scan
  sliceProfiles();
  drawAll();
  refreshCloud(); // B-scan volume reflects the new run
  renderReport(recipeJson);
}

// fresh seed per run for whichever recipe is active
function reseededRecipe(recipeJson) {
  const recipe = JSON.parse(recipeJson);
  recipe.seed = state.baseSeed + run;
  return JSON.stringify(recipe);
}

function fillDefectBands(ctx, xOf, y, h, w) {
  ctx.save();
  ctx.globalAlpha = 0.22;
  for (const d of defectBands()) {
    const x0 = xOf(d.start), x1 = xOf(d.end);
    if (x1 <= x0) continue;
    ctx.fillStyle = DEFECT_COLORS[d.kind] || DEFECT_COLORS.unknown;
    ctx.fillRect(x0, y, Math.min(x1, w) - x0, h);
  }
  ctx.restore();
}

function drawFrameMarker(ctx, x, y, h) {
  ctx.fillStyle = "#ffffff";
  // Snap the 1-pixel marker to the pixel grid so it stays pure white.
  ctx.fillRect(Math.round(x - 0.5), y, 1, h);
}

// Measured depth of one A-scan: physical µm when the recipe carries a
// physics block, raw bins otherwise (the same unit the trace y-axis shows).
function measuredDepthLabel(bin) {
  if (bin < 0) return "no peak";
  if (state.physics) return fmtUm(bin * state.physics.depth_bin_um) + " µm";
  return fmtNum(bin) + " bins";
}

function updateReadout() {
  const el = document.getElementById("readout");
  if (!el) return;
  const rate = state.physics ? state.physics.ascan_rate_hz : 80000;
  const ms = (state.frame / rate) * 1000;
  el.textContent = `frame ${state.frame} · ${ms.toFixed(2)} ms · ` +
    measuredDepthLabel(tracePeaks()[state.frame]) + " · " +
    (defectKindAt(state.frame) || "ok");
}

function drawAll() {
  drawTrace();
  drawAscan();
  updateReadout();
}

function drawAscan() {
  const c = document.getElementById("ascan");
  const ctx = c.getContext("2d");
  const dp = devicePixelRatio;
  const w = c.width = c.clientWidth * dp;
  const h = c.height = 200 * dp;
  ctx.clearRect(0, 0, w, h);
  const off = state.profiles[state.frame] || new Float32Array(DEPTH_BINS);

  // Autoscale to this frame's min..max: profiles peak around ~67, which a
  // fixed /40 scale pushed off the top edge (the keyhole peak was invisible).
  let mn = Infinity, mx = -Infinity;
  for (let i = 0; i < DEPTH_BINS; i++) {
    const v = off[i];
    if (v > mx) mx = v;
    if (v < mn) mn = v;
  }
  const span = mx - mn || 1;
  const Y = (v) => h - ((v - mn) / span) * h;

  ctx.beginPath();
  for (let i = 0; i < DEPTH_BINS; i += 4) {
    const x = (i / DEPTH_BINS) * w;
    const y = Y(off[i]);
    i === 0 ? ctx.moveTo(x, y) : ctx.lineTo(x, y);
  }
  ctx.strokeStyle = "#3fb6ff";
  ctx.stroke();

  // marker at the extracted keyhole peak, coloured by the verdict
  const peak = tracePeaks()[state.frame];
  if (peak >= 0) {
    const x = ((peak + 0.5) / DEPTH_BINS) * w;
    const color = DEFECT_COLORS[defectKindAt(state.frame)] || "#4ade80";
    ctx.fillStyle = color;
    ctx.fillRect(x - 0.5 * dp, 0, dp, h);
    ctx.beginPath();
    ctx.arc(x, Math.min(Math.max(Y(off[peak]), 0), h), 3 * dp, 0, Math.PI * 2);
    ctx.fill();
  }
}

// Keyhole depth (peak bin) per A-scan; -1 when the profile has no peak.
function tracePeaks() {
  const peaks = new Array(state.n).fill(-1);
  const limit = Math.min(1000, DEPTH_BINS);
  for (let i = 0; i < state.n; i++) {
    const profile = state.profiles[i];
    if (!profile) continue;
    let peak = -1, pv = -Infinity;
    for (let b = 40; b < limit; b++) if (profile[b] > pv) { pv = profile[b]; peak = b; }
    peaks[i] = peak;
  }
  return peaks;
}

function drawTrace() {
  const c = document.getElementById("trace");
  const ctx = c.getContext("2d");
  const w = c.width = c.clientWidth * devicePixelRatio;
  const h = c.height = 200 * devicePixelRatio;
  ctx.clearRect(0, 0, w, h);
  const peaks = tracePeaks();
  const physics = state.physics;

  if (!physics) {
    // no physics block: bins over frames, exactly as before
    c.dataset.yAxis = "bins";
    c.dataset.xAxis = "frames";
    fillDefectBands(ctx, (f) => (f / state.n) * w, 0, h, w);
    ctx.beginPath();
    for (let i = 0; i < state.n; i++) {
      if (peaks[i] < 0) continue;
      const x = (i / state.n) * w;
      const y = h - ((peaks[i] - 40) / 960) * h;
      i === 0 ? ctx.moveTo(x, y) : ctx.lineTo(x, y);
    }
    ctx.strokeStyle = "#4ade80";
    ctx.stroke();
    drawFrameMarker(ctx, (state.frame / state.n) * w, 0, h);
    return;
  }

  // physics block: depth in µm (bins * depth_bin_um) over time in ms
  // (frame / ascan_rate_hz), with labelled axes.
  c.dataset.yAxis = "um";
  c.dataset.xAxis = "ms";
  const um = peaks.map((p) => (p < 0 ? 0 : p) * physics.depth_bin_um);
  const tMaxMs = (state.n / physics.ascan_rate_hz) * 1000;
  const sorted = um.filter((v) => v > 0).sort((a, b) => a - b);
  const lo = sorted.length ? sorted[Math.floor(sorted.length * 0.02)] : 0;
  const hi = sorted.length ? sorted[Math.min(sorted.length - 1, Math.ceil(sorted.length * 0.98))] : 1;
  const pad = Math.max((hi - lo) * 0.15, hi * 0.02, 1e-6);
  const y0 = Math.max(0, lo - pad);
  const y1 = hi + pad > y0 ? hi + pad : y0 + 1;

  const dp = devicePixelRatio;
  const mL = 48 * dp, mB = 22 * dp, mT = 10 * dp, mR = 10 * dp;
  const pw = w - mL - mR, ph = h - mT - mB;
  const X = (i) => mL + (i / (state.n - 1)) * pw;
  const Y = (v) => mT + ph - ((Math.min(Math.max(v, y0), y1) - y0) / (y1 - y0)) * ph;

  ctx.font = 10 * dp + "px system-ui, sans-serif";
  ctx.fillStyle = "#9fb2cc";
  ctx.strokeStyle = "#22283a";
  ctx.lineWidth = dp;
  // y ticks (depth in µm)
  ctx.textAlign = "right";
  for (let k = 0; k <= 4; k++) {
    const v = y0 + ((y1 - y0) * k) / 4;
    const y = Y(v);
    ctx.beginPath();
    ctx.moveTo(mL, y);
    ctx.lineTo(w - mR, y);
    ctx.stroke();
    ctx.fillText(k === 4 ? fmtNum(v) + " µm" : fmtNum(v), mL - 6 * dp, y + 3 * dp);
  }
  // x ticks (time in ms); the last one carries the unit
  ctx.textAlign = "center";
  for (let k = 0; k <= 4; k++) {
    const x = mL + (pw * k) / 4;
    const label = k === 4 ? fmtNum((tMaxMs * k) / 4) + " ms" : fmtNum((tMaxMs * k) / 4);
    ctx.fillText(label, k === 4 ? w - 18 * dp : x, h - 6 * dp);
  }
  // the trace itself, clipped to the plot area
  ctx.save();
  ctx.beginPath();
  ctx.rect(mL, mT, pw, ph);
  ctx.clip();
  fillDefectBands(ctx, (f) => X(f), mT, ph, mL + pw);
  ctx.beginPath();
  let started = false;
  for (let i = 0; i < state.n; i++) {
    if (peaks[i] < 0) { started = false; continue; }
    const x = X(i), y = Y(um[i]);
    started ? ctx.lineTo(x, y) : ctx.moveTo(x, y);
    started = true;
  }
  ctx.strokeStyle = "#4ade80";
  ctx.lineWidth = dp;
  ctx.stroke();
  ctx.restore();
  drawFrameMarker(ctx, X(state.frame), mT, ph);
}

// ---- the per-seam quality record -----------------------------------------

function renderReport(recipeJson) {
  const body = document.getElementById("report-body");
  const download = document.getElementById("download-report");
  let raw;
  try {
    raw = state.wasm.seam_report_json(recipeJson, state.depth);
  } catch (err) {
    raw = JSON.stringify({ error: "seam_report_json threw: " + err });
  }
  let doc;
  try {
    doc = JSON.parse(raw);
  } catch (err) {
    doc = { error: "seam_report_json returned no parsable JSON: " + err };
  }
  state.report = doc;
  state.reportRaw = raw;

  if (doc && doc.error) {
    body.innerHTML = '<p class="hint">No seam record: ' + esc(String(doc.error)) + "</p>";
    download.disabled = true;
    return;
  }
  download.disabled = false;

  const unit = state.physics ? "µm" : "bins";
  const verdict = doc.verdict || {};
  const ok = verdict.value === "ok";
  const depth = doc.depth_um || {};
  const defects = Array.isArray(doc.defects) ? doc.defects : [];

  const recipeCell = state.recipeLabel === CUSTOM_LABEL
    ? esc(state.recipeLabel) + ' <span class="hint">(inline recipe)</span>'
    : esc(state.recipeLabel);
  const rows = [
    ["recipe", recipeCell],
    ["A-scan rate", fmtKHz(Number(doc.ascan_rate_hz)) + " kHz"],
    ["seam", esc(String(doc.seam_id)) + " · " + doc.n_ascans + " A-scans · " +
      fmtNum(Number(doc.duration_ms)) + " ms"],
    ["depth (" + unit + ")", "min " + fmtNum(depth.min) + " · median " + fmtNum(depth.median) +
      " · max " + fmtNum(depth.max)],
    ["record hash", '<code id="record-hash">' + esc(String(doc.record_hash)) + "</code>"],
  ];

  const defectRows = defects.map((event) =>
    "<tr><td>" + esc(String(event.kind)) + "</td><td>" + fmtNum(event.start_ms) + " ms</td><td>" +
    fmtNum(event.end_ms) + " ms</td><td>" + (event.expected ? "expected (recipe)" : "detected (depth trace)") +
    "</td></tr>").join("");
  const defectTable = defects.length
    ? '<details class="record-details"><summary>Defect events (' + defects.length + ')</summary>' +
      '<table class="defects"><thead><tr><th>defect</th><th>start</th><th>end</th><th>source</th></tr></thead><tbody>' +
      defectRows + "</tbody></table></details>"
    : '<p class="hint">no defect events</p>';

  body.innerHTML =
    '<p class="verdict-line"><span class="chip ' + (ok ? "ok" : "nok") + '">' +
      (ok ? "ok" : "nok") + "</span> " + esc(String(verdict.reason || "")) + "</p>" +
    '<dl class="report">' +
      rows.map(([k, v]) => "<dt>" + k + "</dt><dd>" + v + "</dd>").join("") +
    "</dl>" +
    defectTable +
    '<details><summary>recipe JSON (verbatim, from the record)</summary><pre>' +
      esc(String(doc.recipe)) + "</pre></details>";
}

function esc(text) {
  return String(text).replace(/[&<>"']/g, (ch) => ({
    "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;",
  }[ch]));
}

function fmtNum(v) {
  const x = Number(v);
  if (!isFinite(x)) return "—";
  const a = Math.abs(x);
  if (a >= 100) return String(Math.round(x));
  if (a >= 10) return x.toFixed(1);
  if (a >= 1) return x.toFixed(1);
  return x.toFixed(2);
}

// Micrometres: 12 µm, 2.5 µm — never "12.0 µm".
function fmtUm(v) {
  const x = Number(v);
  if (!isFinite(x)) return "—";
  return Number.isInteger(x) ? String(x) : fmtNum(x);
}

// A-scan rates in kHz: 80 kHz, 250 kHz, 12.5 kHz — never "80.0 kHz".
function fmtKHz(hz) {
  const khz = Number(hz) / 1000;
  if (!isFinite(khz)) return "—";
  if (Number.isInteger(khz)) return String(khz);
  return khz >= 10 ? khz.toFixed(1) : khz.toFixed(2);
}

let scene = null, cloud = null;

function build3d() {
  const container = document.getElementById("three");
  scene = new THREE.Scene();
  const camera = new THREE.PerspectiveCamera(45, container.clientWidth / 320, 0.1, 5000);
  camera.position.set(0, -40, 90);
  camera.lookAt(0, 0, 0);
  const renderer = new THREE.WebGLRenderer({ antialias: true });
  renderer.setSize(container.clientWidth, 320);
  container.appendChild(renderer.domElement);

  cloud = makeCloud();
  scene.add(cloud);
  const axes = new THREE.AxesHelper(20);
  scene.add(axes);

  let angle = 0;
  const animate = () => {
    requestAnimationFrame(animate);
    angle += 0.004;
    camera.position.x = Math.sin(angle) * 90;
    camera.position.z = Math.cos(angle) * 90;
    camera.lookAt(0, 0, 0);
    renderer.render(scene, camera);
  };
  animate();
}

function makeCloud() {
  const pts = [];
  for (let i = 0; i < state.n; i += 2) {
    const profile = state.profiles[i];
    if (!profile) continue;
    for (let b = 0; b < DEPTH_BINS; b += 4) {
      const v = profile[b];
      if (!(v >= 3)) continue; // also skips NaN
      pts.push((i / state.n - 0.5) * 30, (b / DEPTH_BINS - 0.5) * 40, -(v / 40) * 6);
    }
  }
  const geo = new THREE.BufferGeometry();
  geo.setAttribute("position", new THREE.Float32BufferAttribute(pts, 3));
  const mat = new THREE.PointsMaterial({ color: 0x3fb6ff, size: 0.15 });
  return new THREE.Points(geo, mat);
}

function refreshCloud() {
  if (!scene || !cloud) return;
  cloud.geometry.dispose();
  scene.remove(cloud);
  cloud = makeCloud();
  scene.add(cloud);
}

// profile rows from flat depth buffer
function sliceProfiles() {
  const n = state.n;
  state.profiles = [];
  for (let i = 0; i < n; i++) {
    state.profiles.push(state.depth.slice(i * DEPTH_BINS, (i + 1) * DEPTH_BINS));
  }
}

// ---- controls -------------------------------------------------------------

function onChoose(kind) {
  if (!state.wasm) return;
  const select = document.getElementById(kind);
  const other = document.getElementById(kind === "preset" ? "scenario" : "preset");
  const name = select.value;
  const entry = state.entries.find((e) => e.kind === kind && e.name === name);
  if (name !== CUSTOM_LABEL && !entry) return;
  // the two lists are mutually exclusive: the other one goes back to custom
  other.value = CUSTOM_LABEL;
  const recipeJson = entry ? entry.json : makeSim(CUSTOM_SEED);
  activateRecipe(entry ? entry.name : CUSTOM_LABEL, recipeJson);
  document.getElementById("status").textContent =
    (entry ? entry.name + " — " : "ready (") + "WASM fft computed " + state.n + " ascans" +
    (entry ? "" : ")");
}

document.getElementById("preset").addEventListener("change", () => onChoose("preset"));
document.getElementById("scenario").addEventListener("change", () => onChoose("scenario"));

document.getElementById("play").addEventListener("click", () => {
  if (!state.wasm || !state.recipeJson) return;
  run += 1;
  const sim = reseededRecipe(state.recipeJson); // fresh seed -> visibly new weld run
  const t0 = performance.now();
  computeRun(sim);
  document.getElementById("status").textContent =
    `recomputed ${state.n} FFTs (run ${run}) in ${(performance.now() - t0).toFixed(1)} ms`;
});

document.getElementById("download-report").addEventListener("click", () => {
  const doc = state.report;
  if (!doc || doc.error || !state.reportRaw) return;
  const blob = new Blob([state.reportRaw], { type: "application/json" });
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = "seam-" + doc.record_hash + ".json";
  document.body.appendChild(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(url), 10000);
});

document.getElementById("frame").addEventListener("input", (e) => {
  state.frame = parseInt(e.target.value, 10);
  drawAll();
});

await init();
