# What you take on trust

Finding out what a library does works well for small functions in plain JavaScript, such as `clsx`. It often fails for code that relies on `any` values, that creates its functions with other functions, or that is wrapped for old module systems. Such functions are unknown. A function can also be called impure for changing an object that it did create, but in a way that could not be followed.

For those, write in `effects` what you know, in the same format as the files. This applies to every rule that uses the purity map, and wins over what was made:

```ts
const PURE = { effects: [] };

effects: {
  ...effects,
  // Only importing it.
  "some-library": { import: { effects: [] } },
  // Importing it, and everything in it.
  "chroma-js": { import: { effects: [] }, functions: { "*": PURE } },
  // Functions by name. A method has the name of its class, and a class stands for its constructor.
  dayjs: { import: { effects: [] }, functions: { default: PURE, "Dayjs.add": PURE } },
},
```

An entry is an object with these fields. [What you leave out](./callbacks.md) is filled in from what was generated, and is unknown if there is nothing:

| Field | Meaning |
| --- | --- |
| `effects` | [The list of everything that it does](./callbacks.md) besides returning a value, such as `["network", "throws", { mutates: 0 }]`. It is empty for a pure function |
| `params` | [What it does with functions](./callbacks.md) that are passed to it |
| `returns` | [What it returns](./callbacks.md): a function, a promise, an object with functions inside, or one of its arguments |
| `reviewed` | The version that you looked at |
| `optional: true` | Not every version of the library has this function |

These also mean something in `effects`:

| Notation | Meaning |
| --- | --- |
| `"*"` instead of the name of a function | All others |
| `"*.css"`, `"react-dom/*"` | Every import that fits |
| `false` for a library | Takes back what came before, such as from `extends` |
| A list for a library | [Several versions](./index.md#libraries-from-npm), each with its `version` |
| `globals` | [Functions of JavaScript and the browser](../guide/effects.md), and not a library |

A field that is misspelled is an error, and so is an entry that [does not fit the types](./callbacks.md) of the library, so neither can make a function pure by accident.

An import path is exactly what you import, so `react/jsx-runtime` is another one than `react`. A function with the same name somewhere else is not accepted. What you write is taken at its word, but functions that are passed are still checked: `sortBy(items, log)` is impure if `log` is.

This replaces the whole entry of a library, with what was generated for it. To change some functions and keep the others, use `withChanges`. Then you only have to write what is different:

```ts
import { defineConfig, withChanges } from "pure-program";

effects: { ...effects, "fp-ts/function": withChanges(effects["fp-ts/function"], { functions: { flow: { effects: [] } } }) },
```

Some functions change what is passed to them, and do nothing else. Give the positions of the arguments that they change, or `"this"` for the object that a method is called on:

```ts
"gl-matrix": { functions: { "vec3.add": { effects: [{ mutates: 0 }] } } },
```

Then `vec3.add(result, a, b)` is fine if the code that calls it created `result`, and an error otherwise. All fields are explained in [`effects.ts`](https://github.com/johannes-lindgren/pure-program/blob/main/packages/analysis/src/effects.ts).

For a function of your own, use the path of its file, from the folder of the config. It is an error if that file does not exist. One use is a function that remembers results, which is impure to the checker because it writes to its cache:

```ts
"src/memo.ts": { functions: { memo: { effects: [], returns: { effects: [] } } } },
```

This accepts calling `memo(f)`, and calling the function that it returns, as long as `f` is pure. The rest, such as that the result calls `f`, comes from the code of `memo`.

You can have the same map in the config of ESLint, under `settings["pure-program"].effects`. If you import an effects package there, Node.js has to load TypeScript itself, which it does since 22.18.
