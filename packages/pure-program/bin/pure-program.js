#!/usr/bin/env node
// Has to be first: it decides which TypeScript the rest gets.
await import("@pure-program/typescript/seven");
const [command, ...others] = process.argv.slice(2);

// Without this, it would seem as if the project used no libraries.
if (process.versions.pnp !== undefined && (command === "check" || command === "generate")) {
  console.error(`Error: pure-program ${command} runs on TypeScript 7, which cannot find packages with Yarn Plug'n'Play yet. Use "nodeLinker: node-modules" in .yarnrc.yml for now.`);
  process.exitCode = 2;
} else if (command === "check") {
  const { check } = await import("../dist/check.js");
  process.exitCode = await check(others, process.cwd());
} else {
  const { main } = await import("../dist/cli.js");
  process.exitCode = main(process.argv.slice(2), process.cwd());
}
