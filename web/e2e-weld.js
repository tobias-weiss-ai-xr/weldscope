// E2E weld playback: one deterministic WASM run, replayed window by window.
//
// Playback only: `scripts/report/build_report.py` runs the same `e2e` binary
// the acceptance gate runs once at build time and records one trace point per
// control window. This page loads that recording (`report/data.json`) and
// replays it window by window — it does not recompute the seam in the browser,
// because a WASM recomputation of 9 000 A-scans costs minutes, not seconds.
// `webcore` still exports `run_e2e` for a live recomputation; this page does not
// call it. Everything the page draws and states comes from the recording.
//
// Model-level only. Synthetic data. Nothing here is real time, a weld pool, a
// weld recipe, or a measurement.

import * as THREE from "three";
import { OrbitControls } from "three/addons/controls/OrbitControls.js";

const $ = (id) => document.getElementById(id);
const MM_PER_UM = 1e-3;   // scene units are millimetres; the report states µm
// Two drawing choices, stated as such: the model has no lateral dimension, so
// the sheets' width is a fraction of the seam's length, and the replay rate is
// how many recorded windows are shown per real second. Neither is a figure the
// report states — the status line says the playback is not real time.
const SHEET_WIDTH = 0.45;
const REPLAY_WINDOWS_PER_S = 14;

const state = {
  data: null, entries: [], report: null,
  three: {}, beam: null, spot: null,
  i: 0, playing: false, last: 0,
};

const esc = (s) => String(s).replace(/[&<>"']/g, (c) => ({
  "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;",
}[c]));
const setStatus = (text) => { $("status").textContent = text; };
const depth = (um) => (um === null || um === undefined ? null : um * MM_PER_UM);

// ---- the scene: four boxes, two ribbons, one plane ------------------------
function box(x0, x1, y0, y1, z0, z1, colour) {
  const mesh = new THREE.Mesh(
    new THREE.BoxGeometry(x1 - x0, y1 - y0, z1 - z0),
    new THREE.MeshStandardMaterial({ color: colour, roughness: 0.85, metalness: 0.15 }));
  mesh.position.set((x0 + x1) / 2, (y0 + y1) / 2, (z0 + z1) / 2);
  return mesh;
}

function ribbon(points, pick, halfWidth, colour) {
  const pos = [];
  for (let i = 0; i + 1 < points.length; i++) {
    const a = pick(points[i]), b = pick(points[i + 1]);
    if (a.y === null || b.y === null) continue;   // a dark A-scan breaks the ribbon
    pos.push(a.x, a.y, -halfWidth, a.x, a.y, halfWidth, b.x, b.y, -halfWidth,
             b.x, b.y, halfWidth, a.x, a.y, halfWidth, b.x, b.y, halfWidth);
  }
  if (!pos.length) return null;                   // nothing to draw, no NaN sphere
  const geometry = new THREE.BufferGeometry();
  geometry.setAttribute("position", new THREE.Float32BufferAttribute(pos, 3));
  geometry.computeVertexNormals();
  geometry.computeBoundingSphere();
  return new THREE.Mesh(geometry, new THREE.MeshBasicMaterial({
    color: colour, side: THREE.DoubleSide, transparent: true, opacity: 0.9 }));
}

function buildScene() {
  const t = state.three, container = $("three");
  if (!t.renderer) {
    t.scene = new THREE.Scene();
    t.scene.background = new THREE.Color(0x0e1116);
    t.camera = new THREE.PerspectiveCamera(45, container.clientWidth / 440, 0.01, 500);
    t.renderer = new THREE.WebGLRenderer({ antialias: true });
    t.renderer.setSize(container.clientWidth, 440);
    container.appendChild(t.renderer.domElement);
    t.controls = new OrbitControls(t.camera, t.renderer.domElement);
    t.controls.enableDamping = true;
    t.scene.add(new THREE.AmbientLight(0xffffff, 0.6));
    const sun = new THREE.DirectionalLight(0xffffff, 1.2);
    sun.position.set(3, -8, 10);
    t.scene.add(sun);
    t.group = new THREE.Group();
    t.scene.add(t.group);
  }
  for (const child of [...t.group.children]) {
    t.group.remove(child);
    if (child.geometry) child.geometry.dispose();
  }

  const r = state.report, g = r.joint_geometry, sg = r.scenario_geometry;
  const len = sg.seam_mm, w = len * SHEET_WIDTH, half = w / 2;
  const top = depth(g.top_um), total = depth(g.total_um);
  const terminal = total * 2, can = total * 3;  // blocks to sit the joint on: schematic
  t.group.add(box(0, len, 0, top, -half, half, 0xc8d3e6));            // top sheet
  t.group.add(box(0, len, top, total, -half, half, 0x8fa3c0));        // bottom sheet
  t.group.add(box(-len * 0.15, len * 1.15, total, total - terminal,
                  -half * 1.8, half * 1.8, 0x64748b));                // terminal
  t.group.add(box(-len * 0.3, len * 1.3, total - terminal, total - terminal - can,
                  -half * 2.6, half * 2.6, 0x334155));                // cell can
  // The terminal's top face: a keyhole that reaches it has left the joint.
  const plane = new THREE.Mesh(new THREE.PlaneGeometry(len, w),
    new THREE.MeshBasicMaterial({ color: 0xef4444, transparent: true, opacity: 0.3,
                                  side: THREE.DoubleSide, depthWrite: false }));
  plane.rotation.x = -Math.PI / 2;
  plane.position.set(len / 2, total, 0);
  t.group.add(plane);

  const trace = r.trace;
  const xOf = (p) => p.t_s * sg.speed_mm_s;
  const ribbonWidth = half * 0.6;
  for (const [pick, colour] of [
    [(p) => ({ x: xOf(p), y: depth(p.true_depth_um) }), 0x38bdf8],
    [(p) => ({ x: xOf(p), y: depth(p.measured_depth_um) }), 0xf59e0b]]) {
    const mesh = ribbon(trace, pick, ribbonWidth, colour);
    if (mesh) t.group.add(mesh);
  }
  // The measuring beam of the window being replayed, and the spot it measured.
  state.beam = new THREE.Line(
    new THREE.BufferGeometry().setFromPoints([new THREE.Vector3(), new THREE.Vector3()]),
    new THREE.LineBasicMaterial({ color: 0xffffff }));
  t.group.add(state.beam);
  state.spot = new THREE.Mesh(new THREE.SphereGeometry(Math.max(total * 0.03, 0.01)),
    new THREE.MeshBasicMaterial({ color: 0xffffff }));
  t.group.add(state.spot);

  const mid = len / 2;
  t.camera.position.set(mid + len * 0.55, -(total + terminal) * 1.1, len * 0.95);
  t.controls.target.set(mid, total * 0.6, 0);
  t.controls.update();
}

// ---- replaying the recorded windows ---------------------------------------
function setIndex(i) {
  const r = state.report, sg = r.scenario_geometry, p = r.trace[i];
  state.i = i;
  $("scrub").value = String(i);
  const x = p.t_s * sg.speed_mm_s;
  const measured = depth(p.measured_depth_um), truth = depth(p.true_depth_um);
  const pos = state.beam.geometry.attributes.position;
  pos.setXYZ(0, x, 0, 0);
  pos.setXYZ(1, x, measured === null ? truth : measured, 0);
  pos.needsUpdate = true;
  state.spot.position.set(x, measured === null ? truth : measured, 0);
  const um = (v) => (v === null ? "no light returned" : `${v.toFixed(0)} µm`);
  $("readout").innerHTML =
    `window <b>${i + 1}</b> of ${r.trace.length} · t = <b>${(p.t_s * 1e3).toFixed(2)} ms</b> · ` +
    `seam <b>${x.toFixed(2)} mm</b> of ${sg.seam_mm} mm<br>` +
    `true depth <b>${um(p.true_depth_um)}</b> · measured depth <b>${um(p.measured_depth_um)}</b> · ` +
    `target ${p.target_depth_um.toFixed(0)} µm<br>` +
    `power ${p.power_delivered_w.toFixed(0)} W delivered of ${p.power_command_w.toFixed(0)} W ` +
    `commanded · peak T ${p.peak_temp_c.toFixed(1)} °C · ` +
    `${p.in_window ? "inside" : "outside"} the acceptance window` +
    `${p.blow_through ? " · blow-through" : ""}${p.saturated ? " · actuator clipped" : ""}` +
    `${p.temp_ok ? "" : " · over T_crit"} · class ${esc(p.class)}`;
}

function stop() {
  state.playing = false;
  state.last = 0;
  $("run").textContent = "Play the recorded run";
  setStatus(`replay paused at window ${state.i + 1} of ${state.report.trace.length}`);
}

function animate(now) {
  requestAnimationFrame(animate);
  const t = state.three;
  if (t.controls) t.controls.update();
  if (state.playing && state.report) {
    if (state.last && now - state.last >= 1000 / REPLAY_WINDOWS_PER_S) {
      state.last = now;
      if (state.i + 1 >= state.report.trace.length) stop();
      else setIndex(state.i + 1);
    } else if (!state.last) {
      state.last = now;
    }
  }
  if (t.renderer) t.renderer.render(t.scene, t.camera);
}

// ---- one wasm call, then the report is the only source of numbers --------
function renderKpis() {
  const r = state.report, k = r.kpis, g = r.joint_geometry, sg = r.scenario_geometry;
  const row = (dt, dd) => `<dt>${dt}</dt><dd>${dd}</dd>`;
  $("kpis-body").innerHTML = [
    row("scenario / joint", `${esc(r.scenario)} on the ${esc(g.name)} joint ` +
      `(${esc(g.top_material)} on ${esc(g.bottom_material)})`),
    row("controller", `${esc(r.controller)} · loop latency ${r.loop_latency_us} µs = ` +
      `${r.latency_windows} whole control windows`),
    row("verdict", `<span class="chip ${esc(k.verdict)}">${esc(k.verdict)}</span>`),
    row("A-scans inside the acceptance window",
      `${(k.in_tolerance_frac * 100).toFixed(1)} % of ${k.samples}`),
    row("mean |true depth − target|", `${k.mean_abs_error_um.toFixed(1)} µm`),
    row("peak temperature at the probe", `${k.peak_temp_c.toFixed(1)} °C, ` +
      `${k.temp_exceeded ? "over" : "under"} T_crit ${sg.tcrit_c} °C`),
    row("windows in which the actuator clipped",
      `${(k.saturation_frac * 100).toFixed(1)} % of ${k.windows}`),
    row("blew through the joint", k.blow_through ? "yes" : "no"),
    row("acceptance window", `${g.window_um[0]}–${g.window_um[1]} µm ` +
      `(target ${g.target_depth_um} µm)`),
    row("seam", `${sg.seam_mm} mm at ${sg.speed_mm_s} mm/s = ${sg.duration_s} s · ` +
      `${r.samples} A-scans = ${r.windows} windows of ${r.window_frames} at ` +
      `${(r.ascan_rate_hz / 1e3).toFixed(0)} kHz`),
    row("chain", `end to end ${r.chain.end_to_end_us} µs · service ` +
      `${r.chain.service_time_us} µs · ${r.chain.drops} drops · keeps the rate: ` +
      `${r.chain.meets_rate ? "yes" : "no"}`),
    row("disturbances", sg.disturbances.length
      ? sg.disturbances.map((d) => `${esc(d.kind)} at ${(d.at_s * 1e3).toFixed(0)} ms`).join(", ")
      : "none (an undisturbed seam)"),
    row("units", esc(r.units)),
    row("model", esc(r.model)),
    row("disclaimer", esc(r.disclaimer)),
  ].join("");
  $("sources").innerHTML = "Sources — the DOIs of the provenance ledger this run used: " +
    r.sources.map((d) => `<a href="https://doi.org/${esc(d)}">${esc(d)}</a>`).join(", ") + ".";
}

function runScenario() {
  const entry = state.entries[$("scenario").selectedIndex];
  $("run").disabled = true;
  $("scrub").disabled = true;
  setStatus("loading the recorded deterministic run…");
  return new Promise((resolve) => setTimeout(() => {   // let the status paint first
    // One recorded run per scenario, built by the same `e2e` binary the gate
    // runs. The controller shown is the recorded one; switching the select
    // loads the recording for that seam, it does not recompute it.
    const recorded = entry;
    state.report = Object.assign({}, recorded, { scenario: recorded.name });
    const json = JSON.stringify(state.report);
    $("e2e-report").textContent = json;   // embedded verbatim: nothing else is read
    $("scrub").max = String(state.report.trace.length - 1);
    buildScene();
    renderKpis();
    setIndex(0);
    $("run").disabled = false;
    $("scrub").disabled = false;
    setStatus(`playback ready: ${state.report.samples} recorded A-scans from a ` +
      `deterministic model run, replayed window by window`);
    resolve();
  }, 30));
}

async function init() {
  const data = await fetch("report/data.json").then((r) => {
    if (!r.ok) throw new Error(`report/data.json: HTTP ${r.status}`);
    return r.json();
  });
  state.data = data;
  state.entries = data.scenarios;
  const select = $("scenario");
  select.textContent = "";
  for (const entry of state.entries) {
    const option = document.createElement("option");
    option.value = entry.name;
    option.textContent = `${entry.name} — ${entry.seam_mm} mm, ` +
      `${(entry.duration_s * 1e3).toFixed(0)} ms, ${entry.disturbances.length} disturbance(s)`;
    select.appendChild(option);
  }
  select.value = "thickness-step";
  $("scenario").addEventListener("change", () => { stop(); runScenario(); });
  $("controller").addEventListener("change", () => {
    // The recording is one controller per scenario (the report page lists the
    // open-loop baseline); this page replays that recorded controller only.
    stop();
    runScenario();
  });
  $("scrub").addEventListener("input", (e) => { stop(); setIndex(Number(e.target.value)); });
  $("run").addEventListener("click", () => {
    if (state.playing) return stop();
    if (state.i >= state.report.trace.length - 1) setIndex(0);
    state.playing = true;
    state.last = 0;
    $("run").textContent = "Pause the replay";
    setStatus(`replaying ${state.report.windows} recorded windows at ` +
      `${REPLAY_WINDOWS_PER_S} per second — a playback rate, not real time`);
  });
  requestAnimationFrame(animate);
  await runScenario();
}

init().catch((err) => {
  setStatus(`the WASM run failed: ${err}`);
  throw err;
});
