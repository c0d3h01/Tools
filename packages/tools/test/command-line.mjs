/* The `tools` command and its MCP server, from an installed copy: node command-line.mjs <folder it is installed in> */
import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { copyFile, mkdir, mkdtemp, readFile, readdir, realpath, symlink, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { Client } from "@modelcontextprotocol/client";
import { StdioClientTransport } from "@modelcontextprotocol/client/stdio";

const bin = join(process.argv[2], "node_modules", ".bin", "tools");
const data = (f) => join(dirname(fileURLToPath(import.meta.url)), "..", "..", "..", "testdata", f);
const folder = await realpath(await mkdtemp(join(tmpdir(), "tools-cli-")));
await copyFile(data("sample.pdf"), join(folder, "report.pdf"));
await copyFile(data("form.pdf"), join(folder, "form.pdf"));

const tools = (...args) =>
  new Promise((done) => execFile(bin, args, { cwd: folder }, (error, stdout, stderr) => done({ code: error ? error.code : 0, stdout, stderr })));
let failed = 0;
async function check(name, run) {
  try {
    await run();
    console.log(`✓ ${name}`);
  } catch (e) {
    failed++;
    console.log(`✗ ${name}: ${e.message.slice(0, 500)}`);
  }
}

await check("lists 50 tools", async () => assert.equal(JSON.parse((await tools("list", "--json")).stdout).length, 50));
await check("finds a tool", async () => assert.match((await tools("find", "smaller", "pdf")).stdout, /^ {2}compress /));
await check("explains a tool", async () => assert.match((await tools("rotate", "--help")).stdout, /\| `angle` \|/));
await check("saves to a file", async () => {
  const r = await tools("rotate", "report.pdf", "--angle", "90", "-o", "turned.pdf");
  assert.equal(r.stdout.trim(), join(folder, "turned.pdf"), r.stderr);
});
await check("doesn't replace a file unless told to", async () => {
  assert.equal((await tools("rotate", "report.pdf", "-o", "turned.pdf")).code, 2);
  assert.equal((await tools("rotate", "report.pdf", "-o", "turned.pdf", "--force")).code, 0);
});
await check("numbers a name that is taken", async () => {
  await tools("pdf-to-text", "report.pdf", "-o", "text");
  await tools("pdf-to-text", "report.pdf", "-o", "text");
  assert.deepEqual((await readdir(join(folder, "text"))).sort(), ["report-2.txt", "report.txt"]);
});
await check("reads switches, lists and JSON", async () => {
  await writeFile(join(folder, "secret.json"), '{"userPassword":"s3cret"}');
  assert.equal((await tools("merge", "report.pdf", "form.pdf", "--no-add-bookmarks", "-o", "merged.pdf")).code, 0);
  assert.equal((await tools("protect", "report.pdf", "--options", "secret.json", "--permissions", "printing,copying", "-o", "locked.pdf")).code, 0);
  const r = await tools("redact", "report.pdf", "--areas", '[{"page":1,"x":0,"y":0,"width":1,"height":0.2}]', "--json");
  assert.ok(JSON.parse(r.stdout).files.length, r.stderr);
});
await check("saves one ZIP", async () => {
  assert.equal((await tools("split", "report.pdf", "--mode", "each", "-o", "pages.zip")).code, 0);
  assert.equal((await readFile(join(folder, "pages.zip"))).subarray(0, 2).toString(), "PK");
  assert.equal((await tools("split", "report.pdf", "--mode", "each", "-o", "pages.pdf")).code, 2);
});
await check("reports errors in words and codes", async () => {
  const locked = await tools("pdf-to-text", "locked.pdf", "--json");
  assert.equal(locked.code, 1);
  assert.equal(JSON.parse(locked.stdout).error.code, "password_required");
  assert.match((await tools("rotat", "report.pdf")).stderr, /Did you mean rotate/);
});

/* MCP, with the official client. */
const text = (r) => r.content.map((c) => c.text).join("\n");
async function session(args, run) {
  const client = new Client({ name: "test", version: "1.0.0" });
  await client.connect(new StdioClientTransport({ command: bin, args: ["mcp", ...args], cwd: folder, stderr: "inherit" }));
  try {
    await run(client);
  } finally {
    await client.close();
  }
}
const call = (client, name, args) => client.callTool({ name, arguments: args });
await mkdir(join(folder, "work"));
await copyFile(join(folder, "report.pdf"), join(folder, "work", "report.pdf"));
await symlink(join(folder, "report.pdf"), join(folder, "work", "link.pdf"));

await check("MCP: find, describe and run", () =>
  session(["--root", "work"], async (client) => {
    assert.deepEqual((await client.listTools()).tools.map((t) => t.name), ["find_tool", "describe_tool", "run_tool"]);
    assert.match(text(await call(client, "find_tool", { task: "read a pdf as markdown" })), /pdf-to-markdown/);
    assert.match(text(await call(client, "describe_tool", { tool: "rotate" })), /angle/);
    const made = await call(client, "run_tool", { tool: "pdf-to-markdown", files: ["report.pdf"] });
    assert.ok(!made.isError, text(made));
    assert.match(text(made), /Quarterly Field Report/);
    assert.ok((await readdir(join(folder, "work"))).includes("report.md"));
    const wrong = await call(client, "run_tool", { tool: "rotate", files: ["report.pdf"], options: { degrees: 90 } });
    assert.ok(wrong.isError && /angle/.test(text(wrong)));
  }),
);
await check("MCP: stays in its folders", () =>
  session(["--root", "work"], async (client) => {
    for (const files of [["../report.pdf"], [join(folder, "report.pdf")], ["link.pdf"]]) {
      const r = await call(client, "run_tool", { tool: "rotate", files });
      assert.ok(r.isError && /outside the folders/.test(text(r)), `${files}: ${text(r)}`);
    }
    for (const outputFolder of ["..", "new/../../elsewhere", tmpdir()]) {
      const r = await call(client, "run_tool", { tool: "rotate", files: ["report.pdf"], outputFolder });
      assert.ok(r.isError && /outside the folders/.test(text(r)), `${outputFolder}: ${text(r)}`);
    }
    const asset = await call(client, "run_tool", { tool: "watermark", files: ["report.pdf"], options: { kind: "image", image: "../logo.png" } });
    assert.ok(asset.isError && /outside the folders/.test(text(asset)), text(asset));
  }),
);
await check("MCP: offers chosen tools directly", () =>
  session(["--tools", "merge,qr-code"], async (client) => {
    const { tools: offered } = await client.listTools();
    assert.deepEqual(offered.map((t) => t.name), ["merge", "qr_code"]);
    const r = await call(client, "qr_code", { options: { text: "hello" }, outputFolder: "codes" });
    assert.ok(!r.isError, text(r));
    assert.equal((await readdir(join(folder, "codes"))).length, 2);
  }),
);
await check("MCP: speaks plain JSON-RPC to an older client", async () => {
  const lines = [
    { jsonrpc: "2.0", id: 1, method: "initialize", params: { protocolVersion: "2025-06-18", capabilities: {}, clientInfo: { name: "old", version: "1" } } },
    { jsonrpc: "2.0", method: "notifications/initialized" },
    { jsonrpc: "2.0", id: 2, method: "tools/list" },
  ];
  const child = execFile(bin, ["mcp"], { cwd: folder });
  let output = "";
  const answered = new Promise((done, fail) => {
    child.stdout.on("data", (d) => (output += d).includes('"id":2') && done());
    setTimeout(() => fail(new Error(`no answer: ${output}`)), 10_000).unref();
  });
  child.stdin.write(lines.map((l) => `${JSON.stringify(l)}\n`).join(""));
  await answered;
  child.stdin.end();
  assert.match(output, /run_tool/);
});
console.log(failed ? `\n${failed} failed` : "\nall passed");
process.exitCode = failed ? 1 : 0;
