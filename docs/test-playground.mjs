// Runs the checker of the playground on its examples. It has to report the same as the command: see check-examples.mjs.
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { gunzipSync } from "node:zlib";
import { Checker } from "./.vitepress/playground/checker.ts";
import { EXAMPLES } from "./.vitepress/playground/examples.js";
import { framework } from "./.vitepress/playground/vue.ts";
import playground from "./playground.data.mjs";
import vue from "./playground-vue.data.mjs";

const module = await WebAssembly.compile(gunzipSync(readFileSync(join(import.meta.dirname, "public/checker.wasm.gz"))));
const checker = new Checker(module, playground.load().files);
checker.add(framework, vue.load());
let failed = 0;
for (const { name, files, reports } of EXAMPLES) {
  const problems = checker.check(files);
  if (problems.map(({ rule }) => rule).sort().join() === [...reports].sort().join()) continue;
  failed++;
  console.error(`"${name}": expected ${reports.join(", ") || "no errors"}, but got:`, problems);
}
if (failed > 0) process.exit(1);
console.log(`${EXAMPLES.length} examples, and each gives the errors that it should`);
