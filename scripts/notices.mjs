// Writes apps/web/public/third-party-notices.txt: the open-source software
// that ships inside Alidian (the Rust crates compiled into the engine and the
// npm packages in the page), each with its licence and the notices its
// licence asks to be passed on. Alidian's own code carries no licence; this
// file only passes on other people's.
//
//   bash scripts/win.sh cargo metadata --format-version 1 --filter-platform wasm32-unknown-unknown > .superpowers/cargo-metadata.json
//   bash scripts/win.sh cargo metadata --format-version 1 --filter-platform x86_64-pc-windows-gnu > .superpowers/cargo-metadata-windows.json
//   bash scripts/win.sh cargo metadata --format-version 1 --filter-platform x86_64-unknown-linux-gnu > .superpowers/cargo-metadata-linux.json
//   node scripts/notices.mjs .superpowers/cargo-metadata.json .superpowers/cargo-metadata-windows.json .superpowers/cargo-metadata-linux.json
//
// The last two are for alidian-mcp, the program agents start: its crates are
// those of its Windows and its Linux build together.

import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";

const root = join(dirname(new URL(import.meta.url).pathname.replace(/^\/([A-Za-z]:)/, "$1")), "..");
const metadata = JSON.parse(readFileSync(process.argv[2] ?? join(root, ".superpowers/cargo-metadata.json"), "utf8"));
const distro = process.env.ALIDIAN_WSL_DISTRO ?? "kali-linux";

/** A Linux path from WSL, as Windows reaches it. */
const fromWsl = (p) => (p.startsWith("/") ? `\\\\wsl.localhost\\${distro}${p.replaceAll("/", "\\")}` : p);

/** The licence and notice files beside a package. */
function texts(dir) {
  if (!existsSync(dir)) return [];
  return readdirSync(dir)
    .filter((name) => /^(licen[cs]e|copying|notice)/i.test(name))
    .sort()
    .map((name) => `--- ${name} ---\n${readFileSync(join(dir, name), "utf8").trim()}`);
}

/** The crates a workspace member is built from (not tests or build tools), by name and version. */
function shippedBy(meta, member) {
  const byId = new Map(meta.packages.map((p) => [p.id, p]));
  const nodes = new Map(meta.resolve.nodes.map((n) => [n.id, n]));
  const own = new Set(meta.workspace_members);
  const start = meta.workspace_members.find((id) => byId.get(id)?.name === member);
  if (!start) throw new Error(`${member} is not in the workspace.`);
  const shipped = new Set();
  const walk = [start];
  while (walk.length) {
    const id = walk.pop();
    for (const dep of nodes.get(id)?.deps ?? []) {
      if (!dep.dep_kinds.some((k) => k.kind === null) || shipped.has(dep.pkg)) continue;
      shipped.add(dep.pkg);
      walk.push(dep.pkg);
    }
  }
  return [...shipped].filter((id) => !own.has(id)).map((id) => byId.get(id));
}

/** Packages by name and version, once each, by name. */
const unique = (list) => [...new Map(list.map((c) => [`${c.name} ${c.version}`, c])).values()].sort((a, b) => a.name.localeCompare(b.name));

const crates = unique(shippedBy(metadata, "alidian-wasm"));
const programs = process.argv.slice(3).map((file) => JSON.parse(readFileSync(file, "utf8")));
const mcpCrates = unique(programs.flatMap((meta) => shippedBy(meta, "alidian-mcp")));

// npm packages: everything installed for running the page, not for building or testing it.
const lock = JSON.parse(readFileSync(join(root, "apps/web/package-lock.json"), "utf8"));
const npm = Object.entries(lock.packages)
  .filter(([path, p]) => path.startsWith("node_modules/") && !p.dev && !p.devOptional && !p.optional)
  .map(([path, p]) => ({ name: path.replace(/^.*node_modules\//, ""), version: p.version, license: p.license ?? "see below", dir: join(root, "apps/web", path) }))
  .sort((a, b) => a.name.localeCompare(b.name));

let out = "Third-party software in Alidian\n\nAlidian is built with the open-source software listed below. Each keeps its own licence; the texts and notices those licences ask to be passed on follow each entry. Alidian's own code is not covered by any of these licences.\n";
out += `\n== Rust crates compiled into the engine (${crates.length}) ==\n`;
for (const c of crates) {
  out += `\n${c.name} ${c.version} — ${c.license ?? "see below"}${c.repository ? ` — ${c.repository}` : ""}\n`;
  for (const t of texts(fromWsl(dirname(c.manifest_path)))) out += `${t}\n`;
}
if (programs.length) {
  out += `\n== Rust crates compiled into alidian-mcp, the program agents start (${mcpCrates.length}) ==\n`;
  for (const c of mcpCrates) {
    out += `\n${c.name} ${c.version} — ${c.license ?? "see below"}${c.repository ? ` — ${c.repository}` : ""}\n`;
    for (const t of texts(fromWsl(dirname(c.manifest_path)))) out += `${t}\n`;
  }
}
out += `\n== npm packages in the page (${npm.length}) ==\n`;
for (const p of npm) {
  out += `\n${p.name} ${p.version} — ${p.license}\n`;
  for (const t of texts(p.dir)) out += `${t}\n`;
}
writeFileSync(join(root, "apps/web/public/third-party-notices.txt"), out);
console.log(`${crates.length} engine crates, ${mcpCrates.length} alidian-mcp crates, ${npm.length} npm packages, ${Math.round(out.length / 1024)} KB`);
