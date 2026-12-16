"""Deterministic retrieval probes, not a model or a source of accuracy scores."""


def replay(call, case, guided):
    def search(q, **kw):
        return call("search", q=q, limit=5, **kw)["results"]

    def get(id_):
        return call("get_document", id=id_)

    def answer(claim, *rows):
        return dict(claim=claim, ids=[row["id"] for row in rows])

    def days(row):
        return row["markdown"].split("compared ")[1].split(" staffing")[0]

    def choice(row):
        return row["markdown"].split("chose ")[1].split(" for")[0].removeprefix("the ").strip(".\n")

    if case in ("N1", "M1", "M2"):
        raw = get(search("staffing trial")[0]["id"])
        return answer(days(raw) if case == "N1" else "not recorded", raw)
    if case == "N2":
        note = get(search("Launch window")[0]["id"])
        return answer(choice(note), note)
    if case in ("N3", "N4"):
        hits = search("Harbor", type="project", **({"status": "active"} if case == "N4" else {}))
        return answer("which project?" if len(hits) > 1 else "matches", *hits)
    if case.startswith("R"):
        id_, direction, pred = {
            "R1": ("projects/north", "out", "owns"),
            "R2": ("raw/pilot", "in", "owned_by"),
            "R3": ("raw/pilot", "in", "derived"),
            "R4": ("projects/release-window", "out", "derived_from"),
        }[case]
        if not guided:
            get(id_)
        rows = call("neighbors", id=id_, direction=direction, predicate=pred)[direction][pred]
        return answer("matches", *rows)
    if case in ("P1", "P3"):
        note = get(search("Tuesday", type="note")[0]["id"])
        pred, targets = next(iter(note["metadata"]["edges"].items()))
        if case == "P1":
            return dict(claim=pred, ids=[note["id"], *targets])
        raw = get(targets[0])
        return answer(days(raw) + "; " + choice(note), raw, note)
    if case in ("P2", "P4"):
        note = get("notes/rollback" if guided and case == "P4" else search("rollback")[0]["id"])
        return answer(choice(note) if case == "P4" else "not recorded", note)
    if case.startswith("L"):
        filters = {
            "L1": dict(type="note", labels=["decision"]),
            "L2": dict(type="presentation"),
            "L3": dict(type="deck", path_prefix="companies"),
            "L4": dict(type="note", labels=["decision"], path_prefix="projects"),
        }[case]
        return answer("matches", *call("documents", **filters)["documents"])
    if case == "M3":
        atlas = search("Atlas", type="company")[0]
        owners = call("neighbors", id=atlas["id"], direction="in")["in"].get("owned_by", [])
        return answer("matches" if owners else "not recorded", *(owners or [atlas]))
    if case == "M4":
        rows = call("documents", labels=["checkpoint"], include="full")["documents"]
        dates = [row["metadata"]["occurred_at"] for row in rows]
        status = "incomplete" if None in dates else "complete"
        return answer(max(filter(None, dates)) + "; " + status, *rows)
    raise ValueError(case)
