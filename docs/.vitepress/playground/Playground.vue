<script setup lang="ts">
import { withBase } from "vitepress";
import { computed, onBeforeUnmount, onMounted, ref, shallowRef } from "vue";
import { data } from "../../playground.data.mjs";
import type { Problem } from "./checker.ts";
import type { Answer, Request } from "./checker.worker.ts";
import type { Editor } from "./editor.ts";
import { EXAMPLES } from "./examples.js";

/** Milliseconds without a change, after which the code is checked. */
const PAUSE = 250;
/** Milliseconds. A check takes less than a second, so after this one, the checker starts again. */
const LIMIT = 30_000;

const place = ref<HTMLElement>();
const selected = ref(0);
const files = shallowRef<Record<string, string>>({ ...EXAMPLES[0]!.files });
const current = ref(Object.keys(files.value)[0]!);
const problems = shallowRef<Problem[]>([]);
const progress = ref<{ loaded: number; total: number }>();
const time = ref<number>();
const failure = ref<string>();
const isReady = ref(false);
const isChecking = ref(false);

let editor: Editor | undefined;
let worker: Worker | undefined;
let lastId = 0;
/** Whether the code has changed since the check that is running. */
let isWaiting = false;
let isRemoved = false;
let pause: ReturnType<typeof setTimeout> | undefined;
let limit: ReturnType<typeof setTimeout> | undefined;

const status = computed(() => {
  if (failure.value !== undefined) return failure.value;
  if (!isReady.value) {
    const { loaded = 0, total = 0 } = progress.value ?? {};
    const megabytes = (bytes: number): string => (bytes / 1e6).toFixed(1);
    if (loaded === 0) return "Loading the checker…";
    return loaded < total ? `Loading the checker… ${megabytes(loaded)} of ${megabytes(total)} MB` : "Starting the checker…";
  }
  if (time.value === undefined) return "Checking…";
  const count = problems.value.length;
  return `${count === 0 ? "No errors" : count === 1 ? "1 error" : `${count} errors`} (${(time.value / 1000).toFixed(1)} s)`;
});
const countIn = (name: string): number => problems.value.filter(({ file }) => file === name).length;

const send = (request: Request): void => worker?.postMessage(request);

const check = (): void => {
  if (!isReady.value) return;
  if (isChecking.value) {
    isWaiting = true;
    return;
  }
  isWaiting = false;
  isChecking.value = true;
  limit = setTimeout(() => {
    start();
    failure.value = "The check took too long and was stopped.";
  }, LIMIT);
  send({ kind: "check", id: ++lastId, files: files.value });
};

const receive = ({ data: answer }: MessageEvent<Answer>): void => {
  if (answer.kind === "progress") {
    progress.value = answer;
    return;
  }
  if (answer.kind === "ready") {
    isReady.value = true;
    check();
    return;
  }
  clearTimeout(limit);
  isChecking.value = false;
  if (answer.kind === "failed") {
    failure.value = answer.message;
    problems.value = [];
    editor?.show([]);
  } else if (answer.id === lastId && !isWaiting) {
    // Otherwise, the places are those of older code.
    failure.value = undefined;
    time.value = answer.milliseconds;
    problems.value = answer.problems;
    editor?.show(answer.problems);
  }
  if (isWaiting) check();
};

const start = (): void => {
  worker?.terminate();
  clearTimeout(limit);
  isReady.value = false;
  isChecking.value = false;
  worker = new Worker(new URL("./checker.worker.ts", import.meta.url), { type: "module" });
  worker.addEventListener("message", receive);
  worker.addEventListener("error", () => (failure.value = "The checker cannot run in this browser."));
  send({ kind: "load", url: new URL(withBase("/checker.wasm.gz"), location.href).href, libraries: data.files });
};

const changed = (name: string, text: string): void => {
  files.value = { ...files.value, [name]: text };
  // An answer that is still to come is about older code.
  isWaiting = isChecking.value;
  clearTimeout(pause);
  pause = setTimeout(check, PAUSE);
};
const open = (name: string): void => {
  current.value = name;
  editor?.open(name);
};
const choose = (): void => {
  files.value = { ...EXAMPLES[selected.value]!.files };
  problems.value = [];
  time.value = undefined;
  failure.value = undefined;
  editor?.replace(files.value);
  open(Object.keys(files.value)[0]!);
  check();
};
const goTo = (problem: Problem): void => {
  if (problem.file !== undefined) current.value = problem.file;
  editor?.goTo(problem);
};

onMounted(async () => {
  start();
  const { createEditor } = await import("./editor.ts");
  // The reader can have left the page meanwhile.
  if (isRemoved || place.value === undefined) return;
  editor = createEditor(place.value, changed);
  editor.replace(files.value);
  editor.open(current.value);
  editor.show(problems.value);
});
onBeforeUnmount(() => {
  isRemoved = true;
  clearTimeout(pause);
  clearTimeout(limit);
  worker?.terminate();
});
</script>

<template>
  <div class="playground">
    <div class="bar">
      <label>
        Example
        <select v-model="selected" @change="choose">
          <option v-for="({ name }, index) of EXAMPLES" :key="name" :value="index">{{ name }}</option>
        </select>
      </label>
      <span class="status" :class="{ failed: failure, busy: isChecking }" role="status">{{ status }}</span>
    </div>
    <div class="files">
      <button v-for="(_, name) of files" :key="name" type="button" :aria-pressed="name === current" @click="open(name)">
        {{ name }}<span v-if="countIn(name) > 0" class="count" :aria-label="`${countIn(name)} errors`">{{ countIn(name) }}</span>
      </button>
    </div>
    <div ref="place" class="code"></div>
    <ul v-if="problems.length > 0" class="problems">
      <li v-for="(problem, index) of problems" :key="index">
        <button v-if="problem.file" type="button" class="place" @click="goTo(problem)">{{ problem.file }}:{{ problem.line }}:{{ problem.column }}</button>
        <a v-if="data.pages[problem.rule]" :href="withBase(data.pages[problem.rule])" target="_blank">{{ problem.rule }}</a>
        <span v-else class="rule">{{ problem.rule }}</span>
        <p>
          <template v-for="(part, at) of problem.message.split('`')" :key="at"><code v-if="at % 2 === 1">{{ part }}</code><template v-else>{{ part }}</template></template>
        </p>
      </li>
    </ul>
  </div>
</template>

<style scoped>
.playground { margin: 24px 0; border: 1px solid var(--vp-c-divider); border-radius: 8px; overflow: hidden; }
.bar { display: flex; flex-wrap: wrap; gap: 8px 16px; align-items: center; justify-content: space-between; padding: 12px 16px; font-size: 14px; }
.bar label { display: flex; gap: 8px; align-items: center; min-width: 0; color: var(--vp-c-text-2); }
.bar select { min-width: 0; padding: 4px 28px 4px 10px; border: 1px solid var(--vp-c-divider); border-radius: 6px; color: var(--vp-c-text-1); background: var(--vp-c-bg) url('data:image/svg+xml,%3Csvg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="gray" stroke-width="2"%3E%3Cpath d="m6 9 6 6 6-6"/%3E%3C/svg%3E') no-repeat right 8px center / 14px; }
.status { color: var(--vp-c-text-2); font-variant-numeric: tabular-nums; }
.status.busy { opacity: 0.6; }
.status.failed { color: var(--vp-c-danger-1); }
.files { display: flex; overflow-x: auto; padding: 0 8px; border-bottom: 1px solid var(--vp-c-divider); }
.files button { padding: 8px; border-bottom: 2px solid transparent; font-family: var(--vp-font-family-mono); font-size: 13px; color: var(--vp-c-text-2); }
.files button[aria-pressed="true"] { border-color: var(--vp-c-brand-1); color: var(--vp-c-text-1); }
.count { margin-left: 6px; padding: 0 6px; border-radius: 8px; font-size: 11px; color: var(--vp-c-danger-1); background: var(--vp-c-danger-soft); }
.code { min-height: 280px; background: var(--vp-code-block-bg); }
.problems { margin: 0; padding: 0; border-top: 1px solid var(--vp-c-divider); list-style: none; font-size: 14px; }
.problems li { margin: 0; padding: 12px 16px; }
.problems li + li { border-top: 1px solid var(--vp-c-divider); }
.problems p { margin: 4px 0 0; line-height: 22px; overflow-wrap: anywhere; }
.place, .rule, .problems a { font-family: var(--vp-font-family-mono); font-size: 13px; }
.place { margin-right: 12px; color: var(--vp-c-text-2); }
.place:hover { color: var(--vp-c-text-1); }

.code :deep(.cm-editor) { min-height: 280px; font-size: 14px; color: var(--vp-c-text-1); }
.code :deep(.cm-editor.cm-focused) { outline: 2px solid var(--vp-c-brand-1); outline-offset: -2px; }
.code :deep(.cm-scroller) { font-family: var(--vp-font-family-mono); line-height: 1.7; }
.code :deep(.cm-content) { padding: 16px 0; caret-color: var(--vp-c-text-1); }
.code :deep(.cm-cursor) { border-color: var(--vp-c-text-1); }
.code :deep(.cm-gutters) { padding-left: 8px; border: 0; color: var(--vp-c-text-3); background: transparent; }
.code :deep(.cm-selectionBackground), .code :deep(.cm-focused .cm-selectionBackground) { background: var(--vp-c-default-3) !important; }
.code :deep(.cm-tooltip) { max-width: min(560px, 90vw); border: 1px solid var(--vp-c-divider); border-radius: 6px; color: var(--vp-c-text-1); background: var(--vp-c-bg-elv); }
.code :deep(.cm-diagnostic) { padding: 8px 12px; font-family: var(--vp-font-family-base); line-height: 20px; }
.code :deep(.cm-diagnosticSource) { font-family: var(--vp-font-family-mono); opacity: 1; color: var(--vp-c-text-2); }
/* The colours of the other code in the documentation */
.code { --keyword: #d73a49; --string: #032f62; --name: #6f42c1; --value: #005cc5; --comment: #6a737d; }
.dark .code { --keyword: #f97583; --string: #9ecbff; --name: #b392f0; --value: #79b8ff; --comment: #8b949e; }
.code :deep(:is(.tok-keyword, .tok-operator)) { color: var(--keyword); }
.code :deep(:is(.tok-string, .tok-string2)) { color: var(--string); }
.code :deep(:is(.tok-typeName, .tok-className, .tok-definition)) { color: var(--name); }
.code :deep(:is(.tok-number, .tok-bool, .tok-atom)) { color: var(--value); }
.code :deep(.tok-comment) { color: var(--comment); }
</style>
