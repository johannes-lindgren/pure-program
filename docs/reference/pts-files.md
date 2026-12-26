# `.pts` files

A `.pts` file is a TypeScript file in which effects are written as part of the function signature instead of in [tags](../guide/tags.md):

```
export function load(id: string) ⊨ { effects: ["network", "throws"] }: Promise<User> { ... }

export const computed = <T>(getter: () ⊨ { effects: [] } => T) => { ... };
```

`pure-program strip src` writes a TypeScript file next to each `.pts` file. It converts the annotations to tags, so `load.pts` becomes `load.ts`:

```ts
/** @effects network, throws */ export function load(id: string): Promise<User> { ... }

export const computed = <T>(/** @pure */ getter: () => T) => { ... };
```

Run the command before other tools, which see only the generated file. Do not commit that file. Line numbers are the same in both.

| Annotation | Tag |
| --- | --- |
| `⊨ { effects: [] }` after the parameters of a function | `@pure` |
| `⊨ { effects: ["log", mutates(param(0))] }` | `@effects log, mutates(0)` |
| The same in the type of a parameter that takes a function | The same tag before the parameter |

`⊨` means "satisfies", and is followed by an object in [JSON5](https://json5.org) format, in which [mutations](../guide/effects.md#mutations) are written as in the config.

## Limitations

The format has these limitations:

- Annotations that cannot be checked are errors: those in an `interface`, in the type of a variable, and on a callback of a callback.
- For a parameter that takes a promise, use a tag.
- JSX is not supported.
- Editors do not support the format.
