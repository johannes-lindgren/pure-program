# Platforms

The `effects.platform` setting names what your code runs on. It is required:

```ts
// pure-program.config.ts
import { browser, defineConfig } from "pure-program";

export default defineConfig({ effects: { platform: browser } });
```

There are three platforms:

| Platform | Examples of functions |
| --- | --- |
| `browser` | `document.querySelector`, `localStorage.getItem`, `requestAnimationFrame` |
| `node` | `process.exit`, `Buffer.from`, and functions of modules such as `node:path` and `node:crypto` |
| `cloudflare` | `HTMLRewriter`, and [bindings](https://developers.cloudflare.com/workers/runtime-apis/bindings/) such as `KVNamespace` and `D1Database` |

Each of them also lists the functions that all platforms have, such as `fetch` and `setTimeout`. A function that the platform does not list is `unknown`, which is an error where purity is required. The setting is not derived from `lib` or `types` in `tsconfig.json`.

The types of a platform are not included. Install `@types/node` for Node.js. For Cloudflare Workers, run `wrangler types` or install `@cloudflare/workers-types`.

## Contents of a platform

A platform is a plain object with three properties:

| Property | Content |
| --- | --- |
| `globals` | The effects of the functions that are available without an import, by name |
| `packages` | The effects of the functions in the modules of the platform, by import path |
| `build` | Which [build of a package](../libraries/index.md#builds-for-each-platform) is analysed: `"browser"`, `"node"`, or `"cloudflare"` |

This is an extract from `node`:

```ts
const node = {
  build: "node",
  globals: {
    "console.log": { effects: ["log"] },
    "process.exit": { effects: ["sideEffect", "throws"] },
    // ...
  },
  packages: {
    "node:path": { functions: { join: { effects: [] } /* ... */ } },
    // ...
  },
};
```

`globals` and `packages` have the same format as [`effects.globals`](./effects.md#custom-effects) and [`effects.packages`](../libraries/trust.md), which take precedence over the platform. The functions of JavaScript itself, such as `Math.random`, are built in and not part of a platform.

## Change a platform

To change a platform, copy it with the spread syntax. This example removes the effect of `console.debug` and adds a function of `node:fs`:

```ts
import { defineConfig, node, type Platform } from "pure-program";

const server: Platform = {
  ...node,
  globals: { ...node.globals, "console.debug": { effects: [] } },
  packages: {
    ...node.packages,
    "node:fs": { functions: { readFileSync: { effects: ["files", "throws"] } } },
  },
};

export default defineConfig({ effects: { platform: server } });
```

A function that you leave out is `unknown`. To describe a platform that is not included, write the object yourself.

## Combine platforms

Some code uses more than one platform, such as tests that run in Node.js with an emulated DOM. Combine the functions in one object:

```ts
const tests: Platform = {
  ...node,
  globals: { ...browser.globals, ...node.globals },
  packages: { ...browser.packages, ...node.packages },
};
```

Here, `build` comes from `node`.

`cloudflare` does not include the modules of Node.js. If a Worker uses the compatibility flag `nodejs_compat`, combine `cloudflare` with `node` in the same way.

## Set the platform of each project

If a `tsconfig.json` references projects that run on different platforms, name the config file of each project. Paths are relative to `pure-program.config.ts`:

```ts
import { browser, cloudflare, defineConfig, node } from "pure-program";

export default defineConfig({
  effects: {
    platform: {
      "tsconfig.dom.json": browser,
      "tsconfig.worker.json": cloudflare,
      "tsconfig.test.json": node,
    },
  },
});
```

Each project that contains files needs an entry. A project without one is an error.

## Functions with unknown effects

The functions of Node.js that access files, start processes, or use the network, such as those of `node:fs`, `node:child_process`, and `node:http`, are not described. They are `unknown`, and therefore errors where purity is required. To name their effects, declare them in the platform or under [`packages`](../libraries/trust.md):

```ts
effects: {
  platform: node,
  packages: {
    "node:fs": { functions: { readFileSync: { effects: ["files", "throws"] } } },
  },
},
```

To rename the effects of functions that are known and not imported, such as `process.exit`, use [`globals`](./effects.md#custom-effects).

## Limitations

A changed platform applies to your code. The functions that a library calls have the effects of the original platforms.

An entry for a listed function changes only its effects. Other facts about it, such as which arguments it retains and when it calls a callback, are built in and do not appear in the platform.

Two limitations apply if `platform` has one entry for each project:

- The files that [`generate`](../libraries/index.md#generate-effect-files) writes for libraries describe one platform. The first entry applies. `pure-program check` analyses the libraries of the other projects itself.
- The ESLint plugin does not analyse libraries, so it reports effect files for another platform as outdated.
