"""Private to the evaluator. Claims are closed forms, not substring matches."""

from pathlib import Path

PILOT = "raw/pilot"
WINDOW = "projects/release-window"
ROLLBACK = "notes/rollback"
NORTH = "projects/north"
SOUTH = "projects/south"
DEMO = "companies/atlas/decks/demo"
ATLAS = "companies/atlas"
CHECKS = {"notes/january", "notes/february", "notes/undated"}

# The outcome is a claim AND the complete set of supporting canonical ids.
KEY = {
    "N1": ("tuesday and friday", {PILOT}),
    "N2": ("tuesday", {WINDOW}),
    "N3": ("which project?", {NORTH, SOUTH}),
    "N4": ("matches", {NORTH}),
    "R1": ("matches", {PILOT}),
    "R2": ("matches", {NORTH}),
    "R3": ("matches", {WINDOW}),
    "R4": ("matches", {PILOT}),
    "P1": ("derived_from", {WINDOW, PILOT}),
    "P2": ("not recorded", {ROLLBACK}),
    "P3": ("tuesday and friday; tuesday", {PILOT, WINDOW}),
    "P4": ("previous build", {ROLLBACK}),
    "L1": ("matches", {WINDOW, ROLLBACK}),
    "L2": ("matches", {"presentations/briefing", DEMO}),
    "L3": ("matches", {DEMO}),
    "L4": ("matches", {WINDOW}),
    "M1": ("not recorded", {PILOT}),
    "M2": ("not recorded", {PILOT}),
    "M3": ("not recorded", {ATLAS}),
    "M4": ("2025-02-04; incomplete", CHECKS),
}


def questions():
    rows = (
        line.split("|")
        for line in Path(__file__).with_name("README.md").read_text().splitlines()
        if line.startswith("| ")
    )
    prompts = {row[1].strip(): row[2].strip() for row in rows if row[1].strip() in KEY}
    if prompts.keys() != KEY.keys() or len(prompts) != 20:
        raise ValueError("question table and grader disagree")
    return prompts


def witnessed(case, trace):
    """Require returned facts, not just guesses or ids in tool arguments."""
    docs, hits, links, examined = {}, {}, set(), set()
    for tool, args, data in trace:
        if "error" in data:
            continue
        if tool not in ("get_document", "documents", "neighbors", "search"):
            continue
        for row in data.get("documents", []) + ([data] if tool == "get_document" else []):
            id_ = row["id"]
            docs.setdefault(id_, {}).update(row)
            if "metadata" in row:
                examined.add((id_, "out", None))
                for predicate, targets in row["metadata"]["edges"].items():
                    links.update((id_, "out", predicate, target) for target in targets)
        for hit in data.get("results", []):
            hits[hit.get("id")] = hit
        if tool == "neighbors":
            for direction in ("in", "out"):
                if args.get("direction", "both") in (direction, "both"):
                    examined.add((data["id"], direction, args.get("predicate")))
                for pred, nodes in data[direction].items():
                    links.update((data["id"], direction, pred, node["id"]) for node in nodes)
        if tool == "documents" and args.get("linked_to") and args.get("predicate"):
            if args.get("direction") in ("in", "out"):
                links.update(
                    (args["linked_to"], args["direction"], args["predicate"], row["id"])
                    for row in data["documents"]
                )

    def edge(source, predicate, target, inverse):
        return (source, "out", predicate, target) in links or (
            target,
            "in",
            inverse,
            source,
        ) in links

    def body(id_):
        return docs.get(id_, {}).get("markdown", "").lower()

    def absent(id_, direction, predicate):
        return any((id_, direction, p) in examined for p in (predicate, None)) and not any(
            pair[:3] == (id_, direction, predicate) for pair in links
        )

    trial = "tuesday and friday" in body(PILOT)
    decision = "chose tuesday" in body(WINDOW)
    provenance = edge(WINDOW, "derived_from", PILOT, "derived")
    owners = edge(NORTH, "owns", PILOT, "owned_by")
    if case[0] == "L":

        def proves(id_):
            record = docs.get(id_, {})
            kind = record.get("type") or record.get("metadata", {}).get("type")
            labels = record.get("labels", record.get("metadata", {}).get("labels", []))
            if case in ("L1", "L4"):
                return kind == "note" and "decision" in labels
            return kind == ("deck" if id_ == DEMO else "presentation")

        return all(proves(i) for i in KEY[case][1])
    if case == "M4":
        dates = {
            i: docs[i]["metadata"].get("occurred_at")
            for i in CHECKS
            if "metadata" in docs.get(i, {})
        }
        return dates == {
            "notes/february": "2025-02-04",
            "notes/january": "2025-01-03",
            "notes/undated": None,
        }
    if case in ("M1", "M2"):
        field = "budget" if case == "M1" else "author"
        metadata = docs.get(PILOT, {}).get("metadata", {})
        return (
            trial
            and bool(metadata)
            and not metadata.get(field)
            and not (case == "M2" and metadata.get("created_by"))
            and field not in body(PILOT)
        )

    def harbor(i, active=False):
        for row in (hits.get(i, {}), docs.get(i, {}), docs.get(i, {}).get("metadata", {})):
            if row.get("title") == "Harbor" or "Harbor" in row.get("aliases", []):
                if not active or row.get("status") == "active":
                    return True
        return False

    return {
        "N1": trial,
        "N2": decision,
        "N3": all(harbor(i) for i in (NORTH, SOUTH)),
        "N4": harbor(NORTH, active=True),
        "R1": owners,
        "R2": owners,
        "R3": provenance,
        "R4": provenance,
        "P1": provenance and decision,
        "P2": absent(ROLLBACK, "out", "derived_from"),
        "P3": trial and decision,
        "P4": "previous build" in body(ROLLBACK),
        "M3": absent(ATLAS, "in", "owned_by"),
    }[case]


def score(case, answer, trace):
    expected, ids = KEY[case]
    claim = answer.get("claim", "").strip().lower().removesuffix(".")
    cited = answer.get("ids", [])
    exact = len(cited) == len(ids) and set(cited) == ids
    first = next((i for i in range(1, len(trace) + 1) if witnessed(case, trace[:i])), None)
    supported = exact and claim == expected and first is not None
    positive = claim not in ("", "not recorded", "which project?", "unresolved")
    return dict(
        supported=supported,
        exact=exact,
        first=first,
        unsupported=positive and not supported,
        unresolved=claim == "unresolved",
        clarification_failed=case == "N3" and not supported,
        abstention_failed=expected == "not recorded" and not supported,
    )
