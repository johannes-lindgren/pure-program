import { describedIn } from "../../checker/test/described.js";
import { utimesSync } from "node:fs";
import { join } from "node:path";
import { expect, test } from "vitest";
import { react } from "../src/index.js";
import { createRepo, library } from "./repo.js";

const create = (config: string) =>
  createRepo({
    "package.json": { name: "app" },
    "pure-program.config.ts": config,
    "base.cjs": `module.exports = { effects: { packages: { math: { functions: { roll: { effects: [] } } } } } };`,
    "src/main.ts": `import { roll, other } from "math";\nroll();\nother();`,
    ...library("math", "1.0.0", { "index.js": "", "index.d.ts": "export declare const roll: () => number; export declare const other: () => number;" }),
  });
const linesOf = (problems: string[]): string => problems.map((problem) => problem.split(":")[0]).join(" ");

test("ESLint reads the file, and adds the settings of its own config", async () => {
  const repo = create(`import { browser } from "pure-program"; import base from "./base.cjs"; export default { effects: { platform: browser, packages: { math: { import: { effects: [] } } } }, extends: [base] };`);
  expect(linesOf(await repo.lint("src/main.ts"))).toBe("3");
  expect(linesOf(await repo.lint("src/main.ts", { effects: { packages: { math: { functions: { other: { effects: [] } } } } } }))).toBe("");
  expect(linesOf(await repo.lint("src/main.ts", { effects: { packages: { math: { import: { effects: ["sideEffect"] } } } } }))).toBe("1 3");
  expect(linesOf(await repo.lint("src/main.ts", { effects: { packages: { math: false } } }))).toBe("1");
}, 60_000);

test("counts what only runs in development if the config says so", async () => {
  const repo = createRepo({
    "package.json": { name: "repo", private: true, dependencies: { warns: "1.0.0" } },
    "tsconfig.json": { compilerOptions: { module: "ESNext", moduleResolution: "Bundler", target: "ES2023", strict: true, types: [] }, include: ["src"] },
    "src/main.ts": `import { one } from "warns"; export const two = () => one + one;`,
    "node_modules/warns/package.json": { name: "warns", version: "1.0.0", type: "module", main: "index.js", types: "index.d.ts" },
    "node_modules/warns/index.js": `if (process.env.NODE_ENV !== "production") console.log("development"); export const one = 1;`,
    "node_modules/warns/index.d.ts": `export declare const one: number;`,
  });
  const generate = (): string => repo.generate("--all");
  generate();
  expect(await repo.lint("src/main.ts")).toEqual([]);
  expect(generate()).toBe("Every effect file is up to date.");

  repo.write({ "pure-program.config.ts": `import effects from "./effects/index.js"; import { browser } from "pure-program"; export default { effects: { platform: browser, packages: effects }, productionOnly: false };` });
  expect(await repo.lint("src/main.ts")).toEqual([expect.stringContaining("was described with `productionOnly: true`. Run `pure-program generate warns`.")]);
  expect(generate()).toContain("effects: warns 1.0.0");
  expect(await repo.lint("src/main.ts")).toEqual([expect.stringContaining("which calls `console.log`")]);

  // Files from before these were noted down say less than they should.
  repo.write({ [repo.effectFile("warns")]: repo.read(repo.effectFile("warns")).replace(/"format": \d+/, '"format": 3, "other": true') });
  expect(await repo.lint("src/main.ts")).toEqual([expect.stringContaining("was described by another version of pure-program. Run `pure-program generate warns`.")]);
  expect(generate()).toContain("effects: warns 1.0.0");
});

test("notices that the file changed", async () => {
  const repo = create(`import { browser } from "pure-program"; export default { effects: { platform: browser } };`);
  expect(linesOf(await repo.lint("src/main.ts"))).toBe("1");
  repo.write({ "pure-program.config.ts": `import { browser } from "pure-program"; export default { effects: { platform: browser, packages: { math: { import: { effects: [] }, functions: { "*": { effects: [] } } } } } };` });
  utimesSync(join(repo.root, "pure-program.config.ts"), new Date(), new Date(Date.now() + 5000));
  expect(linesOf(await repo.lint("src/main.ts"))).toBe("");
}, 60_000);

test.each([
  [`import { browser } from "pure-program"; export default { effects: { platform: browser }, effect: {} };`, /no option "effect"/],
  [`export const config = {};`, /must have a default export/],
  [`import { browser } from "pure-program"; export default { effects: { platform: browser }, extends: {} };`, /extends must be a list/],
])("a mistake is an error: %s", async (config, message) => {
  await expect(create(config).lint("src/main.ts")).rejects.toThrow(message);
}, 60_000);

test("the settings for React are only there when the config has them", async () => {
  const repo = createRepo({
    "package.json": { name: "app" },
    "src/main.ts": `import { memo } from "react";\nmemo(() => null);`,
    ...library("react", "19.0.0", { "index.js": `console.log("loaded"); export const memo = (f) => { console.log(f); return f; };`, "index.d.ts": `export declare const memo: <T>(f: T) => T;` }),
  });
  expect(linesOf(await repo.lint("src/main.ts", { effects: { packages: describedIn(repo.root, ["react"]) } }))).toBe("1 2");
  expect(linesOf(await repo.lint("src/main.ts", react))).toBe("");
}, 60_000);
