// Local links and configuration only. No network, server or vault writes.
import assert from "node:assert/strict";
import { existsSync, readFileSync, readdirSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { spawnSync } from "node:child_process";

// Check active guides, not archived prompts or Markdown examples in code.
const prose = (file) =>
  readFileSync(file, "utf8").replace(/```[\s\S]*?```|`[^`]*`/g, "");
for (const file of [
  "README.md",
  "AGENTS.md",
  ...readdirSync("docs")
    .filter((name) => name.endsWith(".md"))
    .map((name) => "docs/" + name),
]) {
  for (const [, link] of prose(file).matchAll(/\]\(([^)\s]+)\)/g)) {
    if (/^[a-z]+:/i.test(link)) continue;
    const [path, anchor] = link.split("#");
    const target = path ? resolve(dirname(file), path) : file;
    assert(existsSync(target), file + ": broken link " + link);
    if (anchor) {
      const headings = [...prose(target).matchAll(/^#+ (.+)$/gm)].map(
        ([, title]) =>
          title
            .toLowerCase()
            .replace(/[^\w -]/g, "")
            .replaceAll(" ", "-"),
      );
      assert(headings.includes(anchor), file + ": broken anchor " + link);
    }
  }
}

// Set the overrides *before* mise loads the project, like the README does.
// A hardcoded [env] used to silently send this command to port 3001.
const env = {
  ...process.env,
  KATAAN_API_PROXY_TARGET: "http://127.0.0.1:3019",
  KATAAN_WEB_PORT: "3903",
};
const result = spawnSync(
  "mise",
  [
    "exec",
    "--",
    "bun",
    "-e",
    `const config = (await import('./apps/web/astro.config.mjs')).default;
   console.log(JSON.stringify([config.vite.server.proxy['/api'], config.server.port]));`,
  ],
  { env, encoding: "utf8" },
);
assert.equal(result.status, 0, result.stderr);
assert.deepEqual(JSON.parse(result.stdout), [
  env.KATAAN_API_PROXY_TARGET,
  Number(env.KATAAN_WEB_PORT),
]);
