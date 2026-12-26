# Platforms

The `effects.platform` setting names what your code runs on. It is required:

```ts
// pure-program.config.ts
import { browser, defineConfig } from "pure-program";

export default defineConfig({ effects: { platform: browser } });
```

There are three platforms, and each describes the effects of the functions that it provides:

| Platform | Examples |
| --- | --- |
| `browser` | `document.querySelector`, `localStorage.getItem`, `requestAnimationFrame` |
| `node` | `process.exit`, `Buffer.from`, and functions of modules such as `node:path` and `node:crypto` |
| `cloudflare` | `HTMLRewriter`, and [bindings](https://developers.cloudflare.com/workers/runtime-apis/bindings/) such as `KVNamespace` and `D1Database` |

Functions that all of them have, such as `fetch` and `setTimeout`, are known everywhere. A function of a platform that is not named is `unknown`, which is an error where purity is required. The setting is not derived from `lib` or `types` in `tsconfig.json`.

The types of a platform are not included. Install `@types/node` for Node.js. For Cloudflare Workers, run `wrangler types` or install `@cloudflare/workers-types`.

## Combine platforms

Some code uses more than one platform, such as tests that run in Node.js with an emulated DOM. Name each of them in an array:

```ts
export default defineConfig({ effects: { platform: [node, browser] } });
```

The first platform determines which [build of a package](../libraries/index.md#builds-for-each-platform) is analysed.

`cloudflare` does not include the modules of Node.js. If a Worker uses the compatibility flag `nodejs_compat`, set `platform: [cloudflare, node]`.

## Set the platform of each project

If a `tsconfig.json` references projects that run on different platforms, name the config file of each project. Paths are relative to `pure-program.config.ts`:

```ts
import { browser, cloudflare, defineConfig, node } from "pure-program";

export default defineConfig({
  effects: {
    platform: {
      "tsconfig.dom.json": browser,
      "tsconfig.worker.json": cloudflare,
      "tsconfig.test.json": [node, browser],
    },
  },
});
```

Each project that contains files needs an entry. A project without one is an error.

## Functions with unknown effects

The functions of Node.js that access files, start processes, or use the network, such as those of `node:fs`, `node:child_process`, and `node:http`, are not described. They are `unknown`, and therefore errors where purity is required. To name their effects, declare them under [`packages`](../libraries/trust.md):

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

Two limitations apply if `platform` has one entry for each project:

- The files that [`generate`](../libraries/index.md#generate-effect-files) writes for libraries describe one platform. The first entry applies. `pure-program check` analyses the libraries of the other projects itself.
- The ESLint plugin does not analyse libraries, so it reports effect files for another platform as outdated.
