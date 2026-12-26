# Pure modules

Code at the top level of a module runs when the module is imported. The `pure-modules` rule requires that this code has no side effects:

```ts
export const TAX = 0.25; // OK
export const routes = buildRoutes(pages); // OK if `buildRoutes` is pure
export const log = () => console.log("Hi"); // OK: only defines a function

const start = Date.now(); // Error
window.addEventListener("resize", onResize); // Error
import { user } from "./session"; // Error if importing `./session` has side effects
```

The order of imports then does not matter, tests can import any file, and the `"sideEffects": false` setting of a package, which bundlers do not verify, is correct.

Reading mutable state and throwing are allowed here, unlike in pure functions. For example, es-toolkit looks for `window` on import and passes.

The rule is off by default. Enable it in [`pure-program.config.ts`](../reference/config.md), and list the entry point under `scripts`:

```ts
export default defineConfig({
  check: [{ rules: { "pure-modules": { scripts: [{ path: "src/main.ts" }] } } }],
});
```

With `"pure-modules": true`, there are no exceptions.

## Permit effects

Entry points need side effects, and some libraries have side effects on import. Permit them with options:

```ts
import { defineConfig, vue, vueImports } from "pure-program";

export default defineConfig({
  extends: [vue],
  check: [
    {
      rules: {
        "pure-modules": {
          allow: [...vueImports, { path: "axios", effects: ["random"] }],
          scripts: [{ path: "src/main.ts" }, { path: "scripts/*.ts", effects: ["log", "network"] }],
        },
      },
    },
  ],
});
```

In ESLint, use `"pure-program/pure-modules": ["error", { allow: [...], scripts: [...] }]`.

| Option | Contents |
| --- | --- |
| `allow` | Libraries, and the [effects](./effects.md) that importing them may have. `path` is the import path, in which `*` matches any text. `effects` is required |
| `scripts` | Files that are run instead of imported. `path` is a file, directory, or pattern, relative to the config file, or to the working directory in ESLint. `effects` lists what the top-level code may do, including its imports. If it is omitted, any effect is permitted |

- Effects that are not listed remain errors. If a new version of a library also uses the network on import, the rule reports it. To find the effects of a library, start with an empty list: the error names them.
- `allow` covers only the import. Calls to functions of the library are checked as usual.
- `allow` applies to indirect imports too, so you can import a file that imports `axios`.
- Permitted effects remain visible to importers. A file that imports a script gets an error, and a package of yours that imports `axios` still has the effect `random`.
- `unknown` permits anything that the checker could not follow. A library without any effect information is always an error, except in a script without `effects`.

`vueImports` and `reactImports` contain the effects of importing Vue and React DOM. Importing React itself has none.

If the checker is wrong about a library, correct its [`effects`](../libraries/trust.md). Do not use `effects` to hide an effect that exists.

## Imports

The effect of an import depends on what is imported:

| Import | Result |
| --- | --- |
| Types only | Ignored, because the import is removed during compilation |
| A package | Depends on its [effects](../libraries/index.md). An error if they are not known |
| A Node.js module, JSON file, image, font, or other asset | Pure |
| `import styles from "./button.module.css"` | Pure |
| `import "./global.css"` | An error. To permit it, add `{ path: "*.css", effects: ["sideEffect"] }` to `allow` |
| A `.vue` file | Its scripts are analysed. For `<script setup>`, only the imports count, because the rest runs for each component. `<style>` blocks are ignored |

`pure-program check` reads `.vue` and [similar files](../frameworks/content-mappers.md) with a content mapper. ESLint has no type information for an imported `.vue` file, so code outside `<script setup>` is accepted there only if it is a plain definition, such as `export default { ... }`.
