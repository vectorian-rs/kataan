# Lookup compatibility cases

Run `mise run check-lookup` (Python 3.10+). The same regression suite runs in
`mise run check`. It uses ephemeral loopback ports, temporary vault and cache
directories, and real MCP and HTTP binaries. To exercise a cache upgrade as
well, run `python3 -B eval/retrieval/lookup.py --previous /path/to/old/bin-dir`
after building. No migration of vault files is required. Refresh search after
upgrading: old cached titles remain until reindexed. Title-sorted results and
keyword scores can move when indexed titles change; IDs do not.

## Names and evidence

Use a temporary vault containing these independent notes. Keep the fixture
free of headings unless the heading is part of the test.

| ID | Aliases | Labels | First heading | Summary title | Keyword hit title |
| --- | --- | --- | --- | --- | --- |
| notes/alpha-trial | A Trial, AT | decision | Pilot Results | A Trial | Pilot Results |
| notes/beta-trial | none | decision | none | Beta Trial | Beta Trial |
| notes/gamma-trial | none | decision | Launch Plan | Gamma Trial | Launch Plan |
| notes/delta-trial | none | none | none | Delta Trial | Delta Trial |

A label remains searchable and filterable. It does not become an entity's
name. Summaries must not read Markdown just to find a heading. Retain the
existing heading-first keyword result when the index already has that data.
Use the same metadata fallback in both paths and on related nodes. Preserve
canonical IDs and collision visibility: both `notes/east` and `notes/west`
must appear as “Shared Landmark” in summaries and search. Check incoming
`derived` neighbors by canonical ID, not just by title.

Test a label-only folder index as well: its fallback comes from the folder's
last ID segment, never the word “index”. Compare a fresh index with one made
by the pre-change binary; upgrade derived titles on refresh without writing
new labels, aliases or IDs into the vault. Compare file bytes and inodes
across read-only sessions to catch rewrites. Include the incremental write path.

## Exact and inclusive types

Create a presentation P, a deck D extending presentation, a pitch K extending
deck, and an unrelated note N. D is a folder index outside presentations/.
All contain the word “orbit”; only D and N contain “lunar”.

| Operation | Exact result | Include subtypes |
| --- | --- | --- |
| List presentation | P | P, D, K |
| Search presentation for orbit | P | P, D, K |
| Search presentation for lunar | empty | D |
| Search deck for orbit | D | D, K |
| Search pitch for orbit | K | K |
| Search presentation, folders only | empty | D |

HTTP and MCP option: **include_subtypes** (boolean). With no option preserve
existing defaults: structured document lists include subtypes and keyword
search is exact. Require a type when a flag is supplied. Validate the same
way on HTTP and MCP; reject malformed booleans. Do not silently broaden
queries against an unknown type. Use the existing registry for transitive
membership, never a path prefix or inferred containment.

Compare sets, not ranking, across surfaces. Apply membership before counting,
sorting and paging; the union of pages of size one must equal the unpaged set
with no duplicate IDs. Aggregate facets must reflect the filtered set even
when only one hit is returned. Compact lookup must return the same hits.
For explicit ID batches, preserve request order and report absent IDs as
missing, not existing documents excluded by the type filter.
Recheck after an inheritance edit, refresh and restart. Keep cyclic registries
invalid. Keep both controls independently reviewable; measure name changes
without changing type filters, then switch only the type option.
