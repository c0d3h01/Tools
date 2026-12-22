import { stat } from "node:fs/promises";

const LIMIT = 25 * 1024 * 1024;
for (const file of process.argv.slice(2)) {
  const { size } = await stat(file);
  console.log(`${file}: ${(size / 1024).toFixed(1)} KiB`);
  if (size > LIMIT) {
    console.error(`${file} is over Cloudflare's 25 MiB limit for one file.`);
    process.exit(1);
  }
}
