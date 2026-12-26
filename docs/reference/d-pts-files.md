# `.d.pts` files

A `.d.pts` file shows an [effect file](../libraries/index.md) as readable signatures, with the parameter names of the library:

```sh
pnpm pure-program convert packages/effects/index.json   # Writes packages/effects/index.d.pts
```

The result looks like this:

```
module "my-library" ⊨ { import: { effects: [] } } {
  add(a, b) ⊨ { effects: [] }
  onIdle(callback ⊨ { runs: "later" }) ⊨ { effects: ["timer"] }
  withLock(run: (release: () ⊨ { effects: ["lock"] }) ⊨ { runs: "now" }) ⊨ { effects: [] }
}
```

The file is for reading only. It omits internal data, such as digests, and cannot be used in a config. Make changes in the JSON file or the config instead. Add `*.d.pts` to `.gitignore`, because the command overwrites these files.

## Notation

`⊨` means "satisfies". It is followed by the [fields](../libraries/trust.md#fields) that the signature does not show.

| Notation | Field |
| --- | --- |
| `f(a, b ⊨ { runs: "later" })` | `params: { 1: { runs: "later" } }`. Names are informative |
| `f(* ⊨ { ... })` | `params: { "*": ... }`, for all other parameters |
| `f(a, ...others)` | `rest: 1` |
| `f() => () ⊨ { ... }` | `returns`, for a returned function |
| `f() => new`, `f() => primitive` | `returns: "new"`, `returns: "primitive"` |
| `f(a, b) => b`, `f() => this` | `returns: { param: 1 }`, `returns: { param: "this" }` |
| `f() => { stop: () ⊨ { ... } }` | `returns: { inside: { stop: ... } }` |
| `f() => Promise ⊨ { effects: ["throws"] }` | `returns: { promise: { effects: ["throws"] } }`. The resolved value follows `&`: `Promise ⊨ { ... } & { stop: () ⊨ { ... } }` |
| `f(user: Promise ⊨ { effects: [] })` | `params: { 0: { promise: { effects: [] } } }` |
| `() & { cancel: () ⊨ { ... } } ⊨ { ... }` | A function with others `inside` |
| `generated f() ⊨ { ... }` | `generated`, next to a handwritten entry for `f` |
| `globals { Math.random() ⊨ { ... } }` | [`globals`](../guide/effects.md#custom-effects) |
| `module "x" ⊨ false` | `false` for a library |

If an entry has several versions, each has its own block: `module "x" ⊨ { version: "1.0.0" } { ... }`.
