import assert from "node:assert/strict";
import { Client } from "@modelcontextprotocol/sdk/client/index.js";
import { StdioClientTransport } from "@modelcontextprotocol/sdk/client/stdio.js";
import { TOOLS } from "../../src/catalog/tools.ts";

const client = new Client({name:"integration-test",version:"1.0.0"});
try {
  await client.connect(new StdioClientTransport({
    command:process.execPath,
    args:["scripts/mcp.mjs"],
    env:Object.fromEntries(["TOOLS_CHROMIUM","TMPDIR"].filter(k=>process.env[k]).map(k=>[k,process.env[k]]))
  }));
  const {tools} = await client.listTools();
  assert.deepEqual(tools.map(t=>t.name),TOOLS.map(t=>t.id));
  const result = await client.callTool({name:"hash-file",arguments:{files:[{name:"abc.txt",type:"text/plain",base64:"YWJj"}]}});
  assert.ok(!result.isError,result.content[0].text);
  assert.match(result.content[0].text,/ba7816bf8f01cfea414140de5dae2223/i);
  console.log("MCP discovery and local SHA-256 passed");
} finally {
  await client.close();
}
