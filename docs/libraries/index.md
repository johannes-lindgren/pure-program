# Effect files

An effect file describes the effects of a package, as a `.d.ts` file describes its types.

## Analysis during a check

`pure-program check` generates effect files automatically for the libraries that it needs. It reads the installed JavaScript, not the `.d.ts` files. Errors in a library are not reported, only their consequences for your code.

Effects that a package from npm declares for itself are ignored, because a package could otherwise disable the check for its own code. To trust such a file, name it [in the config](./trust.md).

The files are cached in the `node_modules` directory of the package that is checked. Each contains a digest of the analysed code, so a changed or patched library is analysed again. The results of [`no-wrong-declaration`](../correctness/wrong-declarations.md) are stored in the same directory.

To commit the files instead, set a directory in [`pure-program.config.ts`](../reference/config.md):

```ts
export default defineConfig({ effects: { platform: browser }, effectsFolder: "./effects" });
```

In CI, use `pure-program check --frozen`. Missing or outdated files are then errors, and nothing is written.

## Generate effect files

The ESLint plugin does not analyse libraries, so it needs effect files in the config. In a monorepo, they also save time for `check`, which otherwise analyses a library once for each package that uses it.

```sh
pnpm pure-program generate dayjs --out packages/effects
```

The command writes three files:

```
packages/effects/index.json      The effects of each library, by import path
packages/effects/index.d.ts      Type declarations
packages/effects/package.json    A package named `@repo/effects`, which you can rename
```

Import the package in [`pure-program.config.ts`](../reference/config.md):

```ts
import effects from "@repo/effects";
import { browser, defineConfig } from "pure-program";

export default defineConfig({ effects: { platform: browser, packages: effects } });
```

If the repository has only one package, use `--out effects`, and refer to the file by its path:

```ts
export default defineConfig({ effects: { platform: browser, packages: "./effects/index.json" } });
```

Afterwards, `--out` is not needed, because the command finds the files through the config:

```sh
pnpm pure-program generate dayjs   # One library, or an import path such as react-dom/client
pnpm pure-program generate --all   # Every imported library in `dependencies` that has no entry or an outdated one
```

`--all` covers the root package and all workspace packages, as listed in `pnpm-workspace.yaml` or under `workspaces` in `package.json`.

Commit the files. They refer to a [JSON Schema](https://json-schema.org), so editors can validate them. You can also write them by hand, or build them in TypeScript with the types `PackageEffects` and `LibraryEffects` from `pure-program`.

To import the package in the ESLint config, use `import effects from "@repo/effects" with { type: "json" }`.

## Updates

An entry applies only to the exact version of the library and its dependencies, and to the files that were analysed. After an update or a patch, the entry is outdated, and an error says so. Run `pure-program generate --all` to renew outdated entries.

If packages in the repository use different versions of a library, its entry contains a declaration for each. The version installed for the importing package applies.

## Corrections

If the analysis is wrong or incomplete, correct it [in the config](./trust.md), or edit the entry and add the version that you reviewed:

```json
"format": { "effects": [], "reviewed": "1.11.13" }
```

`generate` keeps such entries and stores its own result under `generated`, which supplies the fields that you omit. The entry becomes outdated with the next version. Use `"reviewed": "*"` to apply it to every version.

## Development code

Many libraries contain additional checks for development, which bundlers remove. The checker treats packages in the same way: it skips branches that cannot run if `process.env.NODE_ENV` is `"production"`, and uses the `production` condition of `exports`.

Set `productionOnly: false` to include development code, and run `generate` again.

Polyfills for features that all browsers have supported since 2020 are also skipped. In `typeof Map === "undefined" ? OwnMap : Map`, only `Map` counts.

In your own code, all branches count.

## Builds for each platform

A package can contain a different build for each platform. The `build` property of the [platform](../guide/platforms.md#contents-of-a-platform) in the config determines which one is analysed:

| Platform | Conditions in `exports` | Other fields |
| --- | --- | --- |
| `browser` | `browser`, `module`, `import` | `browser`, `module`, `main` |
| `node` | `node`, `import` | `main` |
| `cloudflare` | `workerd`, `worker`, `module`, `browser`, `import` | `browser`, `module`, `main` |

For `browser`, this is the file that Vite would include in a bundle. The builds can differ: the browser build of tslib is pure, but its Node.js build sets global variables. After a change of platform, run `generate` again.

## Reasons

For each effect of an import, the effect file stores one place in the library that causes it:

```json
"import": {
  "effects": ["timer"],
  "reasons": [{ "effect": "timer", "text": "calls `setInterval`", "file": "analytics/index.js", "line": 12 }]
}
```

Errors about the import quote the reason, as in "imports `analytics`, which calls `setInterval` (analytics/index.js:12)". The file can also belong to a dependency of the library. Reasons do not affect what is permitted: only `effects` counts.

## Hidden functions

A library can create an object whose `toString` or getter has an effect. Importing the library is pure as long as nothing calls that function. The effect file lists it under `hidden`, and using such an object where purity is required is an error.

## Limitations

Some libraries cannot be analysed, or only in part:

- **Constructor functions.** TypeScript 7 has no types for classes written as `function Box() {}` with `Box.prototype.open = ...`. Code that uses them is unknown, so [describe it by hand](./trust.md).
- **Yarn Plug'n'Play.** `check` and `generate` require `nodeLinker: node-modules`, because TypeScript 7 does not [support Plug'n'Play](https://github.com/microsoft/TypeScript/issues/63769). The effect rules of the ESLint plugin work with both.
- **Time.** ESLint may spend 10 seconds on each file, and `generate` two minutes on each library. What is not known by then is an error. To change the limit for ESLint, set `timeLimit`.
- **Memory.** The analysis of a library stops after it has worked out a million values for known arguments, so that a library with many nested calls cannot use up the memory. What is not known by then is an error. There is no such limit for your own code.
