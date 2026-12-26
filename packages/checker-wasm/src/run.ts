/**
 * Runs the checker in WebAssembly, in the place of the program for a system:
 *
 *     node run.js '{ "read": ["/repo"], "write": ["/repo/node_modules/.cache/pure-program"] }' <arguments of the checker>
 *
 * The first argument says which folders it may use. The rest, the input and the output are the same as for the program.
 */
import { readFileSync } from "node:fs";
import { availableParallelism } from "node:os";
import { join } from "node:path";
import { Worker } from "node:worker_threads";
import { createSharedList, IGNORES_CASE, type Access } from "./access.js";
import type { Message, ThreadData } from "./thread.js";

/** In units of 64 KB. It has the full size from the start, as `.cargo/config.toml` says and explains. */
const PAGES = 65_535;
/**
 * Most of the stack of a thread is outside of the memory of WebAssembly. It has to be so large that `SIZE` in
 * `crates/typescript/src/stack.rs` is used up first, because only then the checker can go on without the code that is too deep.
 */
const STACK_MB = 512;

const [accessText, ...args] = process.argv.slice(2);
if (accessText === undefined) throw new Error("The first argument has to say which folders the checker may use");
const access = JSON.parse(accessText) as Access;
const module = await WebAssembly.compile(readFileSync(join(import.meta.dirname, "../pure-program.wasm")));

const env = [`PURE_PROGRAM_PROCESSORS=${availableParallelism()}`, `PURE_PROGRAM_PROCESS=${process.pid}`];
if (IGNORES_CASE) env.push("PURE_PROGRAM_IGNORES_CASE=1");
if (process.env["RUST_BACKTRACE"] !== undefined) env.push(`RUST_BACKTRACE=${process.env["RUST_BACKTRACE"]}`);

interface End {
  code: number;
  output: Uint8Array;
}

/** Runs the checker once, with a memory of its own. */
const run = (args: readonly string[], input: Uint8Array, isCaptured: boolean): Promise<End> =>
  new Promise((resolve, reject) => {
    const data: ThreadData = {
      module,
      memory: new WebAssembly.Memory({ initial: PAGES, maximum: PAGES, shared: true }),
      access,
      linked: createSharedList(),
      counts: new SharedArrayBuffer(8),
      args: ["pure-program", ...args],
      env,
      input,
      isCaptured,
    };
    const threads = new Set<Worker>();
    const output: Uint8Array[] = [];
    const end = (finish: () => void): void => {
      for (const thread of threads) void thread.terminate();
      finish();
    };
    const startThread = (start?: ThreadData["start"]): void => {
      const thread = new Worker(new URL("./thread.js", import.meta.url), { workerData: { ...data, ...(start && { start }) }, execArgv: [], env: {}, resourceLimits: { stackSizeMb: STACK_MB } });
      threads.add(thread);
      thread.on("exit", () => threads.delete(thread));
      thread.on("error", (error) => end(() => reject(error)));
      thread.on("message", (message: Message) => {
        if (message.kind === "thread") startThread(message);
        else if (message.kind === "print") output.push(message.bytes);
        else if (message.kind === "exit") end(() => resolve({ code: message.code, output: Buffer.concat(output) }));
        else {
          const { input, port, signal } = message;
          const answer = (bytes: Uint8Array | undefined): void => {
            port.postMessage(bytes);
            Atomics.store(signal, 0, 1);
            Atomics.notify(signal, 0);
          };
          run(["--generate"], input, true).then(({ output }) => answer(output), () => answer(undefined));
        }
      });
    };
    startThread();
  });

try {
  const { code } = await run(args, readFileSync(0), false);
  process.exit(code);
} catch (error) {
  console.error(`Error: the checker stopped too early: ${(error as Error).message}`);
  process.exit(2);
}
