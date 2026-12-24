import { RuleTester } from "@typescript-eslint/rule-tester";
import { afterAll, describe, it } from "vitest";
import { pureArguments } from "../src/pure-arguments.js";

RuleTester.afterAll = afterAll;
RuleTester.describe = describe;
RuleTester.it = it;

const tester = new RuleTester({
  languageOptions: {
    parserOptions: { project: "./tsconfig.json", tsconfigRootDir: import.meta.dirname },
  },
});

const use = `
import { memo, Lazy, state } from "library";
import * as library from "library";
import { memo as otherMemo } from "other";
`;
const options: [Record<string, Record<string, number[]>>] = [{ library: { memo: [0], Lazy: [0], Setter: [0] } }];

const valid = (name: string, code: string) => ({ name, code: use + code, options });
const invalid = (name: string, code: string, messageId: "impure" | "unknown" = "impure") => ({
  name,
  code: use + code,
  options,
  errors: [{ messageId }],
});

tester.run("pure-arguments", pureArguments, {
  valid: [
    valid("pure", `memo(() => 1);`),
    valid("another position", `memo(() => 1, () => console.log(1));`),
    valid("the same name in another package", `otherMemo(() => Math.random());`),
    valid("not a function", `const [, set] = state<number>(); set(Math.random());`),
    { name: "without options", code: `${use} memo(() => Math.random());` },
  ],
  invalid: [
    invalid("impure", `memo(() => Math.random());`),
    invalid("by name", `const log = () => console.log(1); memo(log);`),
    invalid("through a namespace", `library.memo(() => Math.random());`),
    invalid("constructor", `new Lazy(() => Math.random());`),
    invalid("by the name of its type", `const [, set] = state<number>(); set((n) => n + Math.random());`),
    invalid("unknown", `declare const x: any; memo(() => x.y());`, "unknown"),
  ],
});
