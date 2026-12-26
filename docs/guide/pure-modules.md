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

The rule is off by default. Turn it on in [`pure-program.config.ts`](../reference/config.md), and off again for the files that are there to do something:

```ts
export default defineConfig({
  check: [
    { rules: { "pure-modules": true } },
    { files: "src/main.ts", rules: { "pure-modules": false } },
  ],
});
```

That only hides the errors in that file. Another module that imports it still gets one, because its side effects are still there.

## What an import leads to

| Import | Result |
| --- | --- |
| Only types | Ignored, since nothing is left of it in the JavaScript |
| A package | What its [effect file](../libraries/index.md) says. Without one, it is an error |
| A module of Node.js, JSON, or an image, font or other asset | Pure |
| `import styles from "./button.module.css"` | Pure, because it is used as a value |
| A `.vue` file | Its scripts are analyzed, but only the imports of `<script setup>`, because the rest runs for each component. Its `<style>` blocks are ignored. `pure-program check` reads it, and [files of other kinds](../frameworks/vue.md), with a content mapper |
| `import "./global.css"` | An error, because its only purpose is to change the page |

Add what you want to accept anyway to [`effects`](../libraries/trust.md), as written in the import. `*` stands for any text:

```ts
effects: { "*.css": { import: { effects: [] } }, "some-library": { import: { effects: [] } } },
```

The settings `react` and `vue` have React and Vue this way. In ESLint, which has no types of an imported `.vue` file, its code outside `<script setup>` is only accepted if it is a plain definition, such as `export default { ... }`.

This rule is about what importing a module changes. So unlike in other pure functions, reading a value that can change, such as `window.innerWidth`, is not an error here, and neither is code that can throw. For example, es-toolkit looks for `window` when it is imported, and still passes.
