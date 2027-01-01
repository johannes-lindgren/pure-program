# Limitations

Code that the checker cannot follow is an error. However, the checker relies on types, and types can be wrong. These cases are not detected:

- Hidden code in values from outside: getters, setters, and implicitly called methods such as `toString` are checked where an object is created and where its type shows them. They are missed if the object comes from elsewhere under a type that hides them. The same applies to proxies, and to getters in packages, which type declarations do not show. For a proxy created in your code, its handler functions are checked.
- Incorrect types, such as a cast `item as unknown as Other`, or a package with wrong declarations.
- Iterators hidden by a type: `[...items]` consumes `items` if it is an iterator, which counts as a mutation. This is missed if `items` has no type, or if a field or parameter is declared only as `Iterable`.
- Property names built at run time: with the key `__defineGetter__`, `items[key]()` calls a method that every object inherits. This is detected if the name occurs in the code, but not if it is concatenated, as in `"__define" + "Getter__"`. Most methods of arrays and functions, such as `push` and `call`, are always considered.
- Modified built-ins, such as a replaced `Array.prototype.map`, if the code that modifies them is not checked.
- Errors that types do not show: reading a property of `undefined` under a wrong type, writing to a frozen object, and infinite recursion.
- Incorrect [`effects`](../libraries/trust.md) in the config, and incorrect [effect files of packages](../libraries/your-packages.md#verify-effects) where the code of the package cannot be followed.
- Functions inside data of the type `any` or `unknown`, if an array of such data is passed to a function that calls them.
- Functions typed as something else, such as `{ length: number }`, that come from a field, a destructured object, or a reassigned variable, and are then called as `any`.

Some built-in functions depend on the environment, such as `toLocaleString` on the language. The [catalogue](https://github.com/johannes-lindgren/pure-program/blob/main/packages/builtins/README.md) lists them, but no rule reports them.

[Known exceptions](../correctness/known-exceptions.md) lists what the correctness rules do not report.

## Untrusted code

For libraries, the checker reads the installed JavaScript, and ignores tags in `.d.ts` files. Code that runs text, such as `eval`, is never pure.

A package can [provide its own effect files](../libraries/your-packages.md), which are trusted. `check` reports an effect that such a file omits and that the analysis finds, but not an effect that the analysis cannot determine. A package can therefore declare itself pure if its code cannot be followed.

However, the cases listed above also apply to libraries, and hostile code can use them to hide an effect. The checker also does not see code that runs during installation. It can reveal unexpected effects in a dependency, but it does not replace a sandbox.

In your own repository, comments can suppress errors. To check contributions that you do not trust, use [`--no-ignores`](./adopting.md#forbid-suppressions), or `--no-inline-config` in ESLint, and do not let those contributions change the config.

## Not implemented

These cases are known, but not yet supported:

- Functions that a component receives as a prop and calls during its render are not checked. Class components are checked only [where they are rendered](../frameworks/react.md#rendered-components).
- Refs that are initialized on first use, as in `if (ref.current === null) ref.current = create()`, are reported, although React allows them.
- In a class, `this.list.push(item)` is accepted only for a private field, `#list`, that always contains an array created by the object.
