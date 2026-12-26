/** Platforms that a config changes, puts together, or writes itself. The command and the ESLint plugin have to agree on each. */
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, symlinkSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { expect, test } from "vitest";
import { browser, cloudflare, mutates, node, thisObject } from "../src/index.js";
import { createRepo, OPTIONS, type Files } from "./repo.js";

const COMMAND = resolve(import.meta.dirname, "../bin/pure-program.js");
const tsconfig = {
  compilerOptions: { module: "ESNext", moduleResolution: "Bundler", target: "ES2023", lib: ["ES2023", "DOM"], strict: true, skipLibCheck: true, ...OPTIONS, types: ["node"], noEmit: true },
  include: ["src"],
};

const CODE = `import { basename, join } from "node:path";
import { homedir } from "node:os";
import { readFileSync } from "node:fs";
/** @pure */ export const a = () => join("a", "b");
/** @pure */ export const b = () => basename("a");
/** @pure */ export const c = () => homedir();
/** @pure */ export const d = () => readFileSync("a", "utf8");
/** @pure */ export const e = () => process.exit(1);
/** @pure */ export const f = () => { console.debug("a"); };
/** @pure */ export const g = () => { console.log("a"); };
/** @pure */ export const h = () => Bun.hash("a");
/** @pure */ export const i = () => document.createElement("p");
/** @effects throws */ export const j = () => new URL("https://a.b").toString();
/** @effects throws */ export const k = () => { const headers = new Headers(); headers.append("a", "b"); return headers.get("a"); };
/** @effects throws */ export const l = () => atob("a");
`;

/** The names of the functions in the code that are reported, by both. */
const reportedIn = async (config: string, files: Files = {}, folder = "."): Promise<string> => {
  const { lint, root } = createRepo({ "package.json": { name: "app" }, "tsconfig.json": tsconfig, "pure-program.config.ts": config, "src/main.ts": CODE, "src/bun.d.ts": "declare const Bun: { hash(text: string): number };", ...files });
  const types = join(root, "node_modules/@types/node");
  if (!existsSync(types)) {
    mkdirSync(dirname(types), { recursive: true });
    symlinkSync(resolve(import.meta.dirname, "../node_modules/@types/node"), types, "junction");
  }
  const lines = CODE.split("\n");
  const nameAt = (line: string | undefined): string => /const (\w) = \(/.exec(lines[Number(line) - 1] ?? "")?.[1] ?? "?";
  const linted = (await lint("src/main.ts", {}, folder, { "pure-program/require-pure": "error" })).map((problem) => nameAt(problem.split(":")[0]));
  const { stdout, stderr } = spawnSync(process.execPath, [COMMAND, "check", folder], { cwd: root, encoding: "utf8" });
  const checked = [...stdout.matchAll(/^\S*src\/main\.ts:(\d+):.*\[require-pure\]$/gm)].map(([, line]) => nameAt(line));
  expect(checked, stdout + stderr).toEqual(linted);
  return linted.join("");
};

const configOf = (platform: string, others = ""): string => `import { browser, cloudflare, mutates, node, param } from "pure-program";
export default { effects: { platform: ${platform}, ${others} } };`;

test("a platform holds what its functions do", () => {
  expect(node.globals["process.exit"]).toEqual({ effects: ["sideEffect", "throws"] });
  expect(node.globals["console.log"]).toEqual({ effects: ["log"] });
  expect(node.packages["node:path"]).toMatchObject({ functions: { join: { effects: [] } } });
  expect(node.packages["node:assert"]).toMatchObject({ functions: { ok: {}, default: {} } });
  expect(browser.globals["Headers.append"]).toEqual({ effects: [mutates(thisObject), "throws"] });
  expect(browser.globals["Document.createElement"]).toBeDefined();
  expect(browser.packages).toEqual({});
  expect(cloudflare.globals["KVNamespace.get"]).toBeDefined();
  expect(cloudflare.packages["cloudflare:workers"]).toMatchObject({ functions: { waitUntil: {} } });
  expect([browser, node, cloudflare].map(({ build }) => build)).toEqual(["browser", "node", "cloudflare"]);
  // All of it is data.
  for (const platform of [browser, node, cloudflare]) expect(JSON.parse(JSON.stringify(platform))).toEqual(platform);
});

test.each<[string, string, string, string?]>([
  ["one as it is", "node", "cdefghi"],
  ["a copy", "JSON.parse(JSON.stringify(node))", "cdefghi"],
  ["another effect of a global function", `{ ...node, globals: { ...node.globals, "console.debug": { effects: [] } } }`, "cdeghi"],
  ["another effect of a function in a module", `{ ...node, packages: { ...node.packages, "node:os": { functions: { homedir: { effects: [] } } } } }`, "defghi"],
  ["a module without `node:`", `{ ...node, packages: { ...node.packages, "node:os": false, os: { functions: { homedir: { effects: [] } } } } }`, "defghi"],
  ["more effects than by default", `{ ...node, packages: { ...node.packages, "node:path": { functions: { join: { effects: ["files"] }, basename: { effects: [] } } } } }`, "acdefghi"],
  ["a function in a module that the lists do not have", `{ ...node, packages: { ...node.packages, "node:fs": { functions: { readFileSync: { effects: [], returns: "primitive" } } } } }`, "cefghi"],
  ["a global function that the lists do not have", `{ ...node, globals: { ...node.globals, "Bun.hash": { effects: [] } } }`, "cdefgi"],
  ["a module that is left out", `{ ...node, packages: {} }`, "abcdefghi"],
  ["a global function that is left out", `{ ...node, globals: Object.fromEntries(Object.entries(node.globals).filter(([name]) => name !== "new URL")) }`, "cdefghij"],
  ["two platforms in one", `{ ...node, globals: { ...browser.globals, ...node.globals }, packages: { ...browser.packages, ...node.packages } }`, "cdefgh"],
  ["one that is written by hand", `{ build: "node", globals: { "process.exit": { effects: [] } }, packages: { "node:os": { functions: { homedir: { effects: [] } } } } }`, "abdfghijkl"],
  ["nothing", `{ build: "browser", globals: {}, packages: {} }`, "abcdefghijkl"],
  ["settings that say something else", `{ ...node, globals: { ...node.globals, "console.debug": { effects: [] } } }`, "cdghi", `globals: { "process.exit": { effects: [] } }`],
  ["settings about the same function", `{ ...node, globals: { ...node.globals, "console.debug": { effects: [] } }, packages: { ...node.packages, "node:fs": { functions: { readFileSync: { effects: [], returns: "primitive" } } } } }`, "cdefghi", `globals: { "console.debug": { effects: ["log"] } }, packages: { "node:fs": { functions: { readFileSync: { effects: ["files"], returns: "primitive" } } } }`],
])("%s", async (_, platform, expected, others) => {
  expect(await reportedIn(configOf(platform, others))).toBe(expected);
}, 60_000);

test("each tsconfig.json can have one that is changed", async () => {
  const files = Object.fromEntries(["one", "two"].flatMap((folder) => [[`${folder}/tsconfig.json`, tsconfig], [`${folder}/src/main.ts`, CODE], [`${folder}/src/bun.d.ts`, "declare const Bun: { hash(text: string): number };"]]));
  const config = configOf(`{ "one/tsconfig.json": { ...node, globals: { ...node.globals, "console.debug": { effects: [] } } }, "two/tsconfig.json": { ...node, packages: {} } }`);
  expect(await reportedIn(config, files, "one")).toBe("cdeghi");
  expect(await reportedIn(config, files, "two")).toBe("abcdefghi");
}, 60_000);

test("a platform replaces the one of a config that it starts from", async () => {
  const config = `import { browser, node } from "pure-program";
export default { extends: [{ effects: { platform: { ...browser, globals: { ...browser.globals, "console.log": { effects: [] } } } } }], effects: { platform: node } };`;
  expect(await reportedIn(config)).toBe("cdefghi");
}, 60_000);
