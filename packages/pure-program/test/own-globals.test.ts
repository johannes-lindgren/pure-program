/** `effects.globals` can describe global functions that are not part of the platform, such as those of a script on the page. */
import { expect, test } from "vitest";
import { mutates, param } from "../src/index.js";
import { createRepo } from "./repo.js";

const repo = createRepo({
  "package.json": { name: "app" },
  "tsconfig.json": { compilerOptions: { module: "ESNext", moduleResolution: "Bundler", target: "ES2023", lib: ["ES2023", "DOM"], strict: true, types: [] }, include: ["src"] },
  "src/scripts.d.ts": `declare const analytics: { track(event: string): void; load(done: () => void): void; label(item: object): void };
declare function report(event: string): void;
declare class Beacon { constructor(); send(): void }
interface Outbox { post(event: string): void }
declare const outbox: Outbox;
interface Window { analytics: typeof analytics }`,
  "src/other.ts": `declare global { function announce(event: string): void } export const report = (event: string) => { document.title = event; };`,
});

const globals = {
  "analytics.track": { effects: [] },
  "analytics.load": { effects: [], params: { 0: { runs: "now" } } },
  "analytics.label": { effects: [mutates(param(0))] },
  report: { effects: [] },
  announce: { effects: [] },
  Beacon: { effects: [], returns: "new" },
  "Beacon.send": { effects: [] },
  "Outbox.post": { effects: [] },
};

/** How often `@pure` is not right for functions with these bodies. */
const problems = (code: string, settings: object = { effects: { globals } }): Promise<string[]> => {
  repo.write({ "src/main.ts": code });
  return repo.lint("src/main.ts", settings, ".", { "pure-program/require-pure": "error" });
};
const pure = (body: string): string => `export {}; /** @pure */ export const f = () => { ${body} };`;

test.each([
  `analytics.track("a");`,
  `window.analytics.track("a");`,
  `report("a");`,
  `announce("a");`,
  `new Beacon();`,
  `new Beacon().send();`,
  `outbox.post("a");`,
  `analytics.load(() => {});`,
  `analytics.label({});`,
])("%s is described", async (body) => {
  expect(await problems(pure(body))).toEqual([]);
  expect(await problems(pure(body), {})).toHaveLength(1);
}, 60_000);

test.each([
  ["a callback that is called", pure(`analytics.load(() => { console.log(1); });`), "console.log"],
  ["a function that is not described", `declare global { function hidden(): void } ${pure("hidden();")}`, "hidden"],
  ["a function of a module with the same name", `import { report } from "./other"; ${pure(`report("a");`)}`, "report"],
  ["a variable of the module with the same name", `const analytics = { track: (event: string) => { document.title = event; } }; ${pure(`analytics.track("a");`)}`, "analytics.track"],
  ["a declaration in a module, which is not global", `declare const analytics: { track(event: string): void }; ${pure(`analytics.track("a");`)}`, "analytics.track"],
  ["a method of a class of the module with the same name", `class Beacon { send() { document.title = "a"; } } ${pure("new Beacon().send();")}`, "send"],
  ["a function that is taken out of an object first", pure(`const { track } = analytics; track("a");`), "track"],
  ["a parameter with the same name", `export {}; /** @pure */ export const f = (report: { now(): void }) => { report.now(); };`, "report.now"],
])("%s is not covered", async (_, code, name) => {
  expect(await problems(code)).toEqual([expect.stringContaining(name)]);
}, 60_000);

test("names of effects can be given", async () => {
  const tagged = (name: string): string => `export {}; /** @effects ${name} */ export const f = () => { report("a"); };`;
  const settings = { effects: { globals: { report: { effects: ["analytics"] } } } };
  expect(await problems(tagged("analytics"), settings)).toEqual([]);
  expect(await problems(tagged("network"), settings)).toEqual([expect.stringContaining("`analytics`")]);
}, 60_000);

test("a package can be called `globals`", async () => {
  repo.write({
    "node_modules/globals/package.json": { name: "globals", version: "1.0.0", types: "index.d.ts" },
    "node_modules/globals/index.d.ts": "export declare const browser: () => object;",
  });
  const code = `import { browser } from "globals"; ${pure("browser();")}`;
  expect(await problems(code, { effects: { packages: { globals: { import: { effects: [] }, functions: { browser: { effects: [] } } } } } })).toEqual([]);
}, 60_000);

test.each([
  [{ "*": { effects: [] } }, ".effects.globals must name each function"],
  [{ "Math.randon": { effects: [] } }, `there is no function "Math.randon"`],
  [{ "analytics.track": { effect: [] } }, "effect is missing or not valid"],
])("%j is an error", async (globals, message) => {
  await expect(problems("", { effects: { globals } })).rejects.toThrow(message);
}, 60_000);

test.each([
  [{ environment: { name: "browser" } }, `has no option "environment"`],
  [{ effects: { math: { functions: {} } } }, `.effects has no option "math"`],
])("the settings %j are an error", async (settings, message) => {
  await expect(problems("", settings)).rejects.toThrow(message);
}, 60_000);
