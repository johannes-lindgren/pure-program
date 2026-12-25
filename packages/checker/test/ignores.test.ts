import { expect, test } from "vitest";
import { problemsIn } from "./check-code.js";

const messages = (code: string): string[] => problemsIn(code, { "no-any": true, "no-non-null": true }).map(({ rule, message }) => `${rule}: ${message}`);
const ANY = expect.stringContaining("no-any: ");
const NON_NULL = expect.stringContaining("no-non-null: ");

test.each<[name: string, code: string, ...found: unknown[]]>([
  ["the next line", `// pure-program-ignore no-any: a reason\nexport let a: any;`],
  ["the same line", `export let a: any; // pure-program-ignore no-any`],
  ["a block", `/* pure-program-ignore no-any */\nexport let a: any;`],
  ["a block of more lines", `/**\n * pure-program-ignore no-any: a reason\n */\nexport let a: any;`],
  ["two rules", `// pure-program-ignore no-any, no-non-null: a reason\nexport const a: any = [1][0]!;`],
  ["a file", `export let a: any;\n// pure-program-ignore-file no-any: generated\nexport let b: any;`],
  ["not the line after that", `// pure-program-ignore no-any\nexport let a: any;\nexport let b: any;`, ANY],
  ["not after code on the same line", `export let a: any; // pure-program-ignore no-any\nexport let b: any;`, ANY],
  ["not another rule", `// pure-program-ignore no-any\nexport const a: any = [1][0]!;`, NON_NULL],
  ["not in a text", `export const a: any = "// pure-program-ignore no-any";`, ANY],
  ["not without a rule", `// pure-program-ignore\nexport let a: any;`, expect.stringContaining("ignores: Name the rules"), ANY],
  ["not a rule that does not exist", `// pure-program-ignore no-anny\nexport let a: any;`, expect.stringContaining("ignores: There is no rule `no-anny`"), ANY],
  ["one that is not needed", `// pure-program-ignore no-any\nexport let a: string;`, "ignores: `no-any` finds nothing here, so this comment can go."],
  ["one for a rule that is off", `// pure-program-ignore no-assertion\nexport let a: string;`],
  ["one of two is not needed", `// pure-program-ignore no-any, no-non-null\nexport let a: any;`, "ignores: `no-non-null` finds nothing here, so this comment can go."],
  ["another word", `// pure-program-ignored no-any\nexport let a: any;`, ANY],
])("%s", (_, code, ...found) => {
  expect(messages(code)).toEqual(found);
});
