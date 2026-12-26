# `.d.pts` files

JSON is hard to read. This writes the same declarations as signatures, with the names that the parameters have in the types of the library:

```sh
pnpm pure-program convert packages/effects/index.json   # Writes packages/effects/index.d.pts
```

```
module "my-library" ⊨ { import: { effects: [] } } {
  add(a, b) ⊨ { effects: [] }
  onIdle(callback ⊨ { runs: "later" }) ⊨ { effects: ["timer"] }
  withLock(run: (release: () ⊨ { effects: ["lock"] }) ⊨ { runs: "now" }) ⊨ { effects: [] }
}
```

The file is only for you to read, so it leaves out what `generate` needs for itself, such as the digests of files. The JSON is what counts, so a config that names a `.d.pts` file is an error, and changes go in the JSON or in the config. Do not commit the file, and add `*.d.pts` to your `.gitignore`. The next time, the command writes over it.

After `⊨`, which means "satisfies", come the [same fields](../libraries/trust.md) as in the JSON. Only what the signature shows is not in the block:

| Notation | Field |
| --- | --- |
| `f(a, b ⊨ { runs: "later" })` | `params: { 1: { runs: "later" } }`. The names are only there to read |
| `f(* ⊨ { ... })` | `params: { "*": ... }`, for all other parameters |
| `f(a, ...others)` | `rest: 1` |
| `f() => () ⊨ { ... }` | `returns`, for a function that is returned |
| `f() => new`, `f() => primitive` | `returns: "new"`, `returns: "primitive"` |
| `f(a, b) => b`, `f() => this` | `returns: { param: 1 }`, `returns: { param: "this" }` |
| `f() => { stop: () ⊨ { ... } }` | `returns: { inside: { stop: ... } }` |
| `f() => Promise ⊨ { effects: ["throws"] }` | `returns: { promise: { effects: ["throws"] } }`. What it resolves to comes after `&`: `Promise ⊨ { ... } & { stop: () ⊨ { ... } }` |
| `f(user: Promise ⊨ { effects: [] })` | `params: { 0: { promise: { effects: [] } } }` |
| `() & { cancel: () ⊨ { ... } } ⊨ { ... }` | A function with others `inside` |
| `generated f() ⊨ { ... }` | `generated`, next to an entry for `f` that a person wrote |
| `globals { Math.random() ⊨ { ... } }` | [`globals`](../guide/effects.md) |
| `module "x" ⊨ false` | `false` for a library |

Several versions of a library are blocks with the same path, each with its own `version`: `module "x" ⊨ { version: "1.0.0" } { ... }`.
