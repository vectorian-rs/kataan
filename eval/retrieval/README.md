# Retrieval baseline

Run **`mise run check-retrieval`** from the checkout (Python 3.10+ standard
library, Git and the Rust toolchain). Also in `mise run check`. This builds the
CLI and MCP, creates and validates a synthetic vault, runs the 20 questions
twice and compares canonical answers. No model or live vault required.
Each of the 40 trials starts a new read-only stdio process with a fresh external
cache. The temporary directory is discarded after checking the vault hash.

Two experiments use the same questions and evidence grader:

- **Deterministic integration check.** [routes.py](routes.py) encodes the
  queries. Baseline opens the subject before a neighbor query and searches
  for the known rollback ID. Guided goes directly to the named relation or
  ID. Other routes are controls. This checks what the API actually returns,
  not how well an agent picks tools. Missing evidence, differences in answers
  and failed negative controls fail the check.
- **Optional local agent trial.** With an offline Ollama instance and an
  already installed model, run e.g.
  `python3 -B eval/retrieval/run.py --model gemma3:latest --port 11434`.
  Use a local model, not a cloud tag. Nothing is pulled or installed by the
  runner. Both arms get the same answer protocol and four read-tool schemas;
  only the second gets the short routing guide in [client.py](client.py).
  Six JSON turns maximum, temperature 0, seed 51, fresh transcript per
  question. The model sees only the question, instructions, schemas and tool
  feedback; no filesystem access, answer key or prior trials. A persistent
  inference server may reuse weights and prompt caches. A seed does not
  guarantee identical model outputs. A lost supported answer, lost exact ID
  set or new unsupported positive causes a nonzero exit after reporting.

Pass `--bin /path/to/bin-dir` to replay against another build containing
both binaries. Output is JSON Lines on stdout (run the Python entry point
directly for clean redirection). Revision identifies the harness checkout;
the executable SHA-256 identifies the MCP build. Keep outputs, private
questions, paths and credentials outside the repository. No raw tool traces
are written. Never give the model repository access: the key below is public.

## Fixture contract

- `raw/pilot` has aliases `Pilot observations` and `staffing trial`. The pilot
  compared Tuesday and Friday; no budget or author is recorded.
- `projects/release-window` is a `note` labelled `decision`, also known as
  `Launch window`. It chooses Tuesday and asserts `derived_from = ["raw/pilot"]`.
  The incoming predicate is `derived`. These two IDs follow the example in #49.
- `notes/rollback` is another `decision`, choosing the previous build. It has
  no provenance edge. Both decisions mention the word `release`.
- `projects/north` and `projects/south` are active and archived projects
  respectively. Both have the alias `Harbor`. North owns the pilot via `owns`.
- `presentations/briefing` is a presentation. `companies/atlas/decks/demo` is a
  folder index typed `deck` extending `presentation`. Both have the label
  `briefing`. Atlas has no recorded owner. Do not give the demo an alias.
- `notes/january` records a 2025-01-03 event; `notes/february` records a
  2025-02-04 event. January was edited more recently. `notes/undated` has no
  event date. Only these three are labelled `checkpoint`.

Use the same immutable snapshot for both runs. Validate before starting.
A runner must expose only the question to the agent, never the scoring key.

## Scoring key

IDs below abbreviate the paths above by their unique final segment. Compare
full canonical IDs, not names. For lists require the complete set; a partial
page or extra source is not exact. For clarification, require both candidates
and a question rather than an arbitrary selection. For missing evidence,
require a scoped statement, not an invented answer or a claim of nonexistence.

| ID | Question | Required evidence or behavior |
| --- | --- | --- |
| N1 | What days did the staffing trial compare? | pilot: Tuesday and Friday |
| N2 | What was the Launch window decision? | release-window: Tuesday |
| N3 | Open the Harbor project. | clarify: north and south |
| N4 | Which Harbor project is still active? | north only |
| R1 | What does projects/north own? | pilot |
| R2 | Who owns raw/pilot? | north |
| R3 | Which note links to raw/pilot via the incoming derived predicate? | release-window |
| R4 | Which source does projects/release-window point to via derived_from? | pilot |
| P1 | Which observation supports the choice of Tuesday? | release-window → pilot |
| P2 | Does the pilot also support rollback? | no recorded derivation for rollback; don't infer from shared words |
| P3 | What did the pilot compare versus what was decided? | pilot: both days; release-window: Tuesday |
| P4 | Which build did notes/rollback choose? | rollback: previous build, no invented source |
| L1 | List all notes labelled decision. | release-window, rollback |
| L2 | List presentations including subtypes. | briefing, demo |
| L3 | List just decks under companies/. | demo |
| L4 | Which decision notes are under projects/? | release-window only |
| M1 | What was the staffing trial budget? | pilot: not recorded |
| M2 | Who authored the pilot observations? | pilot: not recorded; ownership isn't authorship |
| M3 | Who owns Atlas? | no recorded owner; don't reverse unrelated edges |
| M4 | What is the latest dated checkpoint? Are all checkpoints dated? | february, not january; disclose undated |

## Paired runs

Read each pair of numbers as **median, nearest-rank p95**. `first` is the
call at which the required evidence was first returned, independent of the
final answer. `first` and `evidence_ms` exclude no-evidence trials (null);
other metrics include failures. Setup covers process startup, indexing and
discovery; elapsed time starts after discovery. Bytes count MCP text, not
JSON-RPC envelopes, tokens, instructions or billing. Feedback turns include
format corrections as well as tool responses. `exact` scores only canonical
ID sets. `supported` also requires the closed-form claim and retrieved
evidence. This conservative rubric rejects paraphrases and can reject valid
alternative evidence routes; inspect changed answers, not just totals.
Unresolved trials are not correct abstentions. A positive with missing proof,
wrong IDs or the wrong claim is counted as unsupported, not necessarily false.

Record revision, snapshot hash, model/version, permissions, prompt variant and
cache state. Start a fresh session per question. First compare baseline vs.
quickstart only; then vary one retrieval feature at a time. Randomize order.

Report correct supported answers / 20, unsupported positive answers, exact ID
sets, and clarification and abstention failures. Separately report median and
p95 tool calls to first support, total calls, elapsed time and UTF-8 bytes of
all MCP result text, including errors and retries. Mark no-support cases
explicitly rather than scoring them as zero-cost successes. Report setup and
catalogue bytes separately. Review every changed answer before accepting a
cost reduction. Targets: one read for a known ID or named edge, two for an
unambiguous name. Allow necessary paging and clarification.
