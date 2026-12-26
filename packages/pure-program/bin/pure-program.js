#!/usr/bin/env node
const [command, ...others] = process.argv.slice(2);
/** Whether the program in Rust does the work. */
const isNative = ["check", "generate", "validate"].includes(command);
// Has to be first: it decides which TypeScript the rest gets. These only read the config here.
await (isNative ? import("@pure-program/checker/start") : import("@pure-program/typescript/seven"));

// Without this, it would seem as if the project used no libraries.
if (process.versions.pnp !== undefined && isNative) {
  console.error(`Error: pure-program ${command} runs on TypeScript 7, which cannot find packages with Yarn Plug'n'Play yet. Use "nodeLinker: node-modules" in .yarnrc.yml for now.`);
  process.exitCode = 2;
} else if (command === "check") {
  const { check } = await import("../dist/check.js");
  process.exitCode = check(others, process.cwd());
} else {
  const load = {
    generate: async () => (await import("../dist/generate.js")).generate,
    validate: async () => (await import("../dist/validate.js")).validate,
  };
  const main = await (load[command]?.() ?? import("../dist/cli.js").then(({ main }) => main));
  process.exitCode = main(process.argv.slice(2), process.cwd());
}
