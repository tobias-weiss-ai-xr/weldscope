"""Feasibility sweep for the WeldScope FPGA FFT engine at 250 kHz.

Simulates the design space inside conservative physical limits of a mid-range
FPGA and the sensor link. This is a model simulation, not a synthesis: the
operation counts are derived from the reference crates (docs/design-fpga-ai.md
§8.1), and every limit below is labelled as an engineering limit, not a
measured hardware fact.

Run from the repo root: python scripts/fpga_feasibility.py
"""
import math

B = 11264              # butterflies per A-scan, 2048-pt radix-2 (11 stages x 1024)
MAC = 45056            # real MACs per A-scan (4 per butterfly)
RATE = 250_000         # A-scans/s  -> 4 us frame
CLOCK_MAX = 600e6      # conservative DSP-heavy timing-closure limit, mid-range FPGA
DSP_BUDGET = 900       # representative mid-range DSP48 count
BRAM_BUDGET = 445      # representative 18 Kb BRAM count
L_MAX = 4e-6           # frame-level latency deadline (parameter; unsourced in §6)
ADC_MAX = 512e6        # samples/s the optics must deliver: 2048 bins x 250 kHz


def config(f, p):
    throughput = p * f / B            # A-scans/s
    latency = 2048 / f               # streaming radix-2 FFT, ~N clocks
    dsp = 4 * p                      # complex butterfly = 4 real mults = 4 DSP ops
    bram = 2                         # delay lines ~16 kB -> ~1 18 Kb block, rounded up
    return throughput, latency, dsp, bram


def feasible(f, p, l_max=L_MAX):
    throughput, latency, dsp, bram = config(f, p)
    return (
        throughput >= RATE
        and latency <= l_max
        and dsp <= DSP_BUDGET
        and bram <= BRAM_BUDGET
        and f <= CLOCK_MAX
    )


def sweep(l_max=L_MAX):
    """Pareto boundary: for each butterfly count p, the smallest clock that
    satisfies both throughput and the latency deadline (within physical limits)."""
    rows = []
    for p in range(1, 33):
        f_min = max(2048 / l_max, B * RATE / p)  # latency-bound or throughput-bound
        if f_min > CLOCK_MAX:
            continue
        throughput, latency, dsp, bram = config(f_min, p)
        if dsp > DSP_BUDGET or bram > BRAM_BUDGET:
            continue
        rows.append({
            "clock_mhz": round(f_min / 1e6, 1),
            "p": p,
            "dsp": dsp,
            "bram": bram,
            "latency_us": round(latency * 1e6, 2),
            "throughput_k": round(throughput / 1e3, 1),
        })
    rows.sort(key=lambda r: (r["dsp"], r["clock_mhz"]))
    return rows


def limit_boundary():
    """Smallest clock that puts the streaming FFT latency inside the frame."""
    return math.ceil(2048 / L_MAX / 1e6)


def main():
    assert B == 2048 // 2 * 11, "butterfly count mismatch"
    assert MAC == B * 4, "MAC count mismatch"
    assert abs(2048 * RATE - ADC_MAX) <= 1, "ADC sample rate mismatch"

    rows = sweep()
    print(f"250 kHz frame = {1 / RATE * 1e6:.0f} us; ADC needs 2048 x 250 kHz = "
          f"{ADC_MAX / 1e6:.0f} MS/s ({ADC_MAX * 16 / 1e9:.2f} Gbps at 16 bit)")
    print(f"latency <= {L_MAX * 1e6:.0f} us requires clock >= {limit_boundary()} MHz; "
          f"clock <= {CLOCK_MAX / 1e6:.0f} MHz, DSP <= {DSP_BUDGET}, "
          f"BRAM18 <= {BRAM_BUDGET}")
    print(f"\n{'clock':>6} {'p':>3} {'DSP':>4} {'lat_us':>7} {'kA-scans/s':>11}")
    for r in rows:
        print(f"{r['clock_mhz']:>6} {r['p']:>3} {r['dsp']:>4} "
              f"{r['latency_us']:>7} {r['throughput_k']:>11}")

    if not rows:
        print("NO feasible configuration within the stated physical limits")
        return

    best = rows[0]
    print(f"\nmin-resource feasible point: {best['clock_mhz']} MHz, p={best['p']}, "
          f"{best['dsp']} DSP48, {best['latency_us']} us latency, "
          f"{best['throughput_k']}k A-scans/s")

    # p=4 needs 704 MHz for throughput: outside the physical clock limit.
    assert max(2048 / L_MAX, B * RATE / 4) / 1e6 > CLOCK_MAX
    # DSP budget is never binding in the feasible set.
    assert all(r["dsp"] <= DSP_BUDGET for r in rows)
    t, l, d, b = config(250e6, 12)
    print(f"250 MHz p=12: throughput {t / 1e3:.1f}k/s, latency {l * 1e6:.2f} us "
          f"(throughput OK, sub-frame latency NOT met)      ")
    assert t >= RATE and l > L_MAX

    # sanity: the 250 MHz / p=12 point is feasible for throughput, but not for a
    # 4 us latency (it is ~8.2 us) -- the frame budget is not a latency bound.
    t, l, d, b = config(250e6, 12)
    print(f"250 MHz p=12: throughput {t / 1e3:.1f}k/s, latency {l * 1e6:.2f} us "
          f"(throughput OK, sub-frame latency NOT met)")
    assert t >= RATE and l > L_MAX


if __name__ == "__main__":
    main()
