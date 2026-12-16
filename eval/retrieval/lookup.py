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
from urllib.request import Request, urlopen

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


def rebuild(vault, binaries):
    subprocess.run([binaries / "kataan-cli", "rebuild-indexes", vault], check=True)
    subprocess.run([binaries / "kataan-cli", "validate", vault], check=True)


@contextmanager
def running(vault, binaries, *, read_only=True):
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        bind = "127.0.0.1:" + str(sock.getsockname()[1])
    children = []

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
        with urlopen(req, timeout=10) as response:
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
    for data in (http("graph/neighbors", id="raw/pilot"), mcp("neighbors", id="raw/pilot")):
        assert {r["id"]: r["title"] for r in data["in"]["derived"]}[
            "notes/beta-trial"
        ] == "Beta Trial"
    assert any(c["name"] == "Trial Folder" for c in http("folders/notes")["folders"])


def run(tmp, args):
    vault = tmp / "vault"
    fixture(vault)
    rebuild(vault, args.bin)
    if args.previous:
        with running(vault, args.previous) as (http, mcp, _):
            http("search/reindex", "POST")
            for call in http, mcp:
                assert call("search", q="beta")["results"][0]["title"] == "decision"
    before = {p: p.read_bytes() for p in vault.rglob("*") if p.is_file()}
    with running(vault, args.bin) as (http, mcp, tools):
        http("search/reindex", "POST")
        names(http, mcp)
    with running(vault, args.bin) as (http, mcp, tools):
        names(http, mcp)  # Warm HTTP database, rebuilt MCP database.
    assert before == {p: p.read_bytes() for p in vault.rglob("*") if p.is_file()}
    with running(vault, args.bin, read_only=False) as (http, mcp, _):
        mcp("update_document", id="notes/beta-trial", body="No heading either.")
        assert mcp("search", q="beta")["results"][0]["title"] == "Beta Trial"
        http("documents/notes/beta-trial", "PATCH", {"body": "# Edited Title"})
        assert http("search", q="beta")["results"][0]["title"] == "Edited Title"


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
