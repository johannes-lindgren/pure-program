# `.pts` files

Instead of a tag, you can write the same after the parameters of a function, in a file that ends in `.pts`:

```
export function load(id: string) ⊨ { effects: ["network", "throws"] }: Promise<User> { ... }

export const computed = <T>(getter: () ⊨ { effects: [] } => T) => { ... };
```

`pure-program strip src` writes ordinary TypeScript next to each of these files. `load.pts` becomes `load.ts`, with tags in place of the facts:

```ts
/** @effects network, throws */ export function load(id: string): Promise<User> { ... }

export const computed = <T>(/** @pure */ getter: () => T) => { ... };
```

TypeScript, ESLint and your bundler only see that file, so nothing else has to know about `.pts`. Run the command before those, and do not commit what it writes. Every line stays where it is, so an error is on the same line in both files.

| Notation | Tag |
| --- | --- |
| `⊨ { effects: [] }`, for a function | `@pure` |
| `⊨ { effects: ["log", { mutates: 0 }] }` | `@effects log, mutates(0)` |
| The same, for the type of a parameter that takes a function | The same tag in front of the parameter |

As with tags, this only asks for a check. Facts that nothing could check are an error, such as those in an `interface`, in the type of a variable, or for a callback of a callback. After `⊨`, which means "satisfies", comes a block of [JSON5](https://json5.org). A mistake in it is an error with the line that it is on. [`.d.pts` files](./d-pts-files.md) have the same notation. For a parameter that takes a promise, use a tag here too. Editors do not know these files, and there is no `.pts` file with JSX.
