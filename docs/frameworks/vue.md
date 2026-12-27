# Vue

`pure-program check` reports type errors and unsafe code in `.vue` files, including templates, without `vue-tsc`.

## Set-up

TypeScript cannot read `.vue` files by itself. Since version 7.1, it supports content mappers, which are packages that translate other files to TypeScript. Install the one for Vue. It is an alpha release, so pin the version:

```sh
pnpm add -D --save-exact @vue/content-mapper@4.0.0-alpha.19
pnpm add -D @typescript/native@npm:typescript@~7.1.2 # Only if the project uses TypeScript 6
```

Add it to `tsconfig.json`:

```json
{ "contentMappers": [{ "package": "@vue/content-mapper" }] }
```

Extend the `vue` settings, which describe the Vue API:

```ts
// pure-program.config.ts
import { browser, defineConfig, vue, vueImports } from "pure-program";

export default defineConfig({
  effects: { platform: browser },
  extends: [vue],
  runExternalCode: true,
  check: [
    { rules: { "pure-modules": { allow: vueImports, scripts: [{ path: "src/main.ts" }] } } },
  ],
});
```

- `runExternalCode` permits the content mapper to run during the check. The equivalent for a single run is `pure-program check --runExternalCode`.
- `vueImports` permits the effects of importing Vue. It is needed only for the [`pure-modules`](../guide/pure-modules.md) rule.

## Reactive values

Reading a reactive value has the effect `readsReactive`, because the value can change. The checker recognizes refs, computed properties, props, and the results of `reactive` and similar functions by their type. A function that reads one is therefore not [pure](../guide/pure-functions.md):

```ts
const count = ref(0);

/** @pure */
const double = () => count.value * 2; // Error

/** @effects readsReactive */
const double = () => count.value * 2; // OK
```

Computed properties should read reactive values and have no other effects. The repository contains an example of an ESLint rule for this, [`pure-computed`](https://github.com/johannes-lindgren/pure-program/blob/main/packages/example-rules/src/pure-computed.ts):

```ts
const total = computed(() => items.value.length); // OK
const label = computed(() => `${clicks} clicks`); // Error: `clicks` can change, but is not reactive
```

## Single-file components

How a `.vue` file is checked depends on the part of the file:

| Part | Treatment |
| --- | --- |
| `<script setup>` | Fully checked. For `pure-modules`, only its imports count, because the rest runs for each component |
| `<script>` | Fully checked. For `pure-modules`, it runs on import |
| `<template>` | Checked for type errors and unsafe code. Effects, such as `{{ Date.now() }}`, are not reported |
| `<style>` | Ignored |

Scripts without `lang="ts"` are checked only for type errors and effects.

## Oxlint

The [Oxlint plugin](../guide/oxlint.md) reads the same config, so it needs no other settings for Vue. Oxlint shows errors only in scripts. An error in a template appears at the start of the first script, with its line and column in the message. Files without a script are not checked.

## ESLint

To show errors in the editor with ESLint, use the ESLint config `configs.vue` with the Vue parser:

```js
// eslint.config.js
import purity from "@pure-program/eslint-plugin";
import typescriptParser from "@typescript-eslint/parser";
import vueParser from "vue-eslint-parser";

export default [
  {
    files: ["src/**/*.{ts,vue}"],
    languageOptions: {
      parser: vueParser,
      parserOptions: {
        parser: typescriptParser,
        projectService: true,
        tsconfigRootDir: import.meta.dirname,
        extraFileExtensions: [".vue"],
      },
    },
    plugins: { "pure-program": purity },
    settings: {
      "pure-program": { ...purity.configs.vue.settings["pure-program"], runExternalCode: true },
    },
    rules: purity.configs.vue.rules,
  },
];
```

The effect rules read `.vue` files with the ESLint parser, and the correctness rules with the content mapper. ESLint does not report type errors in templates. For `pure-modules`, code in a plain `<script>` of an imported component is accepted only if it is a definition, such as `export default { ... }`.

## Limitations

Support for `.vue` files has these limitations:

- In templates, these are not detected: an unused result in `{{ log(1) }}`, an array that a component [mutates](../correctness/wider-types.md), and a ref that [changes after a check](../correctness/undone-checks.md), as in `v-if="user"`.
- [Suppression comments](../guide/checking.md#suppress-an-error) work in scripts, but not in templates. `<!-- @vue-ignore -->`, `<!-- @vue-expect-error -->`, and `<!-- @vue-skip -->` are errors, but ESLint does not report them.
- A variable that is mutated only in a template counts as constant.
- With `--tsc`, `no-unsafe-type-guard` and `no-unsafe-narrowing` do not check `.vue` files.
- In templates, `no-deprecated` reports deprecated properties, such as `api.oldName()`, but not deprecated names of the script itself.

The general [limitations of content mappers](./content-mappers.md#limitations) also apply.
