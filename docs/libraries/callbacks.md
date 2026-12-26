# Describe functions

A description in [`effects.packages`](./trust.md) states what a library function does, and how it uses the functions that it receives. For example, the `react` settings contain:

```ts
effects: {
  packages: {
    react: {
      functions: {
        useMemo: { effects: ["react:hook"], params: { 0: { runs: "now", effects: [], returns: { runs: "later" } } } },
        useCallback: { effects: ["react:hook"], params: { "*": { runs: "later" } }, returns: { param: 0 } },
      },
    },
  },
},
```

## Effects

`effects` lists everything that the function does besides returning a value: [names of effects](../guide/effects.md), and [mutations](../guide/effects.md#mutations), such as `mutates(param(0))` or `escapes(param(0))`, for an argument that it mutates or [retains](../guide/tags.md#list-effects). Use `thisObject` for the object of a method:

```ts
insert: { effects: ["database", "throws", mutates(thisObject), escapes(param(0))] },
```

The list is complete: without `"throws"`, the function does not throw.

After you pass an object to a function that retains it, mutating the object is a side effect.

## Parameters

`params` describes arguments by position, starting at 0. `"*"` stands for all others.

| Field | Meaning |
| --- | --- |
| `runs: "now"` | The callback may run during the call, so its effects belong to the call. This is the default |
| `runs: "later"` | The callback runs only after the call, if at all. `useEffect(() => { document.title = "a"; })` therefore has no side effect itself |
| `effects` | The effects that the callback may have. With `[]`, it must be pure. If omitted, any effect is permitted |
| `params` | What the library passes to the callback |
| `returns` | How the library uses a function that the callback returns. With `{ runs: "later" }`, it is only stored |
| `promise` | For a [promise](../guide/errors.md#promises): `{ effects: [] }` if it must not reject |
| `inside` | For an object or array of functions: a description of each, by name |

The `allowed-effects` rule reports callbacks that exceed their `effects`. Arguments of the type `any`, and arguments that are not functions or classes, are ignored. For `promise`, every argument that may be a promise is checked.

## Returned values

`returns`, and the `params` of a callback, describe values that the library provides:

| Value | Meaning |
| --- | --- |
| `{ effects: [...] }` | A function, with the same fields as any other |
| `{ inside: { stop: ... } }` | An object or array, with its contents by name or position. `"*"` stands for all others. For a promise, this describes the resolved value |
| `{ promise: { effects: ["throws"] } }` | A promise that can reject. With an empty list, it never does |
| `{ param: 0 }` | The argument at this position. Calling the result of `useCallback(f)` is equivalent to calling `f` |
| `"new"` | A new object, which the receiver may mutate, such as the draft in `produce(state, (draft) => { ... })`. With contents: `{ new: true, inside: { ... } }` |
| `"primitive"` | A string, number, or other primitive |

## Examples

Descriptions can be nested to any depth:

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

## Omitted fields

Omitted fields are taken from the [generated effects](./index.md) of the function, or, for [your own functions](./trust.md#your-own-functions), from its code. Otherwise they are unknown. An unknown function may have any effect, mutate or retain its arguments, and call every callback, so using it is an error where purity is required.

For example, with `withLock: { effects: [] }`, `withLock((release) => release())` is an error, because nothing describes `release`. If the callback runs only later, as for a component in `memo`, an undescribed function that it receives is not reported.

## Validation

Descriptions are compared with the types of the library. It is an error to describe a function or parameter that does not exist, or a property that is not a function:

> `params.0.params.1` does not exist, since the callback has no parameter at that position

Types that are `any` or missing are not compared. If several versions of a library share a description, add `optional: true` to functions that some of them lack.

A function that is not exported can be described by the name of its type. For example, a React state setter is a `Dispatch`. In that case, only the `effects` of its parameters apply, because any function could have that type.
