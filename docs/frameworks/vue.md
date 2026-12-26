# Vue, Svelte and others

TypeScript cannot read a file such as `Button.vue`. Since version 7.1, it can be given a **content mapper**: a package, usually made by the framework itself, that translates such a file to TypeScript. `pure-program check` uses the same ones. So it finds type errors in templates too, and reports everything where you wrote it, without `vue-tsc` or anything else that is made for one framework.

## Vue

Install Vue's mapper. It is still an alpha version, so pin it:

```sh
pnpm add -D --save-exact @vue/content-mapper@4.0.0-alpha.19
pnpm add -D @typescript/native@npm:typescript@~7.1.2 # Only if your project has TypeScript 6
```

Name it in the `tsconfig.json`:

```json
{ "contentMappers": [{ "package": "@vue/content-mapper" }] }
```

A content mapper runs code of a package. TypeScript only does that if you allow it, and so does the command:

```sh
pnpm pure-program check --runExternalCode
```

To allow it for every run, also for the rules about [correctness](../correctness/index.md) in ESLint, set `runExternalCode: true` in [`pure-program.config.ts`](../reference/config.md). That file is code that runs too, so this is no more of a risk. In ESLint, `settings: { "pure-program": { runExternalCode: true } }` does the same.

## Reactive values

Reading a ref is an [effect](../guide/effects.md) of its own, `readsReactive`, because it can change. Reactive values are recognized by their type: refs, computed properties, props, and the results of `reactive` and the like. This also works in a function with a parameter of type `Ref<number>`. Vue's types are in the settings `vue`. For another library, list its types, and any functions that only read such a value:

```ts
export default defineConfig({
  reactive: {
    types: { "@preact/signals-core": ["Signal", "ReadonlySignal"] },
  },
});
```

## Other frameworks

A mapper does not tell when code runs, which matters for [pure modules](../guide/pure-modules.md). If nothing else is known, all code in the file runs on import. The settings `vue` know better: `extends: [vue]`, with `import { vue } from "pure-program"`. What importing Vue does is [accepted separately](../guide/pure-modules.md#accept-effects). For another framework, you can write this yourself:

```ts
contentMappers: {
  "my-content-mapper": {
    extensions: [".card"], // If there are such files that nothing reads, that is an error
    notOnImport: /^<template>[^]*?^<\/template>/gm, // This code runs later. With a group, only the first group
    hidesErrors: /<!-- @card-ignore -->/g, // Comments of its own that turn off type errors get the error `no-ts-comment`
  },
},
```

## Good to know

- **No file is left out in silence.** It is an error if the mapper is missing, not allowed or fails, and if a declaration such as `declare module "*.vue"` hides that nothing reads a file.
- **You trust the mapper** to translate everything. What it adds itself is not checked, because it is not there when the program runs.
- **Scripts without types**, such as those without `lang="ts"`, only get type errors and the rules about effects.
- **Comments that accept an error** work in scripts, but not in HTML. There, `<!-- @vue-ignore -->`, `<!-- @vue-expect-error -->` and `<!-- @vue-skip -->` hide type errors, so they are errors themselves, as [`@ts-ignore`](../correctness/index.md) is.
- **What is not found in templates of Vue:** a call without a result in `{{ log(1) }}`, a list that a component [adds something to](../correctness/wider-types.md), and a ref that is [changed after it was checked](../correctness/undone-checks.md). No rule looks at what a template does while it is shown, such as `{{ Date.now() }}`. The [tests of the Vue example](https://github.com/johannes-lindgren/pure-program/tree/main/apps/vue-example/template-tests) have code for each rule.
- **With `--tsc`**, type guards and values that change after a check are not looked at in these files, because the official TypeScript cannot check a changed copy of them.
- **In ESLint**, type errors in templates are not shown, comments such as `<!-- @vue-ignore -->` are not found, and the rules about effects do not use the mapper. They need a parser that reads the file, such as `vue-eslint-parser`.
