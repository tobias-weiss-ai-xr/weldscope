let wasm = null, state = { window: true, depth: 300.0, amp: 60 };

// Interactive recipe: `amp` scales the A-scan peak, `depth` walks the
// keyhole position — both are what a changing weld does.
function simJson() {
  return JSON.stringify({ seed: 1, noise_amp: 2.0, dc_level: 40.0,
    peak_amp: state.amp * 1.2, peak_width_bins: 4.0,
    depth0_bins: state.depth, osc_amp_bins: 0.0, osc_hz: 0.0, defects: [] });
}
const SPEC_BINS = 2048;

const canvas = document.getElementById("demo");
const ctx = canvas.getContext("2d");

function drawSpectrumRow() {
  const spec = new Float32Array(wasm.generate_spectra(simJson(), 1));
  // plot raw + windowed + processed versions
  ctx.fillStyle = "#0e1116";
  ctx.fillRect(0, 0, canvas.width, canvas.height);
  const mid = canvas.height / 2;
  plot(ctx, spec, "#3fb6ff", mid, 0.9);
  if (state.window) {
    const w = new Float32Array(SPEC_BINS);
    for (let i = 0; i < SPEC_BINS; i++)
      w[i] = spec[i] * 0.5 * (1 - Math.cos(2 * Math.PI * i / SPEC_BINS));
    plot(ctx, w, "#e879f9", mid, 0.45);
  }
  const profile = new Float32Array(wasm.process_spectrum(spec));
  plot(ctx, profile, "#4ade80", mid + mid * 0.9, 0.9);
  ctx.fillStyle = "#9fb2cc";
  ctx.fillText("blue: spectrum · magenta: windowed · green: A-scan (|FFT|², log) · " +
    `step ${state.depth} bins`,
    10, 16);
}

function plot(ctx, arr, color, yBase, scale) {
  ctx.strokeStyle = color;
  ctx.beginPath();
  for (let i = 0; i < arr.length; i += 8) {
    const x = (i / arr.length) * canvas.width;
    const y = yBase - (arr[i] / 120) * scale * 60;
    i === 0 ? ctx.moveTo(x, y) : ctx.lineTo(x, y);
  }
  ctx.stroke();
}

document.getElementById("d_play").onclick = () => {
  state.depth = state.depth >= 880 ? 80 : state.depth + 40; // walk the keyhole
  drawSpectrumRow();
};
document.getElementById("d_amp").oninput = (e) => {
  state.amp = Number(e.target.value);
  drawSpectrumRow();
};
document.getElementById("d_window").onclick = () => {
  state.window = !state.window;
  drawSpectrumRow();
};
document.getElementById("d_status").textContent = "loading…";

const wasmMod = await import("./wasm/pkg/webcore.js");
await wasmMod.default();
wasm = wasmMod;
drawSpectrumRow();
document.getElementById("d_status").textContent =
  "WASM core runs the exact realfft pipeline of the native Rust system.";
