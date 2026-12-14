import { run } from "./local.mjs";
import { TOOLS } from "../src/catalog/tools.ts";

if (process.argv[2] === "--list") {
  console.log(JSON.stringify(TOOLS));
} else {
  try {
    let input = "";
    process.stdin.setEncoding("utf8");
    for await (const chunk of process.stdin) input += chunk;
    console.log(JSON.stringify(await run(process.argv[2], JSON.parse(input))));
  } catch (error) {
    console.error(error.message);
    process.exitCode = 1;
  }
}
