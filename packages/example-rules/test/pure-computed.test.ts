import { relative } from "node:path";
import { RuleTester } from "@typescript-eslint/rule-tester";
import { afterAll, describe, it } from "vitest";
import { browser, vue } from "@pure-program/presets";
import plugin from "../src/index.js";

RuleTester.afterAll = afterAll;
RuleTester.describe = describe;
RuleTester.it = it;

const tester = new RuleTester({
  languageOptions: {
    parserOptions: { project: "./tsconfig.cases.json", tsconfigRootDir: import.meta.dirname },
  },
  settings: { "pure-program": { ...vue, effects: { ...vue.effects, platform: browser } } } as unknown as Record<string, unknown>,
});

// Messages have paths relative to the working directory of the rule tester, which is the root.
const file = relative("/", `${import.meta.dirname}/file.ts`).replaceAll("\\", "/");

const imports = `import * as Vue from "vue";
  import { computed, reactive, readonly, ref, shallowReactive, shallowRef, toRef, toRefs, toValue, unref } from "vue";
  import type { ComputedRef, MaybeRefOrGetter, Reactive, Ref } from "vue";
  const count = ref(1);
  const state = reactive({ user: { name: "a", tags: ["b"] }, list: [{ n: 1 }] });
`;
const reports = (code: string, ...reasons: string[]) => ({
  code: imports + code,
  errors: reasons.map((reason) => ({
    messageId: "notPure" as const,
    data: { reason: reason.replace(/@(\d+)/, (_, line) => `(${file}:${Number(line) + 5})`) },
  })),
});

tester.run("pure-computed", plugin.rules["pure-computed"], {
  valid: [
    // Reactive values of each kind.
    `computed(() => count.value * 2);`,
    `const double = computed(() => count.value * 2); computed(() => double.value + 1);`,
    `const names = shallowRef(["a"]); computed(() => names.value.length);`,
    `computed(() => state.user.name + state.user.tags.join() + state.list.map(({ n }) => n).join());`,
    `computed(() => { const { user } = state; return user.name; });`,
    `const view = readonly(state); computed(() => view.user.name);`,
    `const flat = shallowReactive({ n: 1 }); computed(() => flat.n);`,
    `const { user } = toRefs(state); computed(() => user.value.name);`,
    `const name = toRef(state.user, "name"); computed(() => name.value);`,
    `computed(() => unref(count) + toValue(count));`,
    `computed(() => toValue(() => 1));`,
    `const items = reactive(new Map([["a", 1]])); computed(() => items.get("a"));`,

    // Reactive values that something else changes.
    `const change = () => { count.value++; state.user.name = "b"; state.list.push({ n: 2 }); };
     computed(() => count.value + state.user.name + state.list.length);`,

    // Through functions.
    `const double = () => count.value * 2; computed(() => double());`,
    `const useDouble = (n: Ref<number>) => computed(() => n.value * 2);`,
    `const useName = (user: Reactive<{ name: string }>) => computed(() => user.name);`,
    `const useValue = (n: MaybeRefOrGetter<number>) => computed(() => toValue(n));`,

    // Values that do not change.
    `const rate = 0.25; const names = ["a"]; names.push("b"); computed(() => names.length * rate);`,
    `computed(() => { const copy = [...state.list]; copy.sort((a, b) => a.n - b.n); return copy; });`,

    `computed(() => typeof window === "undefined" ? 0 : Node.TEXT_NODE);`,

    // Only the getter is checked.
    `computed({ get: () => count.value, set: (n) => { count.value = n; console.log(n); } });`,

    // Another function with this name.
    `const own = { computed: (f: () => void) => f }; own.computed(() => console.log(1));`,
  ].map((code) => imports + code),

  invalid: [
    reports(`computed(() => { if (count.value > 1) throw new Error("no"); return 1; });`, "throws `new Error(\"no\")` @1"),
    reports(`computed(() => console.log(count.value));`, "calls `console.log` @1"),
    reports(`computed(() => { count.value++; return 1; });`, "assigns to `count.value` @1"),
    reports(`computed(() => state.list.sort());`, "calls `state.list.sort` @1"),
    reports(`Vue.computed(() => Math.random());`, "calls `Math.random` @1"),
    reports(`computed({ get: () => Date.now(), set: () => {} });`, "calls `Date.now` @1"),
    reports(`const log = () => console.log(1);\ncomputed(() => log());`, "calls `log` → `console.log` @1"),

    reports(
      `let clicks = 0; const click = () => { clicks++; };\ncomputed(() => { clicks = 0; return 1; });`,
      "assigns to `clicks` @2",
    ),

    // Values that change without Vue knowing.
    reports(
      `let clicks = 0; const click = () => { clicks++; };\ncomputed(() => clicks);`,
      "reads `clicks`, which can change @2",
    ),
    reports(
      `const cache = { n: 1 }; const change = () => { cache.n = 2; };\ncomputed(() => cache.n);`,
      "reads `cache`, which can change @2",
    ),
    reports(
      `const names = ["a"]; const add = () => { names.push("b"); };\nconst size = () => names.length;\ncomputed(() => size());`,
      "calls `size`, which reads `names`, which can change @2",
    ),

    reports(`computed(() => window.innerWidth);`, "reads `window.innerWidth`, which can change @1"),

    // Several reasons at once.
    reports(
      `let clicks = 0; const click = () => { clicks++; };\ncomputed(() => { console.log(1); return clicks; });`,
      "calls `console.log` @2",
      "reads `clicks`, which can change @2",
    ),
    reports(
      `declare const unknown: () => number;\ncomputed(() => unknown());`,
      "uses a function that cannot be traced: `unknown` @2",
    ),
  ],
});
