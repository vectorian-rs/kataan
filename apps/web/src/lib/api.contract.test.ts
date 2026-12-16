//! Does the server still send what this client expects?
//!
//! Validators are generated from Rust response types. Actual serialization,
//! URL construction and the chosen handler still have to agree with them.
//!
//! This runs the real client against a real server over a real vault, so a
//! shape that has drifted from its struct fails here, on the commit that
//! caused it, rather than in someone's browser. Exercise the exported client
//! functions where available. For agent-only views, compare HTTP directly
//! with the read-only MCP binary against the same vault.

import { afterAll, beforeAll, expect, test } from 'bun:test';
import { existsSync, mkdtempSync, mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';

const repoRoot = resolve(import.meta.dir, '../../../..');

/// Debug first: `mise run check` runs `cargo test` before this, which builds
/// the debug binaries.
function binary(name: string) {
  for (const profile of ['debug', 'release']) {
    const path = join(repoRoot, 'target', profile, name);
    if (existsSync(path)) return path;
  }
  throw new Error(
    `${name} is not built. This test drives the real server, so build it first:\n` +
      `  cargo build --workspace --bins`,
  );
}

async function run(command: string[]) {
  const process = Bun.spawn({ cmd: command, stdout: 'pipe', stderr: 'pipe' });
  const code = await process.exited;
  if (code !== 0) {
    throw new Error(
      `${command.join(' ')} exited ${code}: ${await new Response(process.stderr).text()}`,
    );
  }
}

/// A port the OS says is free. Racy in principle; the window is microseconds
/// and the alternative is a hardcoded port that collides with a real server —
/// this repo has one running on 3001.
function freePort() {
  const probe = Bun.serve({ port: 0, fetch: () => new Response('') });
  const { port } = probe;
  probe.stop(true);
  return port;
}

let temp: string;
let vault: string;
let base: string;
let server: ReturnType<typeof Bun.spawn>;
let api: typeof import('./api');

// The default five-second hook can expire during CLI initialization alone
// under build load. Allow setup plus the server's own bounded health wait.
const startupTimeout = 20_000;
beforeAll(async () => {
  temp = mkdtempSync(join(tmpdir(), 'kataan-contract-'));
  vault = join(temp, 'vault');
  mkdirSync(vault);
  await run([binary('kataan-cli'), 'init', vault, '--name', 'Contract']);

  // Two linked documents and a plain file exercise graph filters and file access.
  writeFileSync(join(vault, 'notes/sample.md'), '# Sample\n\nBody text.\n');
  writeFileSync(join(vault, 'notes/sample.toml'), 'type = "note"\nmarkdown = "sample.md"\n');
  writeFileSync(join(vault, 'notes/source.md'), '# Source\n');
  writeFileSync(
    join(vault, 'notes/source.toml'),
    'type = "note"\nmarkdown = "source.md"\n[edges]\nrelated_to = ["notes/sample"]\n',
  );
  mkdirSync(join(vault, 'code'), { recursive: true });
  // A recognised language: `/api/file/highlight` refuses a file it has no
  // lexer for, so a `.txt` would test the error path rather than the shape.
  writeFileSync(join(vault, 'code/hello.rs'), 'fn main() {\n    println!("hi");\n}\n');
  await run([binary('kataan-cli'), 'rebuild-indexes', vault]);

  const port = freePort();
  base = `http://127.0.0.1:${port}`;
  server = Bun.spawn({
    cmd: [binary('kataan-server'), '--vault', vault, '--bind', `127.0.0.1:${port}`],
    env: { ...process.env, XDG_CACHE_HOME: join(temp, 'http') },
    stdout: 'pipe',
    stderr: 'pipe',
  });

  const deadline = Date.now() + startupTimeout;
  for (;;) {
    try {
      if ((await fetch(`${base}/api/health`)).ok) break;
    } catch {
      // not listening yet
    }
    if (Date.now() > deadline) throw new Error('server never became reachable');
    await Bun.sleep(150);
  }

  // Set before the import: `API_BASE` is read once, when the module loads.
  process.env.PUBLIC_KATAAN_API_BASE = base;
  api = await import('./api');
}, startupTimeout + 10_000);

afterAll(async () => {
  server?.kill();
  await server?.exited;
  if (temp) rmSync(temp, { recursive: true, force: true });
});

// Every call below validates its response against the shape the app uses. A
// mismatch throws with the field that disagreed, so "it resolved" is the
// assertion — the extra checks are there to prove the call reached real data
// rather than an empty success.

test('health reports vault access separately from liveness', async () => {
  const health = await api.getHealth();
  expect(health.loaded).toBe(true);
  expect(health.read_only).toBe(false);
});

test('vault index', async () => {
  const index = await api.getVault();
  expect(index.name).toBe('Contract');
  expect(Object.keys(index.type_folders).length).toBeGreaterThan(0);
});

test('folder list', async () => {
  const { folders } = await api.getFolders();
  expect(folders.map((folder) => folder.folder)).toContain('notes');
});

test('folder detail', async () => {
  const folder = await api.getFolder('notes');
  expect(folder.id).toBe('notes');
  expect(folder.documents.map((document) => document.id)).toContain('notes/sample');
});

test('document', async () => {
  const document = await api.getDocument('notes/sample');
  expect(document.id).toBe('notes/sample');
  expect(document.html).toContain('<h1');
  expect(document.metadata.type).toBe('note');
});

test('document with a theme, since the query string is part of the call', async () => {
  const document = await api.getDocument('notes/sample', 'light');
  expect(document.markdown).toContain('Body text.');
});

test('resolve a path to an id', async () => {
  const resolved = await api.resolvePath('notes/sample.md');
  expect(resolved.id).toBe('notes/sample');
  expect(resolved.is_folder_index).toBe(false);
});

test('ontology', async () => {
  const ontology = await api.getOntology();
  expect(ontology.types.length).toBeGreaterThan(0);
  expect(ontology.edges.length).toBeGreaterThan(0);
});

test('file, and the same file highlighted', async () => {
  const file = await api.getFile('code/hello.rs');
  expect(file.kind).toBe('text');
  expect(file.content).toContain('println!');

  const highlighted = await api.getHighlightedFile('code/hello.rs', 'light');
  expect(highlighted.language).toBe('rust');
  expect(highlighted.html).toContain('<span');
});

test('schema for a kataan kind and for a vault type', async () => {
  const document = await api.getSchema('document');
  expect(document.kind).toBe('document');
  expect(document.constraints.allowed_status.length).toBeGreaterThan(0);

  // A vault type takes the other branch, the one that can carry `node_schema`.
  expect((await api.getSchema('note')).kind).toBe('note');
});

test('validate and rebuild', async () => {
  expect((await api.validateVault()).ok).toBe(true);
  expect((await api.rebuildIndexes()).ok).toBe(true);
});

test('search: reindex, status, query', async () => {
  const reindexed = await api.reindexSearch();
  expect(reindexed.ok).toBe(true);

  const status = await api.getSearchStatus();
  expect(status.exists).toBe(true);
  expect(status.state).toBe('indexed');
  expect(status.last_indexed_at).toBeTruthy();
  expect(status.item_count).toBeGreaterThan(0);

  const results = await api.searchVault({ q: 'sample', limit: 10 });
  expect(results.mode).toBe('keyword');
  expect(results.results.map((result) => result.id)).toContain('notes/sample');
});

type Comparison = { args: object; response: unknown };

// One stdio session per test: each new process rebuilds the search cache.
function expectMcp(name: string, checks: Comparison[]) {
  const requests = checks.map(({ args }, id) =>
    JSON.stringify({ jsonrpc: '2.0', id, method: 'tools/call', params: { name, arguments: args } }),
  );
  const child = Bun.spawnSync({
    cmd: [binary('kataan-mcp'), '--vault', vault, '--read-only'],
    env: { ...process.env, XDG_CACHE_HOME: join(temp, 'mcp') },
    stdin: Buffer.from(requests.join('\n') + '\n'),
    timeout: 5000,
  });
  if (!child.success) throw new Error(child.stderr.toString());
  const replies = child.stdout.toString().trim().split('\n');
  expect(replies).toHaveLength(checks.length);
  for (const [index, reply] of replies.entries()) {
    const { id, result } = JSON.parse(reply);
    expect(id).toBe(index);
    expect(result.isError).toBe(false);
    expect(JSON.parse(result.content[0].text)).toEqual(checks[index].response);
  }
}

async function http(route: string, args: object = {}) {
  const query = new URLSearchParams();
  for (const [key, value] of Object.entries(args)) query.set(key, String(value));
  const response = await fetch(`${base}/api/${route}?${query}`);
  expect(response.status).toBe(200);
  return response.json();
}

test('HTTP search defaults to aggregates; MCP defaults to the same page without them', async () => {
  await api.reindexSearch();
  const checks: Comparison[] = [];
  for (const args of [
    { q: 'sample', limit: 1 },
    { type: 'note', limit: 1, offset: 1 },
    { q: 'absent' },
  ]) {
    const full = await http('search', args);
    checks.push({ args: { ...args, compact: false }, response: full });
    expect(await http('search', { ...args, compact: false })).toEqual(full);
    const { facets, ...hits } = full;
    expect(Array.isArray(facets)).toBe(true);
    const page = await http('search', { ...args, compact: true });
    api.searchPage(page, 'compact search');
    expect(page).toEqual(hits);
    expect(page.results.length).toBe(args.q === 'absent' ? 0 : 1);
    checks.push({ args, response: page });
  }
  expectMcp('search', checks);
});

test('HTTP and MCP agree on the whole ontology, vocabulary and individual rules', async () => {
  const checks: Comparison[] = [];
  for (const [args, validate] of [
    [{}, api.ontologyResponse],
    [{ summary: true }, api.ontologySummary],
    [{ predicate: 'derived_from' }, api.ontologyEdge],
    [{ relationships_for: 'project' }, api.relationshipRules],
  ] as const) {
    const response = await http('ontology', args);
    validate(response, 'ontology');
    checks.push({ args, response });
  }
  expectMcp('ontology', checks);
});

test('HTTP and MCP count the same filtered nodes and authored links', async () => {
  const checks: Comparison[] = [];
  for (const [args, links] of [
    [{}, 1],
    [{ types: ['note', 'project'], predicates: ['related_to'] }, 1],
    [{ predicates: ['derived_from'] }, 0],
    [{ types: ['project'] }, 0],
  ] as const) {
    const graph = await http('graph/subgraph', args);
    checks.push({ args, response: graph });
    const counts = await http('graph/subgraph', { ...args, summary: true });
    api.graphSummary(counts, 'graph summary');
    expect(counts.link_count).toBe(links);
    expect(counts).toEqual({ node_count: graph.nodes.length, link_count: graph.links.length });
    checks.push({ args: { ...args, summary: true }, response: counts });
  }
  expectMcp('subgraph', checks);
});

test('a write, and the read that follows it', async () => {
  const before = await api.getDocument('notes/sample');
  const written = await api.updateDocument(
    'notes/sample',
    { body: '# Sample\n\nRewritten.\n', labels: ['contract'] },
    typeof before.metadata.updated_at === 'string' ? before.metadata.updated_at : '',
    before.revision,
  );
  expect(written.ok).toBe(true);

  const after = await api.getDocument('notes/sample');
  expect(after.revision).not.toBe(before.revision);
  expect(after.markdown).toContain('Rewritten.');
  expect(after.metadata.labels).toEqual(['contract']);
});
