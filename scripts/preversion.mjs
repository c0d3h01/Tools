/*
 * Runs before `npm version <patch|minor|major>` (see package.json). A
 * release is cut only from an up-to-date master, so the tag always points at
 * a commit that is already on GitHub's master. npm itself refuses to run with
 * uncommitted changes.
 */
import { execFileSync } from "node:child_process";

const git = (...args) => execFileSync("git", args, { encoding: "utf8" }).trim();
const fail = (message) => {
  console.error(`\nRelease stopped: ${message}\n`);
  process.exit(1);
};

const branch = git("rev-parse", "--abbrev-ref", "HEAD");
if (branch !== "master") fail(`releases are cut from master, and this is ${branch}. Run: git switch master`);

git("fetch", "--quiet", "--tags", "origin", "master");
const [behind, ahead] = git("rev-list", "--left-right", "--count", "origin/master...HEAD").split(/\s+/).map(Number);
if (behind) fail(`master is ${behind} commit(s) behind origin/master. Run: git pull --ff-only`);
if (ahead) fail(`master has ${ahead} commit(s) that aren't on origin/master. Push or drop them first.`);
