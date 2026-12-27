/** The command as a process of its own. It reads the config with less of TypeScript than the other tests have. */
import { spawnSync } from "node:child_process";
import { existsSync, readdirSync, statSync } from "node:fs";
import { join } from "node:path";
import { expect, test } from "vitest";
import { createRepo, library, type Files, withoutRoot } from "./repo.js";

const isChecker = process.env["CHECKER"] !== undefined;
const program = join(import.meta.dirname, "../bin/pure-program.js");

const run = (files: Files): { lines: string[]; errors: string; status: number | null } => {
  const { root } = createRepo(files);
  const { stdout, stderr, status } = spawnSync(process.execPath, [program, "check"], { cwd: root, encoding: "utf8" });
  return { lines: withoutRoot(stdout || stderr, root).trim().split("\n"), errors: stderr, status };
};

const code = `import { roll } from "dice";\n/** @pure */\nexport const f = () => roll();\nexport const a = 1 as unknown as string;\n`;

test.runIf(isChecker)("reads a config that uses TypeScript, other files and `.json` files", () => {
  const files = {
    ...library("dice", "1.0.0", { "index.d.ts": "export declare const roll: () => number;", "index.js": "export const roll = () => Math.random();" }),
    "package.json": { name: "app", type: "module", dependencies: { dice: "1.0.0" } },
    "src/a.ts": code,
    "names.ts": `export enum Name { Assertion = "no-assertion" }`,
    "shared.ts": `import { Name } from "./names.js";\nimport { more } from "./more";\ninterface Shared { check: readonly object[] }\nexport const shared = { check: [{ rules: { [Name.Assertion]: false } }], ...more } satisfies Shared;`,
    "more/index.ts": `export const more: object = { effects: { packages: ["dice.json"] } };`,
    "dice.json": { dice: { import: { effects: [] }, functions: { roll: { effects: ["random"] } } } },
    "pure-program.config.ts": `import { browser } from "pure-program"; import { shared } from "./shared";\nexport default { effects: { platform: browser }, extends: [shared] };`,
  };
  const { lines, errors, status } = run(files);
  expect(lines.slice(0, -1)).toEqual(["src/a.ts:3:18 This function must be `@pure`, but it calls `roll` (src/a.ts:3). [require-pure]", ""]);
  // What it does with libraries is not in the list of problems.
  expect(errors).toMatch(/^Compared the declarations of 1 library with the code \([\d.]+ s\)\nRead the code of dice 1\.0\.0 \([\d.]+ s\)\n$/);
  expect(status).toBe(1);
}, 60_000);

test.runIf(isChecker)("reads several libraries at once with several threads, and keeps only what it needs", () => {
  const names = ["one", "two", "three", "unused"];
  const libraries = names.map((name) =>
    library(name, "1.0.0", { "index.d.ts": `export declare const ${name}: () => number;`, "index.js": `export const ${name} = () => Math.random();` }),
  );
  // Smaller projects get only one thread.
  const files = Array.from({ length: 200 }, (_, index) => {
    const name = names[index % 3];
    return [`src/f${index}.ts`, `import { ${name} } from "${name}";\nimport { unused } from "unused";\n/** @pure */\nexport const f = () => ${name}();\nexport type Unused = typeof unused;\n`];
  });
  const { lines, errors } = run({
    ...Object.assign({}, ...libraries),
    "package.json": { name: "app", type: "module", dependencies: Object.fromEntries(names.map((name) => [name, "1.0.0"])) },
    ...Object.fromEntries(files),
  });
  expect(lines.filter((line) => line.includes("This function must be `@pure`"))).toHaveLength(200);
  expect([...errors.matchAll(/Read the code of (\w+)/g)].map(([, name]) => name).toSorted()).toEqual(["one", "three", "two"]);
}, 60_000);

test.runIf(isChecker)("tells what is wrong with a config", () => {
  const { lines, status } = run({ "src/a.ts": code, "pure-program.config.ts": `import { a } from "./missing";\nexport default a;` });
  expect(lines.join("\n")).toContain("Cannot find module './missing'");
  expect(status).toBe(2);
}, 60_000);

test.runIf(isChecker)("checks a project again only if something changed", () => {
  const { root, write } = createRepo({
    ...library("dice", "1.0.0", { "index.d.ts": "export declare const roll: () => number;", "index.js": "export const roll = () => 4;" }),
    "package.json": { name: "app", type: "module", dependencies: { dice: "1.0.0" } },
    "src/a.ts": code,
  });
  const results = join(root, "node_modules/.cache/pure-program/results");
  /** The names of the rules, and whether a new result was stored. */
  const check = (...args: string[]): { rules: string[]; isNew: boolean } => {
    const times = (): string => (existsSync(results) ? readdirSync(results).map((name) => `${name} ${statSync(join(results, name)).mtimeMs}`) : []).join();
    const before = times();
    const { stdout } = spawnSync(process.execPath, [program, "check", ...args], { cwd: root, encoding: "utf8" });
    return { rules: [...stdout.matchAll(/\[([\w-]+)\]$/gm)].map(([, name]) => name!), isNew: times() !== before };
  };
  expect(check()).toEqual({ rules: ["no-assertion"], isNew: true });
  expect(check()).toEqual({ rules: ["no-assertion"], isNew: false });
  expect(check("--no-cache")).toEqual({ rules: ["no-assertion"], isNew: false });
  write({ "node_modules/dice/index.js": "export const roll = () => Math.random();" });
  expect(check()).toEqual({ rules: ["require-pure", "no-assertion"], isNew: true });
  write({ "pure-program.config.ts": `import { browser } from "pure-program"; export default { effects: { platform: browser }, check: [{ rules: { "no-assertion": false } }] };` });
  expect(check()).toEqual({ rules: ["require-pure"], isNew: true });
  expect(check()).toEqual({ rules: ["require-pure"], isNew: false });
}, 60_000);
