# WebAssembly

The checker is a native program by default. It is also available as WebAssembly, which runs in a sandbox and on every system that has Node.js.

Use it for these reasons:

- You prefer not to run a native program from npm. The WebAssembly module can only call the functions that a few hundred lines of JavaScript provide.
- There is no native program for your system, as on Alpine Linux or Windows on ARM.

## Install

Install `@pure-program/checker-wasm` in the same version as `pure-program`:

::: code-group

```sh [pnpm]
pnpm add -D @pure-program/checker-wasm
```

```sh [npm]
npm install -D @pure-program/checker-wasm
```

```sh [Yarn]
yarn add -D @pure-program/checker-wasm
```

:::

The commands and the plugins for ESLint and Oxlint use the package if it is installed. No option is needed. To return to the native program, remove the package.

The native program is an optional dependency, so package managers still download it. They omit it if you install without optional dependencies.

## Permissions

The module has no access to the network, to other programs, or to environment variables, except those that control the format of the output. It has this access to files:

| Access | Files |
| --- | --- |
| Read | The repository, the directories of the projects that you name, and the targets of symbolic links in them, such as the store of pnpm |
| Write | The directory with the [cached effects](../libraries/index.md#analysis-during-a-check), and the output directory of `pure-program generate` |

Other files do not exist for the module. The repository is the directory with `.git` or the workspace. The access is defined in [`access.ts`](https://github.com/johannes-lindgren/pure-program/blob/main/packages/checker-wasm/src/access.ts), and all functions of the module in [`imports.ts`](https://github.com/johannes-lindgren/pure-program/blob/main/packages/checker-wasm/src/imports.ts).

The sandbox contains only the checker. The command itself, ESLint, and your `pure-program.config.ts` run in Node.js with all permissions.

## Limitations

The WebAssembly version reports the same errors as the native program, with these limitations:

- It takes about two to three times as long. On four cores, a project with 1,001 files took 6 seconds instead of 2.4. A small project takes about half a second longer.
- It cannot start [content mappers](../frameworks/content-mappers.md), so it cannot check projects with `.vue` or `.svelte` files.
- It does not support `--tsc`, which starts the official TypeScript.
- It can use up to 4 GB of memory, which limits the size of a project.
