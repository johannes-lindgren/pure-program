import type { PuritySettings } from "@pure-program/analysis";

/** What the checker has to know about Vue, and what to take on trust. */
export const vue: PuritySettings = {
  effects: {
    vue: {
      // Importing it changes things, but nothing that matters to an app.
      import: "pure",
      // For `pure-modules`: a module can create these when it is imported.
      functions: {
        computed: "pure",
        defineAsyncComponent: "pure",
        defineComponent: "pure",
        markRaw: "pure",
        reactive: "pure",
        readonly: "pure",
        ref: "pure",
        shallowReactive: "pure",
        shallowReadonly: "pure",
        shallowRef: "pure",
      },
    },
  },
  reactive: {
    types: { "@vue/reactivity": "*", "@vue/runtime-core": "*" },
    functions: { "@vue/reactivity": ["toValue", "unref"] },
  },
  later: {
    vue: [
      "computed",
      "defineAsyncComponent",
      "defineComponent",
      // These only keep what they get.
      "markRaw",
      "reactive",
      "readonly",
      "ref",
      "shallowReactive",
      "shallowReadonly",
      "shallowRef",
    ],
  },
};
