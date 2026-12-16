# Working on Kataan

These are repository rules. To **use a vault** instead, start with the
[agent quickstart](docs/kataan-agent-guide.md#start-here-answering-a-question-over-mcp).

## Protect live data

- Never mutate the live vault at `~/code/home/knowledgebase/snuffbox`. Use
  `examples/vault` for read-only examples or `rsync -a --exclude node_modules`
  to a temporary copy for writes and realistic measurements. Read-only
  validation and queries are safe. The live vault changes while you work.
- A long-lived server owns port 3001. Bind probes explicitly, e.g.
  `--bind 127.0.0.1:3019`. Check `pgrep -fl kataan-server` and stop **only**
  the probe PID. Never kill servers by executable name.

## Find the right layer

| Concern | Location |
| --- | --- |
| File format, validation, graph, queries, mutations | `crates/kataan-core` |
| Derived SQLite index and keyword search | `crates/kataan-search` |
| HTTP, MCP (stdio), CLI | `crates/kataan-{server,mcp,cli}` |
| Astro UI and client contracts | `apps/web` |

Verify the premise of an issue against current code. Report stale assumptions
on the issue. Share rules: when only validation learned to recurse into tables,
the loader missed nested references and every target looked absent.

## Before committing

1. Run **`mise run check`**. It must pass. It builds the UI before Rust,
   tests both server configurations and checks formatting, Clippy, web types
   and tests. Run `mise run check-release` for embedded UI changes.
   `mise run check-docs` runs just the onboarding, link and dev-target checks.
2. Keep source files **under 800 lines**, including tests. Split by concern;
   check test names, attributes, doc comments and executed counts after a split.
3. For fixes, prove the regression test fails without the fix. Assert on the
   mechanism: a clean diff hid rewrites (check inodes); a rejected edge once
   failed on an unknown predicate, not the type under test. For refactors,
   compare observable behavior before and after.
4. Before optimizing, measure a representative workload and a control on a
   real-scale copy. Rebuild took 9.3s vs validation's 0.20s on the same
   files: investigate writes before caching hashes.
5. Explain the problem, trade-offs, measurements and deliberate omissions in
   the commit message. Don't just restate the diff.

## Contracts and UI

- Response validators come from `crates/kataan-server/src/shapes.rs`. Register
  new response roots in `roots()`; regenerate with
  `KATAAN_UPDATE_SHAPES=1 cargo test -p kataan-server shapes`. Review the diff
  in `apps/web/src/lib/api-shapes.generated.ts`. Don't hand-edit or format it.
- Bun tests cover DOM-free logic and real API contracts, not browser behavior.
  Exercise DOM, routing and clicks in a real browser against a vault copy.
  Check observable state and reload. Declare values used during dashboard
  boot above the boot block; bundled declarations can initially be undefined.

## File invariants

- A folder index is a document of its type. Count it and preserve its fields
  and edges. Use `edit::set_keys`, `set_derived` or `apply_table`; reserializing
  a projected struct or value tree loses keys, formatting or comments.
- Preserved mtimes do not prove content equality. Atomic rename replaces the
  inode; preserve destination permissions, account for umask, and don't assume
  ownership can be restored. Avoid `Path::join("")` when building IDs.
- After installing, verify resolution with `which -a`. Never copy over an
  existing Mach-O binary, running or not. macOS can kill the result (invalid
  signature, exit 137). Use `cargo install` or remove the old binary first.
