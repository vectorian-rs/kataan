"""One read-only MCP session. Optional inference uses only local Ollama HTTP."""

import http.client
import json
import os
import subprocess
import time


def compact(value):
    return json.dumps(value, separators=(",", ":"), ensure_ascii=False)


class Session:
    def __init__(self, binary, vault, cache):
        self.trace, self.times, self.size, self.turns = [], [], 0, 0
        self.process = subprocess.Popen(
            [binary, "--vault", vault, "--read-only"],
            text=True,
            encoding="utf8",
            env=dict(os.environ, XDG_CACHE_HOME=str(cache)),
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
        )

    def rpc(self, method, **params):
        self.process.stdin.write(
            compact(dict(jsonrpc="2.0", id=1, method=method, params=params)) + "\n"
        )
        self.process.stdin.flush()
        return json.loads(self.process.stdout.readline())["result"]

    def __enter__(self):
        try:
            self.rpc("initialize", protocolVersion="2025-03-26")
            self.catalogue = self.rpc("tools/list")
            self.start = time.monotonic()
            return self
        except BaseException:
            self.close()
            raise

    def close(self):
        self.process.stdin.close()
        self.process.stdout.close()
        self.process.wait(timeout=10)

    def __exit__(self, *_):
        self.close()

    def call(self, tool, /, **args):
        result = self.rpc("tools/call", name=tool, arguments=args)
        raw = result["content"][0]["text"]
        self.size += len(raw.encode())
        data = {"error": raw} if result["isError"] else json.loads(raw)
        self.trace.append((tool, args, data))
        self.times.append(time.monotonic() - self.start)
        return data


def local(port, route, payload=None):
    # No forwarding through HTTP_PROXY, redirects or user-provided hosts.
    conn = http.client.HTTPConnection("127.0.0.1", port, timeout=120)
    try:
        body = compact(payload).encode() if payload is not None else None
        conn.request(
            "POST" if body else "GET", "/api/" + route, body, {"Content-Type": "application/json"}
        )
        response = conn.getresponse()
        if response.status != 200:
            raise RuntimeError(f"Ollama {route}: {response.status}")
        return json.load(response)
    finally:
        conn.close()


FORMAT = """Answer one vault question. Use only the supplied read tools and their returned evidence.
Output exactly one JSON object per turn: {"tool":"name","arguments":{...}} or a final
{"claim":"...","ids":["canonical/id"]}. No prose. Cite the complete set of answer IDs,
not the query subject for relationship lookups. For lists/relationships use claim "matches".
For ambiguous projects use "which project?" with all candidates. For missing information use
"not recorded" with the record checked. For provenance use the predicate and both IDs;
for missing derivation cite only the decision. For facts use just the literal value(s), joining
two days with " and " and separate answers with "; ". For checkpoints give latest ISO date;
complete or incomplete, citing all checkpoints checked. Don't guess."""
GUIDE = """Known ID: get_document. Name: search with a short phrase then open the ID.
Named edge: neighbors; check incoming inverse vs authored outgoing predicate. Use documents
for labels, paths, subtypes (included by default), or status. Use include=full for event dates.
Use canonical IDs even for folders. Ownership isn't authorship; shared words aren't provenance."""


def offered(catalogue):
    return [
        t
        for t in catalogue["tools"]
        if t["name"] in ("get_document", "search", "neighbors", "documents")
    ]


def infer(session, question, guided, model, port):
    tools = offered(session.catalogue)
    system = FORMAT + ("\n" + GUIDE if guided else "") + "\n" + compact(tools)
    messages = [dict(role="system", content=system), dict(role="user", content=question)]
    # A new transcript for each question. No files, previous answers, case ids,
    # expected ids, grading feedback, shell or general-purpose request tool.
    for _ in range(6):
        response = local(
            port,
            "chat",
            dict(
                model=model,
                messages=messages,
                stream=False,
                format="json",
                options=dict(temperature=0, seed=51, num_predict=140, num_ctx=8192),
            ),
        )
        raw = response["message"]["content"]
        messages.append(dict(role="assistant", content=raw))
        try:
            value = json.loads(raw)
        except json.JSONDecodeError:
            value = None
        if isinstance(value, dict) and set(value) == {"claim", "ids"}:
            if (
                isinstance(value["claim"], str)
                and isinstance(value["ids"], list)
                and all(isinstance(i, str) for i in value["ids"])
            ):
                return value
        result = {"error": "Use the specified tool call or final JSON format."}
        if (
            isinstance(value, dict)
            and set(value) == {"tool", "arguments"}
            and isinstance(value["tool"], str)
            and isinstance(value["arguments"], dict)
        ):
            if value["tool"] in [t["name"] for t in tools]:
                result = session.call(value["tool"], **value["arguments"])
            else:
                result = {"error": "Unknown tool. Choose one from the supplied catalogue."}
        messages.append(dict(role="user", content=compact(result)))
        session.turns += 1
    return {"claim": "unresolved", "ids": []}
