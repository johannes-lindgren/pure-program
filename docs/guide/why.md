# Why pure-program

TypeScript checks that types fit together. It does not check whether they are correct at run time, or what code does besides returning a value. pure-program checks both, in the code that you already have.

## Imports without side effects

Importing a module runs its top-level code. A file that only needs a formatting function can start a timer or change a global object, because of a module that it imports indirectly.

Many style guides forbid side effects on import, but the rule is difficult to follow by hand. The effect can be several imports away, or in a library, and nothing in the importing file shows it. pure-program follows the imports and reports the path to the effect:

```
src/price.ts:1:1 - error pure-modules: Importing this file also imports `./analytics`, which calls `setInterval`.

1 import { track } from "./analytics";
  ~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~

  src/analytics.ts:2:1
    2 setInterval(() => queue.splice(0), 5000);
      ~~~~~~~~~~~
    This starts or stops a timer.

  Importing a file should only define things. Move that code into a function, and call it where it is needed.
```

This matters most in libraries, where a side effect runs in every application that imports the library.

See [Side effects on import](./pure-modules.md) for how to find and correct such code.

## Correct types

TypeScript accepts a type assertion without checking it. This function returns whatever the server sends, under the type `User`:

```ts
const loadUser = async (url: string): Promise<User> => {
  const response = await fetch(url);
  return (await response.json()) as User;
};
```

If the data has another structure, the error appears later, in code that relied on the type. pure-program reports the assertion instead. It has [a rule for each kind of code](../correctness/index.md) that can make a type incorrect.

## Visible side effects

The type `(items: Item[]) => number` does not show whether a function also sends a request, reads the clock, or changes `items`. pure-program [infers this](./how-it-works.md) by following the calls, including those into libraries. You state what a function may do in a comment, and the check compares it with the code:

```ts
/** @pure */
const total = (items: Item[]): number => items.reduce((sum, item) => sum + item.price, 0);
```

You can test a [pure function](./pure-functions.md) without mocks, and call it anywhere without changing the rest of the program.

## Predictable dependencies

A tag or a rule is a contract about effects, and the check verifies it on every run. This also covers the code that your code calls. If a new version of a library starts to use the network, and a function of yours that calls it must be pure, the check reports the path to the change. The same applies when a colleague changes a function deep in the call tree.

This also adds a layer of security, because a dependency cannot hide an effect by declaring itself pure. It is not a guarantee: see [Untrusted code](./limits.md#untrusted-code).

## No change to your stack

pure-program reads your code and reports errors. It does not compile anything, so your framework, bundler, test runner, and editor stay as they are.

- Source files remain ordinary `.ts`, `.tsx`, and [`.vue`](../frameworks/vue.md) files.
- [Tags](./tags.md) are comments. There is nothing to import, and nothing is added to your bundle.
- The rules are also available as an [ESLint plugin](./eslint.md).
- You can [adopt the rules gradually](./adopting.md), one rule or one directory at a time.
- You can [remove it again](./how-it-works.md#removal), and your code still compiles and runs.

## Use with PureParse

[PureParse](https://pureparse.dev) is a validation library by the same author. The two projects share some principles: your own TypeScript types come first, and functions have no side effects. They also complement each other. pure-program reports data that is not validated, and PureParse validates it:

```ts
import { isSuccess, object, parseNumber, parseString } from "pure-parse";

type User = {
  id: number;
  name: string;
};

const parseUser = object<User>({ id: parseNumber, name: parseString });

/** @effects network, throws */
const loadUser = async (url: string): Promise<User> => {
  const response = await fetch(url);
  const result = parseUser(await response.json());
  if (!isSuccess(result)) throw new Error("Invalid user");
  return result.value;
};
```

This version of `loadUser` has no type assertion, and pure-program reports no errors. Neither project requires the other. You can also validate data with another library, or with a [type guard](../correctness/type-guards.md).
