# Pure modules

The code at the top level of a module runs when it is imported. The rule `pure-modules` treats that code as one more function that must be pure:

```ts
export const TAX = 0.25; // Fine
export const routes = buildRoutes(pages); // Fine if `buildRoutes` is pure
export const log = () => console.log("Hi"); // Fine: this only defines a function

const start = Date.now(); // Error
window.addEventListener("resize", onResize); // Error
import { user } from "./session"; // Error if importing `./session` has side effects
```

If this holds, the order of imports does not matter, tests can import any file, and it is true that a package has `"sideEffects": false`, which bundlers do not check.

The rule is off by default. Turn it on in [`pure-program.config.ts`](../reference/config.md), and name the file that starts your program:

```ts
export default defineConfig({
  check: [{ rules: { "pure-modules": { scripts: [{ path: "src/main.ts" }] } } }],
});
```

With `"pure-modules": true`, there are no exceptions.

## Accept effects

Some files are there to do something, and some libraries do something when they are imported. The rule takes both as options, so this needs no comments that turn off errors, and also works with [`--no-ignores`](./adopting.md#forbid-ignores):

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

In ESLint, it is `"pure-program/pure-modules": ["error", { allow: [...], scripts: [...] }]`.

| Option | Entries |
| --- | --- |
| `allow` | What importing a library may do. `path` is as written in the import, and `*` stands for any text, as in `"*.css"`. `effects` is required, with [the names of the effects](./effects.md) |
| `scripts` | Files that run, instead of being imported. `path` is a file, folder or pattern, from the folder of the config, or in ESLint, from where it runs. `effects` is everything that its top-level code may do, including its imports. Without `effects`, that can be anything. An empty list accepts nothing |

- **Other effects are still errors.** If an update of a library also uses the network on import, you hear about it. The error lists the effects that are not accepted, so you can start with an empty list.
- **It is only about importing.** Calling a function of the library is checked as before.
- **It does not matter which file has the import.** With `axios` in `allow`, you can also import a file that imports `axios`.
- **The effects stay visible.** A file that imports a script gets an error for what the script does, and a package of yours that imports `axios` still has the effect `random`. Whoever imports that package has to accept it too.
- **`unknown` stands for what the checker could not follow.** Accepting it accepts whatever that is. A library that nothing is known about is an error in any case, except in a script without `effects`.

`vueImports` and `reactImports` have what importing Vue and React DOM does. Importing React itself does nothing.

## What an import leads to

| Import | Result |
| --- | --- |
| Only types | Ignored, since nothing is left of it in the JavaScript |
| A package | What its [effect file](../libraries/index.md) says. Without one, it is an error |
| A module of Node.js, JSON, or an image, font or other asset | Pure |
| `import styles from "./button.module.css"` | Pure, because it is used as a value |
| A `.vue` file | Its scripts are analyzed, but only the imports of `<script setup>`, because the rest runs for each component. Its `<style>` blocks are ignored. `pure-program check` reads it, and [files of other kinds](../frameworks/vue.md), with a content mapper |
| `import "./global.css"` | An error, because its only purpose is to change the page |

To accept styles, add `{ path: "*.css", effects: ["sideEffect"] }` to `allow`. If the checker is wrong about a library, correct it in [`effects`](../libraries/trust.md). Do not write there that a library has no effects if it has some: use [`allow`](#accept-effects).

In ESLint, which has no types of an imported `.vue` file, its code outside `<script setup>` is only accepted if it is a plain definition, such as `export default { ... }`.

This rule is about what importing a module changes. So unlike in other pure functions, reading a value that can change, such as `window.innerWidth`, is not an error here, and neither is code that can throw. For example, es-toolkit looks for `window` when it is imported, and still passes.
