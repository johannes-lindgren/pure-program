/** The effects package: a file for each version of a library, and a module that names them. */
import { spawnSync } from "node:child_process";
import { join } from "node:path";
import { expect, test } from "vitest";
import { createRepo, library, type Files } from "./repo.js";

const code = (name: string): Files =>
  library(name, "1.0.0", { "index.js": "export const load = () => {}; export const each = (f) => f();", "index.d.ts": "export declare const load: () => void; export declare const each: (f: () => void) => void;" });

const configWith = (packages: string, from = "./effects/index.js"): Files => ({ "pure-program.config.ts": `import effects from "${from}"; import { browser } from "pure-program"; export default { effects: { platform: browser, packages: ${packages} } };` });

const createUser = (main = `import { load } from "@scope/box"; load();`) => createRepo({ "package.json": { name: "app", dependencies: { "@scope/box": "1.0.0", other: "1.0.0" } }, "src/main.ts": main, ...code("@scope/box"), ...code("other") });

test("can be a package, which others can add to", async () => {
  const repo = createUser();
  repo.generate("@scope/box");
  const [file] = repo.effectFiles("@scope/box");
  expect(repo.read("effects/index.js")).toBe(`/* eslint-disable */
// Made by \`pure-program generate\`, which replaces it.
export default {
  "@scope/box": {
    "1.0.0": { kind: "file", url: new URL("./${file!.slice("effects/".length)}", import.meta.url) },
  },
};
`);
  repo.write({ "effects/package.json": { name: "@repo/effects", type: "module", exports: "./index.js" } });
  repo.link("@repo/effects", "effects");
  for (const packages of ["effects", "{ ...effects, other: false }", `[effects, { "*.css": { import: { effects: [] } } }]`]) {
    repo.write(configWith(packages, "@repo/effects"));
    expect(await repo.lint("src/main.ts")).toEqual([]);
  }
  repo.write(configWith(`{ ...effects, "@scope/box": false }`, "@repo/effects"));
  expect(await repo.lint("src/main.ts")).toEqual([expect.stringContaining("No effects are known for `@scope/box` 1.0.0.")]);
}, 60_000);

test("one version can have several files", async () => {
  const repo = createUser();
  repo.generate("@scope/box");
  const [file] = repo.effectFiles("@scope/box");
  // Of the two, the one that the digests fit counts.
  const content = repo.json(file!);
  const changed = JSON.parse(JSON.stringify(content).replaceAll(/sha256-\w{8}/g, "sha256-00000000"));
  repo.write({ "effects/@scope/box/1.0.0-00000000.json": { ...changed, import: { effects: ["sideEffect"] } } });
  const { writeIndex } = await import("../src/effects-package.js");
  expect(writeIndex(`${repo.root}/effects`)).toBe(true);
  expect(repo.read("effects/index.js")).toContain(`"1.0.0": [{ kind: "file", url: new URL("./@scope/box/1.0.0-00000000.json", import.meta.url) }, { kind: "file"`);
  expect(await repo.lint("src/main.ts")).toEqual([]);
}, 60_000);

test("a version can be in the config itself, also next to files", async () => {
  const repo = createUser();
  repo.generate("@scope/box");
  const load = (effects: string): string => `{ kind: "inline", effects: { import: { effects: [] }, functions: { load: { effects: ${effects} } } } }`;
  const box = (versions: string): Files => configWith(`{ "@scope/box": { ${versions} } }`);
  repo.write(box(`"1.0.0": ${load("[]")}`));
  expect(await repo.lint("src/main.ts")).toEqual([]);
  repo.write(box(`"1.0.0": ${load('["network"]')}`));
  expect(await repo.lint("src/main.ts")).toHaveLength(1);
  repo.write(box(`...effects["@scope/box"], "2.0.0": ${load('["network"]')}`));
  expect(await repo.lint("src/main.ts")).toEqual([]);

  // Names of effects count, and so do mistakes in them.
  repo.write({ "src/save.ts": `import { load } from "@scope/box";\n/** @effects box:save */\nexport const save = () => load();` });
  const rules = { "pure-program/require-pure": "error" } as const;
  expect((await repo.lint("src/save.ts", {}, ".", rules)).join()).toContain("There is no effect `box:save`.");
  repo.write(box(`...effects["@scope/box"], "2.0.0": ${load('["box:save"]')}`));
  expect((await repo.lint("src/save.ts", {}, ".", rules)).join()).not.toContain("There is no effect");
}, 60_000);

test("says what is wrong with a version", async () => {
  const repo = createUser();
  repo.generate("@scope/box");
  const mistakes = {
    '{ kind: "files" }': '["1"].kind must be "file" or "inline"',
    '{ kind: "file", url: "./a.json" }': '["1"].url must be the URL of a file',
    '{ kind: "file", url: new URL("https://example.com/a.json") }': '["1"].url must be the URL of a file',
    '{ kind: "file", url: new URL("./a.json", import.meta.url), effects: {} }': '["1"] has no option "effects"',
    '{ kind: "inline", effects: { effect: [] } }': '["1"].effects',
    '[{ kind: "inline", effects: {} }, 1]': '["1"][1] must be { kind: "file", url } or { kind: "inline", effects }',
  };
  for (const [version, message] of Object.entries(mistakes)) {
    repo.write(configWith(`{ box: { 1: ${version} } }`));
    await expect(repo.lint("src/main.ts"), version).rejects.toThrow(`effects.packages["box"]${message}`);
  }
  repo.write(configWith('"@repo/effects"'));
  await expect(repo.lint("src/main.ts")).rejects.toThrow('has the text "@repo/effects", but that can only be the path of a .json file. Import anything else: import effects from "@repo/effects"');
  repo.write(configWith(`{ "@scope/box": { 1: { kind: "file", url: new URL("./missing.json", import.meta.url) } } }`));
  expect((await repo.lint("src/main.ts")).join()).toMatch(/has an effect file with a mistake: .*missing\.json/);
}, 60_000);

test("`withChanges` cannot change what is in files", async () => {
  const repo = createUser();
  repo.generate("@scope/box");
  repo.write(configWith(`{ box: withChanges(effects["@scope/box"], {}) }`));
  repo.write({ "pure-program.config.ts": repo.read("pure-program.config.ts").replace("{ browser }", "{ browser, withChanges }") });
  await expect(repo.lint("src/main.ts")).rejects.toThrow("Use a list instead: packages: [effects, { ... }]");
}, 60_000);

test("a module that `generate` did not write stays", () => {
  const repo = createUser();
  repo.write({ "effects/index.js": "export default {};" });
  expect(repo.run(["generate", "@scope/box", "--out", "effects"])).toMatchObject({ code: 1, output: expect.stringContaining("effects/index.js exists already") });
  expect(repo.read("effects/index.js")).toBe("export default {};");
}, 60_000);

test("a conflict in the module goes away with `generate`", () => {
  const repo = createUser();
  repo.generate("@scope/box");
  const before = repo.read("effects/index.js");
  repo.write({ "effects/index.js": before.replace("export default {\n", "export default {\n<<<<<<< ours\n=======\n>>>>>>> theirs\n") });
  repo.generate("@scope/box");
  expect(repo.read("effects/index.js")).toBe(before);
}, 60_000);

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
