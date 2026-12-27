/** Loads the checker, and checks the code each time that the page asks. A thread of its own, so that the page does not stop meanwhile. */
import { Checker, type Problem } from "./checker.ts";

export type Request =
  | { kind: "load"; url: string; /** By path in `node_modules`. */ libraries: Readonly<Record<string, string>> }
  | { kind: "check"; id: number; files: Readonly<Record<string, string>>; /** What code with Vue needs, the first time. */ vue: Readonly<Record<string, string>> | undefined };

export type Answer = { kind: "progress"; loaded: number; total: number } | { kind: "ready" } | { kind: "checked"; id: number; problems: Problem[]; milliseconds: number } | { kind: "failed"; message: string };

let checker: Checker | undefined;

const answer = (message: Answer): void => postMessage(message);

/** Some servers unpack the file, and others send it as it is. */
const unpack = async (content: Blob): Promise<ArrayBuffer> => {
  const start = new Uint8Array(await content.slice(0, 2).arrayBuffer());
  const isPacked = start[0] === 0x1f && start[1] === 0x8b;
  return isPacked ? new Response(content.stream().pipeThrough(new DecompressionStream("gzip"))).arrayBuffer() : content.arrayBuffer();
};

const download = async (url: string): Promise<Blob> => {
  const response = await fetch(url);
  if (!response.ok || response.body === null) throw new Error(`The checker cannot be downloaded (${response.status}).`);
  const total = Number(response.headers.get("Content-Length"));
  const parts: BlobPart[] = [];
  let loaded = 0;
  for (const reader = response.body.getReader(); ; ) {
    const { done, value } = await reader.read();
    if (done) return new Blob(parts);
    parts.push(value);
    loaded += value.length;
    answer({ kind: "progress", loaded, total });
  }
};

const load = async (url: string, libraries: Readonly<Record<string, string>>): Promise<void> => {
  checker = new Checker(await WebAssembly.compile(await unpack(await download(url))), libraries);
  answer({ kind: "ready" });
};

const messageOf = (error: unknown): string => {
  // The stack of the browser is smaller than the one that the checker has elsewhere.
  if (error instanceof RangeError) return "This code is nested too deeply for the checker in a browser.";
  return error instanceof Error ? error.message : String(error);
};

addEventListener("message", async ({ data }: MessageEvent<Request>) => {
  try {
    if (data.kind === "load") return await load(data.url, data.libraries);
    if (checker === undefined) return;
    if (data.vue !== undefined) checker.add((await import("./vue.ts")).framework, data.vue);
    const start = performance.now();
    const problems = checker.check(data.files);
    answer({ kind: "checked", id: data.id, problems, milliseconds: performance.now() - start });
  } catch (error) {
    answer({ kind: "failed", message: messageOf(error) });
  }
});
