# Kataan: the way forward

Make Kataan the easiest and safest way for agents to retrieve evidence and
update knowledge, whether they use MCP or REST. Keep Markdown and TOML as the
source of truth. Share query semantics, validation and permissions across the
two interfaces without requiring a running HTTP server for standalone MCP.

## 1. Review lookup quality independently

[PR #53](https://github.com/vectorian-rs/kataan/pull/53) is still a draft.
Its readable fallback titles made 121 of 131 label-only records discoverable
in the top five, up from 18. First-alias successes held at 702 of 723. Those
are self-lookups using each build's displayed names, **not** a fixed-query
ranking comparison. Explicit subtype filters returned matching sets over
both transports (34 inclusive and six exact in one hierarchy).

[PR #51](https://github.com/vectorian-rs/kataan/pull/51) was closed without
merging the experimental framework. Keep its [questions and evidence key](https://github.com/vectorian-rs/kataan/blob/52ff60c9b8dd638ad016f9006014e6248e93039d/eval/retrieval/README.md)
as research, not a mandatory inference job or a prerequisite for #53.

The scripted routes found enough evidence for all 20 questions on both builds.
But in the [local model trial](https://github.com/vectorian-rs/kataan/pull/51#issuecomment-7772695898),
the guided agent lost its only supported answer and made new unsupported
claims. In a [controlled replay](https://github.com/vectorian-rs/kataan/pull/53#issuecomment-7772701573),
changing advertised schemas changed a citation despite identical evidence.
The model non-regression criterion remains unmet.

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

[PR #57](https://github.com/vectorian-rs/kataan/pull/57) added compact search,
focused ontology views and graph counts to HTTP. Match filters and projections,
not defaults: MCP omits aggregate facets by default; HTTP includes them.
Test both against identical data and reject unsupported selectors.

Keep the remaining changes together in one independent PR, reviewable by commit:

- [Schema constraints](kataan-format.md#conditional-presence-and-unique-identifiers)
  cover conditional presence and exact-value uniqueness. Keep offline checks
  and pre-write validation aligned. Uniqueness is not a concurrent writer lock.
- [MCP operations](kataan-operations.md) expose effective permissions,
  validation, standalone file pages, search status and search-only reindex.
  Status must not silently repair a cache. Keep explicit source comparisons
  off the ordinary search path. Do not equate validation with repair.
- Speed up fresh loads first. Avoid keeping old records when a new load fails,
  files become unreadable, or edits preserve both length and modification time.

On an isolated 1,127-document copy, 25 warm calls per operation in persistent
read-only release MCP sessions gave these local medians:

| Operation | Baseline | Bounded parallel load and filtered walk |
| --- | ---: | ---: |
| Five projects | 112 ms | 50 ms |
| Neighbors | 110 ms | 48 ms |
| Individual document | 0.16 ms | 0.16 ms |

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
4. Check runtime capabilities, permissions and search freshness. Refresh the
   derived index after a file-policy or naming upgrade. A build alone does
   not update installed executables or running processes.
5. Repeat the benchmark and known-item lookups on an isolated copy of the real
   vault. Record the revision, snapshot, cache conditions and cohort sizes so
   future comparisons are reproducible.

See the [operations guide](kataan-operations.md) for build and runtime details.

## What to defer

Defer vector search, graph database migration, automatic ontology generation,
semantic reranking, new abstraction layers and mandatory MCP-only access.
Revisit these only when a repeatable failure shows what the existing system
cannot do and gives us a way to measure whether the proposed change helps.
