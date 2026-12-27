/** `pure-program lsp`: a server for editors, which speaks the Language Server Protocol on the standard input and output. */
import { fileURLToPath, pathToFileURL } from "node:url";
import { startChecks, type Document, type Problem } from "./checks.js";
import { readMessages, writeMessage, type Message } from "./messages.js";
import { VERSION } from "../version.js";

const HELP = `Usage: pure-program lsp

Starts a language server on the standard input and output. Editors start this
themselves. It shows the same errors as "pure-program check", except for the type
errors, which the language server of TypeScript shows.`;

/** Files that decide what a check finds. */
const WATCHED = "**/*.{ts,tsx,mts,cts,js,mjs,json,pts,vue,svelte,astro}";

const FULL_TEXT = 1;
const ERROR = 1;
const NOT_INITIALIZED = -32002;
const INVALID_REQUEST = -32600;
const METHOD_NOT_FOUND = -32601;

interface Capabilities {
  textDocument?: { publishDiagnostics?: { relatedInformation?: boolean } };
  workspace?: { didChangeWatchedFiles?: { dynamicRegistration?: boolean } };
}

const pathOf = (uri: string): string | undefined => {
  if (!uri.startsWith("file:")) return undefined;
  try {
    return fileURLToPath(uri).replaceAll("\\", "/");
  } catch {
    // On Windows, a path needs a drive.
    return undefined;
  }
};

/** Lines and columns start at 0 here. Both sides count in UTF-16 code units. */
const rangeOf = ({ line, column, endLine, endColumn }: Pick<Problem, "line" | "column" | "endLine" | "endColumn">): object => ({
  start: { line: line - 1, character: column - 1 },
  end: { line: endLine - 1, character: endColumn - 1 },
});

/** Runs until the editor ends it, and returns the exit code. */
export const serve = (args: readonly string[]): Promise<number> => {
  // Many editors add this one, to say what is the only choice here.
  const unknown = args.find((arg) => arg !== "--stdio" && !arg.startsWith("--clientProcessId"));
  if (unknown !== undefined) {
    const isHelp = unknown === "--help" || unknown === "-h";
    if (isHelp) console.log(HELP);
    else console.error(`Error: Unknown option '${unknown}'\n\n${HELP}`);
    return Promise.resolve(isHelp ? 0 : 2);
  }

  const send = (message: object): void => writeMessage(process.stdout, message);
  const documents = new Map<string, Document>();
  /** The closed files for which the editor shows problems. */
  const shown = new Map<string, string>();
  let capabilities: Capabilities | undefined;
  let isShutDown = false;

  const toDiagnostic = (problem: Problem): object => {
    const { rule, message, details } = problem;
    const start = { range: rangeOf(problem), severity: ERROR, code: rule, source: "pure-program" };
    // The declarations of JavaScript itself are part of the checker, and not a file that an editor can open.
    const canLink = capabilities?.textDocument?.publishDiagnostics?.relatedInformation && details?.related.every(({ place }) => !place.fileName.includes("://"));
    if (details === undefined || !canLink) return { ...start, message };
    return {
      ...start,
      message: details.help === null ? details.text : `${details.text}\n\n${details.help}`,
      relatedInformation: details.related.map(({ message, place }) => ({ message, location: { uri: documents.get(place.fileName)?.uri ?? pathToFileURL(place.fileName).href, range: rangeOf(place) } })),
    };
  };

  const checks = startChecks({
    documents,
    show: (path, problems) => {
      const document = documents.get(path);
      const params = { uri: document?.uri ?? pathToFileURL(path).href, ...(document && { version: document.version }), diagnostics: problems.map(toDiagnostic) };
      const text = JSON.stringify(params);
      // An editor moves the problems of an open file when its text changes, so it always gets the new ones.
      if (document === undefined && (shown.get(path) ?? "") === (problems.length === 0 ? "" : text)) return;
      if (problems.length === 0) shown.delete(path);
      else shown.set(path, text);
      send({ method: "textDocument/publishDiagnostics", params });
    },
    fail: (message) => send({ method: "window/showMessage", params: { type: ERROR, message: `pure-program: ${message}` } }),
  });

  const requests: Record<string, (params: never) => unknown> = {
    initialize: (params: { capabilities?: Capabilities }) => {
      capabilities = params.capabilities ?? {};
      return { capabilities: { textDocumentSync: { openClose: true, change: FULL_TEXT, save: true } }, serverInfo: { name: "pure-program", version: VERSION } };
    },
    shutdown: () => {
      isShutDown = true;
      checks.stop();
      return null;
    },
  };

  const setDocument = (uri: string, version: number, text: string): Document | undefined => {
    const path = pathOf(uri);
    if (path === undefined) return undefined;
    const document = { uri, path, text, version };
    documents.set(path, document);
    return document;
  };

  const notifications: Record<string, (params: never) => void> = {
    initialized: () => {
      if (!capabilities?.workspace?.didChangeWatchedFiles?.dynamicRegistration) return;
      const registrations = [{ id: "files", method: "workspace/didChangeWatchedFiles", registerOptions: { watchers: [{ globPattern: WATCHED }] } }];
      send({ id: "register", method: "client/registerCapability", params: { registrations } });
    },
    "textDocument/didOpen": ({ textDocument: { uri, version, text } }: { textDocument: { uri: string; version: number; text: string } }) => {
      const document = setDocument(uri, version, text);
      if (document !== undefined) checks.opened(document);
    },
    "textDocument/didChange": ({ textDocument: { uri, version }, contentChanges }: { textDocument: { uri: string; version: number }; contentChanges: { text: string }[] }) => {
      const last = contentChanges.at(-1);
      const document = last && setDocument(uri, version, last.text);
      if (document !== undefined) checks.changed(document.path);
    },
    "textDocument/didSave": () => checks.checkAll(),
    "textDocument/didClose": ({ textDocument: { uri } }: { textDocument: { uri: string } }) => {
      const document = documents.get(pathOf(uri) ?? "");
      if (document === undefined) return;
      documents.delete(document.path);
      checks.closed(document);
    },
    "workspace/didChangeWatchedFiles": ({ changes }: { changes: { uri: string }[] }) => {
      // The checker keeps what it found in there.
      if (changes.some(({ uri }) => !uri.includes("/node_modules/"))) checks.checkAll();
    },
  };

  const answer = (id: number | string, method: string, params: unknown): object => {
    const error = (code: number, message: string): object => ({ id, error: { code, message } });
    if (isShutDown) return error(INVALID_REQUEST, "The server is shut down");
    if (capabilities === undefined && method !== "initialize") return error(NOT_INITIALIZED, "The first request has to be `initialize`");
    const request = Object.hasOwn(requests, method) ? requests[method] : undefined;
    return request === undefined ? error(METHOD_NOT_FOUND, `There is no method ${method}`) : { id, result: request((params ?? {}) as never) };
  };

  return new Promise((resolve) => {
    const end = (): void => {
      checks.stop();
      process.stdin.destroy();
      resolve(isShutDown ? 0 : 1);
    };
    const receive = ({ id, method, params }: Message): void => {
      // The answers of the editor say nothing that matters here.
      if (method === undefined) return;
      if (method === "exit") end();
      else if (id !== undefined && id !== null) send(answer(id, method, params));
      else if (capabilities !== undefined && !isShutDown && Object.hasOwn(notifications, method)) notifications[method]?.(params as never);
    };
    readMessages(process.stdin, receive, (error) => console.error(error.message));
    // The editor may have stopped without a word.
    process.stdin.on("end", end);
    process.stdout.on("error", end);
  });
};
