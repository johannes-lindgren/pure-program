/** What browsers, Node.js and Cloudflare Workers have, in the code of a project. In the code of packages, that is tested in `packages/checker`. */
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, symlinkSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { expect, test } from "vitest";
import { browser, cloudflare, node, type Environments } from "../src/index.js";
import { createRepo, OPTIONS, type Files } from "./repo.js";

const COMMAND = resolve(import.meta.dirname, "../bin/pure-program.js");

const optionsWith = (types: readonly string[], lib: readonly string[] = ["ES2023"]): object => ({
  compilerOptions: { module: "ESNext", moduleResolution: "Bundler", target: "ES2023", lib, strict: true, skipLibCheck: true, ...OPTIONS, types, noEmit: true },
  include: ["src"],
});

const configOf = (environment: unknown): string => `export default { environment: ${JSON.stringify(environment)} };`;

/** The few lines of the real types that these tests use. */
const workers = `
interface Body { json<T>(): Promise<T> }
declare abstract class KVNamespace { get(key: string): Promise<string | null>; }
declare class HTMLRewriter { constructor(); on(selector: string, handlers: object): HTMLRewriter; }
declare class URL { constructor(url: string); get href(): string; toString(): string; }
interface ExecutionContext { waitUntil(promise: Promise<unknown>): void }
declare module "cloudflare:workers" { export const env: { cache: KVNamespace }; }
`;

const createProject = (environment: Environments | undefined, files: Files): ReturnType<typeof createRepo> => {
  const repo = createRepo({
    "package.json": { name: "app" },
    "pure-program.config.ts": configOf(environment),
    "node_modules/@cloudflare/workers-types/package.json": { name: "@cloudflare/workers-types", version: "5.0.0", types: "index.d.ts" },
    "node_modules/@cloudflare/workers-types/index.d.ts": workers,
    ...files,
  });
  const types = join(repo.root, "node_modules/@types/node");
  if (!existsSync(types)) {
    mkdirSync(dirname(types), { recursive: true });
    symlinkSync(resolve(import.meta.dirname, "../node_modules/@types/node"), types, "junction");
  }
  return repo;
};

/** The lines with functions that may do something. */
const linesOf = (problems: readonly string[]): number[] => problems.map((problem) => Number(problem.split(":")[0]));

const main = "src/main.ts";
const pureRule = { "pure-program/require-pure": "error" } as const;
const pure = (...bodies: string[]): string => bodies.map((body) => `/** @pure */ export ${body}`).join("\n");

const nodeCode = `import { join } from "node:path"; import { StringDecoder } from "node:string_decoder"; import { readFileSync } from "node:fs"; import { EventEmitter } from "node:events"; import { homedir } from "node:os";
${pure(
  "const a = (name: string) => join(name, name);",
  `const b = (text: string) => new StringDecoder(text === "" ? "hex" : "utf8").write(Buffer.from(text));`,
  `const c = () => Buffer.from("a").toString("hex");`,
  "const d = () => { const events = new EventEmitter(); return events.listenerCount('a'); };",
  `const e = () => URL.canParse("a");`,
  "const f = () => homedir();",
  `const g = () => readFileSync("a", "utf8");`,
  "const h = () => process.exit(1);",
  "const i = (events: EventEmitter) => { events.setMaxListeners(2); };",
)}`;
const nodeFiles = { "tsconfig.json": optionsWith(["node"]), [main]: nodeCode };

test("functions of Node.js are known if the config names it", async () => {
  const { lint } = createProject(node, nodeFiles);
  const problems = await lint(main, {}, ".", pureRule);
  expect(problems).toEqual([
    "7: This function must be `@pure`, but it calls `homedir`, which reads something that can change (src/main.ts:7).",
    "8: This function must be `@pure`, but that cannot be determined: it calls `readFileSync` (src/main.ts:8).",
    "9: This function must be `@pure`, but it calls `process.exit` (src/main.ts:9).",
    "10: This function must be `@pure`, but it calls `events.setMaxListeners` (src/main.ts:10).",
  ]);
}, 60_000);

test("functions of Node.js that can throw with arguments of the right types cannot be used with `@noThrow`", async () => {
  const throwing = [
    "process.chdir(text)",
    "process.exit(text)",
    "process.kill(1)",
    `process.on("SIGKILL", () => {})`,
    `process.once("SIGKILL", () => {})`,
    "process.send?.(text)",
    "process.disconnect?.()",
    "process.setUncaughtExceptionCaptureCallback(null)",
    "process.umask(text)",
    `process.emit("exit", 0)`,
    "inherits(() => {}, () => {})",
  ];
  const harmless = ["process.nextTick(() => {})", "process.uptime()", "basename(text)"];
  const code = [`import { inherits } from "node:util"; import { basename } from "node:path";`, ...[...throwing, ...harmless].map((call, index) => `/** @noThrow */ export const f${index} = (text: string) => { ${call}; };`)].join("\n");
  const { lint, root } = createProject(node, { "tsconfig.json": optionsWith(["node"]), [main]: code });
  const lines = throwing.map((_, index) => index + 2);
  expect(linesOf(await lint(main, {}, ".", pureRule))).toEqual(lines);
  const { stdout } = spawnSync(process.execPath, [COMMAND, "check"], { cwd: root, encoding: "utf8" });
  expect([...stdout.matchAll(/^src\/main\.ts:(\d+):.*\[require-pure\]$/gm)].map(([, line]) => Number(line))).toEqual(lines);
}, 60_000);

test("without it, only what all environments have is known", async () => {
  const { lint } = createProject(browser, nodeFiles);
  const problems = await lint(main, {}, ".", pureRule);
  expect(linesOf(problems)).toEqual([2, 3, 4, 5, 7, 8, 9, 10]);
}, 60_000);

const workerCode = `import { env } from "cloudflare:workers";
${pure(
  "const a = () => new HTMLRewriter();",
  `const b = () => env.cache.get("a");`,
  "const c = (context: ExecutionContext, promise: Promise<void>) => context.waitUntil(promise);",
)}`;

test.each([
  ["from the package", { "tsconfig.json": optionsWith(["@cloudflare/workers-types"]) }],
  ["from Wrangler", { "tsconfig.json": optionsWith([]), "src/worker-configuration.d.ts": `/* eslint-disable */\n// Generated by Wrangler\n// Runtime types generated with workerd@1.20261223.1 2026-12-26\n${workers}` }],
])("functions of Cloudflare Workers are known, with types %s", async (_, files) => {
  const problems = async (environment: Environments) => await createProject(environment, { ...files, [main]: workerCode }).lint(main, {}, ".", pureRule);
  const found = await problems(cloudflare);
  expect(linesOf(found)).toEqual([3, 4]);
  expect(found[0]).toContain("`env.cache.get`");
  const others = await problems([node, browser]);
  expect(linesOf(others)).toEqual([2, 3, 4]);
}, 60_000);

test("each tsconfig.json can have its own", async () => {
  const code = pure(`const a = () => document.createElement("p");`);
  const dom = optionsWith([], ["ES2023", "DOM"]);
  const { lint } = createProject(undefined, {
    "pure-program.config.ts": configOf({ "app/tsconfig.json": browser, "./worker/tsconfig.json": [cloudflare, node] }),
    "app/tsconfig.json": dom,
    "worker/tsconfig.json": dom,
    "other/tsconfig.json": dom,
    ...Object.fromEntries(["app", "worker", "other"].map((folder) => [`${folder}/${main}`, code])),
  });
  expect(await lint(main, {}, "app", pureRule)).toEqual([]);
  expect(await lint(main, {}, "worker", pureRule)).toHaveLength(1);
  await expect(lint(main, {}, "other", pureRule)).rejects.toThrow("`environment` in the config says nothing about other/tsconfig.json");
}, 60_000);

test("the config can say what a function of Node.js does", async () => {
  const { lint } = createProject(node, {
    ...nodeFiles,
    "pure-program.config.ts": `export default { environment: { name: "node" }, effects: { globals: { "os.homedir": { effects: [] }, "process.exit": { effects: [] } }, "node:fs": { functions: { readFileSync: { effects: [], returns: "primitive" } } } } };`,
  });
  const problems = await lint(main, {}, ".", pureRule);
  expect(linesOf(problems)).toEqual([10]);
}, 60_000);

test.each([
  ["nothing", undefined, "does not say what your code runs on"],
  ["text", "browser", ".environment must be `browser`, `node`, `cloudflare`, or a list of those"],
  ["an empty list", [], ".environment must be"],
  ["a file that does not exist", { "tsconfig.dom.json": browser }, ".environment: there is no file tsconfig.dom.json"],
  ["something else for a file", { "tsconfig.json": "node" }, '.environment["tsconfig.json"] must be'],
])("%s is an error", async (_, environment, message) => {
  const { lint } = createProject(undefined, { "pure-program.config.ts": `export default { environment: ${JSON.stringify(environment)} };`, [main]: "" });
  await expect(lint(main)).rejects.toThrow(message);
});
