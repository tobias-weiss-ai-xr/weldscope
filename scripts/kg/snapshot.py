"""Embed the sibling ``oct-research`` corpus into ``docs/oct-research/``.

The corpus is a *generated* literature output: ``papers.yaml`` is the curated
source of truth, the upstream pipeline turns it into ``papers.json``,
``concepts.json`` and ``concept_graph.json``. WeldScope does not re-derive any of
it; it keeps a byte-exact, attributed snapshot so that every number the model
cites can be checked against the corpus it came from.

Rules this script obeys:
- stdlib only, no network, no submodule, no new dependency;
- the sibling checkout is read, never written to (its ``papers.yaml``,
  ``README.md``, ``docs/papers.json`` and ``statistics.json`` stay untouched);
- tracked files come from ``git archive HEAD``, read with ``core.autocrlf=false``
  so the embedded bytes are the ones stored in the commit, not a local
  line-ending conversion of them (a checkout with ``core.autocrlf=true`` would
  otherwise turn every LF file into a CRLF copy and the snapshot would stop
  being byte-identical across machines);
- the three generated JSON outputs are gitignored upstream, so they are copied
  from the same checkout's working tree and cross-checked against
  ``papers.yaml`` (same paper count) — a stale pipeline output is rejected, not
  embedded silently;
- the snapshot is reproducible: ``SNAPSHOT.md`` records the upstream commit, its
  commit date and the repository URL, so a re-run over the same commit rewrites
  byte-identical files (``--check`` compares exactly that).

Usage (from the repository root):
    python scripts/kg/snapshot.py           # refresh docs/oct-research/
    python scripts/kg/snapshot.py --check   # exit 1 when missing or stale
"""
from __future__ import annotations

import argparse
import io
import json
import os
import re
import subprocess
import sys
import tarfile
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
SNAP = REPO / "docs" / "oct-research"

# Files tracked in the upstream repository -> taken with `git archive HEAD`.
ARCHIVED = (
    "papers.yaml",
    "config/taxonomy.yaml",
    "CITATION.cff",
    "LICENSE",
    "README.md",
)
# Pipeline outputs, gitignored upstream -> copied from the working tree.
GENERATED = (
    "papers.json",
    "concepts.json",
    "concept_graph.json",
)
# Display order of the explicit file list (task contract).
FILES = (
    "papers.yaml",
    "papers.json",
    "concepts.json",
    "concept_graph.json",
    "config/taxonomy.yaml",
    "CITATION.cff",
    "LICENSE",
    "README.md",
)

# Where the sibling checkout lives when OCT_RESEARCH_DIR is not set: next to the
# Git common dir of this repository (works from a worktree and from main), then
# the author's checkout.
DEFAULT_UPSTREAM = "C:/Users/Tobias/git/oct-research"
FALLBACK_URL = "https://github.com/tobias-weiss-ai-xr/oct-research"
SHA_RE = re.compile(r"\b([0-9a-f]{40})\b")


def upstream_dir():
    """Locate the sibling checkout without touching the network."""
    env = os.environ.get("OCT_RESEARCH_DIR")
    if env:
        return Path(env)
    try:
        common = subprocess.run(["git", "rev-parse", "--git-common-dir"],
                                cwd=str(REPO), capture_output=True, text=True).stdout.strip()
    except OSError:
        common = ""
    if common:
        candidate = Path(common).resolve().parent.parent / "oct-research"
        if candidate.is_dir():
            return candidate
    candidate = Path(DEFAULT_UPSTREAM)
    return candidate if candidate.is_dir() else None


def git(*args, cwd):
    proc = subprocess.run(["git", *args], cwd=str(cwd), capture_output=True, text=True)
    if proc.returncode != 0:
        sys.exit(f"snapshot: git {' '.join(args)} failed in {cwd}:\n{proc.stderr.strip()}")
    return proc.stdout.strip()


def repo_url(upstream):
    """https URL of the upstream repository (local git config only, no network)."""
    try:
        raw = git("config", "--get", "remote.origin.url", cwd=upstream)
    except SystemExit:
        raw = ""
    raw = (raw or "").strip()
    if raw.startswith("git@github.com:"):
        raw = "https://github.com/" + raw.split(":", 1)[1]
    raw = raw[:-4] if raw.endswith(".git") else raw
    return raw or FALLBACK_URL


def collect(upstream):
    """{relative path: bytes} for the whole explicit file list."""
    # `-c core.autocrlf=false`: archive the blobs as stored in the commit. Without
    # it git applies the local checkout conversion, so the snapshot would depend
    # on core.autocrlf of the machine that runs this script.
    proc = subprocess.run(["git", "-c", "core.autocrlf=false", "-C", str(upstream),
                           "archive", "--format=tar", "HEAD", "--", *ARCHIVED],
                          capture_output=True)
    if proc.returncode != 0:
        sys.exit("snapshot: git archive failed:\n" + proc.stderr.decode("utf-8", "replace").strip())
    blobs = {}
    with tarfile.open(fileobj=io.BytesIO(proc.stdout)) as tar:
        for member in tar.getmembers():
            if member.isfile():
                fh = tar.extractfile(member)
                blobs[member.name] = fh.read() if fh else b""
    missing = [f for f in ARCHIVED if f not in blobs]
    if missing:
        sys.exit(f"snapshot: upstream HEAD does not contain {missing}")
    for rel in GENERATED:  # gitignored upstream: generated outputs of the same checkout
        src = upstream / rel
        if not src.is_file():
            sys.exit(f"snapshot: {upstream / rel} missing — run the upstream pipeline first")
        blobs[rel] = src.read_bytes()
    return blobs


def cross_check(blobs):
    """The generated corpus must describe the same papers as papers.yaml."""
    try:
        papers = json.loads(blobs["papers.json"].decode("utf-8"))
        concepts = json.loads(blobs["concepts.json"].decode("utf-8"))
        graph = json.loads(blobs["concept_graph.json"].decode("utf-8"))
    except ValueError as ex:
        sys.exit(f"snapshot: generated corpus is not valid JSON: {ex}")
    if not isinstance(papers, list) or not papers:
        sys.exit("snapshot: papers.json must be a non-empty list of papers")
    yaml_papers = sum(1 for line in blobs["papers.yaml"].decode("utf-8").splitlines()
                      if line.startswith("- title:"))
    if yaml_papers != len(papers):
        sys.exit(f"snapshot: stale pipeline output — papers.yaml lists {yaml_papers} papers but "
                 f"papers.json has {len(papers)}; rerun the upstream pipeline, then this script")
    concept_nodes = [n for n in graph.get("nodes", []) if n.get("kind") != "paper"]
    if len(concept_nodes) != len(concepts.get("concepts", [])):
        sys.exit("snapshot: concepts.json and concept_graph.json disagree on the concept count")
    return len(papers), len(concept_nodes)


def snapshot_md(sha, date, url, n_papers, n_concepts):
    lines = [
        "# Embedded corpus snapshot: `oct-research`",
        "",
        "**Generated outputs — read-only.** Everything in this directory is a",
        "byte-exact copy of the sibling `oct-research` repository at the commit",
        "below. Do not edit it here: refresh it with `python scripts/kg/snapshot.py`",
        "and verify it with `--check`.",
        "",
        "| Field | Value |",
        "|---|---|",
        f"| Upstream repository | {url} |",
        f"| Upstream commit (40 hex) | `{sha}` |",
        f"| Upstream commit date | {date} |",
        f"| Corpus size | {n_papers} curated papers, {n_concepts} concepts |",
        "| License | MIT License — see `LICENSE` in this directory |",
        "| Taken with | `git -C <oct-research> archive HEAD -- <tracked files>`, stdlib only, offline |",
        "| Taken by | `scripts/kg/snapshot.py` |",
        "",
        "## Attribution",
        "",
        "The corpus is published under the **MIT License** by the `oct-research`",
        "contributors (see `LICENSE` and `CITATION.cff` in this directory).",
        "WeldScope embeds it for provenance only: the papers stay the work of their",
        "authors, the corpus metadata stays the work of its maintainers, and nothing",
        "in here is a WeldScope measurement or a WeldScope derivation.",
        "",
        "## Files",
        "",
        "| File | Origin |",
        "|---|---|",
    ]
    for rel in FILES:
        origin = "`git archive HEAD` (tracked)" if rel in ARCHIVED else \
            "working-tree copy (gitignored upstream: pipeline output)"
        lines.append(f"| `{rel}` | {origin} |")
    lines += [
        "",
        "## What this is and is not",
        "",
        "- It **is** the curated literature corpus plus its concept knowledge graph;",
        "  `docs/kg/concepts.md` extracts it and `config/sources.json` cites it as",
        "  the provenance ledger of every constant the end-to-end model uses.",
        "- It **is not** a data set: no raw OCT recording, no weld recipe and no",
        "  penetration-depth law is in it (the gaps are listed in",
        "  `docs/kg/concepts.md`).",
        "- `papers.yaml` is the upstream source of truth; `papers.json`,",
        "  `concepts.json` and `concept_graph.json` are generated from it by the",
        "  upstream pipeline (which is why they are not in git there). They are",
        "  copied, never regenerated here, and cross-checked against `papers.yaml`.",
        "",
    ]
    return "\n".join(lines)


def write_snapshot():
    upstream = upstream_dir()
    if upstream is None:
        sys.exit("snapshot: sibling checkout oct-research not found (set OCT_RESEARCH_DIR)")
    blobs = collect(upstream)
    n_papers, n_concepts = cross_check(blobs)
    sha = git("rev-parse", "HEAD", cwd=upstream)
    date = git("show", "-s", "--format=%cI", "HEAD", cwd=upstream)
    url = repo_url(upstream)
    SNAP.mkdir(parents=True, exist_ok=True)
    for rel, data in blobs.items():
        target = SNAP / rel
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(data)
    (SNAP / "SNAPSHOT.md").write_text(snapshot_md(sha, date, url, n_papers, n_concepts),
                                      encoding="utf-8", newline="\n")
    print(f"snapshot: wrote {len(blobs)} files + SNAPSHOT.md at {sha[:10]} "
          f"({n_papers} papers, {n_concepts} concepts) from {upstream}")
    return 0


def same_bytes(rel, data):
    """Byte comparison that survives a line-ending policy change.

    The snapshot is byte-exact by contract, so raw equality is the first test.
    If a checkout rewrote CRLF <-> LF (core.autocrlf differs from the machine
    that took the snapshot) the comparison falls back to newline-normalised
    bytes instead of reporting a false "stale" — a real content change still
    fails, because normalisation only touches CR characters.
    """
    disk = (SNAP / rel).read_bytes()
    if disk == data:
        return True, "byte-exact"
    if disk.replace(b"\r\n", b"\n") == data.replace(b"\r\n", b"\n"):
        return True, "equal up to line endings"
    return False, "differs"


def check():
    if not (SNAP / "SNAPSHOT.md").is_file():
        print("STALE: docs/oct-research/SNAPSHOT.md missing — run python scripts/kg/snapshot.py")
        return 1
    text = (SNAP / "SNAPSHOT.md").read_text(encoding="utf-8")
    m = SHA_RE.search(text)
    if not m:
        print("STALE: SNAPSHOT.md does not record a 40-hex upstream commit")
        return 1
    sha = m.group(1)
    missing = [f for f in FILES if not (SNAP / f).is_file()]
    if missing:
        print(f"STALE: snapshot files missing {missing} — run python scripts/kg/snapshot.py")
        return 1
    upstream = upstream_dir()
    if upstream is None:
        print(f"note: no oct-research sibling checkout; freshness check skipped (snapshot {sha[:10]})")
        return 0
    head = git("rev-parse", "HEAD", cwd=upstream)
    if head != sha:
        print(f"STALE: snapshot is at {sha[:10]} but upstream HEAD is {head[:10]} — "
              "run python scripts/kg/snapshot.py")
        return 1
    blobs = collect(upstream)
    for rel, data in blobs.items():
        ok, why = same_bytes(rel, data)
        if not ok:
            print(f"STALE: docs/oct-research/{rel} differs from upstream {head[:10]} — "
                  "run python scripts/kg/snapshot.py")
            return 1
    n_papers, n_concepts = cross_check(blobs)
    expected = snapshot_md(sha, git("show", "-s", "--format=%cI", "HEAD", cwd=upstream),
                           repo_url(upstream), n_papers, n_concepts)
    if text.replace("\r\n", "\n") != expected.replace("\r\n", "\n"):
        print("STALE: SNAPSHOT.md metadata differs from the upstream commit — "
              "run python scripts/kg/snapshot.py")
        return 1
    print(f"SNAPSHOT OK: docs/oct-research/ matches oct-research {sha[:10]} "
          f"({len(FILES)} files, {n_papers} papers, {n_concepts} concepts)")
    return 0


def main():
    parser = argparse.ArgumentParser(description="embed the oct-research corpus (stdlib, offline)")
    parser.add_argument("--check", action="store_true",
                        help="exit 1 when the snapshot is missing or stale, write nothing")
    args = parser.parse_args()
    return check() if args.check else write_snapshot()


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    sys.exit(main())
