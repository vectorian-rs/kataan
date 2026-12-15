# Kataan

[![CI](https://github.com/vectorian-rs/kataan/actions/workflows/ci.yml/badge.svg)](https://github.com/vectorian-rs/kataan/actions/workflows/ci.yml)

Kataan is a local knowledge workspace for people and agents. Markdown holds
content, TOML holds metadata and relationships, and the files remain the
source of truth. Browse a vault in the web app, validate it with the CLI, or
query it over MCP. No database service or model provider is required.

## Try the example

From the repository root, with [mise](https://mise.jdx.dev/) installed:

```sh
mise install
mise run cli -- validate examples/vault
mise run server -- --vault examples/vault --bind 127.0.0.1:3019
```

Open [the app](http://127.0.0.1:3019) or [check the API](http://127.0.0.1:3019/api/health).
The server task builds the UI first. Edits write to disk; use a copy of
[the example](examples/vault) if you want to experiment.

## Connect an agent

Install just the stdio server with `cargo install --locked --path crates/kataan-mcp`.
Register it in your [MCP client](https://modelcontextprotocol.io/) with an
absolute vault path. No HTTP server is needed.

```json
{
  "mcpServers": {
    "kataan": {
      "command": "kataan-mcp",
      "args": ["--vault", "/absolute/path/to/vault"]
    }
  }
}
```

**The tools can write.** Restrict permissions in the client or start with a
disposable vault. Use the [agent quickstart](docs/kataan-agent-guide.md#start-here-answering-a-question-over-mcp)
to answer “Which note used the pilot, and what did it decide?” in one call.

## Develop or install

- **Hot reload:** with the example server above running, use
  `KATAAN_API_PROXY_TARGET=http://127.0.0.1:3019 mise run dev-web`.
  Check the logged API target before editing: it should be port **3019**.
  Astro uses port 3003 (`KATAAN_WEB_PORT`); the default API target is port 3001.
- **Standalone release:** `mise run build-app` builds `target/release/kataan-server`
  with the UI embedded. Debug builds read `apps/web/dist` from disk. For an
  API-only server, use `cargo run -p kataan-server --no-default-features -- --vault /path/to/vault`.
- **Install:** `mise run install-bins` installs the server, CLI and MCP binaries.
  Check `which -a kataan-server` before restarting an existing installation.
- **Contribute:** read [AGENTS.md](AGENTS.md) and run `mise run check`.

## Reference

[Vault format](docs/kataan-format.md) · [Type placement](docs/kataan-type-scopes.md) ·
[Operations](docs/kataan-operations.md) · [Graph and analytics](docs/kataan-analytics-guide.md) ·
[Search](docs/search.md)
