/** What browsers, Node.js and Cloudflare Workers have, in the code of packages. In the code of a project, that is tested in `packages/pure-program`. */
import { expect, test } from "vitest";
import { global, mutates, type EnvironmentName } from "@pure-program/analysis";
import { effectsOfAll } from "./effects-of.js";
import type { Module } from "./modules.js";
import { impure, other, pure } from "./node-programs.js";

/** The same program with `require`. */
const withRequire = (code: string): string =>
  code
    .replace(/import (\w+), \{(.*?)\} from "(.*?)";?/g, 'const $1=require("$3"), {$2}=$1;')
    .replace(/import \{(.*?)\} from "(.*?)";?/g, (_, names: string, path: string) => `const {${names.replaceAll(" as ", ":")}}=require("${path}");`)
    .replace(/import (?:\* as )?(\w+) from "(.*?)";?/g, 'const $1=require("$2");')
    .replaceAll(".default.", ".")
    .replaceAll("import.meta.url", "__filename")
    .replace(/export (const|class) /g, "$1 ")
    .replace(/export \{(\w+)\}/, "exports.$1=$1");

const packagesFor = (programs: readonly string[]): Record<string, Module> =>
  Object.fromEntries(
    programs
      .flatMap((code) => [code, withRequire(code)])
      .map((code) => [code, { "index.js": code, "../other/package.json": `{ "name": "other", "version": "1.0.0", "type": "module" }`, "../other/index.js": other }]),
  );

test.each(effectsOfAll(packagesFor(impure), ["node"]))("in Node.js, this does something: %s", (_, effects) => expect(effects).not.toEqual([]));

/** The time and random values are effects, but nothing else is. */
test.each(effectsOfAll(packagesFor(pure), ["node"]))("in Node.js, this does nothing: %s", (_, effects) => expect(effects.filter((effect) => effect !== "time" && effect !== "random")).toEqual([]));

const cases: [code: string, knownIn: EnvironmentName[]][] = [
  [`export const url = new URL("https://a.b/c?d=1").searchParams.get("d");`, ["browser", "node", "cloudflare"]],
  [`export const text = new TextDecoder().decode(new TextEncoder().encode("a"));`, ["browser", "node", "cloudflare"]],
  [`export const answer = Response.json({ a: 1 });`, ["browser", "node", "cloudflare"]],
  [`export const node = document.createElement("p");`, ["browser"]],
  [`export const isDark = CSS.supports("color", "red");`, ["browser"]],
  [`import { join } from "node:path"; export const path = join("a", "b");`, ["node"]],
  [`export const text = Buffer.from("a").toString("hex");`, ["node"]],
  [`export const rewriter = new HTMLRewriter().on("a", { element() {} });`, ["cloudflare"]],
  [`import { WorkerEntrypoint } from "cloudflare:workers"; export const api = new (class Api extends WorkerEntrypoint {})(1, 2);`, ["cloudflare"]],
];

const programs = Object.fromEntries(cases.map(([code]) => [code, code]));

test.each(["browser", "node", "cloudflare"] as const)("what is only in another environment than %s is unknown", (environment) => {
  const found = effectsOfAll(programs, [environment]);
  expect(found.filter(([, effects]) => effects.length === 0).map(([code]) => code)).toEqual(cases.filter(([, knownIn]) => knownIn.includes(environment)).map(([code]) => code));
});

test("several environments together have what each of them has", () => {
  expect(effectsOfAll(programs, ["cloudflare", "browser", "node"]).filter(([, effects]) => effects.length > 0)).toEqual([]);
});

test("the first environment decides which build of a package counts", () => {
  const files = { "index.js": `import "other";`, "../other/browser.js": "", "../other/node.js": `console.log(1);`, "../other/worker.js": "globalThis.a = 1;" };
  const exports = { workerd: "./worker.js", node: "./node.js", browser: "./browser.js" };
  const module = { ...files, "../other/package.json": JSON.stringify({ name: "other", version: "1.0.0", type: "module", exports }) };
  const effects = (environment: readonly EnvironmentName[]) => effectsOfAll({ module }, environment)[0]![1];
  expect(effects(["browser", "node"])).toEqual([]);
  expect(effects(["node", "browser"])).toEqual(["log"]);
  expect(effects(["cloudflare", "node"])).toEqual([mutates(global("a"))]);
});
