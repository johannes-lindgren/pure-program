# Effect files

An effect file says what the functions of a package do, as a `.d.ts` file does for types. It is read instead of the code of the package, which would take too long each time.

## Effects during a check

`pure-program check` makes effect files itself for the libraries that it needs to know about, unless the config already has one that fits. It reads the JavaScript that is installed, not the `.d.ts` files. An error in a library is never reported, only what it means for your code. What a package from npm says about its own effects is ignored, because then a package could turn off the check for itself. To trust it anyway, name its file [in the config](./trust.md).

The files go to a cache in the `node_modules` folder of the package where the command runs, so that no package changes files of another one or of the root. Each has a digest of all code that was read. If that is different, for instance because someone patched the library, the check reads it again.

To commit the files instead, name a folder in [`pure-program.config.ts`](../reference/config.md):

```ts
export default defineConfig({ effectsFolder: "./effects" });
```

Then `pure-program check --frozen` makes sure in CI that they are up to date: what is missing or old is an error, and nothing is written.

## Libraries from npm

ESLint only reads effect files that the config has. They also save time in a repository with many packages, because `check` would read a library once for each package that uses it. When a file imports a library without an effect file, the error names the command to run. The first time, say where the files go:

```sh
pnpm pure-program generate dayjs --out packages/effects
```

```
packages/effects/index.json      What the functions of each library do, by import path
packages/effects/index.d.ts      Its types
packages/effects/package.json    An ordinary package, `@repo/effects`
```

You can give the package another name. Import it in [`pure-program.config.ts`](../reference/config.md), in the root or in each package that needs it, as you would share a config of ESLint:

```ts
import effects from "@repo/effects";
import { defineConfig } from "pure-program";

export default defineConfig({ effects });
```

In a repository with one package, use `--out effects`, and name the file instead, from the folder of the config:

```ts
export default defineConfig({ effects: "./effects/index.json" });
```

The command then finds the folder through the config, so it does not need `--out` again:

```sh
pnpm pure-program generate dayjs        # One library, or an import path such as react-dom/client
pnpm pure-program generate --all        # Every library in `dependencies` that your code imports, if it has no entry or an old one
```

`--all` looks at the packages in `pnpm-workspace.yaml`, or under `workspaces` in `package.json`, and at the root. For each of them, it takes what the code imports and `dependencies` lists. So one run fills the file for the whole repository.

Commit the files. The JSON names a [JSON Schema](https://json-schema.org), which comes with `pure-program`, so that an editor explains the fields and marks mistakes. Nothing depends on how the file is made: `effects` takes any object of the type `Effects`, which `pure-program` exports, with `LibraryEffects` for one library, or the path of a JSON file. A mistake in it is an error.

In the config of ESLint itself, which Node.js runs, the import needs `import effects from "@repo/effects" with { type: "json" }`.

### Old JavaScript

The command runs on TypeScript 7, which has no types for classes in the style from before `class`: `function Box() {}` with `Box.prototype.open = ...`. What uses them is unknown in the file. Write the effects of such a library by hand, as under [Corrections](#corrections).

### Yarn Plug'n'Play

TypeScript 7 cannot find packages in it [yet](https://github.com/microsoft/TypeScript/issues/63769), so `generate` and `check` need `nodeLinker: node-modules`. The ESLint plugin works with both, also with files that were made with the other setting.

### Versions

A file has the exact version of the library and of the packages it uses, and whether [only production counts](#development-and-production). It also has a digest of the files that the analysis read, in the library and in those packages. If the installed version or the contents of those files differ, the file does not count, and the error says so. So a library that was patched or linked needs `pure-program generate` again too, although its version is the same. After an update, run `pure-program generate --all`: it renews what is out of date and leaves the rest.

### Several versions

If packages of the repository have different versions of a library, its entry is a list with one declaration for each version. The one that is installed where the import is counts. The same goes for one version that is installed twice, with other versions of what it uses. A package can also have files of its own: run the command in its folder with `--out effects`, and name them in a config there.

### Corrections

If the file has a function as unknown and you know better, say so [in the config](./trust.md). You can also change the entry itself, and add the version that you looked at:

```json
"format": { "effects": [], "reviewed": "1.11.13" }
```

The command keeps those entries, and writes what it found next to them, under `generated`. That is used for what your entry leaves out. They stop counting when the version changes, so that someone looks again. With `reviewed: "*"`, they count for every version.

## Development and production

Many libraries have extra checks and warnings for development. Bundlers leave those out of a production build, by looking at `process.env.NODE_ENV`. pure-program does the same with the code of npm packages: a branch that cannot run if `NODE_ENV` is `"production"` is skipped, and of the conditions in `exports`, `production` counts and `development` does not. It is the same for every package.

Replacements for what every browser has had since 2020 are skipped too: with `typeof Map === "undefined" ? OwnMap : Map`, only `Map` counts.

Set `productionOnly: false` to look at the development build. Then code for both counts, and `development` is the condition that is followed. Run `pure-program generate` after changing this, since the old effect files stop counting.

In your own code, both branches always count.

## Which file is checked

A package can have separate files for browsers and for Node.js. The checker takes the file that Vite would put in a browser bundle: it follows the conditions `browser`, `module` and `import` in `exports`, and otherwise the fields `browser`, `module` and `main`. tslib is an example: bundlers get `tslib.es6.mjs`, which is pure, and Node.js gets `tslib.js`, which sets global variables. If your code runs in Node.js without a bundler for browsers, set `platform: "node"`. Then the condition is `node` instead of `browser`, and the field `browser` is ignored. Run `pure-program generate` after changing this.

This is for [production](#development-and-production). With `productionOnly: false`, fewer pass. React fails then, because its development build calls the React extension, and so do packages that import it.

## Hidden functions

A library can create an object with a `toString` or a getter that has an effect. Importing it is pure as long as nothing in the library runs that function. The effect file then lists its name under `hidden`, and code that uses such an object, or a function that could give you one, is an error where purity is required.

## Time limit

The analysis may take 10 seconds for each file that is linted. What is not known by then is an error, which says so. Set `timeLimit` to another number of milliseconds if you need to. `pure-program generate` has 2 minutes for each library.
