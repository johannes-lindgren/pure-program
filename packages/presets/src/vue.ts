import type { PuritySettings, WrittenEffects } from "@pure-program/analysis";

/** It only keeps what it gets, or calls it later. */
const LATER: WrittenEffects = { effects: [], params: { "*": { runs: "later" } }, optional: true };

/** An attribute as HTML wants it. Tags with anything else are left out, so their code counts as run on import. */
const ATTRIBUTE = String.raw`\s+[^\s"'<>/=]+(?:\s*=\s*(?:"[^"]*"|'[^']*'|[^\s"'<>/=\x60]+))?`;

const SCRIPT = String.raw`<script(?=[\s/>])`;

const END_OF_SCRIPT = String.raw`</script(?=[\s>])`;

/** Any text without the start of a script. */
const NO_SCRIPT = `(?:(?!${SCRIPT})[^])*`;

/**
 * `<script setup>`, `<template>` and `<style>` do not run on import, but for each
 * component that is created. The first group has these.
 *
 * Others are only there to be left out. An ordinary script is one match, whatever
 * is in it, and nothing goes past the start of a script. So text that looks like
 * one of these, in a comment, a string or another block, cannot hide a script.
 */
const RUNS_LATER = new RegExp(
  [
    // Commented out.
    `<!--(?:(?!-->|${SCRIPT})[^]|${SCRIPT}[^]*?${END_OF_SCRIPT})*-->`,
    // Without content.
    String.raw`<script(?:${ATTRIBUTE})*(?:\s+|(?<=["']))/>`,
    [
      String.raw`(<script(?:${ATTRIBUTE})*\s+setup(?:=(?:"[^"]*"|'[^']*'))?(?:${ATTRIBUTE})*\s*>${NO_SCRIPT}?${END_OF_SCRIPT}`,
      // Up to the last end, because there can be others inside.
      String.raw`<template(?:${ATTRIBUTE})*\s*>${NO_SCRIPT}</template\s*>`,
      String.raw`<style(?:${ATTRIBUTE})*\s*>${NO_SCRIPT}?</style\s*>)`,
    ].join("|"),
    `${SCRIPT}[^]*?${END_OF_SCRIPT}`,
  ].join("|"),
  "g",
);

/**
 * For `allow` of the rule `pure-modules`: what importing Vue does. It sets global variables,
 * and there are parts of it that the checker cannot follow, which is `unknown`.
 */
export const vueImports = [{ path: "vue", effects: ["sideEffect", "unknown"] }] as const;

/** What the checker has to know about Vue, and what to take on trust. */
export const vue: PuritySettings = {
  effects: {
    packages: {
      vue: {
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
  },
  contentMappers: { "@vue/content-mapper": { extensions: [".vue"], notOnImport: RUNS_LATER, hidesErrors: /<!--\s*@vue-(?:ignore|expect-error|skip)\b[^]*?-->/g } },
  reactive: {
    types: { "@vue/reactivity": "*", "@vue/runtime-core": "*" },
    functions: { "@vue/reactivity": ["toValue", "unref"] },
  },
};
