/** `pure-program lsp`, as an editor uses it. */
import { spawn, type ChildProcessWithoutNullStreams } from "node:child_process";
import { once } from "node:events";
import { rmSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { afterEach, expect, test } from "vitest";
import { readMessages, writeMessage, type Message } from "../src/lsp/messages.js";
import { createRepo, type Files } from "./repo.js";

// It has no ESLint in it, so once is enough.
const isChecker = process.env["CHECKER"] !== undefined;

interface Diagnostic {
  range: { start: { line: number; character: number }; end: { line: number; character: number } };
  code: string;
  message: string;
  relatedInformation?: { message: string; location: { uri: string; range: Diagnostic["range"] } }[];
}

const running: ChildProcessWithoutNullStreams[] = [];
afterEach(() => {
  for (const server of running.splice(0)) server.kill();
});

const open = async (files: Files, capabilities: object = { textDocument: { publishDiagnostics: { relatedInformation: true } } }) => {
  const repo = createRepo(files);
  const server = spawn(process.execPath, [join(import.meta.dirname, "../bin/pure-program.js"), "lsp", "--stdio"], { cwd: repo.root });
  running.push(server);
  const received: Message[] = [];
  const waiting = new Set<() => void>();
  readMessages(
    server.stdout,
    (message) => {
      received.push(message);
      for (const look of waiting) look();
    },
    (error) => {
      throw error;
    },
  );
  /** Waits for a message, also if it came before. */
  const find = (isIt: (message: Message) => boolean): Promise<Message> =>
    new Promise((resolve) => {
      const look = (): void => {
        const found = received.find(isIt);
        if (found === undefined) return;
        waiting.delete(look);
        resolve(found);
      };
      waiting.add(look);
      look();
    });
  let requests = 0;
  const request = async (method: string, params: object = {}): Promise<Record<string, unknown>> => {
    const id = ++requests;
    writeMessage(server.stdin, { id, method, params });
    return (await find((message) => message.id === id && message.method === undefined)) as Record<string, unknown>;
  };
  const notify = (method: string, params: object = {}): void => writeMessage(server.stdin, { method, params });
  const uriOf = (path: string): string => pathToFileURL(join(repo.root, path)).href;

  /** The next problems of a file for which this holds. What came before is forgotten. */
  const problems = async (path: string, areThey: (diagnostics: Diagnostic[]) => boolean = () => true): Promise<Diagnostic[]> => {
    const paramsOf = ({ params }: Message) => params as { uri: string; diagnostics: Diagnostic[] };
    const found = await find((message) => message.method === "textDocument/publishDiagnostics" && paramsOf(message).uri === uriOf(path) && areThey(paramsOf(message).diagnostics));
    received.splice(0);
    return paramsOf(found).diagnostics;
  };
  let version = 0;
  return {
    ...repo,
    server,
    received,
    find,
    request,
    notify,
    uriOf,
    problems,
    openFile: (path: string, text = repo.read(path)) => notify("textDocument/didOpen", { textDocument: { uri: uriOf(path), languageId: "typescript", version: ++version, text } }),
    change: (path: string, text: string) => notify("textDocument/didChange", { textDocument: { uri: uriOf(path), version: ++version }, contentChanges: [{ text }] }),
    save: (path: string, text: string) => {
      repo.write({ [path]: text });
      notify("textDocument/didSave", { textDocument: { uri: uriOf(path) } });
    },
    initialize: async () => {
      const answer = await request("initialize", { capabilities });
      notify("initialized");
      return answer;
    },
  };
};

const clock = `export const now = () => 1;\n`;
const impure = `export const now = () => Date.now();\n`;
const user = `import { now } from "./clock.js";\n/** @pure */\nexport const f = () => now();\nexport const wrong: string = 1;\n`;
const files = { "src/clock.ts": clock, "src/user.ts": user };

const codes = (diagnostics: Diagnostic[]): string[] => diagnostics.map(({ code }) => code);

test.runIf(isChecker)("shows what a change means for other files after saving, without type errors", async () => {
  const editor = await open(files);
  expect(await editor.initialize()).toMatchObject({ result: { capabilities: { textDocumentSync: { openClose: true, change: 1, save: true } } } });
  editor.openFile("src/clock.ts");
  editor.openFile("src/user.ts");
  // TypeScript shows the wrong type itself.
  expect(await editor.problems("src/user.ts")).toEqual([]);

  editor.change("src/clock.ts", impure);
  editor.save("src/clock.ts", impure);
  const [problem, ...others] = await editor.problems("src/user.ts", (found) => found.length > 0);
  expect(others).toEqual([]);
  expect(problem).toEqual({
    range: { start: { line: 2, character: 17 }, end: { line: 2, character: 28 } },
    severity: 1,
    code: "require-pure",
    source: "pure-program",
    message: "This function must be `@pure`, but it calls `now` → `Date.now`.",
    relatedInformation: [{ message: "This reads the clock.", location: { uri: editor.uriOf("src/clock.ts"), range: { start: { line: 0, character: 25 }, end: { line: 0, character: 33 } } } }],
  });

  editor.change("src/clock.ts", clock);
  editor.save("src/clock.ts", clock);
  expect(await editor.problems("src/user.ts", (found) => found.length === 0)).toEqual([]);
}, 20_000);

test.runIf(isChecker)("checks unsaved text, and forgets it when the file is closed", async () => {
  const editor = await open(files, {});
  await editor.initialize();
  editor.openFile("src/clock.ts");
  expect(await editor.problems("src/clock.ts")).toEqual([]);
  // Letters outside of ASCII take more than one byte, and this one two UTF-16 code units.
  editor.change("src/clock.ts", `/* 😀 */ export const a = JSON.parse("") as string;\n`);
  const [problem] = await editor.problems("src/clock.ts", (found) => found.length > 0);
  expect(problem).toMatchObject({ code: "no-assertion", range: { start: { line: 0, character: 26 }, end: { line: 0, character: 50 } } });
  editor.notify("textDocument/didClose", { textDocument: { uri: editor.uriOf("src/clock.ts") } });
  expect(await editor.problems("src/clock.ts", (found) => found.length === 0)).toEqual([]);
}, 20_000);

test.runIf(isChecker)("shows problems of files that are not open, and only of the project", async () => {
  const editor = await open({ ...files, "src/clock.ts": impure, "other.ts": `export const a = JSON.parse("") as string;` }, {});
  await editor.initialize();
  editor.openFile("src/clock.ts");
  // Without support for other places, the message has them.
  expect((await editor.problems("src/user.ts")).map(({ message }) => message)).toEqual(["This function must be `@pure`, but it calls `now` → `Date.now` (src/clock.ts:1)."]);
  expect(editor.received.filter(({ params }) => JSON.stringify(params)?.includes("other.ts"))).toEqual([]);
}, 20_000);

test.runIf(isChecker)("reads the config again, whatever it prints", async () => {
  const config = (rules: string): string => `import { browser } from "pure-program"; console.log("Content-Length: 5"); export default { effects: { platform: browser }, check: [{ rules: ${rules} }] };`;
  const editor = await open({ "src/a.ts": `export const a = JSON.parse("") as string;\n`, "pure-program.config.ts": config("{}") });
  await editor.initialize();
  editor.openFile("src/a.ts");
  expect(codes(await editor.problems("src/a.ts"))).toEqual(["no-assertion"]);
  editor.save("pure-program.config.ts", config(`{ "no-assertion": false }`));
  expect(await editor.problems("src/a.ts")).toEqual([]);
  // The problems stay as they were until the config can be read.
  editor.save("pure-program.config.ts", "export default {");
  const { params } = await editor.find(({ method }) => method === "window/showMessage");
  expect((params as { message: string }).message).toMatch(/^pure-program: .*tsconfig\.json: /);
  editor.save("pure-program.config.ts", config("{}"));
  expect(codes(await editor.problems("src/a.ts"))).toEqual(["no-assertion"]);
}, 20_000);

test.runIf(isChecker)("is silent in a project without a config", async () => {
  const editor = await open({ "src/a.ts": `export const a = JSON.parse("") as string;\n` });
  rmSync(join(editor.root, "pure-program.config.ts"));
  await editor.initialize();
  editor.openFile("src/a.ts");
  // With a config, it starts to check.
  await new Promise((resolve) => setTimeout(resolve, 2000));
  expect(editor.received.filter(({ method }) => method !== undefined)).toEqual([]);
  editor.write({ "pure-program.config.ts": `import { browser } from "pure-program"; export default { effects: { platform: browser } };` });
  editor.notify("workspace/didChangeWatchedFiles", { changes: [{ uri: editor.uriOf("pure-program.config.ts"), type: 1 }] });
  expect(codes(await editor.problems("src/a.ts"))).toEqual(["no-assertion"]);
}, 20_000);

test.runIf(isChecker)("follows the protocol", async () => {
  const editor = await open(files, { workspace: { didChangeWatchedFiles: { dynamicRegistration: true } } });
  expect(await editor.request("textDocument/hover")).toMatchObject({ error: { code: -32002 } });
  await editor.initialize();
  expect(await editor.find(({ method }) => method === "client/registerCapability")).toMatchObject({ params: { registrations: [{ method: "workspace/didChangeWatchedFiles" }] } });
  expect(await editor.request("textDocument/hover")).toMatchObject({ error: { code: -32601 } });
  editor.notify("$/something");
  editor.openFile("src/user.ts");
  expect(await editor.request("shutdown")).toMatchObject({ result: null });
  expect(await editor.request("shutdown")).toMatchObject({ error: { code: -32600 } });
  editor.notify("exit");
  expect((await once(editor.server, "exit"))[0]).toBe(0);
}, 20_000);

test.runIf(isChecker)("ends with the editor", async () => {
  const editor = await open(files);
  await editor.initialize();
  editor.openFile("src/user.ts");
  editor.server.stdin.end();
  expect((await once(editor.server, "exit"))[0]).toBe(1);
}, 20_000);
