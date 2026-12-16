"""Exercise the same public lookup contract over real HTTP and stdio MCP."""

import argparse
from contextlib import contextmanager
import json
import os
from pathlib import Path
import shutil
import socket
import subprocess
import tempfile
import time
from urllib.error import HTTPError, URLError
from urllib.parse import urlencode
from urllib.request import ProxyHandler, Request, build_opener

ROOT = Path(__file__).resolve().parents[2]


def fixture(vault):
    shutil.copytree(ROOT / "examples/vault", vault)

    def write(id_, kind, body, extra="", **fields):
        base = vault / id_
        base.parent.mkdir(parents=True, exist_ok=True)
        base.with_suffix(".md").write_text(body + "\n")
        fields.update(type=kind, markdown=base.name + ".md")
        base.with_suffix(".toml").write_text(
            "".join(f"{k} = {json.dumps(v)}\n" for k, v in fields.items()) + extra
        )

    write(
        "notes/alpha-trial",
        "note",
        "# Pilot Results",
        aliases=["A Trial", "AT"],
        labels=["decision"],
    )
    write(
        "notes/beta-trial",
        "note",
        "orbit lunar",
        '[edges]\nderived_from = ["raw/pilot"]\n',
        labels=["decision"],
    )
    write("notes/gamma-trial", "note", "# Launch Plan", labels=["decision"])
    write("notes/delta-trial", "note", "No heading")
    write("notes/trial-folder/index", "note", "Folder", labels=["decision"])
    for side in ("east", "west"):
        write(f"notes/{side}", "note", side, aliases=["Shared Landmark"])

    with (vault / "kataan.toml").open("a") as f:
        f.write('\ncompany = "companies"\ncollection = "presentations"\n')
    for kind, folder, parent in [
        ("company", "companies", None),
        ("collection", "presentations", None),
        ("presentation", "presentations", None),
        ("deck", "companies/*/decks/*", "presentation"),
        ("pitch", "companies/*/pitches", "deck"),
    ]:
        write(
            "type/" + kind,
            "type-definition",
            kind,
            name=kind,
            folder=folder,
            **({"extends": parent} if parent else {}),
        )
    write("presentations/index", "collection", "Slides", '[type_folders]\npresentation = "."\n')
    write("presentations/update", "presentation", "Orbit", labels=["slides"])
    write("companies/index", "company", "Companies")
    write("companies/atlas/index", "company", "Company", labels=["slides"])  # distractor
    write("companies/atlas/decks/index", "company", "Slides")
    write("companies/atlas/decks/demo/index", "deck", "Orbit lunar", labels=["slides", "deck"])
    write("companies/atlas/pitches/index", "company", "Slides", '[type_folders]\npitch = "."\n')
    write("companies/atlas/pitches/demo", "pitch", "Orbit", labels=["slides", "pitch"])


def rebuild(vault, binaries):
    subprocess.run([binaries / "kataan-cli", "rebuild-indexes", vault], check=True)
    subprocess.run([binaries / "kataan-cli", "validate", vault], check=True)


@contextmanager
def running(vault, binaries, *, read_only=True):
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        bind = "127.0.0.1:" + str(sock.getsockname()[1])
    children = []
    local = build_opener(ProxyHandler({}))

    def launch(binary, *extra):
        proc = subprocess.Popen(
            [binaries / binary, "--vault", vault, *extra, *(["--read-only"] if read_only else [])],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            text=True,
            env=dict(os.environ, XDG_CACHE_HOME=str(vault.parent / binary)),
        )
        children.append(proc)
        return proc

    def http(route, method="GET", body=None, **args):
        params = {k: (str(v).lower() if isinstance(v, bool) else v) for k, v in args.items()}
        url = f"http://{bind}/api/{route}?" + urlencode(params)
        req = Request(
            url,
            method=method,
            headers={"Content-Type": "application/json"},
            data=json.dumps(body).encode() if body is not None else None,
        )
        with local.open(req, timeout=10) as response:
            return json.load(response)

    def rpc(method, **params):
        proc.stdin.write(json.dumps(dict(jsonrpc="2.0", id=1, method=method, params=params)) + "\n")
        proc.stdin.flush()
        return json.loads(proc.stdout.readline())["result"]

    def mcp(name, **args):
        result = rpc("tools/call", name=name, arguments=args)
        raw = result["content"][0]["text"]
        if result["isError"]:
            raise ValueError(raw)
        return json.loads(raw)

    try:
        server = launch("kataan-server", "--bind", bind)
        proc = launch("kataan-mcp")
        for _ in range(200):
            if server.poll() is not None:
                raise RuntimeError("test server exited")
            try:
                if http("health")["loaded"]:
                    break
            except URLError:
                time.sleep(0.05)
        else:
            raise TimeoutError("server not ready")
        assert server.poll() is None
        yield http, mcp, rpc("tools/list")["tools"]
    finally:
        for child in children:
            child.terminate()
            child.wait(timeout=10)


def names(http, mcp):
    expected = {
        "notes/alpha-trial": ("A Trial", "Pilot Results"),
        "notes/beta-trial": ("Beta Trial", "Beta Trial"),
        "notes/gamma-trial": ("Gamma Trial", "Launch Plan"),
        "notes/delta-trial": ("Delta Trial", "Delta Trial"),
        "notes/trial-folder": ("Trial Folder", "Trial Folder"),
    }
    for query in (http, mcp):
        docs = query("documents", path_prefix="notes")["documents"]
        titles = {r["id"]: r["title"] for r in docs}
        hits = query("search", q="trial")["results"]
        keywords = {r["id"]: r["title"] for r in hits}
        for id_, pair in expected.items():
            assert (titles[id_], keywords[id_]) == pair, (id_, titles[id_], keywords[id_])
        labels = {r["id"] for r in query("search", q="decision", facet="decision")["results"]}
        assert labels >= expected.keys() - {"notes/delta-trial"}
        # Titles are not identifiers. Neither path may collapse two equally named notes.
        shared = [r["id"] for r in docs if r["title"] == "Shared Landmark"]
        assert shared == ["notes/east", "notes/west"]
        matches = query("search", q="Shared Landmark")["results"]
        assert sorted((r["id"], r["title"]) for r in matches) == [
            (id_, "Shared Landmark") for id_ in shared
        ]
    for data in (http("graph/neighbors", id="raw/pilot"), mcp("neighbors", id="raw/pilot")):
        assert {r["id"]: r["title"] for r in data["in"]["derived"]} == {
            "notes/beta-trial": "Beta Trial",
            "projects/release-window": "Release window",
        }
    assert any(c["name"] == "Trial Folder" for c in http("folders/notes")["folders"])


def subtypes(http, mcp, tools):
    p = "presentations/update"
    d = "companies/atlas/decks/demo"
    k = "companies/atlas/pitches/demo"
    for op, filters, exact, inclusive in [
        ("documents", dict(type="presentation"), {p}, {p, d, k}),
        ("search", dict(type="presentation"), {p}, {p, d, k}),
        ("search", dict(type="presentation", q="orbit"), {p}, {p, d, k}),
        ("search", dict(type="presentation", q="lunar"), set(), {d}),
        ("search", dict(type="deck", q="orbit"), {d}, {d, k}),
        ("search", dict(type="pitch", q="orbit"), {k}, {k}),
        ("search", dict(type="presentation", kind="folder"), set(), {d}),
    ]:
        for selector in (None, True, False):
            args = filters.copy()
            if selector is not None:
                args["include_subtypes"] = selector
            include = selector if selector is not None else op == "documents"
            expected = inclusive if include else exact
            rows = "documents" if op == "documents" else "results"
            seen = []
            for offset in range(len(expected) + 1):
                page = dict(args, limit=1, offset=offset)
                full = http(op, **page)
                if op == "search":
                    assert full == mcp(op, compact=False, **page)
                    facets = {f["facet"]: f["count"] for f in full.pop("facets")}
                    assert full == http(op, compact=True, **page)
                    assert facets.get("slides", 0) == len(expected) and ("pitch" in facets) == (
                        k in expected
                    )
                else:
                    assert full["total"] == len(expected)
                assert full == mcp(op, **page)
                seen.extend(r["id"] for r in full[rows])
                assert len(full[rows]) == int(offset < len(expected))
            assert set(seen) == expected, (args, seen)
            assert seen == [r["id"] for r in http(op, **args)[rows]]
    # Known IDs keep request order. An existing row rejected by the type
    # filter is not a missing document, even on a one-result page.
    ids = [k, "notes/absent", "notes/beta-trial", p, d]
    for include, expected in [(True, [k, p, d]), (False, [p])]:
        for offset, id_ in enumerate(expected):
            args = dict(type="presentation", include_subtypes=include, limit=1, offset=offset)
            page = http("documents", ids=",".join(ids), **args)
            assert page == mcp("documents", ids=ids, **args)
            assert page["missing"] == ["notes/absent"] and page["total"] == len(expected)
            assert [r["id"] for r in page["documents"]] == [id_]
    for op in ("documents", "search"):
        schema = next(t["inputSchema"] for t in tools if t["name"] == op)
        assert schema["properties"]["include_subtypes"]["type"] == "boolean"
        for bad in [
            dict(type="unknown", include_subtypes=True),
            dict(include_subtypes=False),
            dict(type="deck", include_subtypes="maybe"),
            dict(type="", include_subtypes=True),
            dict(type="deck", include_subtypes=None),
        ]:
            for call in http, mcp:
                try:
                    call(op, **bad)
                except HTTPError as error:
                    assert error.code == 400, (bad, error)
                except ValueError:
                    assert call is mcp
                else:
                    raise AssertionError((op, bad))


def snapshot(vault):
    return {p: (p.stat().st_ino, p.read_bytes()) for p in vault.rglob("*") if p.is_file()}


def run(tmp, args):
    vault = tmp / "vault"
    fixture(vault)
    rebuild(vault, args.bin)
    if args.previous:
        with running(vault, args.previous) as (http, mcp, _):
            http("search/reindex", "POST")
            for call in http, mcp:
                assert call("search", q="beta")["results"][0]["title"] == "decision"
    before = snapshot(vault)
    with running(vault, args.bin) as (http, mcp, tools):
        if args.previous:
            assert http("search/status")["state"] == "unverified"
            assert http("search", q="beta")["results"][0]["title"] == "decision"
        http("search/reindex", "POST")
        names(http, mcp)
        subtypes(http, mcp, tools)
    with running(vault, args.bin) as (http, mcp, tools):
        names(http, mcp)  # Warm HTTP database, rebuilt MCP database.
        subtypes(http, mcp, tools)
    assert before == snapshot(vault)
    with running(vault, args.bin, read_only=False) as (http, mcp, _):
        mcp("update_document", id="notes/beta-trial", body="# Temporary Title")
        assert mcp("search", q="beta")["results"][0]["title"] == "Temporary Title"
        mcp("update_document", id="notes/beta-trial", body="No heading either.")
        assert mcp("search", q="beta")["results"][0]["title"] == "Beta Trial"
        http("documents/notes/beta-trial", "PATCH", {"body": "# Edited Title"})
        assert http("search", q="beta")["results"][0]["title"] == "Edited Title"

    # Moving the parent leaves placement untouched. Refresh the same cache.
    pitch = vault / "type/pitch.toml"
    pitch.write_text(pitch.read_text().replace('extends = "deck"', 'extends = "note"'))
    rebuild(vault, args.bin)
    with running(vault, args.bin) as (http, mcp, _):
        http("search/reindex", "POST")
        for call in http, mcp:
            for op, key in [("documents", "documents"), ("search", "results")]:
                result = call(op, type="presentation", include_subtypes=True)
                assert {r["id"] for r in result[key]} == {
                    "presentations/update",
                    "companies/atlas/decks/demo",
                }
    pitch.write_text(pitch.read_text().replace('extends = "note"', 'extends = "pitch"'))
    check = subprocess.run(
        [args.bin / "kataan-cli", "validate", vault, "--json"], capture_output=True
    )
    assert check.returncode and b"type-extends-cycle" in check.stdout


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Assertions required; do not run with -O")
    parser = argparse.ArgumentParser()
    parser.add_argument("--bin", type=Path, default=ROOT / "target/debug")
    parser.add_argument(
        "--previous", type=Path, help="Pre-change binary directory for upgrade test"
    )
    with tempfile.TemporaryDirectory() as path:
        run(Path(path), parser.parse_args())
