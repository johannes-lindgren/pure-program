import { spawn, spawnSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join } from "node:path";
import { pathToFileURL } from "node:url";
import { expect, test } from "vitest";

const { resolve } = createRequire(import.meta.url);
const oxlint = join(dirname(resolve("oxlint/package.json")), "bin/oxlint");
const command = join(dirname(resolve("pure-program")), "../bin/pure-program.js");
const project = join(import.meta.dirname, "project");

interface Diagnostic {
  message: string;
  filename: string;
  labels: { span: { line: number; column: number } }[];
}

// Oxlint loads the plugin itself, so these tests are about the built one.
const lint = (folder = project): string[] => {
  const { stdout, stderr } = spawnSync(process.execPath, [oxlint, "--format", "json"], { cwd: folder, encoding: "utf8" });
  if (!stdout.startsWith("{")) throw new Error(stdout + stderr);
  const { diagnostics } = JSON.parse(stdout) as { diagnostics: Diagnostic[] };
  return diagnostics.map(({ message, filename, labels: [label] }) => `${filename.replaceAll("\\", "/")}:${label?.span.line}:${label?.span.column} ${message}`).toSorted();
};

const check = (): string[] => {
  const { stdout } = spawnSync(process.execPath, [command, "check"], { cwd: project, encoding: "utf8" });
  return stdout.split("\n").filter((line) => /\[[\w-]+\]$/.test(line)).toSorted();
};

test("reports what the command does, each once, and follows its config", () => {
  const found = lint();
  const isOther = (text: string): boolean => !text.includes("[typescript-options]");
  const others = found.filter(isOther);
  // Oxlint lints the files in any order, and the first one tells what is about the project.
  expect(found.length - others.length).toBe(1);
  expect(others.map((text) => text.replace(/ .*\[/, " ["))).toEqual([
    "src/pure.ts:4:23 [require-pure]",
    "src/pure.ts:8:1 [pure-modules]",
    "src/pure.ts:9:21 [no-assertion]",
  ]);
  const last = expect.stringMatching(/^src\/pure\.ts:13:21 .*\[no-assertion\]$/);
  expect(check().filter(isOther)).toEqual([last, ...others].toSorted((a, b) => (String(a) < String(b) ? -1 : 1)));
  // The second time, the result comes from the last run.
  expect(lint().filter(isOther)).toEqual(others);
});

test("says once why nothing can be checked", () => {
  const found = lint(join(import.meta.dirname, "without-config"));
  expect(found).toEqual([expect.stringContaining("This could not be checked. ")]);
  expect(found[0]).toContain("There is no pure-program.config.ts");
});

test("shows errors in an editor, also in what is not saved", async () => {
  const server = spawn(process.execPath, [oxlint, "--lsp"], { cwd: project, stdio: ["pipe", "pipe", "inherit"] });
  const send = (message: object): void => {
    const text = JSON.stringify({ jsonrpc: "2.0", ...message });
    server.stdin.write(`Content-Length: ${Buffer.byteLength(text)}\r\n\r\n${text}`);
  };
  type Message = { id?: number; method?: string; params?: { items?: unknown[]; diagnostics?: { message: string; range: { start: { line: number } } }[] } };
  const waiting: { isWanted: (message: Message) => boolean; give: (message: Message) => void }[] = [];
  const next = (isWanted: (message: Message) => boolean): Promise<Message> => new Promise((give) => waiting.push({ isWanted, give }));
  let rest = Buffer.alloc(0);
  server.stdout.on("data", (data: Buffer) => {
    rest = Buffer.concat([rest, data]);
    for (;;) {
      const start = rest.indexOf("\r\n\r\n") + 4;
      const length = Number(/Content-Length: (\d+)/i.exec(rest.subarray(0, Math.max(start, 0)).toString())?.[1]);
      if (start < 4 || rest.length < start + length) return;
      const message = JSON.parse(rest.subarray(start, start + length).toString()) as Message;
      rest = rest.subarray(start + length);
      // The server asks for settings.
      if (message.method !== undefined && message.id !== undefined) send({ id: message.id, result: message.params?.items?.map(() => null) ?? null });
      const index = waiting.findIndex(({ isWanted }) => isWanted(message));
      if (index >= 0) waiting.splice(index, 1)[0]!.give(message);
    }
  });

  try {
    const [rootUri, uri] = [project, join(project, "src/log.ts")].map((path) => pathToFileURL(path).href);
    const ready = next(({ id, method }) => id === 1 && method === undefined);
    send({ id: 1, method: "initialize", params: { processId: process.pid, rootUri, workspaceFolders: [{ uri: rootUri, name: "project" }], capabilities: {} } });
    await ready;
    send({ method: "initialized", params: {} });

    const told = async (change: object): Promise<string[]> => {
      const answer = next(({ method }) => method === "textDocument/publishDiagnostics");
      send(change);
      const { params } = await answer;
      const found = params?.diagnostics?.map(({ message, range }) => `${range.start.line + 1} ${/\[[\w-]+\]$/.exec(message)?.[0]}`) ?? [];
      return found.filter((text) => !text.includes("typescript-options"));
    };
    const text = readFileSync(join(project, "src/log.ts"), "utf8");
    const changeTo = (version: number, text: string): object => ({ method: "textDocument/didChange", params: { textDocument: { uri, version }, contentChanges: [{ text }] } });
    expect(await told({ method: "textDocument/didOpen", params: { textDocument: { uri, languageId: "typescript", version: 1, text } } })).toEqual([]);
    expect(await told(changeTo(2, `${text}export const some: any = 1;\n`))).toEqual(["4 [no-any]"]);
    expect(await told(changeTo(3, `// é\n${text}log("");\n`))).toEqual(["5 [pure-modules]"]);
    expect(await told(changeTo(4, text))).toEqual([]);
  } finally {
    server.kill();
  }
}, 60_000);
