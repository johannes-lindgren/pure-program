# Override effects

The analysis works well for small functions in plain JavaScript. It often fails for code that relies on `any`, creates functions dynamically, or is wrapped for old module systems. Such functions are unknown. Occasionally, a function is reported as impure for mutating an object that it created itself.

Declare the actual effects of these functions under `effects.packages` in [`pure-program.config.ts`](../reference/config.md). Your declarations take precedence over generated ones and apply to all effect rules:

```ts
import effects from "@repo/effects";

const PURE = { effects: [] };

effects: {
  packages: [
    effects,
    {
      // The import only
      "some-library": { import: { effects: [] } },
      // The import and all functions
      "chroma-js": { import: { effects: [] }, functions: { "*": PURE } },
      // Individual functions. A method is prefixed with its class. A class name stands for the constructor
      dayjs: { import: { effects: [] }, functions: { default: PURE, "Dayjs.add": PURE } },
    },
  ],
},
```

The first item refers to the [generated files](./index.md#generate-effect-files). Without those, `packages` can be a single object.

These declarations are trusted, so they must be correct. Callbacks are still checked: `sortBy(items, log)` is impure if `log` is.

## Fields

The declaration of a function has these fields:

| Field | Meaning |
| --- | --- |
| `effects` | [All effects](./callbacks.md#effects), such as `["network", "throws", mutates(param(0))]`. Empty for a pure function |
| `params` | [How the function uses callbacks](./callbacks.md#parameters) |
| `returns` | [What it returns](./callbacks.md#returned-values), if that is a function, a promise, an object with functions, or an argument |
| `reviewed` | The version that you reviewed, or `"*"` for all versions |
| `optional: true` | Some versions of the library do not have this function |

In a [generated declaration](./index.md#corrections), `reviewed` stands for the code of that version, and also applies to other versions with the same code. A declaration that you write from scratch contains no digests, so its version must match the installed one exactly. Without a version, it applies to all.

Omitted fields are taken from the generated declaration. If there is none, they are unknown.

Some keys and values have a special meaning:

| Key or value | Meaning |
| --- | --- |
| `"*"` as a function name | All other functions |
| `"*.css"`, `"react-dom/*"` | All matching imports |
| `false` for a library | Removes an earlier declaration, such as one from `extends` |
| An array for a library | One declaration for each `version` |
| An object with versions as keys | [One source for each version](#describe-several-versions) |

Unknown fields are errors, and so are entries that do not [match the types](./callbacks.md#validation) of the library.

An entry applies to one import path: `react` does not include `react/jsx-runtime`. Functions that are not imported are described under [`globals`](../guide/effects.md#custom-effects).

## Change part of a library

In an array, an entry changes only what it contains. Everything else comes from the items before it:

```ts
effects: {
  packages: [effects, { "fp-ts/function": { functions: { flow: { effects: [] } } } }],
},
```

In an object, an entry replaces another one with the same key completely. To change part of an object that you share between projects, use `withChanges`:

```ts
import { shared } from "./shared-effects";
import { withChanges } from "pure-program";

effects: {
  packages: { ...shared, dayjs: withChanges(shared.dayjs, { functions: { "Dayjs.add": { effects: [] } } }) },
},
```

## Describe several versions

An object can list the versions of a library, each with a source of its effects:

```ts
effects: {
  packages: {
    ...effects,
    dayjs: {
      ...effects.dayjs,
      "1.11.13": { kind: "inline", effects: { import: { effects: [] }, functions: { "Dayjs.add": { effects: [] } } } },
    },
  },
},
```

| Source | Meaning |
| --- | --- |
| `{ kind: "file", url }` | A JSON file with the declaration. `url` is a `URL` object, such as `new URL("./dayjs.json", import.meta.url)`. `generate` writes this form |
| `{ kind: "inline", effects }` | The declaration itself |
| An array of sources | Several declarations for one version, such as for copies with different dependencies. The one whose digests match the installed code applies |

## Mutated arguments

If a function only mutates an argument, name its position, or use `thisObject`:

```ts
"gl-matrix": { functions: { "vec3.add": { effects: [mutates(param(0))] } } },
```

`vec3.add(result, a, b)` is then pure if the calling code created `result`.

## Your own functions

Use the path of a file as the key, relative to the config. For example, a function that caches results is impure to the checker, because it writes to the cache:

```ts
"src/memo.ts": { functions: { memo: { effects: [], returns: { effects: [] } } } },
```

Calling `memo(f)` and the function that it returns is then pure if `f` is. Omitted fields are inferred from the code of `memo`. A path that does not exist is an error.
