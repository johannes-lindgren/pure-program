#!/usr/bin/env node
const [command, ...others] = process.argv.slice(2);
// Has to be first: it decides which TypeScript the rest gets. These two only read the config here.
await (command === "check" || command === "generate" ? import("@pure-program/checker/start") : import("@pure-program/typescript/seven"));

// Without this, it would seem as if the project used no libraries.
if (process.versions.pnp !== undefined && (command === "check" || command === "generate")) {
  console.error(`Error: pure-program ${command} runs on TypeScript 7, which cannot find packages with Yarn Plug'n'Play yet. Use "nodeLinker: node-modules" in .yarnrc.yml for now.`);
  process.exitCode = 2;
} else if (command === "check") {
  const { check } = await import("../dist/check.js");
  process.exitCode = check(others, process.cwd());
} else {
  const main = command === "generate" ? (await import("../dist/generate.js")).generate : (await import("../dist/cli.js")).main;
  process.exitCode = main(process.argv.slice(2), process.cwd());
}
