# What it cannot promise

The checker is made to fail safely: code that it cannot follow is an error, not a pass. It still reads types, and types can lie. These get through:

- **Values that come from outside with hidden code.** Getters, setters, and methods such as `toString` that JavaScript calls by itself, are checked where an object is created and where its type shows them. An object that a pure function gets from elsewhere, under a type that hides them, is not.
- **Proxies** that come from elsewhere, for the same reason, and getters in packages, because type declarations do not show them. For a proxy that your code creates, the functions in its handler count there.
- **Wrong types**: a cast such as `item as unknown as Other`, or a package with wrong declarations.
- **Iterators that the types hide.** `[...items]` uses up `items` if that is an iterator, and then it counts as a change. That cannot be seen if it has no type, or if the type of a field or a parameter only says `Iterable`, which can also be a list.
- **Names that are put together while the code runs.** With the key `__defineGetter__`, `items[key]()` calls a method that every object has, and not one of the items. The checker expects that if such a name is written somewhere in the code, but not if it is put together, as in `"__define" + "Getter__"`. For methods of lists and functions, such as `push` and `call`, it expects most of those too.
- **Changes to JavaScript itself**, such as another `Array.prototype.map`, made by code that is not checked.
- **Errors that no type tells of**: reading a property of `undefined` under a wrong type, changing a frozen object, or a function that calls itself forever.
- **What you take on trust** in `effects`.
- **Data of the type `any` or `unknown`** that has functions in it, if a list of it is given to a function that calls them.
- **A function whose type says that it is something else**, such as `{ length: number }`, if it comes from a field, from an object that is taken apart, or from a variable that is changed later, and is then called as `any`.

Some standard functions depend on the machine, such as `toLocaleString` on its language. [The catalog](https://github.com/johannes-lindgren/pure-program/blob/main/packages/builtins/README.md) lists which, but no rule reports it.

Anyone who can write code can also write `// eslint-disable`. If the checker has to hold for code that you do not trust, run ESLint with `--no-inline-config`, and keep the config out of reach of that code. Trust can only be given in the config, never in the code itself. For hostile code, use this next to a sandbox, not instead of one.

## Not built yet

- **Functions that a component gets as a prop**, and calls during its render, are not checked. Class components are only checked [where they are rendered](../frameworks/react.md#what-is-rendered).
- **Refs that are filled when first needed**, as in `if (ref.current === null) ref.current = create()`, are reported. React allows them.
- **Fields of own objects**: in a class, `this.list.push(item)` is only accepted for a private field, `#list`, that always holds a list of its own.
- **Oxlint.** Its plugins get no type information yet, so calls cannot be followed there.
