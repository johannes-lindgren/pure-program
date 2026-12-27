/** The one checker that all editors of the page share. It checks their code one after the other. */
import { computed, ref, shallowRef } from "vue";
import type { Problem } from "./checker.ts";
import type { Answer, Request } from "./checker.worker.ts";

export type Outcome = { problems: Problem[]; milliseconds: number } | { failure: string };
type Files = Readonly<Record<string, string>>;
interface Task {
  files: Files;
  /** Whether somebody has just changed it, and does not want to wait for the others. */
  isUrgent: boolean;
  done(outcome: Outcome): void;
}

/** Milliseconds. A check takes less than a second, so after this one, the checker starts again. */
const LIMIT = 30_000;

const isReady = ref(false);
const failure = ref<string>();
const progress = shallowRef<{ loaded: number; total: number }>();

/** What to show until the checker is there. */
export const loading = computed(() => {
  if (failure.value !== undefined) return failure.value;
  if (isReady.value) return undefined;
  const { loaded = 0, total = 0 } = progress.value ?? {};
  const megabytes = (bytes: number): string => (bytes / 1e6).toFixed(1);
  if (loaded === 0) return "Loading the checker…";
  return loaded < total ? `Loading the checker… ${megabytes(loaded)} of ${megabytes(total)} MB` : "Starting the checker…";
});
export const hasFailed = computed(() => failure.value !== undefined);

let worker: Worker | undefined;
let source: Extract<Request, { kind: "load" }> | undefined;
let limit: ReturnType<typeof setTimeout> | undefined;
let users = 0;
/** The files that code with Vue needs. They are large, so only pages with such code load them. */
let vue: Files | undefined;
let loadingVue: Promise<void> | undefined;
let hasSentVue = false;
let lastId = 0;
let running: { key: symbol; task: Task } | undefined;
/** The newest code of each editor that waits for its turn. */
const waiting = new Map<symbol, Task>();

const usesVue = ({ files }: Task): boolean => Object.keys(files).some((name) => name.endsWith(".vue"));

const loadVue = async (): Promise<void> => {
  try {
    // VitePress replaces the module by one with its data.
    vue = ((await import("../../playground-vue.data.mjs")) as unknown as { data: Files }).data;
    next();
  } catch {
    loadingVue = undefined;
    for (const [key, task] of [...waiting].filter(([, task]) => usesVue(task))) {
      waiting.delete(key);
      task.done({ failure: "The files for Vue cannot be downloaded." });
    }
  }
};

const send = (request: Request): void => worker?.postMessage(request);

const next = (): void => {
  if (!isReady.value || running !== undefined) return;
  const all = [...waiting].filter(([, task]) => vue !== undefined || !usesVue(task));
  const first = all.find(([, { isUrgent }]) => isUrgent) ?? all[0];
  if (first === undefined) return;
  const [key, task] = first;
  waiting.delete(key);
  running = { key, task };
  limit = setTimeout(() => {
    start();
    finish({ failure: "The check took too long and was stopped." });
  }, LIMIT);
  const isFirstWithVue = usesVue(task) && !hasSentVue;
  hasSentVue ||= isFirstWithVue;
  send({ kind: "check", id: ++lastId, files: task.files, vue: isFirstWithVue ? vue : undefined });
};

const finish = (outcome: Outcome): void => {
  clearTimeout(limit);
  const ended = running;
  running = undefined;
  // Otherwise, the places are those of older code.
  if (ended !== undefined && !waiting.has(ended.key)) ended.task.done(outcome);
  next();
};

const receive = ({ data: answer }: MessageEvent<Answer>): void => {
  if (answer.kind === "progress") progress.value = answer;
  else if (answer.kind === "ready") {
    isReady.value = true;
    next();
  } else if (answer.kind === "checked") finish(answer);
  else if (isReady.value) finish({ failure: answer.message });
  else failure.value = answer.message;
};

const stop = (): void => {
  worker?.terminate();
  clearTimeout(limit);
  isReady.value = false;
  hasSentVue = false;
  failure.value = undefined;
};
const start = (): void => {
  stop();
  worker = new Worker(new URL("./checker.worker.ts", import.meta.url), { type: "module" });
  worker.addEventListener("message", receive);
  worker.addEventListener("error", () => (failure.value = "The checker cannot run in this browser."));
  if (source !== undefined) send(source);
};

export interface Client {
  check(task: Task): void;
  /** What an answer would be about has changed, although the new code is not complete yet. */
  forget(): void;
  close(): void;
}

/** The first editor loads the checker, and the last one stops it. */
export const connect = (url: string, libraries: Files): Client => {
  const key = Symbol();
  if (users++ === 0) {
    source = { kind: "load", url, libraries };
    start();
  }
  const forget = (): void => {
    waiting.delete(key);
    if (running?.key === key) running.task = { ...running.task, done: () => {} };
  };
  return {
    check: (task) => {
      waiting.delete(key);
      waiting.set(key, task);
      if (usesVue(task)) loadingVue ??= loadVue();
      next();
    },
    forget,
    close: () => {
      forget();
      if (--users > 0) return;
      stop();
      running = undefined;
    },
  };
};
