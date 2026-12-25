/** `pure-program check --tsc`, which asks the official TypeScript in the place of tsrs. */
import { expect, test } from "vitest";
import { createRepo, type Files } from "./repo.js";

const isChecker = process.env["CHECKER"] !== undefined;
const { check } = isChecker ? await import("../src/check.js") : { check: undefined };

const run = (root: string, ...args: string[]): { code: number; lines: string[] } => {
  const lines: string[] = [];
  const code = check!(args, root, (text) => lines.push(...text.split("\n")));
  return { code, lines: lines.map((line) => line.replaceAll(root, "").replace(/ \([\d.]+ s\)$/, "")) };
};

const files: Files = {
  "src/clock.ts": `export const now = () => Date.now();\n`,
  "src/main.ts": `import { now } from "./clock.js";\nexport const later: string = 1;\n/** @pure */\nexport const f = () => now();\nexport const a = JSON.parse("") as string;\n`,
};

test.runIf(isChecker)("finds the same as with tsrs", () => {
  const { root } = createRepo(files);
  const { code, lines } = run(root, "--tsc");
  expect(lines).toHaveLength(5);
  expect({ code, lines }).toEqual(run(root));
}, 60_000);
