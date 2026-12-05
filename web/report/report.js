// Renders web/report/data.json into the static E2E report page.
//
// Nothing is computed here and nothing is hard-coded: every number on the page
// is a figure of that document, which scripts/report/build_report.py freezes
// out of the same `cargo run -q -p pipeline --bin e2e -- --scenario <name>
// --controller p --report` the acceptance gate runs. Each number is a link to
// docs/literature.md, so a reader is one click from the source of the figure
// (or from the ledger entry that says the sources are silent).
//
// Model, not silicon; synthetic data. No server, no live data.
//
// Beside the deterministic KPIs each card carries the seam's natural-variability
// band (`natural` in the same document): min/mean/max across sensor
// realisations, from a second `e2e --natural-trials` run. Each trial of that
// run varies the sensor seed *and* three realism assumptions nobody has
// measured — the surface reflector fraction, the secondary reflector fraction
// and the detector floor — across their stated model bands, and the row says so.
// A model variability check, not a measurement, and not the recording the
// playback page replays.

const DATA = "./data.json";
// docs/ is not deployed next to web/, so the page points at the repository copy.
const LIT = "https://github.com/tobias-weiss-ai-xr/weldscope/blob/main/docs/literature.md";
const DOI = "https://doi.org/";

const esc = (s) => String(s).replace(/[&<>"']/g, (c) => ({
  "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;",
}[c]));

// A number that links its own provenance.
const num = (value, digits = 1, unit = "") => {
  const v = typeof value === "number" ? value : Number(value);
  const text = Number.isFinite(v) ? v.toFixed(digits) : String(value);
  return `<a class="num" href="${LIT}" ` +
    `title="figure of web/report/data.json; sources: docs/literature.md">${esc(text)}${esc(unit)}</a>`;
};
const pct = (v, digits = 1) => num(v * 100, digits, " %");
const flag = (v) => (v ? "yes" : "no");

const $ = (sel) => document.querySelector(sel);
const lit = (text) =>
  `<a href="${LIT}" title="docs/literature.md">${esc(text)}</a>`;

// ---- 1. Pareto: depth error against peak temperature ----------------------
function pareto(doc) {
  const svg = $("#pareto-chart");
  const W = 900, H = 420, m = { l: 74, r: 24, t: 24, b: 56 };
  const xs = [], ys = [];
  for (const s of doc.scenarios) {
    xs.push(s.kpis.mean_abs_error_um, s.open_loop.kpis.mean_abs_error_um);
    ys.push(s.kpis.peak_temp_c, s.open_loop.kpis.peak_temp_c);
  }
  const xMax = Math.max(...xs) * 1.12 || 1, xMin = 0;
  const yMax = Math.max(...ys, ...doc.scenarios.map((s) => s.tcrit_c)) * 1.05 || 1;
  const yMin = Math.min(...ys) * 0.9;
  const X = (v) => m.l + ((v - xMin) / (xMax - xMin)) * (W - m.l - m.r);
  const Y = (v) => H - m.b - ((v - yMin) / (yMax - yMin)) * (H - m.t - m.b);
  const out = [];
  out.push(`<rect x="0" y="0" width="${W}" height="${H}" fill="#151a24"/>`);
  for (let i = 0; i <= 4; i++) {
    const y = yMin + ((yMax - yMin) * i) / 4, yy = Y(y);
    out.push(`<line x1="${m.l}" y1="${yy}" x2="${W - m.r}" y2="${yy}" stroke="#22283a"/>`);
    out.push(`<text x="${m.l - 8}" y="${yy + 4}" fill="#9fb2cc" font-size="11" ` +
      `text-anchor="end">${y.toFixed(1)}</text>`);
    const x = xMin + ((xMax - xMin) * i) / 4, xx = X(x);
    out.push(`<line x1="${xx}" y1="${m.t}" x2="${xx}" y2="${H - m.b}" stroke="#1b2233"/>`);
    out.push(`<text x="${xx}" y="${H - m.b + 16}" fill="#9fb2cc" font-size="11" ` +
      `text-anchor="middle">${x.toFixed(0)}</text>`);
  }
  // T_crit of the ledger: the wall every seam is judged against.
  const tcrit = doc.scenarios[0].tcrit_c, yT = Y(tcrit);
  out.push(`<line x1="${m.l}" y1="${yT}" x2="${W - m.r}" y2="${yT}" ` +
    `stroke="#f87171" stroke-dasharray="6 4"/>`);
  out.push(`<text x="${W - m.r - 6}" y="${yT - 6}" fill="#f87171" font-size="11" ` +
    `text-anchor="end">${lit("T_crit " + tcrit.toFixed(0) + " degC")}</text>`);
  for (const s of doc.scenarios) {
    const o = s.open_loop.kpis, c = s.kpis;
    const x1 = X(o.mean_abs_error_um), y1 = Y(o.peak_temp_c);
    const x2 = X(c.mean_abs_error_um), y2 = Y(c.peak_temp_c);
    out.push(`<line x1="${x1}" y1="${y1}" x2="${x2}" y2="${y2}" stroke="#4a5a78" ` +
      `stroke-width="1.4"/>`);
    out.push(`<circle cx="${x1}" cy="${y1}" r="5.5" fill="#151a24" ` +
      `stroke="#9fb2cc" stroke-width="1.6"><title>${esc(s.name)} open loop: ` +
      `${o.mean_abs_error_um.toFixed(1)} um, ${o.peak_temp_c.toFixed(1)} degC</title></circle>`);
    out.push(`<circle cx="${x2}" cy="${y2}" r="5.5" fill="#3fb6ff" ` +
      `stroke="#0b6ea8"><title>${esc(s.name)} closed loop: ` +
      `${c.mean_abs_error_um.toFixed(1)} um, ${c.peak_temp_c.toFixed(1)} degC</title></circle>`);
    out.push(`<text x="${x2 + 9}" y="${y2 + 4}" fill="#c8d3e6" font-size="11">` +
      `<a href="#s-${esc(s.name)}">${esc(s.name)}</a></text>`);
  }
  out.push(`<text x="${m.l}" y="${m.t - 8}" fill="#9fb2cc" font-size="11">` +
    `${lit("peak temperature (degC)")}</text>`);
  out.push(`<text x="${W - m.r}" y="${H - 8}" fill="#9fb2cc" font-size="11" ` +
    `text-anchor="end">${lit("mean |depth error| (um)")}</text>`);
  svg.innerHTML = out.join("");
  $("#pareto-legend").innerHTML =
    `<span><span class="sw" style="background:#9fb2cc"></span>open loop (no controller)</span>` +
    `<span><span class="sw" style="background:#3fb6ff"></span>closed loop (controller p)</span>` +
    `<span><span class="sw" style="background:#f87171"></span>T_crit of the ledger</span>`;
}

// ---- 2. Timescale ladder --------------------------------------------------
function ladder(doc) {
  const rungs = doc.timescales;
  const lo = Math.log10(Math.min(...rungs.map((r) => r.value_s)));
  const hi = Math.log10(Math.max(...rungs.map((r) => r.value_s)));
  const colour = { sourced: "#4ade80", derived: "#3fb6ff", assumption: "#a855f7" };
  const rows = rungs.map((r) => {
    const w = Math.max(1.5, ((Math.log10(r.value_s) - lo) / (hi - lo || 1)) * 100);
    const unit = r.value_s < 1e-3 ? "us" : r.value_s < 1 ? "ms" : "s";
    const v = unit === "us" ? r.value_s * 1e6 : unit === "ms" ? r.value_s * 1e3 : r.value_s;
    const doi = r.doi
      ? `<a class="doi" href="${DOI}${esc(r.doi)}">${esc(r.doi)}</a>`
      : `<span class="kind">no doi</span>`;
    return `<div class="ladder-row" title="${esc(r.note)}">` +
      `<span>${esc(r.label)}<br><span class="kind">${esc(r.kind)} · ${esc(r.origin)}</span></span>` +
      `<span class="bar ${esc(r.kind)}" style="width:${w.toFixed(1)}%"></span>` +
      `<span>${num(v, v < 10 ? 2 : 1, " " + unit)}</span><span>${doi}</span></div>`;
  });
  $("#ladder-chart").innerHTML = rows.join("");
}

// ---- 3. One card per scenario --------------------------------------------
// `mean [min, max]`: the natural-variability band of a KPI across the sensor
// realisations of `natural.rows`. Model variability, not a measurement.
const band = (mean, lo, hi, digits = 3) =>
  `${num(mean, digits)} <span class="range">[${num(lo, digits)}, ${num(hi, digits)}]</span>`;

// The natural-variability summary of one seam, as the build froze it: the same
// seam welded with three different sensor realisations — the seed, and the
// surface reflector fraction, the secondary reflector fraction and the detector
// floor each interpolated across its model band. A model variability check — it
// says whether the KPIs move when the sensor's own noise realisation and the
// realism assumptions move, and nothing about a real sensor.
function naturalBlock(n) {
  if (!n) return "";
  const rows = (n.rows || []).map((r) =>
    `<tr><td>${num(r.trial, 0)}</td><td class="r">${num(r.seed, 0)}</td>` +
    `<td class="r">${num(r.surface_amp, 2)}</td>` +
    `<td class="r">${num(r.secondary_amp, 2)}</td>` +
    `<td class="r">${num(r.detector_noise_amp, 2, " µm")}</td>` +
    `<td class="r">${esc(r.verdict)}</td>` +
    `<td class="r">${num(r.in_tolerance_frac, 3)}</td>` +
    `<td class="r">${num(r.mean_confidence, 4)}</td></tr>`).join("");
  return `<div class="natural">
    <h4>natural variability (model, not measurement)</h4>
    <table>
      <tbody>
        <tr><td>sensor realisations (trials)</td>
          <td class="r">${num(n.trials, 0)}</td></tr>
        <tr><td>verdicts across the trials</td>
          <td class="r">${num(n.pass, 0)} pass / ${num(n.scrap, 0)} scrap ` +
    `(${pct(n.pass_frac, 0)})</td></tr>
        <tr><td>in_tolerance, mean [min, max]</td>
          <td class="r">${band(n.mean_in_tolerance_frac, n.min_in_tolerance_frac,
                               n.max_in_tolerance_frac)}</td></tr>
        <tr><td>confidence, mean [min, max]</td>
          <td class="r">${band(n.mean_confidence, n.min_confidence, n.max_confidence, 4)}</td></tr>
      </tbody>
    </table>
    <p class="hint">Three welds of this seam with three different sensor seeds
      and three different realism assumptions: the <b>surface reflector</b>
      fraction (0 to 0.5 of the keyhole return), the <b>secondary reflector</b>
      fraction (0 to 0.3) and the <b>detector floor</b> (0.5x to 1.5x the
      recipe's value) are interpolated across their model bands, trial by trial.
      The plant, the control law and the actuator stay the same model. The band
      therefore varies the surface, secondary and detector-floor assumptions,
      not only the seed. It is a model variability check — the seed, the two
      reflector fractions and the detector floor are model choices, no measured
      sensor statistic is involved, and no trial predicts weld penetration. The
      deterministic trace above stays the playback recording; it is not replaced
      by these trials.</p>
    <details><summary class="hint">one row per trial, with the parameters it ran at</summary>
      <table class="natural-rows">
        <thead><tr><th>trial</th><th class="r">seed</th>
          <th class="r">surface_amp</th><th class="r">secondary_amp</th>
          <th class="r">detector floor</th><th class="r">verdict</th>
          <th class="r">in_tolerance</th><th class="r">confidence</th></tr></thead>
        <tbody>${rows}</tbody>
      </table>
      <p class="hint"><code>surface_amp</code> and <code>secondary_amp</code> are
        the two extra reflectors of §19.10 as a fraction of the keyhole return;
        the detector floor is the recipe's <code>detector_noise_amp</code>. All
        three are model choices, not measured reflector ratios or noise levels.</p>
    </details>
    <p class="hint">${esc(n.disclaimer || "")}</p>
  </div>`;
}

function scenarios(doc) {
  const cards = doc.scenarios.map((s) => {
    const o = s.open_loop.kpis, c = s.kpis;
    const row = (label, key, digits, unit, scale = 1) =>
      `<tr><td>${esc(label)}</td><td>${num(o[key] * scale, digits, unit)}</td>` +
      `<td>${num(c[key] * scale, digits, unit)}</td></tr>`;
    const disturbances = s.disturbances.length
      ? s.disturbances.map((d) =>
        `<li>${esc(d.kind)} at ${num(d.at_s * 1e3, 1, " ms")}</li>`).join("")
      : `<li>none (an undisturbed seam)</li>`;
    return `<article class="card" id="s-${esc(s.name)}">
      <h3>${esc(s.name)} <span class="chip ${esc(c.verdict)}">${esc(c.verdict)}</span>
        <span class="chip ${esc(o.verdict)}">open loop: ${esc(o.verdict)}</span></h3>
      <p class="hint">Joint <code>${esc(s.joint)}</code>, ${num(s.seam_mm, 1, " mm")} of seam at
        ${num(s.speed_mm_s, 0, " mm/s")} (${num(s.duration_s * 1e3, 0, " ms")}),
        ${num(s.samples, 0, " A-scans")} = ${num(s.windows, 0, " windows")} of
        ${num(s.window_frames, 0, " A-scans")} at ${num(s.ascan_rate_hz / 1e3, 0, " kHz")},
        T_crit ${num(s.tcrit_c, 0, " degC")}.</p>
      <table>
        <thead><tr><th>KPI (relative, per controller)</th><th class="r">open loop</th>
          <th class="r">closed loop</th></tr></thead>
        <tbody>
          <tr><td>verdict</td><td class="r">${esc(o.verdict)}</td>
            <td class="r">${esc(c.verdict)}</td></tr>
          ${row("A-scans inside the acceptance window", "in_tolerance_frac", 3, "")}
          <tr><td>A-scans with <b>no measured depth</b> (<code>dark_frac</code>)</td>
            <td class="r">${pct(o.dark_frac)}</td><td class="r">${pct(c.dark_frac)}</td></tr>
          ${row("mean |true depth − target|", "mean_abs_error_um", 1, " µm")}
          ${row("peak temperature at the probe", "peak_temp_c", 1, " °C")}
          ${row("windows in which the actuator clipped", "saturation_frac", 3, "")}
          <tr><td>samples</td><td class="r">${num(o.samples, 0)}</td>
            <td class="r">${num(c.samples, 0)}</td></tr>
          <tr><td>blew through the joint / over T_crit</td>
            <td class="r">${esc(flag(o.blow_through))} / ${esc(flag(o.temp_exceeded))}</td>
            <td class="r">${esc(flag(c.blow_through))} / ${esc(flag(c.temp_exceeded))}</td></tr>
        </tbody>
      </table>
      <p class="hint"><code>dark_frac</code> is the fraction of the seam's A-scans on
        which the chain found <b>no measured depth</b>: no return above the loop's
        minimum detectable depth, so the frame carries no depth at all — a dark
        A-scan is <em>no measured depth</em>, never a depth of zero. It is a
        <em>model availability</em> KPI of this simulated run, read from the same
        <code>web/report/data.json</code> as every other figure on the page — not
        a sensor statistic and not a weld result: it does not say the beam was
        off, that the detector was silent, or that the weld was bad. A seam that
        measures every A-scan reads 0 %.</p>
      ${naturalBlock(s.natural)}
      <p class="hint">Loop latency ${num(s.loop_latency_us, 2, " µs")} =
        ${num(s.latency_windows, 0, " whole windows")}; chain end to end
        ${num(s.chain.end_to_end_us, 2, " µs")}, service
        ${num(s.chain.service_time_us, 2, " µs")}, ${num(s.chain.drops, 0, " drops")},
        keeps the line rate: ${esc(flag(s.chain.meets_rate))}. The latency-0 variant
        (FPGA-only comparison) changes no KPI:
        <b>${s.latency_zero.identical_kpis ? "true" : "false"}</b>.</p>
      <p class="hint">Disturbances:</p><ul>${disturbances}</ul>
      <div class="chips">${s.sources.map((d) =>
        `<a class="doi" href="${DOI}${esc(d)}">${esc(d)}</a>`).join(" ")}</div>
      <p class="notes">${esc(s.notes)}</p>
    </article>`;
  });
  // A scenario the static table of contents does not name yet is appended, so
  // the page never silently drops a seam the model runs.
  const toc = $("#toc");
  for (const s of doc.scenarios) {
    if (!toc.querySelector(`a[href="#s-${s.name}"]`)) {
      toc.insertAdjacentHTML("beforeend", ` · <a href="#s-${esc(s.name)}">${esc(s.name)}</a>`);
    }
  }
  $("#scenario-cards").innerHTML = cards.join("");
}

// ---- 4. The FFT design-space sweep ---------------------------------------
function sweep(doc) {
  $("#sweep-model").textContent = doc.sweep.model;
  const head = `<thead><tr><th>tiles</th><th class="r">clock (MHz)</th>` +
    `<th class="r">latency (us)</th><th class="r">A-scans/s</th>` +
    `<th class="r">LUT</th><th class="r">FF</th><th class="r">DSP</th>` +
    `<th class="r">BRAM36</th><th class="r">utilisation</th><th class="r">meets</th></tr></thead>`;
  const body = doc.sweep.rows.map((r) =>
    `<tr><td>${num(r.tiles, 0)}</td><td class="r">${num(r.clock_mhz, 0)}</td>` +
    `<td class="r">${num(r.latency_us, 2)}</td>` +
    `<td class="r">${num(r.throughput_ascans_per_s / 1e3, 0, " k")}</td>` +
    `<td class="r">${num(r.lut, 0)}</td><td class="r">${num(r.ff, 0)}</td>` +
    `<td class="r">${num(r.dsp, 0)}</td><td class="r">${num(r.bram36, 0)}</td>` +
    `<td class="r">${pct(r.utilisation)}</td>` +
    `<td class="r">${esc(flag(r.meets_250khz))}</td></tr>`).join("");
  $("#sweep-table").innerHTML = head + `<tbody>${body}</tbody>`;
}

async function main() {
  const doc = await (await fetch(DATA)).json();
  $("#disclaimer").textContent = doc.disclaimer;
  $("#commands").textContent = `Regenerated by scripts/report/build_report.py from ` +
    `"${doc.commands.scenarios}" (every scenario, plus the latency-0 variant and the ` +
    `open-loop baseline), "${doc.commands.natural}" (the natural-variability band of ` +
    `every scenario) and "${doc.commands.sweep}". Units: ${doc.units}.`;
  pareto(doc);
  ladder(doc);
  scenarios(doc);
  sweep(doc);
}

main().catch((err) => {
  $("#scenario-cards").innerHTML =
    `<p class="hint">web/report/data.json could not be read: ${esc(err)}</p>`;
  throw err;
});
