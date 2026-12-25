/** Code that turns off what TypeScript checks. Each case has what is reported. */
import { describe, expect, test } from "vitest";
import { placesIn, problemsIn } from "./check-code.js";

type Case = [name: string, code: string, ...places: string[]];

const before = `interface User { name: string; age?: number } declare const user: User; declare const text: string | undefined; declare const unknown: unknown; declare const data: any; `;

const describeRule = (rule: string, cases: Case[]): void =>
  describe(rule, () => {
    test.each(cases)("%s", (_, code, ...places) => {
      expect(placesIn(rule, `${before.replace("declare const data: any;", rule === "no-any" ? "" : "declare const data: any;")}${code}`)).toEqual(places);
    });
  });

describeRule("no-any", [
  ["a variable", `export const a: any = 1;`, "any"],
  ["inside of a type", `export const a: Map<string, any[]> = new Map();`, "any"],
  ["a parameter and a result", `export const f = (x: any): any => x;`, "any", "any"],
  ["an assertion", `export const a = 1 as any;`, "any"],
  ["a type argument", `export const a = new Set<any>();`, "any"],
  ["a type", `export type A = { b: any };`, "any"],
  ["a constraint", `export const f = <T extends any>(x: T) => x;`, "any"],
  ["unknown is fine", `export const a: unknown = 1;`],
  ["a name", `export const any = { any: 1 }; any.any;`],
]);

describeRule("no-assertion", [
  ["another type", `export const a = {} as User;`, "{} as User"],
  ["a part of a union", `export const a = text as string;`, "text as string"],
  ["from unknown", `export const a = unknown as User;`, "unknown as User"],
  ["through unknown", `export const a = 1 as unknown as User;`, "1 as unknown as User"],
  ["from any", `export const a = data as User;`, "data as User"],
  ["any inside of a type", `export const a = user as unknown as Map<string, User>;`, "user as unknown as Map<string, User>"],
  ["with angle brackets", `export const a = <string>text;`, "<string>text"],
  ["a function", `export const f = ((x: string) => x) as (x: string) => number;`, "((x: string) => x) as (x: string) => number"],
  ["a type parameter", `export const f = <T,>(x: unknown) => x as T;`, "x as T"],
  ["a literal", `export const f = (x: string) => x as "a" | "b";`, `x as "a" | "b"`],
  ["a wider type is fine", `export const a = user as { name: string }; export const b = "a" as string;`],
  ["an empty list is fine", `export const a = [] as string[];`],
  ["as const is fine", `export const a = { b: 1 } as const; export const c = <const>["d"];`],
  ["satisfies is fine", `export const a = { name: "a" } satisfies User;`],
  ["to unknown is fine", `export const a = user as unknown;`],
  ["names of imports are fine", `import { a as b } from "./other.js"; export { b as c };`],
]);

describeRule("no-non-null", [
  ["a value", `export const a = text!;`, "text!"],
  ["before a property", `export const a = text!.length;`, "text!"],
  ["a list", `export const a = [1][0]!;`, "[1][0]!"],
  ["a variable", `let a!: string; export const f = () => a;`, "a"],
  ["a field", `export class A { b!: string }`, "b"],
  ["not is fine", `export const a = !text; export const b = !!text;`],
  ["not equal is fine", `export const a = text !== undefined;`],
  ["optional is fine", `export class A { b?: string } export const c = text?.length;`],
]);

describeRule("no-ts-comment", [
  ["ignore", `// @ts-ignore\nexport const a: string = 1;`, "// @ts-ignore"],
  ["expect-error", `// @ts-expect-error: later\nexport const a: string = 1;`, "// @ts-expect-error: later"],
  ["nocheck", `/* @ts-nocheck */`, "/* @ts-nocheck */"],
  ["in a block", `/**\n * @ts-ignore\n */\nexport const a = 1;`, "/**\n * @ts-ignore\n */"],
  ["ts-check is fine", `// @ts-check\nexport const a = 1;`],
  ["a text is fine", `export const a = "// @ts-ignore";`],
  ["a mention is fine", `// Do not use @ts-ignore here\nexport const a = 1;`],
]);

describeRule("no-unsafe-any", [
  ["a property", `export const a = data.name;`, "data"],
  ["only the first of many", `export const a = data.user.name.first();`, "data"],
  ["an element", `export const a = data[0];`, "data"],
  ["a call", `data();`, "data"],
  ["an object", `new data();`, "data"],
  ["a template", "data`a`;", "data"],
  ["what a library gives", `export const a: User = JSON.parse("{}");`, `JSON.parse("{}")`],
  ["a property of that", `export const a = JSON.parse("{}").name;`, `JSON.parse("{}")`],
  ["an argument", `const f = (x: string) => x; f(data);`, "data"],
  ["a result", `export const f = (): string => { return data; };`, "data"],
  ["a result without a block", `export const f = (): string => data;`, "data"],
  ["a list", `const list: any[] = []; export const a: string[] = list;`, "list"],
  ["an assignment", `let a = ""; a = data; export const f = () => a;`, "data"],
  ["a property that is set", `export const a: User = { name: data };`, "data"],
  ["taking it apart", `export const { name } = data;`, "data"],
  ["taking a parameter apart", `export const f = ({ name }: any) => 1;`, "{ name }"],
  ["only having it is fine", `export const a = data; export const f = () => data;`],
  ["passing it to unknown is fine", `const f = (x: unknown) => x; f(data); export const a: unknown = data;`],
  ["checking it is fine", `export const a = typeof data === "string" ? data.length : 0;`],
  ["comparing it is fine", `export const a = data === 1;`],
]);

test("the messages", () => {
  const code = `${before.replace(/declare const data: any; $/, "")}// @ts-ignore\nexport const a = {} as User, b: any = text!, c = JSON.parse("").d;\nexport const e: User = JSON.parse("");`;
  expect(problemsIn(code, { correctness: true }).map(({ rule, message }) => `${rule}: ${message}`)).toMatchInlineSnapshot(`
    [
      "no-declare: Nothing checks that what this declares exists. Import the real thing, or move this to a \`.d.ts\` file.",
      "no-declare: Nothing checks that what this declares exists. Import the real thing, or move this to a \`.d.ts\` file.",
      "no-declare: Nothing checks that what this declares exists. Import the real thing, or move this to a \`.d.ts\` file.",
      "no-ts-comment: \`@ts-ignore\` hides type errors. Fix the error instead.",
      "no-assertion: Nothing checks that this has the type \`User\`. Check it in code, or give the value the right type where it is made.",
      "no-any: \`any\` turns off type checking. Use \`unknown\` instead, or the real type.",
      "no-non-null: Nothing checks that this is not \`null\` or \`undefined\`. Check it in code instead of with \`!\`.",
      "no-unsafe-any: \`JSON.parse("")\` has the type \`any\`, so nothing checks that reading a property of it works.",
      "no-unsafe-any: \`JSON.parse("")\` has the type \`any\`, so nothing checks that it is a \`User\`.",
    ]
  `);
});

test("JSX", () => {
  const code = `declare global { namespace JSX { interface IntrinsicElements { p: { title: string } } interface Element {} } } declare const data: any; export const a = <p title={data} />; export const b = <p {...data} />;`;
  expect(placesIn("no-unsafe-any", code, "view.tsx")).toEqual(["data", "data"]);
});
