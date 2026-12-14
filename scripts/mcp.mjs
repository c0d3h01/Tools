import { Server } from "@modelcontextprotocol/sdk/server/index.js";
import { StdioServerTransport } from "@modelcontextprotocol/sdk/server/stdio.js";
import { CallToolRequestSchema, ListToolsRequestSchema } from "@modelcontextprotocol/sdk/types.js";
import { TOOLS } from "../src/catalog/tools.ts";
import { run } from "./local.mjs";

const file = {type:"object",required:["name","base64"], properties:{
  name:{type:"string"}, type:{type:"string"}, base64:{type:"string",contentEncoding:"base64"}
}};
function schema(tool) {
  const properties = {};
  for (const f of tool.fields) {
    if (f.type === "asset") continue;
    const type = f.type === "checks" ? "array" : typeof f.default === "boolean" ? "boolean" : typeof f.default === "number" ? "number" : "string";
    properties[f.key] = {type,description:f.help || f.label,default:f.default,minimum:f.min,maximum:f.max,
      ...(f.options ? type==="array" ? {items:{enum:f.options.map(o=>o.value)}} : {enum:f.options.map(o=>o.value)} : {})};
  }
  if(tool.special==="chat") properties.question={type:"string"};
  if(tool.special==="fill-form") properties.values={type:"object"};
  return {type:"object", properties:{
    files:{type:"array",items:file,description:tool.accept,minItems:tool.allowNoInput?0:tool.minFiles,maxItems:tool.maxFiles},
    options:{type:"object",properties},assets:{type:"object",additionalProperties:file}
  },required:tool.allowNoInput?[]:["files"]};
}
const server = new Server({ name:"tools-local", version:"1.0.0" },{capabilities:{tools:{}}});
server.setRequestHandler(ListToolsRequestSchema,async()=>({tools:TOOLS.map(t=>({
  name:t.id,title:t.name,description:t.description,inputSchema:schema(t)
}))}));
server.setRequestHandler(CallToolRequestSchema,async({params},{signal})=>{
  try {
    const result = await run(params.name,params.arguments ?? {},signal);
    return {content:[{type:"text",text:JSON.stringify(result)}]};
  } catch(error) {
    return {isError:true,content:[{type:"text",text:error.message}]};
  }
});
await server.connect(new StdioServerTransport());
