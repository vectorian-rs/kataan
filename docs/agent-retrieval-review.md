# Kataan: how an agent gets to evidence

Review of `ce107d2`, 2026-12-15. For the actual onboarding instructions, use
[the first screen of the agent guide](kataan-agent-guide.md#start-here-answering-a-question-over-mcp).
This review is for maintainers, not part of an agent's startup context.

**Keep the files, local keyword index and explicitly authored graph.** Let the
question choose the first tool. Use recorded edges to skip a search when a
relationship is known. Consult the ontology when you need to know which
relationships are possible, not as a prerequisite for every question.

## What the current system can do

A person asks: “Which decision came out of this pilot?” Given the source ID
and the relationship name, a folder walk, keyword search and separate body
fetch are all avoidable. In the [example vault](../examples/vault):

```text
projects/release-window (note) ──derived_from──▶ raw/pilot (raw)
                               ◀──derived──────
```

Only the [note](../examples/vault/projects/release-window.toml) asserts the
edge. The [ontology](../examples/vault/ontology.toml) names its inverse. One
`documents` call from the pilot can follow that inverse, restrict the result
to notes and return the Markdown. The [MCP test](../crates/kataan-mcp/src/tools.rs)
checks the ID and decision, not just that the call succeeds. With only the
phrase “staffing trial”, search for that alias first. With an unfamiliar
relationship, inspect `neighbors` rather than guessing the inverse.

This works because the system already separates:

| Question | Mechanism | Rule of thumb |
| --- | --- | --- |
| Where do people maintain it? | Path and folder index | One canonical home. A move changes the ID. Don't duplicate a file to put it in two views. |
| What is it? | Sidecar `type` and `type/` definition | Give it a new type only when a query, field rule or edge needs the distinction. Use `extends` for genuine “is a” relationships. |
| What might someone call it? | Heading and `aliases` | Put a distinctive readable name first, then abbreviations and old names. Check collisions before assuming identity. |
| Which collection is it part of? | `labels`, `status`, path filters | Use a label for a cross-cutting category like `decision`. A label isn't a name, a person or a fact about ownership. |
| What fact connects two records? | Named edge | Record once, traverse either way. Prefer a specific predicate when it rules out plausible wrong answers. Keep `related_to` for discovery, not proof. |
| What supports the answer? | Source ID, Markdown, provenance, event date | Follow `derived_from` when appropriate. Cite the passage or authored fact. Distinguish the event date from the edit time. |

For folder placement, keep the starter one-root-per-type convention until it
gets in the way. Use a [local claim](../examples/vault/projects/index.toml)
for one subtree and a type's `folders` patterns for a repeated layout. Neither
requires relocating existing documents. An `extends` chain isn't a directory
tree. The [scope resolver](../crates/kataan-core/src/scope.rs) enforces placement;
[the graph](../crates/kataan-core/src/graph.rs) derives adjacency separately.

**Don't turn every role into a subtype.** A deck is a presentation. An
organization can be both a customer and a partner, and those roles can change.
Use a label if it is only a grouping, an edge if “whose customer?” matters,
or an engagement document if the relationship needs dates, terms or evidence.
Use `[nodes.*]` for fields that must validate, not to make a field searchable:
[search](../crates/kataan-search/src/lib.rs) does not index arbitrary custom
fields, and a `reference` field does not create an edge.

## What I measured

I built the CLI and MCP server from this checkout, validated an isolated copy
of a working vault (no diagnostics), then queried the server over stdio. These
are counts for one snapshot, not properties of the example or guarantees
about other vaults.

- **1,127 documents**, including 238 folder indexes; 19 types, 15 declared
  predicates. 646 IDs touch at least one of 926 exported links. Of those links,
  379 are `related_to`. A graph-only strategy misses isolated documents and a
  generic connection doesn't explain why two things are related.
- **34 vs 6 presentations.** `documents` includes 28 `deck` subtypes;
  `search` with the same type and no keywords returns only the six exact
  matches. All 28 decks are folder indexes under `companies/`. Restricting to
  `kind:"document"` or starting at `presentations/` would also miss them.
  The pilot described in the original [scope plan](kataan-type-scopes.md)
  is already in use.
- **Only 21 records had `occurred_at`.** A date filter excludes undated
  records. For “latest”, say which clock you used and whether coverage is
  sufficient. Backfill from evidence in the relevant collection, not file mtimes.
- **A tour can cost more than an answer.** In indented UTF-8 JSON, the root
  mappings were 490 bytes, the ontology 10,273 and the full graph 467,978
  (with the MCP node limit raised). A five-summary page of active projects
  took 1,469 bytes and reported the total, 45, without loading their bodies.
- **Five results did not mean five results' worth of context.** A `project`
  search with `limit:5` returned 35,602 bytes of MCP text including 564
  aggregate facets. Omitting only the top-level facet list and reserializing
  as indented UTF-8 JSON gave 2,675 bytes, keeping all hits and their individual
  facets. That's a response-size experiment, not a shipped mode or a token count.

### Known-item checks

For each record, take the indicated string as `q`, request five unfiltered
hits and check whether its canonical ID appears. Count per record, including
collisions. The last two rows compare **the same 131 records**.

| Query source | Target in first five |
| --- | ---: |
| First alias where present | 702 / 723 |
| `documents` summary title, all records | 941 / 1,127 |
| First label when no alias exists | 18 / 131 |
| Final ID segment instead of that label | 121 / 131 |

The [display-name fallback](../crates/kataan-core/src/document.rs) promotes a
category to a name when aliases are absent. A shared label is useful for
filtering but terrible for identifying a single item. This is a diagnostic of
how well the system's own names round-trip, **not** question-answer accuracy,
a reason to search for a known ID, or proof that adding aliases will help all
queries. Use `get_document` directly when the ID is known.

## What to do next, in order

1. **Onboard by task.** Keep repository development rules in `AGENTS.md`.
   In a vault's instructions keep local safety rules, unusual vocabulary and
   a pointer to the short routing guide. Put task-specific writing conventions
   with the task. Give a new agent the example exercise before access to real
   data. MCP exposes writes too: restrict tools in the client or use a sandbox
   for a read-only trial. A prompt is not access control.
2. **Measure real questions before adding tools.** Keep a private set of 20
   questions: four each on aliases/ambiguity, relationships, provenance,
   cross-folder lists, and missing or stale evidence. Record acceptable source
   IDs, expected claims and cases that require abstention. Compare fresh agent
   sessions with the same model, vault snapshot and permissions, with and
   without the short guide. Track correct cited answers first, then calls to
   first supporting evidence, bytes returned and false confident answers.
   Target one read for known IDs or relations, two for name → evidence, and
   allow clarification for ambiguous names. Do not penalize necessary paging.
3. **Try the smallest changes independently.** Test an opt-in compact search
   response without aggregate facets; preserve existing clients and ranking.
   Compare a readable ID fallback against the first label on ambiguous records.
   Decide whether exact subtype filtering should be explicit or shared with
   `documents`; test both endpoints on the deck case before changing semantics.
   A separate gap: file hits have paths but MCP has no file reader. Measure
   how often this blocks answers before exposing more file access.
4. **Invest in the failed cases.** If the same question repeatedly requires
   sifting through `related_to`, pilot one evidence-backed predicate on a copy.
   If agents find the right document but read too much, try heading-sized
   excerpts with source IDs. Only test hybrid lexical/vector retrieval if
   paraphrases still miss well-named sources. Don't add a graph database,
   auto-generated edges, or a new catch-all context tool on speculation.

## Outside evidence and its limits

- [W3C SKOS](https://www.w3.org/TR/skos-reference/) separates preferred and
  alternative labels from broader, narrower and associative relationships.
  Borrow that distinction, not a new serialization or inference engine.
- [Anthropic's tool design guidance](https://www.anthropic.com/engineering/writing-tools-for-agents)
  and [context engineering notes](https://www.anthropic.com/engineering/effective-context-engineering-for-ai-agents)
  recommend evaluating realistic workflows, returning useful identifiers and
  loading detail on demand. This motivates testing short routes, not giving
  every agent a copy of the model.
- [Evaluating AGENTS.md](https://arxiv.org/abs/2602.11988) found that extra
  repository context did not generally improve coding task success and raised
  cost. Coding tasks aren't vault queries; test the onboarding card locally.
- [Filesystem-Based Memory for LLM Agents](https://arxiv.org/abs/2607.26637)
  reports search cost benefits without consistent answer-quality gains from
  organization alone. That is why the proposed evaluation separates cost
  from correctness.
- [Evidence Units](https://arxiv.org/abs/2604.00500) studies structured
  documents, grouping visual elements with the text that explains them. If
  Kataan starts returning excerpts, test whether a decision stays together
  with its qualifications and source. That is a hypothesis for Markdown,
  not a demonstrated result here.
- [GraphRAG's original study](https://arxiv.org/abs/2404.16130) targets global
  questions such as corpus-wide themes. [A comparative evaluation](https://arxiv.org/abs/2502.11371)
  finds task-dependent trade-offs. Neither establishes that an LLM-extracted
  graph beats a known ID or an explicit one-hop link for a named source.
