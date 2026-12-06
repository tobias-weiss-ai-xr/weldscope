# Embedded corpus snapshot: `oct-research`

**Generated outputs — read-only.** Everything in this directory is a
byte-exact copy of the sibling `oct-research` repository at the commit
below. Do not edit it here: refresh it with `python scripts/kg/snapshot.py`
and verify it with `--check`.

| Field | Value |
|---|---|
| Upstream repository | https://github.com/tobias-weiss-ai-xr/oct-research |
| Upstream commit (40 hex) | `ccea559bb53e87d36716f49f70aba3f8e1d5ea15` |
| Upstream commit date | 2026-12-06T07:56:39+01:00 |
| Corpus size | 1593 curated papers, 59 concepts |
| License | MIT License — see `LICENSE` in this directory |
| Taken with | `git -C <oct-research> archive HEAD -- <tracked files>`, stdlib only, offline |
| Taken by | `scripts/kg/snapshot.py` |

## Attribution

The corpus is published under the **MIT License** by the `oct-research`
contributors (see `LICENSE` and `CITATION.cff` in this directory).
WeldScope embeds it for provenance only: the papers stay the work of their
authors, the corpus metadata stays the work of its maintainers, and nothing
in here is a WeldScope measurement or a WeldScope derivation.

## Files

| File | Origin |
|---|---|
| `papers.yaml` | `git archive HEAD` (tracked) |
| `papers.json` | working-tree copy (gitignored upstream: pipeline output) |
| `concepts.json` | working-tree copy (gitignored upstream: pipeline output) |
| `concept_graph.json` | working-tree copy (gitignored upstream: pipeline output) |
| `config/taxonomy.yaml` | `git archive HEAD` (tracked) |
| `CITATION.cff` | `git archive HEAD` (tracked) |
| `LICENSE` | `git archive HEAD` (tracked) |
| `README.md` | `git archive HEAD` (tracked) |

## What this is and is not

- It **is** the curated literature corpus plus its concept knowledge graph;
  `docs/kg/concepts.md` extracts it and `config/sources.json` cites it as
  the provenance ledger of every constant the end-to-end model uses.
- It **is not** a data set: no raw OCT recording, no weld recipe and no
  penetration-depth law is in it (the gaps are listed in
  `docs/kg/concepts.md`).
- `papers.yaml` is the upstream source of truth; `papers.json`,
  `concepts.json` and `concept_graph.json` are generated from it by the
  upstream pipeline (which is why they are not in git there). They are
  copied, never regenerated here, and cross-checked against `papers.yaml`.
