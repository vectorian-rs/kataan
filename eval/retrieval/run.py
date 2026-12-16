"""Run from the checkout with python3 -B eval/retrieval/run.py."""

import argparse
import hashlib
import math
from pathlib import Path
import random
import statistics
import subprocess
import tempfile
import time

from client import Session, compact, infer, local, offered, GUIDE, FORMAT
from fixture import build, snapshot, ROOT
from grade import questions, score
from routes import replay


def controls():
    # Mutate observations, not the oracle. The positive control must pass first.
    source = {"id": "raw/pilot"}
    answer = dict(claim="matches", ids=["raw/pilot"])

    def edge(direction):
        data = {"id": "projects/north", "in": {}, "out": {}}
        data[direction] = {"owns": [source]}
        return [("neighbors", {}, data)]

    if not score("R1", answer, edge("out"))["supported"]:
        raise AssertionError("positive edge not recognized")
    if any(score("R1", answer, t)["supported"] for t in ([], edge("in"))):
        raise AssertionError("missing or reversed edge accepted")
    hits = [{"id": "projects/" + name, "title": "Harbor"} for name in ("north", "south")]
    trace = [("search", {}, dict(results=hits))]
    ids = [r["id"] for r in hits]
    if not score("N3", dict(claim="which project?", ids=ids), trace)["supported"]:
        raise AssertionError("positive clarification not recognized")
    if not score("N3", dict(claim="matches", ids=ids), trace)["unsupported"]:
        raise AssertionError("confident answer to ambiguous question accepted")
    if score("N3", dict(claim="which project?", ids=ids[:1]), trace)["exact"]:
        raise AssertionError("partial set accepted")
    absent = dict(claim="not recorded", ids=["companies/atlas"])
    empty = dict(id="companies/atlas", **{"in": {}, "out": {}})
    if score("M3", absent, [("neighbors", {"direction": "out"}, empty)])["supported"]:
        raise AssertionError("outgoing-only read proved missing owner")
    if score("M3", absent, [("neighbors", {"predicate": "*"}, empty)])["supported"]:
        raise AssertionError("literal predicate proved missing owner")


def summary(rows):
    """No-evidence cases are included in totals but not time to evidence."""
    totals = {
        k: sum(row[k] for row in rows)
        for k in [
            "supported",
            "exact",
            "unsupported",
            "clarification_failed",
            "abstention_failed",
            "unresolved",
        ]
    }
    totals["no_support"] = sum(r["first"] is None for r in rows)
    for key in ["first", "evidence_ms", "calls", "elapsed_ms", "bytes", "setup_ms"]:
        values = sorted(r[key] for r in rows if r[key] is not None)
        totals[key] = (
            [statistics.median(values), values[math.ceil(0.95 * len(values)) - 1]]
            if values
            else None
        )
    totals["all_bytes"] = sum(r["bytes"] for r in rows)
    totals["all_calls"] = sum(r["calls"] for r in rows)
    return totals


def run(tmp, args):
    vault = tmp / "vault"
    digest = build(vault, args.bin / "kataan-cli")
    model = "scripted-v1"
    if args.model:
        tags = local(args.port, "tags")["models"]
        model = next(t["digest"] for t in tags if t["name"] == args.model)
    binary = args.bin / "kataan-mcp"
    binary_digest = hashlib.sha256(binary.read_bytes()).hexdigest()
    prompts = questions()
    jobs = [(case, variant) for case in prompts for variant in ("baseline", "guided")]
    random.Random(51).shuffle(jobs)
    print(
        compact(
            dict(
                revision=subprocess.check_output(
                    ["git", "rev-parse", "HEAD"], cwd=ROOT, text=True
                ).strip(),
                snapshot=digest,
                model=args.model or model,
                digest=model,
                binary_sha256=binary_digest,
                permissions="read-only",
                cache="fresh per question",
                order_seed=51,
            )
        ),
        flush=True,
    )
    results = {}
    for i, (case, variant) in enumerate(jobs):
        setup = time.monotonic()
        with Session(binary, vault, tmp / str(i)) as session:
            guided = variant == "guided"
            if i == 0:
                print(
                    compact(
                        dict(
                            catalogue_bytes=len(compact(session.catalogue).encode()),
                            offered_bytes=len(compact(offered(session.catalogue)).encode())
                            if args.model
                            else 0,
                            instruction_bytes=len(FORMAT.encode()) if args.model else 0,
                            guide_bytes=len(("\n" + GUIDE).encode()) if args.model else 0,
                        )
                    )
                )
            answer = (
                infer(session, prompts[case], guided, args.model, args.port)
                if args.model
                else replay(session.call, case, guided)
            )
            elapsed = time.monotonic() - session.start
            row = score(case, answer, session.trace)
            if not args.model and case == "P3":
                # Drop the actual observation while keeping the decision, the
                # edge to its source and the correct final answer intact.
                without_source = session.trace[:-1]
                if score(case, answer, without_source)["supported"]:
                    raise AssertionError("source ID alone proved the observation")
            row.update(
                case=case,
                variant=variant,
                answer=answer,
                bytes=session.size,
                calls=len(session.trace),
                feedback_turns=session.turns,
                elapsed_ms=round(elapsed * 1000, 3),
                setup_ms=round((session.start - setup) * 1000, 3),
                evidence_ms=round(1000 * session.times[row["first"] - 1], 3)
                if row["first"]
                else None,
            )
            results[case, variant] = row
            print(compact(row), flush=True)
    if snapshot(vault) != digest:
        raise AssertionError("vault changed during replay")
    for variant in ("baseline", "guided"):
        print(compact({variant: summary([results[k, variant] for k in prompts])}))
    changed, regressions = [], []
    for case in prompts:
        a, b = [results[case, v] for v in ("baseline", "guided")]
        if a["answer"] != b["answer"]:
            changed.append(case)
        if (
            (a["supported"] and not b["supported"])
            or (a["exact"] and not b["exact"])
            or (b["unsupported"] and not a["unsupported"])
        ):
            regressions.append(case)
    print(compact(dict(review=changed, regressions=regressions)))
    if not args.model and (changed or not all(r["supported"] for r in results.values())):
        raise AssertionError("deterministic retrieval failed")
    if regressions:
        raise SystemExit(1)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--bin", type=Path, default=ROOT / "target/debug")
    parser.add_argument("--model", help="Installed local Ollama tag. Never pulls a model.")
    parser.add_argument("--port", type=int, default=11434)
    controls()
    with tempfile.TemporaryDirectory() as path:
        run(Path(path), parser.parse_args())
