import type { FunctionEffects, PuritySettings } from "@pure-program/analysis";

const PURE: FunctionEffects = { effects: [] };

/** It only keeps what it gets, or calls it later. */
const LATER: FunctionEffects = { effects: [], callbacks: { "*": { runs: "later" } } };

/** What the checker has to know about Vue, and what to take on trust. */
export const vue: PuritySettings = {
  effects: {
    vue: {
      // Importing it changes things, but nothing that matters to an app.
      import: PURE,
      // For `pure-modules`: a module can create these when it is imported.
      functions: {
        computed: LATER,
        defineAsyncComponent: LATER,
        defineComponent: LATER,
        markRaw: LATER,
        reactive: LATER,
        readonly: LATER,
        ref: LATER,
        shallowReactive: LATER,
        shallowReadonly: LATER,
        shallowRef: LATER,
      },
    },
  },
  reactive: {
    types: { "@vue/reactivity": "*", "@vue/runtime-core": "*" },
    functions: { "@vue/reactivity": ["toValue", "unref"] },
  },
};
