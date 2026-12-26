# Changes to globals

All code on a page shares one `window` object. A function that replaces `window.fetch` or adds a method to `Array.prototype` changes how every other module behaves, including libraries. The `forbidden-effects` rule reports such code. It is on by default.

```ts
window.fetch = logRequests(window.fetch); // Error
Object.assign(globalThis, { config }); // Error
Array.prototype.last = function () { return this.at(-1); }; // Error

document.title = "Cart"; // OK
window.location.href = "/login"; // OK
```

The error names what the code changes, and the entry that forbids it:

```
src/api.ts:3:1 This changes `window.fetch`, which all code shares. The config forbids `mutates(global("*"))`. [forbidden-effects]
```

The rule recognizes other names for the same object, as in `const root = globalThis; root.fetch = send`. It also reports a call that passes a global object to a function that mutates it.

## Choose what is forbidden

The option is an array of [mutations](./effects.md#mutations). The default forbids any property of `window` itself, and the prototypes of built-in classes:

```ts
import { browser, defineConfig, global, mutates } from "pure-program";

export default defineConfig({
  effects: { platform: browser },
  check: [
    { rules: { "forbidden-effects": [mutates(global("*")), mutates(global("*.prototype.*"))] } },
    { files: "test/setup.ts", rules: { "forbidden-effects": false } },
  ],
});
```

A name is written without `window`, and `*` stands for one property:

| Entry | Forbids |
| --- | --- |
| `mutates(global("fetch"))` | `window.fetch = send`, `globalThis.fetch = send` |
| `mutates(global("*"))` | Assigning any property of `window` |
| `mutates(global("document.title"))` | `document.title = "Cart"` |
| `mutates(global("document.*"))` | Assigning any property of `document` |

## Limitations

The rule has these limitations:

- It checks the code of the project. A library that changes `window` when it is imported is reported by [`pure-modules`](./pure-modules.md).
- It reports changes that TypeScript or the checker can trace to a global object. A change through a value of the type `any` that comes from elsewhere is not reported.
- It is not available in the [ESLint plugin](./eslint.md#differences-from-the-command).
