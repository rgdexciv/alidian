// Writes apps/web/public/third-party-notices.txt: the open-source software
// that ships inside Datum (the Rust crates compiled into the engine and the
// npm packages in the page), each with its licence and the notices its
// licence asks to be passed on. Datum's own code carries no licence; this
// file only passes on other people's.
//
//   bash scripts/win.sh cargo metadata --format-version 1 --filter-platform wasm32-unknown-unknown > .superpowers/cargo-metadata.json
//   node scripts/notices.mjs .superpowers/cargo-metadata.json

import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";

const root = join(dirname(new URL(import.meta.url).pathname.replace(/^\/([A-Za-z]:)/, "$1")), "..");
const metadata = JSON.parse(readFileSync(process.argv[2] ?? join(root, ".superpowers/cargo-metadata.json"), "utf8"));
const distro = process.env.DATUM_WSL_DISTRO ?? "kali-linux";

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

// Crates: those the engine is built from, not tests or build tools.
const byId = new Map(metadata.packages.map((p) => [p.id, p]));
const nodes = new Map(metadata.resolve.nodes.map((n) => [n.id, n]));
const own = new Set(metadata.workspace_members);
const wasm = metadata.workspace_members.find((id) => byId.get(id)?.name === "datum-wasm");
const shipped = new Set();
const walk = [wasm];
while (walk.length) {
  const id = walk.pop();
  for (const dep of nodes.get(id)?.deps ?? []) {
    if (!dep.dep_kinds.some((k) => k.kind === null) || shipped.has(dep.pkg)) continue;
    shipped.add(dep.pkg);
    walk.push(dep.pkg);
  }
}
const crates = [...shipped].filter((id) => !own.has(id)).map((id) => byId.get(id)).sort((a, b) => a.name.localeCompare(b.name));

// npm packages: everything installed for running the page, not for building or testing it.
const lock = JSON.parse(readFileSync(join(root, "apps/web/package-lock.json"), "utf8"));
const npm = Object.entries(lock.packages)
  .filter(([path, p]) => path.startsWith("node_modules/") && !p.dev && !p.devOptional && !p.optional)
  .map(([path, p]) => ({ name: path.replace(/^.*node_modules\//, ""), version: p.version, license: p.license ?? "see below", dir: join(root, "apps/web", path) }))
  .sort((a, b) => a.name.localeCompare(b.name));

let out = "Third-party software in Datum\n\nDatum is built with the open-source software listed below. Each keeps its own licence; the texts and notices those licences ask to be passed on follow each entry. Datum's own code is not covered by any of these licences.\n";
out += `\n== Rust crates compiled into the engine (${crates.length}) ==\n`;
for (const c of crates) {
  out += `\n${c.name} ${c.version} — ${c.license ?? "see below"}${c.repository ? ` — ${c.repository}` : ""}\n`;
  for (const t of texts(fromWsl(dirname(c.manifest_path)))) out += `${t}\n`;
}
out += `\n== npm packages in the page (${npm.length}) ==\n`;
for (const p of npm) {
  out += `\n${p.name} ${p.version} — ${p.license}\n`;
  for (const t of texts(p.dir)) out += `${t}\n`;
}
writeFileSync(join(root, "apps/web/public/third-party-notices.txt"), out);
console.log(`${crates.length} crates, ${npm.length} npm packages, ${Math.round(out.length / 1024)} KB`);
