/** One thread of the checker. `run.ts` starts it. */
import { writeSync } from "node:fs";
import { MessageChannel, parentPort, receiveMessageOnPort, workerData, type MessagePort } from "node:worker_threads";
import { Guard, type Access } from "./access.js";
import { createImports, type Host } from "./imports.js";

export interface ThreadData {
  module: WebAssembly.Module;
  memory: WebAssembly.Memory;
  access: Access;
  /** Where links lead: see `Guard`. */
  linked: SharedArrayBuffer;
  /** How many files and threads there have been. */
  counts: SharedArrayBuffer;
  args: readonly string[];
  env: readonly string[];
  input: Uint8Array;
  /** Whether what it prints is an answer to another thread. */
  isCaptured: boolean;
  /** Without it, this is the first thread. */
  start?: { id: number; argument: number };
}

/** What a thread asks the first one of Node.js for. */
export type Message =
  | { kind: "thread"; id: number; argument: number }
  | { kind: "exit"; code: number }
  | { kind: "print"; bytes: Uint8Array; signal: Int32Array }
  | { kind: "apart"; input: Uint8Array; port: MessagePort; signal: Int32Array };

const { module, memory, access, linked, counts, args, env, input, isCaptured, start } = workerData as ThreadData;
const send = (message: Message, transfer: MessagePort[] = []): void => parentPort!.postMessage(message, transfer);

const createSignal = (): Int32Array => new Int32Array(new SharedArrayBuffer(4));

/** Threads end when the process does. */
const waitForever = (): never => {
  for (;;) Atomics.wait(createSignal(), 0, 0);
};

/** Waits for a reader that is slow. */
const writeAll = (target: number, bytes: Uint8Array): void => {
  for (let done = 0; done < bytes.length; ) {
    try {
      done += writeSync(target, bytes, done);
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code !== "EAGAIN") throw error;
      Atomics.wait(createSignal(), 0, 0, 1);
    }
  }
};

const host: Host = {
  startThread: (argument) => {
    const id = Atomics.add(new Int32Array(counts), 1, 1) + 1;
    send({ kind: "thread", id, argument });
    return id;
  },
  exit: (code) => {
    send({ kind: "exit", code });
    return waitForever();
  },
  runApart: (input) => {
    const { port1, port2 } = new MessageChannel();
    const signal = createSignal();
    send({ kind: "apart", input, port: port2, signal }, [port2]);
    Atomics.wait(signal, 0, 0);
    const answer = receiveMessageOnPort(port1)?.message as Uint8Array | undefined;
    port1.close();
    return answer;
  },
  print: (target, bytes) => {
    if (!isCaptured) return writeAll(target, bytes);
    if (target !== 1) return;
    // Messages of two threads can arrive in another order, and the one that ends the program must not overtake this.
    const signal = createSignal();
    send({ kind: "print", bytes, signal });
    Atomics.wait(signal, 0, 0);
  },
};

const guard = new Guard(access, linked);
const instance = new WebAssembly.Instance(module, createImports({ memory, args, env, input, guard, files: new Int32Array(counts), host }));
const { _start: startProgram, wasi_thread_start: startThread } = instance.exports as Record<string, (...args: number[]) => void>;
if (start === undefined) {
  startProgram!();
  host.exit(0);
} else {
  startThread!(start.id, start.argument);
}
