# Effect files

An effect file describes the effects of a package, as a `.d.ts` file describes its types.

## Generate effect files

Generate the effect files, commit them, and require in CI that they are [up to date](#check-the-files-in-ci). Changes in the effects of a library are then visible in code review. The ESLint plugin requires these files, because it does not analyse libraries. In a monorepo, they also save time for `check`, which otherwise analyses a library once for each package that uses it.

```sh
pnpm pure-program generate --all --out packages/effects
```

The command writes a directory for each import path, with a file for each version of the library, and a module that refers to these files:

```
packages/effects/clsx/2.1.1-85cac341.json
packages/effects/react-dom/client/19.3.1-f5b48d77.json
packages/effects/index.js        The effect files, by import path and version
packages/effects/index.d.ts      Type declarations
packages/effects/package.json    A package named `@repo/effects`, which you can rename
```

The name of a file contains the version and the start of a digest of the [analysed code](#updates). `generate` deletes files that no installed version uses, unless you [corrected](#corrections) a library that is not installed any more.

Import the package in [`pure-program.config.ts`](../reference/config.md):

```ts
import effects from "@repo/effects";
import { browser, defineConfig } from "pure-program";

export default defineConfig({ effects: { platform: browser, packages: effects } });
```

The module contains the locations of the files, not the effects. The checker opens only the files of libraries whose effects it needs:

```js
export default {
  "clsx": {
    "2.1.1": { kind: "file", url: new URL("./clsx/2.1.1-85cac341.json", import.meta.url) },
  },
};
```

`generate` replaces the module each time. If it has a merge conflict, run `generate` again. To describe a library yourself, [add to the object](./trust.md) in the config.

If the repository has only one package, use `--out effects`, and import the module by its path:

```ts
import effects from "./effects/index.js";
```

Afterwards, `--out` is not needed, because the command finds the module through the config:

```sh
pnpm pure-program generate dayjs   # One library, or an import path such as react-dom/client
pnpm pure-program generate --all   # Every imported library in `dependencies` that has no file or an outdated one
```

`--all` covers the root package and all workspace packages, as listed in `pnpm-workspace.yaml` or under `workspaces` in `package.json`.

The files refer to a [JSON Schema](https://json-schema.org), so editors can validate them.

## Check the files in CI

With `--frozen`, `check` reports missing and outdated files as errors, and writes nothing:

```sh
pnpm pure-program check --frozen
```

It considers only the libraries whose effects the check needs, and ignores the [cache](#analysis-during-a-check).

After an update of dependencies, run `pure-program generate --all`, and commit the result. Do not run it in a `postinstall` script: CI would then renew the files before `check --frozen` compares them.

## Updates

Each file contains digests of the code that was analysed, in the library and in its dependencies. The digests determine whether the file applies to the installed code:

- A new version with the same code needs no update, so one file can apply to several versions.
- Any change to the analysed code makes the file outdated, even if the version is the same, as with a patch. An error says so, and `pure-program generate --all` replaces it.

The digests also cover the fields of `package.json` that determine which file an import loads, such as `exports`. The version in the name of a file, and those inside, are for information. They can be older than the installed ones. There is one exception: if no file of a dependency was analysed, its version must match.

If packages in the repository use versions of a library with different code, the directory of the library contains a file for each. The one that matches the code installed for the importing package applies.

## Corrections

If the analysis is wrong or incomplete, correct it [in the config](./trust.md), or edit the file and add the version that you reviewed:

```json
"format": { "effects": [], "reviewed": "1.11.13" }
```

The correction applies to the code that the file describes, and does not change the name of the file. `generate` keeps it, and stores its own result under `generated`, which supplies the fields that you omit. It also replaces the version with the digest of the reviewed code:

```json
"reviewed": { "version": "1.11.13", "digest": "sha256-…" }
```

When the code of the library or its dependencies changes, the correction is outdated, and `generate` lists it. Review it again, and set `reviewed` to the installed version. Use `"reviewed": "*"` to apply it to all code.

## Analysis during a check

Without effect files, `pure-program check` analyses the libraries that it needs. It reads the installed JavaScript, not the `.d.ts` files. Errors in a library are not reported, only their consequences for your code.

Effects that a package from npm declares for itself are ignored, because a package could otherwise disable the check for its own code. To trust such effects, declare them [in the config](./trust.md).

The results are cached in the `node_modules` directory of the package that is checked, and apply as long as the analysed code is unchanged. The results of [`no-wrong-declaration`](../correctness/wrong-declarations.md) are stored in the same directory.

If you use only `check`, you can commit these results instead of generating the files. Set a directory in [`pure-program.config.ts`](../reference/config.md):

```ts
export default defineConfig({ effects: { platform: browser }, effectsFolder: "./effects" });
```

`check` then writes the files there, and `check --frozen` requires them.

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
