"""Synthetic sources only. The answer key is never copied into the vault."""

import hashlib
import json
from pathlib import Path
import re
import shutil
import subprocess

ROOT = Path(__file__).resolve().parents[2]


def snapshot(root):
    digest = hashlib.sha256()
    for path in sorted(root.rglob("*")):
        if path.is_file():
            digest.update(path.relative_to(root).as_posix().encode() + b"\0")
            digest.update(hashlib.sha256(path.read_bytes()).digest())
    return digest.hexdigest()


def build(root, cli):
    shutil.copytree(ROOT / "examples/vault", root)

    def append(path, text):
        with (root / path).open("a") as f:
            f.write("\n" + text + "\n")

    def write(path, kind, body, extra="", **fields):
        base = root / path
        base.parent.mkdir(parents=True, exist_ok=True)
        base.with_suffix(".md").write_text(body + "\n")
        attrs = dict(type=kind, markdown=base.name + ".md", **fields)
        base.with_suffix(".toml").write_text(
            "".join(f"{key} = {json.dumps(value)}\n" for key, value in attrs.items()) + extra
        )

    append(
        "ontology.toml",
        '''[edges.owns]
from = ["project"]
to = ["raw", "company"]
inverse = "owned_by"
cardinality = "many-to-many"''',
    )
    # The presentations container isn't itself a presentation. Folder indexes
    # count as entities, including the demo, so don't subtract them in scoring.
    append("kataan.toml", 'company = "companies"\ncollection = "presentations"')
    for kind, folder in [
        ("company", "companies"),
        ("collection", "presentations"),
        ("presentation", "presentations"),
        ("deck", "companies/*/decks/*"),
    ]:
        write(
            "type/" + kind,
            "type-definition",
            kind,
            name=kind,
            folder=folder,
            **({"extends": "presentation"} if kind == "deck" else {}),
        )
    write("presentations/index", "collection", "Slides", '[type_folders]\npresentation = "."\n')
    write("presentations/briefing", "presentation", "Weekly update.", labels=["briefing"])
    write("companies/index", "company", "Companies")
    write("companies/atlas/index", "company", "Atlas", aliases=["Atlas"])
    write("companies/atlas/decks/index", "company", "Slides")
    write("companies/atlas/decks/demo/index", "deck", "Product demo.", labels=["briefing"])
    write(
        "raw/pilot",
        "raw",
        "We compared Tuesday and Friday staffing.",
        aliases=["Pilot observations", "staffing trial"],
    )
    write(
        "projects/release-window",
        "note",
        "We chose Tuesday for the release.",
        '[edges]\nderived_from = ["raw/pilot"]\n',
        aliases=["Launch window"],
        labels=["decision"],
    )
    write(
        "notes/rollback",
        "note",
        "For release rollback we chose the previous build.",
        labels=["decision"],
    )
    write(
        "projects/north",
        "project",
        "Northern branch.",
        '[edges]\nowns = ["raw/pilot"]\n',
        aliases=["Harbor"],
        status="active",
    )
    write("projects/south", "project", "Southern branch.", aliases=["Harbor"], status="archived")
    for month, event, edit in [
        ("january", "2025-01-03", "2025-05-01"),
        ("february", "2025-02-04", "2025-03-01"),
        ("undated", None, "2025-04-01"),
    ]:
        write(
            "notes/" + month,
            "note",
            "Progress report.",
            labels=["checkpoint"],
            updated_at=edit + "T12:00:00Z",
            **({"occurred_at": event} if event else {}),
        )
    subprocess.run([cli, "rebuild-indexes", root], check=True, stdout=subprocess.DEVNULL)
    # Rebuild stamps the root with wall time, which would defeat fixture hashes.
    config = root / "kataan.toml"
    config.write_text(
        re.sub(r"(?m)^updated_at = .*$", 'updated_at = "2026-04-28T12:00:00Z"', config.read_text())
    )
    report = json.loads(subprocess.check_output([cli, "validate", root, "--json"]))
    if not report["ok"] or report["diagnostics"]:
        raise ValueError(report)
    return snapshot(root)
