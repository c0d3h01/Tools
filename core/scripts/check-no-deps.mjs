// Fails when any crate's Cargo.toml depends on something outside this
// workspace: every dependency must be a `path` to crates/.
import { readFile, readdir } from "node:fs/promises";

let bad = 0;
for (const dir of await readdir("crates")) {
  const toml = await readFile(`crates/${dir}/Cargo.toml`, "utf8").catch(() => null);
  if (toml === null) continue;
  let section = "";
  for (const raw of toml.split("\n")) {
    const line = raw.trim();
    if (line.startsWith("[")) section = line;
    else if (/dependencies\]$/.test(section) && line && !line.startsWith("#")) {
      if (!/\bpath\s*=\s*"\.\.\//.test(line)) {
        console.error(`crates/${dir}/Cargo.toml: ${line} is not a crate in this workspace`);
        bad++;
      }
    }
  }
}
if (bad) process.exit(1);
console.log("Only workspace crates are used.");
