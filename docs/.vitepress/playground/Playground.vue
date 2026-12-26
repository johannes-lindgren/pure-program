<script setup lang="ts">
import { withBase } from "vitepress";
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef } from "vue";
import { data } from "../../playground.data.mjs";
import type { Problem } from "./checker.ts";
import { connect, hasFailed, loading, type Client } from "./client.ts";
import type { Editor } from "./editor.ts";
import { EXAMPLES } from "./examples.js";

const { example } = defineProps<{ /** The name of one in examples.js. */ example: string }>();

/** Milliseconds without a change, after which the code is checked. */
const PAUSE = 250;

const found = EXAMPLES.find(({ name }) => name === example);
if (found === undefined) throw new Error(`The playground has no example "${example}"`);
const original = found.files;

const place = ref<HTMLElement>();
const files = shallowRef<Readonly<Record<string, string>>>(original);
const current = ref(Object.keys(original)[0]!);
const problems = shallowRef<Problem[]>([]);
const time = ref<number>();
const failure = ref<string>();
const isChecking = ref(true);
const hasEditor = ref(false);

let editor: Editor | undefined;
let client: Client | undefined;
let isRemoved = false;
let pause: ReturnType<typeof setTimeout> | undefined;

const isChanged = computed(() => Object.entries(original).some(([name, text]) => files.value[name] !== text));
const status = computed(() => {
  if (loading.value !== undefined) return loading.value;
  if (failure.value !== undefined) return failure.value;
  if (time.value === undefined) return "Checking…";
  const count = problems.value.length;
  return `${count === 0 ? "No errors" : count === 1 ? "1 error" : `${count} errors`} (${(time.value / 1000).toFixed(1)} s)`;
});
const countIn = (name: string): number => problems.value.filter(({ file }) => file === name).length;

const check = (isUrgent: boolean): void => {
  isChecking.value = true;
  client?.check({
    files: files.value,
    isUrgent,
    done: (outcome) => {
      isChecking.value = false;
      failure.value = "failure" in outcome ? outcome.failure : undefined;
      problems.value = "failure" in outcome ? [] : outcome.problems;
      if (!("failure" in outcome)) time.value = outcome.milliseconds;
      editor?.show(problems.value);
    },
  });
};
const changed = (name: string, text: string): void => {
  files.value = { ...files.value, [name]: text };
  isChecking.value = true;
  client?.forget();
  clearTimeout(pause);
  pause = setTimeout(() => check(true), PAUSE);
};
const open = (name: string): void => {
  current.value = name;
  editor?.open(name);
};
const reset = (): void => {
  clearTimeout(pause);
  files.value = original;
  editor?.replace(original);
  open(current.value);
  check(true);
};
const goTo = (problem: Problem): void => {
  if (problem.file !== undefined) current.value = problem.file;
  editor?.goTo(problem);
};

onMounted(async () => {
  client = connect(new URL(withBase("/checker.wasm.gz"), location.href).href, data.files);
  check(false);
  const { createEditor } = await import("./editor.ts");
  // The reader can have left the page meanwhile.
  if (isRemoved) return;
  // The editor measures its lines, which it cannot do while it is hidden.
  hasEditor.value = true;
  await nextTick();
  if (place.value === undefined) return;
  editor = createEditor(place.value, changed);
  editor.replace(files.value);
  editor.open(current.value);
  editor.show(problems.value);
});
onBeforeUnmount(() => {
  isRemoved = true;
  clearTimeout(pause);
  client?.close();
});
</script>

<template>
  <div class="playground">
    <div class="bar">
      <div class="files">
        <button v-for="(_, name) of files" :key="name" type="button" :aria-pressed="name === current" @click="open(name)">
          {{ name }}<span v-if="countIn(name) > 0" class="count" :aria-label="`${countIn(name)} errors`">{{ countIn(name) }}</span>
        </button>
      </div>
      <button v-if="isChanged" type="button" class="reset" @click="reset">Reset</button>
      <span class="status" :class="{ failed: hasFailed || failure, busy: isChecking }" role="status">{{ status }}</span>
    </div>
    <!-- The page has the same height before the editor is loaded. -->
    <pre v-if="!hasEditor" class="text">{{ files[current] }}</pre>
    <div v-show="hasEditor" ref="place" class="code"></div>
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
.playground { margin: 16px 0 24px; border: 1px solid var(--vp-c-divider); border-radius: 8px; overflow: hidden; }
.bar { display: flex; flex-wrap: wrap; column-gap: 16px; align-items: center; justify-content: flex-end; padding: 0 16px 0 8px; border-bottom: 1px solid var(--vp-c-divider); font-size: 13px; line-height: 20px; }
.files { display: flex; flex: 1; overflow-x: auto; }
.files button { padding: 10px 8px 8px; border-bottom: 2px solid transparent; font-family: var(--vp-font-family-mono); white-space: nowrap; color: var(--vp-c-text-2); }
.files button[aria-pressed="true"] { border-color: var(--vp-c-brand-1); color: var(--vp-c-text-1); }
.count { margin-left: 6px; padding: 0 6px; border-radius: 8px; font-size: 11px; color: var(--vp-c-danger-1); background: var(--vp-c-danger-soft); }
.reset { font-weight: 500; color: var(--vp-c-brand-1); }
.status { padding: 8px 0; color: var(--vp-c-text-2); font-variant-numeric: tabular-nums; }
.status.busy { opacity: 0.6; }
.status.failed { opacity: 1; color: var(--vp-c-danger-1); }
.code, .text { background: var(--vp-code-block-bg); }
.text { margin: 0; padding: 16px 0 16px 41px; overflow-x: auto; font-family: var(--vp-font-family-mono); font-size: 14px; line-height: 1.7; color: var(--vp-c-text-1); }
.problems { margin: 0; padding: 0; border-top: 1px solid var(--vp-c-divider); list-style: none; font-size: 14px; }
.problems li { margin: 0; padding: 12px 16px; }
.problems li + li { border-top: 1px solid var(--vp-c-divider); }
.problems p { margin: 4px 0 0; line-height: 22px; overflow-wrap: anywhere; }
.place, .rule, .problems a { font-family: var(--vp-font-family-mono); font-size: 13px; }
.place { margin-right: 12px; color: var(--vp-c-text-2); }
.place:hover { color: var(--vp-c-text-1); }

.code :deep(.cm-editor) { font-size: 14px; color: var(--vp-c-text-1); }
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
