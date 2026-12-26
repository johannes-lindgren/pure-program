# Describe a function

A function of a library cannot get a tag, so the config says what it does with the functions that are passed to it. This is what the config for React has for `useMemo` and `useCallback`:

```ts
effects: {
  react: {
    functions: {
      useMemo: { effects: ["react:hook"], params: { 0: { runs: "now", effects: [], returns: { runs: "later" } } } },
      useCallback: { effects: ["react:hook"], params: { "*": { runs: "later" } }, returns: { param: 0 } },
    },
  },
},
```

`params` goes by the position of the argument. The first one is 0, and `"*"` stands for all others.

| Field | Meaning |
| --- | --- |
| `runs: "now"` | The function can run during the call, so the call does what it does. This is also so for a callback that is not described |
| `runs: "later"` | It can only run after the call, if at all. So `useEffect(() => { document.title = "a"; })` has no side effect by itself |
| `effects` | The only effects that the function may have, whenever it runs. With `[]`, it has to be pure. Without this, it may do anything, and what it does counts for whoever makes the call |
| `params` | What the function gets from the library, by position |
| `returns` | What the library does with a function that it returns. With `{ runs: "later" }`, it is only kept |
| `promise` | For a [promise](../guide/errors.md#promises) instead of a function: `{ effects: [] }` if it must never be rejected |
| `inside` | For an object or list of functions, the same for each of them, by name. Without this, they run when the object is described with `"now"`, or not at all |

Like types in TypeScript, these descriptions can go as deep as you need. A callback gets values from the library, and those are described in the same way as what a function returns. If such a value is a function, it has `effects` again, and can have `params` and `returns` of its own. Some examples:

```ts
// withLock((release) => release())
withLock: { effects: [], params: { 0: { runs: "now", params: { 0: { effects: ["lock"] } } } } },

// transaction((db) => db.query("...", (row) => row.id))
transaction: {
  effects: ["database"],
  params: {
    0: { runs: "now", params: { 0: { inside: { query: { effects: ["database"], params: { 1: { runs: "now", effects: [] } } } } } } },
  },
},

// const { stop } = watch(() => { ... })
watch: { effects: ["timer"], params: { 0: { runs: "later" } }, returns: { inside: { stop: { effects: ["timer"] } } } },
```

`effects` is one list with everything that the function does besides returning a value. Next to [names](../guide/effects.md), it can have `{ mutates: 0 }` and `{ escapes: 0 }`, for an argument that it changes or [keeps](../guide/tags.md#list-the-effects). Instead of a position, that can be `"this"`:

```ts
insert: { effects: ["database", "throws", { mutates: "this" }, { escapes: 0 }] },
```

If your code creates an object and passes it to a function that keeps it outside, the object is not only yours any more. Changing it after that is a side effect.

So there are two sides, as with types: a return type says what you get, and the type of a parameter says what you have to pass. For what the library gives, `effects` say what it does. For what you give, they say what it may do at most, and `runs` says when it runs. A value that a library gives is one of these:

| Value | Meaning |
| --- | --- |
| `{ effects: [...] }` | A function, with the same fields as any other one |
| `{ inside: { stop: ... } }` | An object or list, with what is in it by name or position. `"*"` stands for all others. For a promise, this is about what it resolves to |
| `{ promise: { effects: ["throws"] } }` | A [promise](../guide/errors.md#promises) that can be rejected. With an empty list, it never is |
| `{ param: 0 }` | The argument at this position, of the call that gives the value. So calling the result of `useCallback(f)` is the same as calling `f` |
| `"new"` | An object that was created for this call, so that you may change it, such as the draft in `produce(state, (draft) => { draft.done = true; })`. Together with `inside`, it is `{ new: true, inside: { ... } }` |
| `"primitive"` | A text, a number or the like |

**What you leave out** is filled in, like a type that TypeScript infers. This goes for every field, at any depth, but not for what a list leaves out: a list of effects is complete, so without `"throws"`, the function does not throw. What is inferred comes from what [`pure-program generate`](./index.md#libraries-from-npm) found for the same function. For [a function of your own](./trust.md), it comes from its code.

If that does not tell either, it is unknown, and an unknown function could do anything: have any effect, change or keep its arguments, and call every function that it gets. Using it is an error in every rule, and the error names what is missing. So without an effect file, `withLock` needs its list of `effects`. With `withLock: { effects: [] }`, `withLock((release) => release())` is still an error, because nothing says what `release` does. For a callback that only runs later, such as a component in `memo`, a function that it gets is not reported unless you describe it.

**It has to fit the types.** A declaration describes the same functions as the types of the library, so the two are compared. It is an error if an entry is about a function that the library does not have, a parameter that does not exist, or a property that is no function. The error says where: "`params.0.params.1` does not exist, since the callback has no parameter at that position". Where a type is `any`, or the library has no types, there is nothing to compare with. If several versions of a library share a declaration, add `optional: true` to the functions that some of them do not have.

The rule `allowed-effects` reports what goes beyond the `effects` of a parameter. It needs no options for that. Arguments that are not functions or classes are ignored, and so are those of the type `any`. For a `promise`, every argument that is or could be one is checked.

A function that is not exported can be listed by the name of its type. A state setter of React is `Dispatch`. Then only the `effects` of its parameters count: what the function does stays unknown, because any function could be given that type.
