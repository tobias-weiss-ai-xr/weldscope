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
const STATION_DISTANCE_MM = 2600;   // schematic: processing unit a few metres from the head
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

function cylinder(radius, height, colour, x, y, z) {
  const mesh = new THREE.Mesh(
    new THREE.CylinderGeometry(radius, radius, height, 16),
    new THREE.MeshStandardMaterial({ color: colour, roughness: 0.7, metalness: 0.25 }));
  mesh.position.set(x, y, z);
  return mesh;
}

function tube(points, radius, colour) {
  const curve = new THREE.CatmullRomCurve3(points);
  const mesh = new THREE.Mesh(
    new THREE.TubeGeometry(curve, 48, radius, 10, false),
    new THREE.MeshStandardMaterial({ color: colour, roughness: 0.5, metalness: 0.2 }));
  return mesh;
}

function line(points, colour) {
  const geometry = new THREE.BufferGeometry().setFromPoints(points);
  return new THREE.Line(geometry, new THREE.LineBasicMaterial({ color: colour }));
}

function label(text, x, y, z, w = 260, h = 65) {
  const canvas = document.createElement("canvas");
  canvas.width = 512;
  canvas.height = 128;
  const ctx = canvas.getContext("2d");
  ctx.fillStyle = "rgba(10,14,20,0.82)";
  ctx.fillRect(0, 0, 512, 128);
  ctx.fillStyle = "#9fb2cc";
  ctx.font = "bold 24px system-ui, sans-serif";
  ctx.fillText(text, 18, 72);
  const texture = new THREE.CanvasTexture(canvas);
  texture.colorSpace = THREE.SRGBColorSpace;
  const sprite = new THREE.Sprite(new THREE.SpriteMaterial({
    map: texture, transparent: true, depthWrite: false }));
  sprite.scale.set(w, h, 1);
  sprite.position.set(x, y, z);
  return sprite;
}

function buildScene() {
  const t = state.three, container = $("three");
  if (!t.renderer) {
    t.scene = new THREE.Scene();
    t.scene.background = new THREE.Color(0x0e1116);
    t.camera = new THREE.PerspectiveCamera(45, container.clientWidth / 440, 0.01, 10000);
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
    if (child.material) {
      if (child.material.map) child.material.map.dispose();
      child.material.dispose();
    }
  }

  const r = state.report, g = r.joint_geometry, sg = r.scenario_geometry;
  const len = sg.seam_mm, w = len * SHEET_WIDTH, half = w / 2;
  $("scale-note").textContent =
    `Not to scale: seam ${len.toFixed(1)} mm; station span ` +
    `${(STATION_DISTANCE_MM / 1000).toFixed(1)} m — schematic, not a measured layout.`;
  const top = depth(g.top_um), total = depth(g.total_um);
  const terminal = total * 2, can = total * 3;  // blocks to sit the joint on: schematic
  t.group.add(box(0, len, 0, top, -half, half, 0xc8d3e6));            // top sheet
  t.group.add(box(0, len, top, total, -half, half, 0x8fa3c0));        // bottom sheet
  t.group.add(box(-len * 0.15, len * 1.15, total, total + terminal,
                  -half * 1.8, half * 1.8, 0x64748b));                // terminal
  t.group.add(box(-len * 0.3, len * 1.3, total + terminal, total + terminal + can,
                  -half * 2.6, half * 2.6, 0x334155));                // cell can

  // ---- the station around the seam: schematic, not a layout drawing ----
  const baseY = total + terminal + can + 20;
  const unitX = len + STATION_DISTANCE_MM;
  t.group.add(box(-300, unitX + 300, baseY, baseY + 20, -700, 700, 0x111827)); // table
  const grid = new THREE.GridHelper(4000, 40, 0x334155, 0x1f2937);
  grid.position.set(len / 2 + STATION_DISTANCE_MM / 2, baseY - 1, 0);
  t.group.add(grid);

  const columnX = len * 0.35;
  const columnZ = -half * 3;
  const columnTop = -40;
  t.group.add(cylinder(10, baseY - columnTop, 0x475569, columnX, (baseY + columnTop) / 2, columnZ));
  t.group.add(box(columnX - 18, len / 2 + 22, -42, -30, columnZ, -half * 1.2, 0x475569)); // arm

  const laserHead = new THREE.Vector3(len / 2, -40, 0);
  t.group.add(box(len / 2 - 40, len / 2 + 40, -50, -30, -half * 1.2, half * 1.2, 0x3b4252));
  t.group.add(cylinder(6, 10, 0x64748b, laserHead.x, -28, laserHead.z)); // lens
  t.group.add(line([new THREE.Vector3(len / 2, -30, 0), new THREE.Vector3(len / 2, top, 0)], 0xff6b3d)); // laser beam

  const octHead = new THREE.Vector3(len / 2, -25, half * 2.4);
  t.group.add(box(len / 2 - 25, len / 2 + 25, -35, -15, half * 1.4, half * 2.4, 0x475569));
  t.group.add(cylinder(6, 10, 0xbae6fd, octHead.x, -13, octHead.z)); // OCT lens

  // fibre from the OCT head to the processing unit a few metres away
  const fibre = tube([
    new THREE.Vector3(octHead.x, octHead.y, octHead.z),
    new THREE.Vector3(len / 2 + STATION_DISTANCE_MM * 0.35, baseY - 120, 120),
    new THREE.Vector3(unitX, baseY - 90, 0),
  ], 3, 0x22d3ee);
  t.group.add(fibre);

  t.group.add(box(unitX - 160, unitX + 160, baseY - 160, baseY, -220, 220, 0x1e293b)); // processing unit
  const screen = new THREE.Mesh(
    new THREE.PlaneGeometry(220, 100),
    new THREE.MeshBasicMaterial({ color: 0x38bdf8, transparent: true, opacity: 0.75,
                                 side: THREE.DoubleSide }));
  screen.rotation.y = -Math.PI / 2;
  screen.position.set(unitX - 160, baseY - 100, 0);
  t.group.add(screen);
  t.group.add(cylinder(5, 10, 0x22c55e, unitX - 120, baseY - 145, 150)); // status light

  // high-current cabling near the cell
  const cable = tube([
    new THREE.Vector3(-len * 0.15, total + terminal + can, half * 2.6),
    new THREE.Vector3(len * 0.2, total + terminal, half * 2.6),
    new THREE.Vector3(len * 0.8, total, half * 2.6),
  ], 5, 0xb45309);
  t.group.add(cable);

  // labels are part of the drawing, not the report
  const stationSpan = line([
    new THREE.Vector3(len / 2, baseY - 8, 260),
    new THREE.Vector3(unitX, baseY - 8, 260),
  ], 0x64748b);
  t.group.add(stationSpan);
  t.group.add(label("~2.6 m schematic — not to scale",
                    (len / 2 + unitX) / 2, baseY - 24, 260, 340, 50));
  t.group.add(label("seam " + len.toFixed(0) + " mm", len * 0.78, top - 8, half + 40, 210, 50));
  t.group.add(label("laser head", len / 2, -70, 0));
  t.group.add(label("OCT head", octHead.x, -48, octHead.z + 30));
  t.group.add(label("fibre link", len / 2 + STATION_DISTANCE_MM * 0.5, baseY - 135, 120));
  t.group.add(label("processing unit", unitX, baseY - 180, 0));
  t.group.add(label("battery cell", len * 0.2, total + terminal + can + 30, 0));
  state.octHead = octHead;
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
    new THREE.BufferGeometry().setFromPoints([octHead.clone(), new THREE.Vector3()]),
    new THREE.LineBasicMaterial({ color: 0xffffff }));
  t.group.add(state.beam);
  state.spot = new THREE.Mesh(new THREE.SphereGeometry(Math.max(total * 0.03, 0.01)),
    new THREE.MeshBasicMaterial({ color: 0xffffff }));
  t.group.add(state.spot);

  t.controls.minDistance = 30;
  t.controls.maxDistance = 9000;
  setView("station");
}

function setView(name) {
  const t = state.three, r = state.report, g = r.joint_geometry, sg = r.scenario_geometry;
  const len = sg.seam_mm, total = depth(g.total_um), terminal = total * 2;
  if (name === "seam") {
    t.camera.position.set(len / 2 + len * 0.55, -(total + terminal) * 1.1 - 20, len * 0.95);
    t.controls.target.set(len / 2, total * 0.6, 0);
  } else {
    const midX = len / 2 + STATION_DISTANCE_MM / 2;
    t.camera.position.set(midX - 200, -700, 3800);
    t.controls.target.set(midX, 0, 0);
  }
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
  pos.setXYZ(0, state.octHead.x, state.octHead.y, state.octHead.z);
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
    setView($("view").value);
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
  $("view").addEventListener("change", () => setView($("view").value));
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
