# Check a project

The `check` command reports all errors in a project:

```sh
pnpm pure-program check
```

The command combines `tsc --noEmit`, typed linting, and effect analysis. It has no stylistic rules. This is an example of its output, with one line for each error:

```
src/user.ts:3:14 Nothing checks that this has the type `User`. Check it in code, or give the value the right type where it is made. [no-assertion]
src/user.ts:8:9 Type 'string' is not assignable to type 'number'. (TS2322) [types]
src/cart.ts:12:7 This function must be `@pure`, but it calls `now` → `Date.now` (src/clock.ts:1). [require-pure]

3 problems in 214 files (2.1 s)
```

Each error ends with the name of its rule. See the [list of rules](../correctness/index.md).

## Output

In a terminal, errors have the format of `tsc`: the code is underlined, and related places are shown below it. This also applies to type errors:

```
src/cart.ts:12:15 - error require-pure: This function must be `@pure`, but it calls `now` → `Date.now`.

12 const total = () => now() - start;
                 ~~~~~~~~~~~~~~~~~~~

  src/clock.ts:1:26
    1 export const now = () => Date.now();
                               ~~~~~~~~
    This reads the clock.
```

Elsewhere, such as in a pipe or in CI, each error is one line. The `--pretty` and `--pretty false` options select the format. As in `tsc`, the environment variables `FORCE_COLOR` and `NO_COLOR` change the default.

## Files

The command reads `tsconfig.json` in the current directory, and the projects that it references. To check other projects, name their directories or config files:

```sh
pnpm pure-program check apps/shop apps/admin/tsconfig.json
```

The exit code is 1 if there are problems, and 2 if the check could not run.

## Rules

All rules except `pure-modules` and `strict-boolean-expressions` are enabled by default:

| Rule | Default | Reports |
| --- | --- | --- |
| `types` | Always on | Type errors, as in `tsc` |
| `require-pure` | On | Functions that do not match their [tag](./tags.md) |
| `forbidden-effects` | On | [Changes to global objects](./globals.md), such as `window.fetch = send` |
| `allowed-effects` | On | [Effects that a function may not have](./effects.md#restrict-effects-by-name) |
| `pure-modules` | Off | Modules with [side effects on import](./pure-modules.md) |
| `typescript-options` | On | Missing [compiler options](../correctness/typescript-options.md) |
| `strict-boolean-expressions` | Off | Conditions that are [also false for `0` or `""`](../correctness/overlooked-values.md#strict-boolean-expressions) |
| `no-any`, `no-floating-promises`, and 52 others | On | [Unsafe code](../correctness/index.md) |

## Configure rules

Set rules under `check` in [`pure-program.config.ts`](../reference/config.md). Paths are relative to the config file. If several entries match a file, the last one that sets a rule applies:

```ts
import { browser, componentsAndHooks, defineConfig, react, reactImports } from "pure-program";

export default defineConfig({
  effects: { platform: browser },
  extends: [react],
  check: [
    { rules: { "pure-modules": { allow: reactImports, scripts: [{ path: "src/main.tsx" }] }, "allowed-effects": [componentsAndHooks] } },
    { files: ["**/*.test.ts", "scripts"], ignores: "scripts/release", rules: { "no-any": false, "no-non-null": false } },
  ],
});
```

## Suppress an error

Name the rule in a comment on the same line or the line above, followed by the reason:

```ts
// pure-program-ignore no-assertion: validated by the server
const user = data as User;
```

A comment that suppresses nothing is itself an error. To suppress a rule in a whole file, use `// pure-program-ignore-file no-any: generated code`.

The [`--no-ignores`](./adopting.md#forbid-suppressions) option forbids these comments.

## Libraries

When the check needs the effects of a library function, it analyses the JavaScript of that library and caches the result. No setup is required, but the first run takes longer: 12 seconds for 120 libraries on four cores.

For projects in version control, generate [effect files](../libraries/index.md), commit them, and run `check --frozen` in CI, which reports missing and outdated files as errors.

## Repeated checks

The command stores the result for each project. If nothing has changed since then, the next run reports the stored result without checking the project again, usually in about 0.1 seconds.

A stored result is valid only if every file and directory that the check read is unchanged, including `tsconfig.json` files, the config, and the code of libraries. Files are compared by their contents, not by their modification dates. If a project has any change, all its files are checked again.

The results are stored in `node_modules/.cache/pure-program/results`, in the package where the command runs. To reuse them in CI, restore this directory from the previous run, at the same path.

For projects with [content mappers](../frameworks/content-mappers.md), such as Vue projects, the installed packages, the code of the mapper, and the files that it depends on must also be unchanged. Results are not stored for mappers with plugins, or with `--tsc`. To check everything regardless of stored results, use `--no-cache`.

## TypeScript version

The command has its own TypeScript implementation: [tsrs](https://github.com/oxc-project/tsrs), a Rust port of TypeScript 7.1 by the developers of Oxlint. Your project can therefore stay on TypeScript 6, for example for typescript-eslint.

tsrs produced the same results as the official compiler in all tests of this project, and is [several times faster](../reference/performance.md#type-aware-linting). To compare the two on your code, run `pure-program check --tsc`, which uses the official TypeScript 7.1.

## Platforms

The checker is a native program for macOS, Windows (x64), and Linux with glibc (x64 and arm64). On other systems, such as Alpine Linux, install the [WebAssembly version](./webassembly.md).

To see errors while editing, set up the [language server](./editors.md), or use the plugin for [Oxlint](./oxlint.md) or [ESLint](./eslint.md).
