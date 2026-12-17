// Checks datum-mcp with real clients.
//
//   node scripts/mcp-check.cjs inspect [datum-mcp]
//     The official MCP Inspector's command line, over stdio and over HTTP:
//     initialize, the tool list (14 tools), and a datum_status call. Each
//     run has a folder and ports of its own.
//
//   node scripts/mcp-check.cjs agents [datum-mcp]
//     The Datum page (localhost:5190) open in Edge with agents allowed and a
//     datum-mcp holding the port, then one real call from Claude Code
//     (claude -p) and one from Antigravity (agy -p): each must answer with
//     the tab's version.
//
// The program defaults to the Windows or Linux build in apps/web/public/downloads.

const { spawn, spawnSync } = require("node:child_process");
const { mkdtempSync, rmSync, writeFileSync } = require("node:fs");
const { tmpdir } = require("node:os");
const { join, resolve } = require("node:path");

const root = resolve(__dirname, "..");
const INSPECTOR = "@modelcontextprotocol/inspector@2.16.0";
const mode = process.argv[2];
const exe = process.argv[3] ?? join(root, "apps/web/public/downloads", process.platform === "win32" ? "datum-mcp-windows-x64.exe" : "datum-mcp-linux-x64");
const windows = process.platform === "win32";

let failed = 0;
function check(what, ok, detail = "") {
  console.log(`${ok ? "ok  " : "FAIL"} ${what}${ok ? "" : `: ${detail}`}`);
  if (!ok) failed++;
}

/** A folder of its own, with datum-mcp.json setting the ports. */
function home(port, httpPort) {
  const dir = mkdtempSync(join(tmpdir(), "datum-mcp-check-"));
  writeFileSync(join(dir, "datum-mcp.json"), JSON.stringify({ port, http_port: httpPort }));
  return dir;
}

/** The Inspector's command line; its JSON answer. */
function inspector(args, env = {}) {
  const run = spawnSync("npx", ["-y", INSPECTOR, "--cli", ...args], { encoding: "utf8", shell: windows, env: { ...process.env, ...env }, timeout: 180_000 });
  const out = run.stdout ?? "";
  const start = out.indexOf("{");
  try {
    return JSON.parse(out.slice(start));
  } catch {
    return { error: `${out}\n${run.stderr ?? ""}`.trim().slice(-800) };
  }
}

function toolsAndStatus(label, target, env) {
  const listed = inspector([...target, "--method", "tools/list"], env);
  const names = (listed.tools ?? []).map((t) => t.name);
  check(`${label}: 14 tools listed`, names.length === 14 && names.includes("datum_status"), JSON.stringify(listed).slice(0, 400));
  const status = inspector([...target, "--method", "tools/call", "--tool-name", "datum_status"], env);
  const text = (status.content ?? []).map((c) => c.text ?? "").join("");
  check(`${label}: datum_status answers`, /"connected"/.test(text), JSON.stringify(status).slice(0, 400));
}

/** Start datum-mcp with HTTP; resolves with its MCP address. */
function serveHttp(dir) {
  return new Promise((done, fail) => {
    const child = spawn(exe, ["--http"], { env: { ...process.env, DATUM_HOME: dir }, stdio: ["pipe", "ignore", "pipe"] });
    let said = "";
    const timer = setTimeout(() => fail(new Error(`datum-mcp --http did not start: ${said}`)), 20_000);
    child.stderr.on("data", (chunk) => {
      said += chunk;
      const found = said.match(/(http:\/\/127\.0\.0\.1:\d+\/mcp\/[A-Za-z0-9_-]+)/);
      if (found) {
        clearTimeout(timer);
        done({ child, url: found[1] });
      }
    });
  });
}

async function inspect() {
  const stdioHome = home(48330, 48331);
  toolsAndStatus("stdio", [exe], { DATUM_HOME: stdioHome });
  const httpHome = home(48332, 48333);
  const { child, url } = await serveHttp(httpHome);
  try {
    toolsAndStatus("HTTP", [url, "--transport", "http"], {});
  } finally {
    child.kill();
  }
  for (const dir of [stdioHome, httpHome]) rmSync(dir, { recursive: true, force: true });
}

/** One real agent's answer to a prompt, run in a folder of its own. */
function ask(program, args) {
  const cwd = mkdtempSync(join(tmpdir(), "datum-agent-"));
  const run = spawnSync(program, args, { encoding: "utf8", shell: windows, cwd, timeout: 300_000 });
  rmSync(cwd, { recursive: true, force: true });
  return `${run.stdout ?? ""}${run.stderr ? `\n${run.stderr}` : ""}`.trim();
}

async function agents() {
  const { chromium } = require(require.resolve("playwright-core", { paths: [join(root, "apps/web")] }));
  // A datum-mcp holds the port first, so the agents' own become its peers.
  const hub = spawn(exe, [], { stdio: ["pipe", "ignore", "ignore"] });
  const browser = await chromium.launch({ channel: "msedge", headless: true });
  try {
    const page = await browser.newPage();
    await page.goto("http://localhost:5190/");
    await page.waitForFunction(() => Boolean(window.__datum), null, { timeout: 60_000 });
    const version = await page.evaluate(() => document.querySelector('[data-testid="version"]')?.textContent?.replace("Datum ", "").trim());
    await page.getByRole("button", { name: "Let an AI agent work here" }).click();
    // Look only: a level only the connected tab can report.
    await page.evaluate(() => window.__datum.run("agents.level", JSON.stringify({ level: "look" })));
    await page.waitForFunction(() => JSON.parse(window.__datum.snapshot("agents")).connected?.length > 0, null, { timeout: 30_000 });
    const prompt = "Call the datum_status tool of the datum MCP server once, then reply with only the values of its version and level fields, separated by one space.";
    const claude = ask("claude", ["-p", JSON.stringify(prompt), "--allowedTools", "mcp__datum__datum_status"]);
    check(`Claude Code answers with the tab's version (${version}) and level (look)`, claude.includes(version) && /\blook\b/.test(claude), claude.slice(-600));
    const agy = ask("agy", ["-p", JSON.stringify(prompt), "--print-timeout", "240s"]);
    check(`Antigravity answers with the tab's version (${version}) and level (look)`, agy.includes(version) && /\blook\b/.test(agy), agy.slice(-600));
    console.log(`     Claude Code said: ${claude.split("\n").pop()}`);
    console.log(`     Antigravity said: ${agy.split("\n").pop()}`);
    await page.evaluate(() => window.__datum.run("agents.allow", JSON.stringify({ on: false })));
  } finally {
    await browser.close();
    hub.kill();
  }
}

(mode === "inspect" ? inspect() : mode === "agents" ? agents() : Promise.reject(new Error("node scripts/mcp-check.cjs inspect|agents [datum-mcp]")))
  .then(() => process.exit(failed ? 1 : 0))
  .catch((e) => {
    console.error(e.message);
    process.exit(2);
  });
