/** The folder with a file for each version of a library, as `packages` names it. */
import { spawnSync } from "node:child_process";
import { join } from "node:path";
import { expect, test } from "vitest";
import { createRepo, library, type Files } from "./repo.js";

const code = (name: string): Files =>
  library(name, "1.0.0", { "index.js": "export const load = () => {}; export const each = (f) => f();", "index.d.ts": "export declare const load: () => void; export declare const each: (f: () => void) => void;" });

const configWith = (packages: unknown): Files => ({ "pure-program.config.ts": `import { browser } from "pure-program"; export default { effects: { platform: browser, packages: ${JSON.stringify(packages)} } };` });

const createUser = (main = `import { load } from "@scope/box"; load();`) => createRepo({ "package.json": { name: "app", dependencies: { "@scope/box": "1.0.0", other: "1.0.0" } }, "src/main.ts": main, ...code("@scope/box"), ...code("other") });

test("can be in a package, or in a folder of one", async () => {
  const repo = createUser();
  repo.generate("@scope/box");
  for (const exports of [undefined, { "./*": "./*" }, { ".": "./index.js" }]) {
    repo.write({ "effects/package.json": { name: "@repo/effects", ...(exports && { exports }) } });
    repo.link("@repo/effects", "effects");
    repo.write(configWith("@repo/effects"));
    expect(await repo.lint("src/main.ts")).toEqual([]);
  }
  repo.write({ "all/package.json": { name: "all" }, ...Object.fromEntries(repo.effectFiles("@scope/box").map((file) => [`all/web/${file.slice("effects/".length)}`, repo.read(file)])) });
  repo.link("all", "all");
  repo.write(configWith(["all/web"]));
  expect(await repo.lint("src/main.ts")).toEqual([]);
  repo.write(configWith("all"));
  expect(await repo.lint("src/main.ts")).toEqual([expect.stringContaining("No effects are known for `@scope/box` 1.0.0.")]);
}, 60_000);

test("has to exist", async () => {
  const repo = createUser();
  repo.write(configWith("@repo/effects"));
  await expect(repo.lint("src/main.ts")).rejects.toThrow('names the package "@repo/effects", which is not installed. The path of a folder starts with "./"');
  repo.write(configWith("./missing"));
  await expect(repo.lint("src/main.ts")).rejects.toThrow('names the folder "./missing", which does not exist');
});

test("only the files of libraries that the code uses are read", async () => {
  const repo = createUser();
  repo.generate("@scope/box", "other");
  repo.write({ [repo.effectFile("other")]: "{" });
  expect(await repo.lint("src/main.ts")).toEqual([]);
  repo.write({ "src/main.ts": `import { load } from "other"; load();` });
  expect(await repo.lint("src/main.ts")).toContainEqual(expect.stringMatching(/^1: imports `other`, which has an effect file with a mistake: .*effects\/other\/1\.0\.0-\w+\.json cannot be read/));
}, 60_000);

test("what a person wrote in a file counts for callbacks and for names of effects", async () => {
  const repo = createUser(`import { each } from "@scope/box"; each(() => console.log(1));`);
  repo.generate("@scope/box");
  const file = repo.effectFile("@scope/box");
  const { functions, ...others } = repo.json(file);
  const write = (entries: object): void => repo.write({ [file]: { ...others, functions: { ...functions, ...entries } } });
  const rules = { "pure-program/allowed-effects": "error" } as const;
  expect(await repo.lint("src/main.ts", {}, ".", rules)).toEqual([]);
  write({ each: { effects: [], params: { 0: { runs: "now", effects: [] } }, reviewed: "1.0.0" } });
  expect(await repo.lint("src/main.ts", {}, ".", rules)).toEqual([expect.stringContaining("console.log")]);

  // Another rule reads these names in comments.
  repo.write({ "src/main.ts": `import { load } from "@scope/box";\n/** @effects box:save */\nexport const save = () => load();` });
  const lint = () => repo.lint("src/main.ts", {}, ".", { "pure-program/require-pure": "error" });
  expect((await lint()).join()).toContain("There is no effect `box:save`.");
  write({ load: { effects: ["box:save"], reviewed: "1.0.0" } });
  expect(await lint()).toEqual([]);
}, 60_000);

const program = join(import.meta.dirname, "../bin/pure-program.js");

test.runIf(process.env["CHECKER"] !== undefined)("`check` notices a change, although it keeps its results", () => {
  const repo = createUser(`import { load } from "@scope/box";\n/** @pure */\nexport const f = () => load();`);
  repo.generate("@scope/box");
  const check = (): string[] => [...spawnSync(process.execPath, [program, "check"], { cwd: repo.root, encoding: "utf8" }).stdout.matchAll(/\[([\w-]+)\]$/gm)].map(([, name]) => name!);
  expect([check(), check()]).toEqual([[], []]);
  const file = repo.effectFile("@scope/box");
  const content = repo.json(file);
  repo.write({ [file]: { ...content, functions: { ...content.functions, load: { effects: ["log"], reviewed: "1.0.0" } } } });
  expect(check()).toEqual(["require-pure"]);
  repo.write({ [file]: content });
  expect(check()).toEqual([]);
}, 60_000);
