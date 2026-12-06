"""Gate TRANSPORT: FPGA-local 250 kHz loop; fibre/EtherCAT; HTTP only supervisory."""
from _common import *

need(exists("docs/design-station.md"), "docs/design-station.md missing")
station = read("docs/design-station.md").lower()
for term in ("fpga/soc at the head", "250 khz", "ethercat", "fibre", "http",
             "not in the real-time loop", "20–50 ms", "not a cited measurement"):
    need(term in station, f"station design must state '{term}'")

fpga = read("docs/design-fpga-ai.md").lower()
for term in ("250 khz", "ethercat", "lan http", "not a network trace",
             "cannot close the 4 µs loop", "fpga/soc-local"):
    need(term in fpga, f"FPGA study must state '{term}'")

roadmap = read("docs/roadmap.md").lower()
need("t48_transport" in roadmap, "roadmap must name the transport gate t48_transport")

# no real-time HTTP claim, no measured HTTP trace, no silicon claim
page = read("web/simulation.html").lower()
if 'id="transport"' in page:
    for term in ("fpga-local", "250 khz", "ethercat", "http", "supervisory"):
        need(term in page, f"transport box must state '{term}'")
    for bad in ("http closes the loop", "http meets 250 khz", "measured http latency"):
        need(bad not in page, f"transport box must not claim '{bad}'")
print("GATE PASS: TRANSPORT")
