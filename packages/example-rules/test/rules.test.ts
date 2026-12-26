import { RuleTester } from "@typescript-eslint/rule-tester";
import { browser } from "@pure-program/presets";
import { afterAll, describe, it } from "vitest";
import plugin from "../src/index.js";

RuleTester.afterAll = afterAll;
RuleTester.describe = describe;
RuleTester.it = it;

const tester = new RuleTester({
  languageOptions: {
    parserOptions: { project: "./tsconfig.cases.json", tsconfigRootDir: import.meta.dirname },
  },
  settings: { "pure-program": { effects: { platform: browser } } },
});

tester.run("pure-array-callbacks", plugin.rules["pure-array-callbacks"], {
  valid: [
    `[1].map((n) => n + 1);`,
    `[1].forEach((n) => console.log(n));`,
  ],
  invalid: [
    { code: `declare const unseen: (n: number) => number; [1].map(unseen);`, errors: [{ messageId: "unknown" }] },
    { code: `[1].map((n) => console.log(n));`, errors: [{ messageId: "impure" }] },
    { code: `const log = (n: number) => { console.log(n); return true; }; [1].filter(log);`, errors: [{ messageId: "impure" }] },
  ],
});

tester.run("pure-by-name", plugin.rules["pure-by-name"], {
  valid: [
    `function formatPrice(n: number) { return n.toFixed(2); }`,
    `function print() { console.log(1); }`,
    { code: `const formatPrice = () => console.log(1);`, options: [{ pattern: "^get" }] },
  ],
  invalid: [
    { code: `function formatPrice() { console.log(1); }`, errors: [{ messageId: "notPure" }] },
    { code: `const calculate = () => Math.random();`, errors: [{ messageId: "notPure" }] },
    { code: `const getOne = () => Math.random();`, options: [{ pattern: "^get" }], errors: [{ messageId: "notPure" }] },
  ],
});

const run = `const run = (f: () => number) => f();`;
tester.run("no-unused-pure-call", plugin.rules["no-unused-pure-call"], {
  valid: [
    `const n = Math.max(1, 2);`,
    `console.log(1);`,
    `${run} run(() => Math.random());`,
    `const list = [2, 1]; list.sort();`,
    `const check = (n: number): void => { if (n < 0) throw new Error("negative"); }; check(1);`,
  ],
  invalid: [
    { code: `Math.max(1, 2);`, errors: [{ messageId: "unused" }] },
    { code: `${run} run(() => 1);`, errors: [{ messageId: "unused" }] },
    { code: `const list = [2, 1]; list.toSorted();`, errors: [{ messageId: "unused" }] },
  ],
});
