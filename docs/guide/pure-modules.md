# Side effects on import

Code at the top level of a module runs when the module is imported. If that code starts a timer, sends a request, or changes a global object, then every file that imports the module does so too:

```ts
// src/analytics.ts
const queue: string[] = [];
setInterval(() => queue.splice(0), 5000);

export const track = (event: string) => { queue.push(event); };
```

```ts
// src/price.ts
import { track } from "./analytics";

export const formatPrice = (price: number) => `€${price.toFixed(2)}`;
export const buy = () => track("buy");
```

Here, a test of `formatPrice` starts a timer, although `formatPrice` does not use it. Nothing in `src/price.ts` shows this.

Side effects on import cause several problems:

- The program depends on the order of its imports.
- Tests and scripts cannot import one function without running unrelated code.
- The caller cannot decide when the code runs, pass arguments to it, handle its errors, or stop it.
- Bundlers cannot remove unused modules safely.

## Detect side effects

The `pure-modules` rule reports modules that have side effects when they are imported. It follows calls and imports, including those into libraries, and shows the path to the effect:

```
src/analytics.ts:2:1 - error pure-modules: `setInterval` runs as soon as this file is imported, and it starts or stops a timer.

2 setInterval(() => queue.splice(0), 5000);
  ~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~

  Importing a file should only define things. Move this into a function, and call it where it is needed.

src/price.ts:1:1 - error pure-modules: Importing this file also imports `./analytics`, which calls `setInterval`.

1 import { track } from "./analytics";
  ~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~

  src/analytics.ts:2:1
    2 setInterval(() => queue.splice(0), 5000);
      ~~~~~~~~~~~
    This starts or stops a timer.

  Importing a file should only define things. Move that code into a function, and call it where it is needed.
```

For a library, the error names the code that causes the effect, even if it is in a dependency of the library:

```
src/main.ts:1:1 - error pure-modules: Importing this file also imports `fakelib`, which assigns to `window.fetch` (fakelib/patch.js:3).
```

Definitions and pure calls are allowed:

```ts
export const TAX = 0.25; // OK
export const routes = buildRoutes(pages); // OK if `buildRoutes` is pure
export const log = () => console.log("Hi"); // OK: only defines a function

const start = Date.now(); // Error
window.addEventListener("resize", onResize); // Error
import { user } from "./session"; // Error if importing `./session` has side effects
const page = import("./page"); // Error: loads a module. `() => import("./page")` is OK
```

Reading mutable state and throwing are also allowed here, unlike in pure functions. For example, es-toolkit looks for `window` on import and passes.

## Enable the rule

The rule is off by default. Enable it in [`pure-program.config.ts`](../reference/config.md), and list the entry point under `scripts`:

```ts
export default defineConfig({
  effects: { platform: browser },
  check: [{ rules: { "pure-modules": { scripts: [{ path: "src/main.ts" }] } } }],
});
```

With `"pure-modules": true`, there are no exceptions.

## Libraries

In a library, a side effect on import runs in every application that uses the library, and its authors cannot turn it off. Enable the rule without exceptions:

```ts
export default defineConfig({
  effects: { platform: browser },
  check: [{ rules: { "pure-modules": true } }],
});
```

The rule also verifies the `"sideEffects": false` setting in `package.json`. With this setting, bundlers remove the modules that an application does not use. They do not check that it is correct: if a removed module had a side effect, the application behaves differently after bundling.

## Move the code into a function

To correct an error, move the code into a function, and call it from the entry point of the program:

```ts
// src/analytics.ts
export const createAnalytics = () => {
  const queue: string[] = [];
  const timer = setInterval(() => queue.splice(0), 5000);
  return {
    track: (event: string) => { queue.push(event); },
    stop: () => clearInterval(timer),
  };
};
```

```ts
// src/main.ts
import { createAnalytics } from "./analytics";

const analytics = createAnalytics();
```

The entry point decides when the timer starts, and a test can stop it. Other files receive `analytics` as an argument.

## Permit effects

Entry points need side effects, and some libraries have side effects on import. Permit them with options:

```ts
import { browser, defineConfig, vue, vueImports } from "pure-program";

export default defineConfig({
  effects: { platform: browser },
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

- Effects that are not listed remain errors. If a new version of a library also uses the network on import, the rule reports it. To find the effects of a library, start with an empty list: the error contains the entry to add.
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
