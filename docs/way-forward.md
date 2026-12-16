# Kataan: the way forward

Make Kataan the easiest and safest way for agents to retrieve evidence and
update knowledge, whether they use MCP or REST. Keep Markdown and TOML as the
source of truth. Share query semantics, validation and permissions across the
two interfaces without requiring a running HTTP server for standalone MCP.

## 1. Check what agents can answer, not just what they can retrieve

[PR #53](https://github.com/vectorian-rs/kataan/pull/53) separates names from
labels and adds explicit subtype filters. The [lookup checks](../eval/retrieval/lookup.md)
exercise both HTTP and MCP, including ambiguous names, folder indexes outside
the usual directory, paging, facet counts and cache upgrades.

On one 1,127-document copy, the target appeared in the first five hits for
121 of 131 label-only records, up from 18. First-alias successes held at
702 of 723. No previously successful target was lost. These are self-lookups
using each build's displayed names, **not** a fixed-query ranking comparison.
In the presentation hierarchy, lists and search returned the same 34 IDs
with `include_subtypes=true` and the same six with `false`. Omission still
means inclusive lists and exact search.

[PR #51](https://github.com/vectorian-rs/kataan/pull/51) was closed without
merging the experimental framework. Keep its [questions and evidence key](https://github.com/vectorian-rs/kataan/blob/52ff60c9b8dd638ad016f9006014e6248e93039d/eval/retrieval/README.md)
as research, not a mandatory inference job or a prerequisite for #53.

**Open: independent answer quality.** In the [repeat after #58](https://github.com/vectorian-rs/kataan/pull/53#issuecomment-7789352212),
scripted routes retrieved enough evidence for 20/20 questions on both builds.
The guided local model again lost its only supported answer and gave three
new unsupported answers. On R3 it retrieved the right relation but added a
nonexistent prefix to the cited ID. An [earlier crossover](https://github.com/vectorian-rs/kataan/pull/53#issuecomment-7772701573)
changed the citation by changing only the advertised schemas. That makes
citation handling worth testing; it does not excuse the regression.

Repeat with a capable agent using native MCP calls. Compare the same snapshot,
permissions, cache conditions, questions and instructions in fresh sessions.
Keep the answer key out of the vault and prompts. Compare the following separately:

- Correct answers supported by returned evidence and complete canonical ID sets.
- Invented IDs, unsupported claims and incorrect handling of ambiguity or missing information.
- Tool calls, including errors and retries.
- Context consumed by tool discovery, instructions and results, reported separately.
- Time to first useful evidence and total elapsed time. Count unanswered cases explicitly.

Review every changed answer before merging #53. Investigate any lost supported
answer or new unsupported claim. Fewer calls or bytes do not offset a loss of
answer quality.

## 2. Keep the two interfaces aligned

[Compact MCP search](https://github.com/vectorian-rs/kataan/pull/55) and
[smaller schemas and responses](https://github.com/vectorian-rs/kataan/pull/56)
reduced discovery and result size. [PR #57](https://github.com/vectorian-rs/kataan/pull/57)
added compact search, focused ontology views and graph counts to HTTP. Match
filters and projections, not defaults: MCP omits aggregate facets by default;
HTTP includes them. Test both against identical data and reject unsupported
selectors.

[PR #58](https://github.com/vectorian-rs/kataan/pull/58) merged three changes:

- [Schema constraints](kataan-format.md#conditional-presence-and-unique-identifiers)
  cover conditional presence and exact-value uniqueness in validation and
  before writes. This closed #37 and #38. Uniqueness does not lock writers.
- [MCP operations](kataan-operations.md) expose effective permissions,
  validation, standalone file pages, search status and search-only reindex.
  Status observes the cache without repairing it. Only explicit MCP status
  checks compare indexed content with current sources, not ordinary searches.
- Large vaults load sidecars in bounded parallel batches without retaining
  old snapshots. The same standalone file rules govern MCP reads and indexing.

Two paired runs on an isolated 1,127-document copy gave these local medians
in milliseconds (25 warm calls per operation in persistent read-only release
MCP sessions; before → after #58):

| Operation | Run 1 | Run 2 |
| --- | ---: | ---: |
| Five projects | 112 → 50 | 176 → 77 |
| Neighbors | 110 → 48 | 171 → 75 |
| Individual document | 0.16 → 0.16 | 1.13 → 0.70 |
| Keyword search | 10.5 → 10.7 | 14.6 → 17.2 |

Structured reads took less than half the time in both runs. Keyword search
did not get faster. The file policy excluded one NUL-containing file; only
scores changed among the five hits compared.

The sub-10-ms target for structured queries is still open. Measure again
before retaining state. Test permission changes, concurrent readers and
writers, external changes and failed refreshes. Do not trade freshness for
a favorable median or require a running HTTP service for standalone MCP.

## 3. Find out why agents switch interfaces

Run short questions and extended, multi-step knowledge tasks under four
conditions:

| Experiment | Available interfaces |
| --- | --- |
| A | MCP only |
| B | REST only |
| C | MCP and REST |
| D | MCP, REST and explicitly authorized filesystem access |

Hold the tasks, model, starting snapshot and effective permissions constant.
Use disposable vault copies for write tasks. Record which operation preceded
each switch, what response or error the agent saw and whether the next
interface resolved the problem. Distinguish observed causes from hypotheses;
a switch alone does not establish a preference.

Compare evidence quality, calls, context and time using the benchmark metrics.
For writes, also check whether the agent respected revisions, handled conflicts
and left the vault valid. Keep private prompts, source material and traces out
of Git.

Use the findings to refine the [agent guide](kataan-agent-guide.md). Prefer
validated Kataan operations and canonical evidence over a blanket MCP-only
rule.

## 4. Deploy and establish a new baseline

Once the relevant PRs have merged and deployment is authorized:

1. Build the production web UI and release binaries, then install the CLI,
   MCP server and HTTP server.
2. Verify which executables the shell and configured clients actually resolve.
3. Restart the affected services and MCP clients.
4. Check runtime capabilities and permissions. After #58 expect 16 read-only
   tools or 21 writable tools. Check the actual schemas for #53's subtype
   option, not just the version string. Refresh HTTP search with
   `POST /api/search/reindex` after file-policy or title changes, then check
   freshness. Do not rebuild authored folder indexes for a search upgrade.
   A build alone does not update installed executables or running processes.
5. Repeat the benchmark and known-item lookups on an isolated copy of the real
   vault. Record the revision, snapshot, cache conditions and cohort sizes so
   future comparisons are reproducible.

See the [operations guide](kataan-operations.md) for build and runtime details.

## What to defer

Defer vector search, graph database migration, automatic ontology generation,
semantic reranking, new abstraction layers and mandatory MCP-only access.
Revisit these only when a repeatable failure shows what the existing system
cannot do and gives us a way to measure whether the proposed change helps.
