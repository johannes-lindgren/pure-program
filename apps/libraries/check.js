/**
 * Checks what each library in this package does when it is imported, without
 * settings: `pnpm check`, or `pnpm check rxjs dayjs` for some of them.
 * `results.json` has what is expected. `more.js` does the same for libraries that
 * are not installed with this repository.
 */
// As the command does. This has to be the first import.
import "@pure-program/typescript/seven";
import { readFileSync } from "node:fs";
import { availableParallelism } from "node:os";
import { fileURLToPath } from "node:url";
import { isMainThread, parentPort, Worker, workerData } from "node:worker_threads";
import { isAction } from "@pure-program/analysis";

const TIME_LIMIT = 300_000;

export const readResults = () => JSON.parse(readFileSync(new URL("results.json", import.meta.url), "utf8"));

/** The effects of importing each of these from a file, by name. */
export const check = async (names, onResult = () => {}, from = fileURLToPath(import.meta.url)) => {
  const waiting = [...names];
  const found = {};
  const run = () =>
    new Promise((resolve, reject) => {
      const worker = new Worker(new URL(import.meta.url), { workerData: from });
      const next = () => {
        const name = waiting.shift();
        if (name === undefined) worker.terminate().then(resolve, reject);
        else worker.postMessage(name);
      };
      worker.on("message", ({ name, effects }) => {
        found[name] = effects;
        onResult(name, effects);
        next();
      });
      worker.on("error", reject);
      next();
    });
  await Promise.all(Array.from({ length: Math.min(availableParallelism(), names.length) }, run));
  return found;
};

/** An error, or reading something that can change, does not matter for an import. */
export const isPure = (effects) => !effects.some(isAction);

if (!isMainThread) {
  const { describeImport, findLibrary, libraryOptions } = await import("@pure-program/analysis");
  parentPort.on("message", (name) => {
    const file = findLibrary(name, workerData, libraryOptions());
    parentPort.postMessage({ name, effects: [...describeImport(file.resolvedFileName, TIME_LIMIT).effects] });
  });
} else if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const { pure, sideEffect, notProven } = readResults();
  const names = process.argv.slice(2);
  const found = await check(names.length > 0 ? names : [...pure, ...Object.keys(sideEffect), ...Object.keys(notProven)], (name, effects) => {
    const reason = sideEffect[name] ?? notProven[name];
    console.log(`${isPure(effects) ? "pure    " : "not pure"} ${name}${reason && !isPure(effects) ? `: ${reason}` : ""}`);
  });
  const all = Object.values(found);
  console.log(`\n${all.filter(isPure).length} of ${all.length} pass`);
}
