# pure-program

**Correctness for TypeScript.** `pure-program` closes the holes in the type system, so that your types are true at run time, and shows which functions have side effects.

What it cannot check is an error, or one of the [known exceptions](#known-exceptions). See [Correctness](#correctness) for what it finds, and [What counts as pure](#what-counts-as-pure) for the side effects.

The code stays ordinary TypeScript. The name says what this helps you write: a program with a pure core, and its effects at the edge, such as in `main.ts`.

> **Status: early.** The first rules work, see [What counts as pure](#what-counts-as-pure). Nothing is published to npm yet.

## Usage

```ts
/** @pure */
const total = (items: Item[]) => items.reduce((sum, item) => sum + item.price, 0);

const computed = <T>(/** @pure */ getter: () => T) => { /* ... */ };

computed(() => total(items)); // The plugin checks this function, and everything it calls.
```

`@pure` is a tag in an ordinary comment. There is nothing to import, and nothing is added to the compiled code. It also works in JavaScript.

The point is that the return type of a pure function tells everything: it has no side effects, it does not depend on something that changes, and it does not throw. See [What counts as pure](#what-counts-as-pure), and [Options](#options) for all settings.

### Tags

Use `@pure` for most functions. It stands for the three other tags together, so there is no need to write those next to it.

The others are for a function that cannot be fully pure, or not yet. They keep the part that does hold:

```ts
/** @noThrow @noMutation */
const report = (items: Item[]) => console.log(items); // Fine: this logs, so it cannot be `@pure`
```

| Tag | The function, with everything it calls |
| --- | --- |
| `@pure` | Is [pure](#what-counts-as-pure), which is the same as the three others together |
| `@noThrow` | Does not [throw an error](#errors), or return a promise that is rejected |
| `@noMutation` | Does not change its arguments, or anything inside them |
| `@effects log, throws` | Has [no other effects](#listing-effects) than these |
| `@noEffect` | Has no other side effect: it does not change `this` or anything else outside, and does not read [something that can change](#values-that-change), the time or a random number |

A tag only asks for a check. It never makes the checker believe something, and what cannot be followed is an error. For `@noMutation`, that includes changing an object that may have come from an argument. For `@noEffect`, it includes calling a function that changes something inside its arguments, such as `item.tags`, because that may not be from an argument of the function with the tag.

In front of a parameter, a tag is about the function that is passed for it. Everyone who calls `computed` above has to pass a pure function, so `computed(() => Date.now())` is an error. A tag does nothing in front of a function type or a property of a type, so a type for pure functions cannot be shared: the tag has to be on each parameter.

A parameter can also take a [promise](#promises). There, `@pure` and `@noThrow` say that it must never be rejected.

TypeScript keeps these comments in `.d.ts` files, so this also works between packages, unless `removeComments` is on. It is an error to give `computed` to something of which the type does not have the tag, such as `[log].map(computed)`, because the function that it gets would not be checked. The same goes for `computed.call`. It is not noticed if `computed` is inside an object that gets another type.

### Listing effects

A function at the edge of a program does have effects. `@effects` says which, so that no others get in unnoticed:

```ts
/** @effects network, throws */
const loadUser = async (id: string) => { /* ... */ };

/** @effects mutates(lines) */
const sortLines = (lines: Line[]) => { lines.sort(byPrice); };

class Cart {
  /** @effects mutates(this), escapes(line) */
  add(line: Line) { this.lines = [...this.lines, line]; }
}
```

The list has these, with a comma in between. It goes on after a line that ends with a comma:

| In the list | The function may |
| --- | --- |
| [A name](#effects), such as `network` or `throws` | have this effect |
| `mutates(lines)` | change this argument, and what is inside of it |
| `escapes(line)` | keep this argument after the call, in a variable outside, in `this` or in another argument. Then someone else can change it later, or notice that you do |

A place is the name of a parameter, its position, starting with 0, or `this`.

It is the most that a function may do: it may do less, and all else is an error. Like every tag, it is only a check. A function that calls `loadUser` has the effects that the checker finds in the code, and not those in the list. A list that is empty is an error, because `@pure` says that. So is a name that no function has.

- `sideEffect` stands for every change of something that the function did not create, so it covers `mutates` and `escapes` too. It does not cover effects with a name of their own.
- Keeping an argument in a variable outside also changes that variable, which is a `sideEffect`. So `escapes` is mostly of use next to `mutates`, or for functions [that you describe](#functions-of-others).
- What an argument holds counts as a part of it: `save(item.tags)` keeps `item`.
- A callback that runs later, such as that of a timer, can use the arguments for as long as it exists. That alone is not an `escapes`.

In front of a parameter, the list is about the function that is passed for it:

```ts
const withRetry = <T>(/** @effects network, throws */ request: () => Promise<T>) => { /* ... */ };
```

The app `apps/shop-example` uses all of these.

The rule `require-pure` checks the tags. It also reports a tag that is misspelled, that is not in a `/** */` comment, or that has nothing after it that it could be about, and mistakes in a list.

### `.pts` files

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

As with tags, this only asks for a check. Facts that nothing could check are an error, such as those in an `interface`, in the type of a variable, or for a callback of a callback. After `⊨`, which means "satisfies", comes a block of [JSON5](https://json5.org). A mistake in it is an error with the line that it is on. [`.d.pts` files](#dpts-files) have the same notation. For a parameter that takes a promise, use a tag here too. Editors do not know these files, and there is no `.pts` file with JSX.

### Functions of others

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
| `promise` | For a [promise](#promises) instead of a function: `{ effects: [] }` if it must never be rejected |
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

`effects` is one list with everything that the function does besides returning a value. Next to [names](#effects), it can have `{ mutates: 0 }` and `{ escapes: 0 }`, for an argument that it changes or [keeps](#listing-effects). Instead of a position, that can be `"this"`:

```ts
insert: { effects: ["database", "throws", { mutates: "this" }, { escapes: 0 }] },
```

If your code creates an object and passes it to a function that keeps it outside, the object is not only yours any more. Changing it after that is a side effect.

So there are two sides, as with types: a return type says what you get, and the type of a parameter says what you have to pass. For what the library gives, `effects` say what it does. For what you give, they say what it may do at most, and `runs` says when it runs. A value that a library gives is one of these:

| Value | Meaning |
| --- | --- |
| `{ effects: [...] }` | A function, with the same fields as any other one |
| `{ inside: { stop: ... } }` | An object or list, with what is in it by name or position. `"*"` stands for all others. For a promise, this is about what it resolves to |
| `{ promise: { effects: ["throws"] } }` | A [promise](#promises) that can be rejected. With an empty list, it never is |
| `{ param: 0 }` | The argument at this position, of the call that gives the value. So calling the result of `useCallback(f)` is the same as calling `f` |
| `"new"` | An object that was created for this call, so that you may change it, such as the draft in `produce(state, (draft) => { draft.done = true; })`. Together with `inside`, it is `{ new: true, inside: { ... } }` |
| `"primitive"` | A text, a number or the like |

**What you leave out** is filled in, like a type that TypeScript infers. This goes for every field, at any depth, but not for what a list leaves out: a list of effects is complete, so without `"throws"`, the function does not throw. What is inferred comes from what [`pure-program generate`](#libraries-from-npm) found for the same function. For [a function of your own](#what-you-take-on-trust), it comes from its code.

If that does not tell either, it is unknown, and an unknown function could do anything: have any effect, change or keep its arguments, and call every function that it gets. Using it is an error in every rule, and the error names what is missing. So without an effect file, `withLock` needs its list of `effects`. With `withLock: { effects: [] }`, `withLock((release) => release())` is still an error, because nothing says what `release` does. For a callback that only runs later, such as a component in `memo`, a function that it gets is not reported unless you describe it.

**It has to fit the types.** A declaration describes the same functions as the types of the library, so the two are compared. It is an error if an entry is about a function that the library does not have, a parameter that does not exist, or a property that is no function. The error says where: "`params.0.params.1` does not exist, since the callback has no parameter at that position". Where a type is `any`, or the library has no types, there is nothing to compare with. If several versions of a library share a declaration, add `optional: true` to the functions that some of them do not have.

The rule `allowed-effects` reports what goes beyond the `effects` of a parameter. It needs no options for that. Arguments that are not functions or classes are ignored, and so are those of the type `any`. For a `promise`, every argument that is or could be one is checked.

A function that is not exported can be listed by the name of its type. A state setter of React is `Dispatch`. Then only the `effects` of its parameters count: what the function does stays unknown, because any function could be given that type.

### Allowing some effects

The rule `allowed-effects` also takes functions of your own, with the effects that those may have:

```js
"pure-program/allowed-effects": ["error",
  { selector: "FunctionDeclaration[id.name=/^load/]", allow: ["network", "throws"] },
  { selector: "Property[key.name='reducer'] > :function", allow: [], message: "Reducers run more than once." },
  { selector: "MethodDefinition > :function", allow: [{ mutates: "this" }] },
],
```

- `selector` is a [selector of ESLint](https://eslint.org/docs/latest/extend/selectors), which has to pick functions. One that picks nothing is not noticed.
- `allow` has everything that these functions may do, also through other functions, in the same format as [`effects`](#functions-of-others). All else is an error, and so is a name that no function has. [These are the names](#effects).
- `message` is what the error says after the reason. Without it, it lists what is allowed.

### Effects

| Effect | The function, or anything it calls |
| --- | --- |
| `sideEffect` | changes something outside, or does something else without a name of its own |
| `unknown` | does something that cannot be traced |
| `readsReactive` | reads a [reactive value](#rules-about-effects) |
| `readsMutable` | reads another value from outside that [changes](#values-that-change) |
| `throws` | can [throw an error](#errors), or give a promise that is rejected |

These have a name of their own by default:

| Effect | Functions |
| --- | --- |
| `random` | `Math.random` |
| `time` | `Date.now`, `new Date()`, `performance.now` |
| `log` | `console.log` and the other methods of `console` |
| `network` | `fetch`, and reading the response: `text`, `json` and the like |
| `storage` | `getItem`, `setItem`, `removeItem` and `clear` of `localStorage` and `sessionStorage` |
| `timer` | `setTimeout`, `setInterval`, `requestAnimationFrame`, `queueMicrotask`, and what clears them |
| `dom` | `addEventListener`, `removeEventListener`, `dispatchEvent`, `alert`, `confirm`, `prompt` |

This is only about calling these functions. `document.title = "a"` is a `sideEffect`, and `window.innerWidth` is `readsMutable`. Functions of the browser that the checker does not know are `unknown`.

You can make up a name for functions of a library, such as `react:hook`. For functions of JavaScript and the browser, use `globals`. The list of an entry there replaces the default as a whole:

```ts
effects: {
  ...effects,
  globals: {
    "Math.random": { effects: ["math:random"] },
    "console.debug": { effects: [] }, // This is allowed everywhere
    fetch: { effects: ["api", "throws"] },
  },
},
```

A name can be any text without spaces, commas and parentheses. `mutates` and `escapes` always need to say which argument.

An effect belongs to where a function is declared, not to its name. If you write your own `fetch` or `useState`, the checker looks at what yours does. For `@pure` and for `pure-modules`, every named effect is an error, so giving something a name never makes it pass.

### React

```js
export default [
  {
    files: ["src/**/*.{ts,tsx}"],
    // Typed linting has to be set up here too.
    plugins: { "pure-program": purity },
    ...purity.configs.react,
  },
];
```

This turns on the rules about [correctness](#correctness), and `allowed-effects`, for three things. The first is what is passed to `useMemo`, `useReducer`, `useState` and state setters, which has to be pure. A pure function cannot change what it did not create, so this also finds changes to state:

```ts
useMemo(() => todos.sort(), [todos]); // Error: changes `todos`
useMemo(() => todos.toSorted(), [todos]); // Fine
setTodos((old) => { old.push(todo); return old; }); // Error: changes `old`
```

Event handlers and effects may be impure, so `todos.push(todo)` is not reported there.

The second is what components and hooks do while they render. They may use other hooks, but they may not have other effects, throw an error, or read a ref or another value that can change. Functions that cannot be traced are reported too.

Components and hooks go by their name, as in React's own plugin: a function whose name starts with a capital letter, or with `use` and then a capital letter. What it returns does not matter. So other functions with such a name are checked too. For example, turn the rule off for the files with route handlers of Next.js, which have to be called `GET` and `POST`:

```js
{ files: ["src/app/**/route.ts"], rules: { "pure-program/allowed-effects": "off" } },
```

The third is [what is rendered](#jsx). `<Profile />` is an error if `Profile` does more than a component may, whatever its name is, and wherever it comes from:

```tsx
const Clock = () => <p>{Date.now()}</p>;

export const Page = () => <Clock />; // Error: `Clock` is used in JSX here, but it calls `Date.now`
```

The two checks of components overlap, and each finds something that the other one misses:

| | By name | Where it is rendered |
| --- | --- | --- |
| A component that this code exports, but does not render | Yes | No |
| A hook | Yes | Only as a part of the component |
| A component with a name in lower case, such as `ui.button`, or without a name | No | Yes |
| A class | No | Yes, its constructor, `render` and `shouldComponentUpdate` |
| A component of a package | No | Yes. It needs [an entry in `effects`](#functions-of-others) |
| A component that comes from props, as in `as={Link}` | No | Always an error, because it cannot be followed |
| Another function with a capital letter, such as `GET` | Yes, by mistake | No |

To allow more for the functions that go by their name, change the options that `configs.react` has:

```js
const [level, components] = purity.configs.react.rules["pure-program/allowed-effects"];

{ rules: { "pure-program/allowed-effects": [level, { ...components, allow: [...components.allow, "log"] }] } },
```

For what is rendered, the list is in the settings:

```js
effects: {
  "react/jsx-runtime": { functions: { jsx: { params: { 0: { effects: ["react:hook", "readsReactive", "log"] } } } } },
},
```

What the rule knows about React is in [`packages/presets`](packages/presets/src/react.ts), as ordinary settings. The checker itself makes no exception for any library, so without `configs.react`, React is checked like every other package. Add your own for other libraries:

```js
{
  settings: {
    "pure-program": {
      effects: {
        "my-library": { functions: { onIdle: { effects: ["react:hook"], params: { 0: { runs: "later" } } } } },
      },
      // Types of objects that can change at any time, such as refs.
      mutable: { "my-library": ["Box"] },
    },
  },
},
```

React has its own plugin, `eslint-plugin-react-hooks`. Version 7.1.1 has rules for some of the same mistakes, such as `purity`, `globals` and `refs`. In our tests, those mostly found what happens directly in one component, while the rules here also follow calls to other functions and files. React's plugin has rules that are missing here, such as `rules-of-hooks`, `exhaustive-deps` and `set-state-in-render`, so use both.

### JSX

JSX is a short notation for a call: compilers turn `<Profile name="Ada" />` into `jsx(Profile, { name: "Ada" })`. The setting `jsx` says in which module that function is, and `effects` says what it does, as for every other function. This is in `configs.react`, somewhat shortened:

```ts
jsx: "react/jsx-runtime",
effects: {
  "react/jsx-runtime": {
    functions: {
      jsx: {
        effects: [],
        params: {
          0: {
            runs: "later",
            effects: ["react:hook", "readsReactive"],
            returns: { runs: "later", inside: { render: { runs: "later", effects: ["react:hook", "readsReactive"] } } },
          },
          "*": { runs: "later" },
        },
      },
    },
  },
},
```

So the rule `allowed-effects` reports `<Profile />` if `Profile` has other effects than those. Nothing in the checker is about React, and the same goes for `createElement(Profile)`. If a library runs a component at once, say `runs: "now"`. What the component does is then a part of the function around it. Without the setting `jsx`, JSX does nothing by itself.

- **Tags of HTML**, such as `<div>`, and variables that hold a text are ignored.
- **`memo`, `forwardRef` and context** are followed, because the settings say what they return.
- **`lazy`** has the same `effects` for what its `import()` gives. So that component is checked where `lazy` is called.
- **Classes** are called with `new`. `effects` are then about creating the object, and `inside` of `returns` is about its methods. This works for every parameter with `effects`. A class in `memo` cannot be followed.
- **A component that is a parameter** is an error, unless the parameter has [a tag](#tags): `const withBorder = (/** @effects react:hook */ Inner: ComponentType) => ...`. The rule `require-pure` then checks what is passed for it. There is no tag for a component inside of props.
- **A component of a package** is an error until `effects` says what it does. To accept all of them: `"my-ui-library": { functions: { "*": { effects: [] } } }`.
- In JSX, `effects` of a parameter only work for what is rendered, and not for props.

### Pure modules

The code at the top level of a module runs when it is imported. The rule `pure-modules` treats that code as one more function that must be pure:

```ts
export const TAX = 0.25; // Fine
export const routes = buildRoutes(pages); // Fine if `buildRoutes` is pure
export const log = () => console.log("Hi"); // Fine: this only defines a function

const start = Date.now(); // Error
window.addEventListener("resize", onResize); // Error
import { user } from "./session"; // Error if importing `./session` has side effects
```

If this holds, the order of imports does not matter, tests can import any file, and it is true that a package has `"sideEffects": false`, which bundlers do not check.

#### Accepting effects

Some files are there to do something, and some libraries do something when they are imported. The rule takes both as options, so this needs no comments that turn off errors, and also works with [`--no-ignores`](#forbidding-ignores):

```ts
import { defineConfig, vue, vueImports } from "pure-program";

export default defineConfig({
  extends: [vue],
  check: [
    {
      rules: {
        "pure-modules": {
          allow: [...vueImports, { path: "axios", effects: ["random"] }],
          scripts: [{ path: "src/main.ts" }, { path: "scripts/*.ts", effects: ["log", "network"] }],
        },
      },
    },
  ],
});
```

In ESLint, it is `"pure-program/pure-modules": ["error", { allow: [...], scripts: [...] }]`.

| Option | Entries |
| --- | --- |
| `allow` | What importing a library may do. `path` is as written in the import, and `*` stands for any text, as in `"*.css"`. `effects` is required, with [the names of the effects](#effects) |
| `scripts` | Files that run, instead of being imported. `path` is a file, folder or pattern, from the folder of the config, or in ESLint, from where it runs. `effects` is everything that its top-level code may do, including its imports. Without `effects`, that can be anything. An empty list accepts nothing |

- **Other effects are still errors.** If an update of a library also uses the network on import, you hear about it. The error lists the effects that are not accepted, so you can start with an empty list.
- **It is only about importing.** Calling a function of the library is checked as before.
- **It does not matter which file has the import.** With `axios` in `allow`, you can also import a file that imports `axios`.
- **The effects stay visible.** A file that imports a script gets an error for what the script does, and a package of yours that imports `axios` still has the effect `random`. Whoever imports that package has to accept it too.
- **`unknown` stands for what the checker could not follow.** Accepting it accepts whatever that is. A library that nothing is known about is an error in any case, except in a script without `effects`.

`vueImports` and `reactImports` have what importing Vue and React DOM does. Importing React itself does nothing.

What an import leads to:

| Import | Result |
| --- | --- |
| Only types | Ignored, since nothing is left of it in the JavaScript |
| A package | What its [effect file](#effect-files) says. Without one, it is an error |
| A module of Node.js, JSON, or an image, font or other asset | Pure |
| `import styles from "./button.module.css"` | Pure, because it is used as a value |
| A `.vue` file | Its scripts are analyzed, but only the imports of `<script setup>`, because the rest runs for each component. Its `<style>` blocks are ignored. `pure-program check` reads it, and [files of other kinds](#vue-svelte-and-others), with a content mapper |
| `import "./global.css"` | An error, because its only purpose is to change the page |

To accept styles, add `{ path: "*.css", effects: ["sideEffect"] }` to `allow`. If the checker is wrong about a library, correct it in [`effects`](#what-you-take-on-trust). Do not write there that a library has no effects if it has some: use [`allow`](#accepting-effects).

In ESLint, which has no types of an imported `.vue` file, its code outside `<script setup>` is only accepted if it is a plain definition, such as `export default { ... }`.

This rule is about what importing a module changes. So unlike in other pure functions, reading a value that can change, such as `window.innerWidth`, is not an error here, and neither is code that can throw. For example, es-toolkit looks for `window` when it is imported, and still passes.

## Checking without ESLint

```sh
pnpm pure-program check
```

This one command replaces three: `tsc --noEmit`, ESLint with this plugin, and the rules of typescript-eslint against unsafe code. It reads the project once for all of them, so it takes [about a thirtieth of the time](#next-to-other-tools). It has no rules about style.

```
src/user.ts:3:14 Nothing checks that this has the type `User`. Check it in code, or give the value the right type where it is made. [no-assertion]
src/user.ts:8:9 Type 'string' is not assignable to type 'number'. (TS2322) [types]
src/cart.ts:12:7 This function must be `@pure`, but it calls `now` → `Date.now` (src/clock.ts:1). [require-pure]

3 problems in 214 files (2.1 s)
```

It reads the `tsconfig.json` in the folder where it runs, with the projects that this one refers to. You can also name folders or files: `pure-program check apps/shop apps/admin/tsconfig.json`. The exit code is 1 if there are problems, and 2 if it could not check.

| Rule | On by default | What it finds |
| --- | --- | --- |
| `types` | Always | Type errors, as `tsc` does |
| `require-pure` | Yes | Functions that are not what their [tag](#tags) says |
| `allowed-effects` | Yes | [Effects that some functions may not have](#allowing-some-effects) |
| `pure-modules` | No | Files that [do something when they are imported](#pure-modules) |
| `no-any`, `no-floating-promises` and 41 others | Yes | Code that TypeScript accepts, but that is [probably a mistake](#correctness) |
| `typescript-options` | Yes | [Options of TypeScript](#options-of-typescript) that the project needs |

Turn rules on and off with `check` in [`pure-program.config.ts`](#pure-programconfigts). The paths start from the folder of that file, and the last entry about a file and a rule counts:

```ts
import { componentsAndHooks, defineConfig, react, reactImports } from "pure-program";

export default defineConfig({
  extends: [react],
  check: [
    { rules: { "pure-modules": { allow: reactImports, scripts: [{ path: "src/main.tsx" }] }, "allowed-effects": [componentsAndHooks] } },
    { files: ["**/*.test.ts", "scripts"], ignores: "scripts/release", rules: { "no-any": false, "no-non-null": false } },
  ],
});
```

`componentsAndHooks` is what React requires of functions with the name of a component or a hook. You can write such entries yourself. They pick functions by name, and not with a selector as in ESLint:

```ts
"allowed-effects": [{ functions: /Reducer$/, allow: [], message: "Reducers must be pure." }],
```

To accept one place, name the error in a comment, on the same line or the one before it. If there is no such error any more, that is an error too, so these comments do not outlive their reason:

```ts
// pure-program-ignore no-assertion: the server has checked this
const user = data as User;
```

`// pure-program-ignore-file no-any: generated code` does the same for a whole file.

#### Adopting it step by step

An existing project can start with type errors and the rules that typescript-eslint has too. Put the rest in a config that all your projects share, and delete one line after the other:

```ts
// packages/config/pure-program.ts
import { defineConfig } from "pure-program";

export const shared = defineConfig({
  check: [
    {
      rules: {
        "allowed-effects": false,
        "require-pure": false,
        "no-assertion": false,
        "no-declare": false,
        "no-unsafe-method": false,
        "no-unsafe-mutation": false,
        "no-unsafe-narrowing": false,
        "no-unsafe-property-value": false,
        "no-unsafe-spread": false,
        "no-unsafe-type-guard": false,
        "typescript-options": false,
      },
    },
  ],
});
```

```ts
// apps/shop/pure-program.config.ts
import { defineConfig } from "pure-program";
import { shared } from "@acme/config/pure-program";

export default defineConfig({
  extends: [shared],
  check: [{ files: "src/new", rules: { "no-assertion": true } }], // Counts more than what is shared
});
```

#### What each rule costs

A rule that is off costs nothing. These are times for the [app with 1,041 files](#next-to-other-tools), on one core and on four, with only these rules on:

| Rules | 1 core | 4 cores |
| --- | ---: | ---: |
| None, only type errors | 0.8 s | 0.3 s |
| One that only looks at the code, such as `no-any` or `no-assertion` | 0.8 s | 0.3 s |
| One that looks at types, such as `no-floating-promises` | 0.8 to 1.1 s | 0.3 to 0.5 s |
| `no-unsafe-mutation` and `no-unsafe-spread`, or only one of them | 1.3 s | 0.6 s |
| `no-unsafe-narrowing` | 1.3 s | 0.7 s |
| All about [correctness](#correctness) | 2.2 s | 0.8 s |

Rules share what they find out, so together they take less than the sum. The three with a line of their own cost the most, because they need to know what each function changes. `require-pure` and `allowed-effects` need that only where code has to be pure, and `pure-modules` for everything that runs on import.

#### Forbidding ignores

With `pure-program check --no-ignores`, no comment can turn off an error. `pure-program-ignore`, `@ts-ignore`, `@ts-expect-error` and `@ts-nocheck` are errors themselves, also in `.d.ts` files, and `pure-program-ignore` has no effect. What the three of TypeScript hide only shows up once they are gone. The config can still turn off rules, because it is in one place that you can review.

**Libraries.** If the check needs to know what a function of a library does, it reads the JavaScript of that library, and keeps the answer. So there is nothing to set up, but the first run takes longer: 12 seconds for 120 libraries, on 4 cores. See [Effects during a check](#effects-during-a-check). ESLint does not do this: it needs [effect files](#effect-files).

**Next to ESLint.** The command brings its own version of TypeScript, so your project can keep TypeScript 6, which typescript-eslint needs. The two versions sort some errors in another order, but find the same effects. There is no support for editors yet: until then, the ESLint plugin shows problems while you type, with the same rules.

**Which TypeScript.** The command finds types and type errors with [tsrs](https://github.com/oxc-project/tsrs), a port of TypeScript 7.1 to Rust by the makers of Oxlint. It is built in, so there is nothing to install. It is [several times as fast](#tsrs-and-the-official-typescript) as asking the official TypeScript, and found exactly the same in all our tests, also in Vue files. But it is a port, so it could find something else in your code. To compare, run `pure-program check --tsc`, which uses the official TypeScript 7.1.

**Systems.** The checker is a program of its own, for Linux with glibc (x64 and arm64), macOS and Windows (x64). It does not run on Alpine Linux yet.

### Vue, Svelte and others

TypeScript cannot read a file such as `Button.vue`. Since version 7.1, it can be given a **content mapper**: a package, usually made by the framework itself, that translates such a file to TypeScript. `pure-program check` uses the same ones. So it finds type errors in templates too, and reports everything where you wrote it, without `vue-tsc` or anything else that is made for one framework.

For Vue, install Vue's mapper. It is still an alpha version, so pin it:

```sh
pnpm add -D --save-exact @vue/content-mapper@4.0.0-alpha.19
pnpm add -D @typescript/native@npm:typescript@~7.1.2 # Only if your project has TypeScript 6
```

Name it in the `tsconfig.json`:

```json
{ "contentMappers": [{ "package": "@vue/content-mapper" }] }
```

A content mapper runs code of a package. TypeScript only does that if you allow it, and so does the command:

```sh
pnpm pure-program check --runExternalCode
```

To allow it for every run, also for the rules about [correctness](#correctness) in ESLint, set `runExternalCode: true` in [`pure-program.config.ts`](#pure-programconfigts). That file is code that runs too, so this is no more of a risk. In ESLint, `settings: { "pure-program": { runExternalCode: true } }` does the same.

A mapper does not tell when code runs, which matters for [pure modules](#pure-modules). If nothing else is known, all code in the file runs on import. The settings `vue` know better. For another framework, you can write this yourself:

```ts
contentMappers: {
  "my-content-mapper": {
    extensions: [".card"], // If there are such files that nothing reads, that is an error
    notOnImport: /^<template>[^]*?^<\/template>/gm, // This code runs later. With a group, only the first group
    hidesErrors: /<!-- @card-ignore -->/g, // Comments of its own that turn off type errors get the error `no-ts-comment`
  },
},
```

Good to know:

- **No file is left out in silence.** It is an error if the mapper is missing, not allowed or fails, and if a declaration such as `declare module "*.vue"` hides that nothing reads a file.
- **You trust the mapper** to translate everything. What it adds itself is not checked, because it is not there when the program runs.
- **Scripts without types**, such as those without `lang="ts"`, only get type errors and the rules about effects.
- **Comments that accept an error** work in scripts, but not in HTML. There, `<!-- @vue-ignore -->`, `<!-- @vue-expect-error -->` and `<!-- @vue-skip -->` hide type errors, so they are errors themselves, as [`@ts-ignore`](#correctness) is.
- **What is not found in templates of Vue:** a call without a result in `{{ log(1) }}`, a list that a component [adds something to](#wider-types), and a ref that is [changed after it was checked](#checks-that-a-function-or-an-await-undoes). No rule looks at what a template does while it is shown, such as `{{ Date.now() }}`. The [tests of the Vue example](apps/vue-example/template-tests) have code for each rule.
- **With `--tsc`**, type guards and values that change after a check are not looked at in these files, because the official TypeScript cannot check a changed copy of them.
- **In ESLint**, type errors in templates are not shown, comments such as `<!-- @vue-ignore -->` are not found, and the rules about effects do not use the mapper. They need a parser that reads the file, such as `vue-eslint-parser`.

### Correctness

These are the rules of typescript-eslint's config `strict-type-checked` that are about what the code does, and some of our own. Each is a rule of its own, and all of them are on. The command and the ESLint plugin have the same ones.

In `pure-program.config.ts`, turn one off with its name, or all of them with `correctness`. A name counts more than `correctness` in the same entry:

```ts
{ files: "src/old", rules: { "no-any": false } },
{ files: "scripts", rules: { correctness: false, "no-floating-promises": true } },
```

In ESLint, `configs.react` and `configs.vue` turn them on, and so does `configs.correctness`, which has nothing else:

```js
export default [
  {
    files: ["src/**/*.ts"],
    languageOptions: { parser },
    plugins: { "pure-program": purity },
    rules: { ...purity.configs.correctness.rules, "pure-program/no-any": "off" },
  },
];
```

If you have rules with these names from typescript-eslint, turn those off, or you get each error twice. In ESLint, these rules run in the checker of the command, with its own TypeScript 7.1. So typed linting does not have to be set up for them, and they are [much faster](#correctness-in-eslint). They do not run on Alpine Linux or with Yarn Plug'n'Play yet, where one error in each file says so.

| About | Errors |
| --- | --- |
| Turning off type checking | `no-any` (`any` in a type), `no-unsafe-any` (using a value of the type `any`, such as what `JSON.parse` or `await response.json()` returns), `no-assertion` (`value as User`, but not `as const` or what TypeScript accepts without it), `no-non-null` (`value!`, also in `let name!: string`), `no-ts-comment` (`@ts-ignore`, `@ts-expect-error` and `@ts-nocheck`), `no-declare` ([`declare`](#declare) outside of `.d.ts` files), `no-unsafe-type-guard` ([type guards](#type-guards) that do not check what they say), `no-unsafe-type-parameter` (`<T>() => T`), `no-unsafe-type-argument` ([types that you claim](#types-that-you-claim) for what a library returns) |
| Types that say something else than they seem to | `no-empty-object-type`, `no-generated-empty-object-type`, `no-invalid-void-type`, `no-misused-new`, `no-unsafe-class-instance-assignment`, `no-unsafe-declaration-merging`, `no-unsafe-function-type`, `no-wrapper-object-types`, `related-getter-setter-pairs` |
| Promises | `await-thenable`, `no-floating-promises`, `no-misused-promises`, `return-await` |
| Errors | `only-throw-error`, `prefer-promise-reject-errors`, `use-unknown-in-catch-callback-variable` |
| Code that does nothing | `no-confusing-void-expression`, `no-unnecessary-condition`, `no-unused-expressions`, `no-useless-default-assignment` |
| Operators and texts | `no-base-to-string`, `no-unsafe-unary-minus`, `restrict-plus-operands`, `restrict-template-expressions` |
| Lists, objects and methods | `no-array-delete`, `no-for-in-array`, `no-implied-eval`, `no-misused-spread`, `no-var`, `unbound-method` |
| Values that get a [wider type](#wider-types) | `no-unsafe-mutation`, `no-unsafe-spread` |
| Checks that a [function or an `await` undoes](#checks-that-a-function-or-an-await-undoes) | `no-unsafe-narrowing` |
| Methods that [accept too little](#methods-that-accept-too-little) | `no-unsafe-method` |
| Values that [do not fit their property](#values-that-do-not-fit-their-property) | `no-unsafe-property-value` |
| Enums | `no-duplicate-enum-values`, `no-mixed-enums`, `no-unsafe-enum-assignment`, `no-unsafe-enum-comparison` |

Except for those that turn off type checking, those about wider types and undone checks, `no-unsafe-method`, `no-unsafe-property-value`, and `no-var`, the names are those of typescript-eslint, and so is what they find. They leave out what is only a matter of style:

- `no-confusing-void-expression` accepts `() => console.log(value)`, and `return log(value)` in a function that returns nothing.
- `no-empty-object-type` accepts an empty interface that extends another.
- `no-unnecessary-condition` accepts `while (true)`.
- `no-unused-expressions` accepts `isOpen && close()`.
- `only-throw-error` accepts to throw what a `catch` got, and `restrict-template-expressions` accepts numbers.
- `return-await` is only about places where it changes which errors are handled.

Rules that are only about style are not here, such as `no-deprecated`, `no-namespace`, `no-unnecessary-type-arguments` and `require-await`.

### `declare`

`declare` tells TypeScript that something exists, and nothing checks that. `no-declare` only allows it in `.d.ts` files, so that all such claims are in one place:

```ts
declare const VERSION: string; // Error: if the build does not set it, this crashes
console.log(VERSION.length);
```

Import the real thing, or move the line to a `.d.ts` file. That also goes for functions, classes, enums, `declare global` and `declare module "..."`. There are no exceptions, so these are errors too:

- **Fields.** Nothing sets `declare name: string` in a class. Give the field a value instead.
- **Types.** In `declare namespace Options { ... }` with only types, and in `declare type`, the word does nothing. Remove it.
- **Keys of branded types**, as in `declare const brand: unique symbol`. A type can do without: `type UserId = string & { readonly __brand: "UserId" }`.

What a `.d.ts` file says is still not checked.

### Type guards

TypeScript believes a type guard without looking at its code. `no-unsafe-type-guard` reports a guard whose code does not prove the type:

```ts
interface User { name: string; age?: number }

// Error: this can return `true` without a check that `value.name` has the type `string`.
const isUser = (value: unknown): value is User => typeof value === "object" && value !== null && "name" in value;

// Fine
const isUser = (value: unknown): value is User =>
  typeof value === "object" && value !== null &&
  "name" in value && typeof value.name === "string" &&
  (!("age" in value) || typeof value.age === "number");
```

It looks at both results, because TypeScript believes both:

- Where the guard returns `true`, each property has to be checked, also the optional ones.
- Where it returns `false`, the value may not have the type. `(value: unknown): value is string => typeof value === "string" && value !== ""` is an error: for `string | number`, TypeScript takes `""` for a number in the `else`. Return a `boolean` in such a case. In `list.filter(...)`, `find` and `findLast`, this does not matter, so it is not checked for a guard that is written there.

`asserts value is User`, `asserts value` and `this is User` are checked too, and so are overloads. Guards that are only declared, such as those of a library, are not.

The proof comes from TypeScript itself, so what works in an `if` works here: `typeof`, `instanceof`, `in`, comparisons, `switch`, and calls of other guards. These work too:

- reading properties after an assertion, as in `const user = value as Partial<User>`: the asserted type does not count, only the checks do
- `["a", "b"].includes(value)` and `names.has(value)`, `Object.hasOwn(value, "name")`, and `Boolean(value)`
- `Array.isArray(value) && value.every(isUser)`

It cannot follow loops over a list, a schema such as `schema.safeParse(value).success`, a regular expression, or a function that returns a `boolean`. For a list, use `every`. With a schema, use the value that it returns instead of a guard. For a type such as `string & { __brand: "email" }`, which no code can prove, accept the error with a comment (`// pure-program-ignore no-unsafe-type-guard: ...`) in the one place that makes such values.

### Types that you claim

Some libraries let you choose the type of what they return, although nothing checks it. `no-unsafe-type-argument` reports that:

```ts
// In axios: get<T>(url: string): Promise<{ data: T; ... }>
const { data } = await axios.get<User>("/user"); // Error: nothing checks that this is a `User`.

const { data } = await axios.get<unknown>("/user");
if (isUser(data)) show(data); // Fine
```

This is the same as `data as User`. Types are gone when the program runs, so `get<User>("/user")` and `get<string>("/user")` are the same call, and no function can return the right thing for both. A type that is only expected, as in `const user: User = get("/user")`, is an error too, because TypeScript then chooses it for you.

Fine is everything that can be true:

- `unknown`, `void`, and what the library itself says: `getConfig()` for `getConfig<T = Config>(): T`. Then the library claims it, and not you.
- A function that gets something with that type, such as a schema or a callback: `parse<User>(userSchema, data)`.
- A result that can be there without such a value: `useState<User>()` can give `undefined`, and `new Set<User>()` is empty.

In your own code, the error is where such a function is written: `no-unsafe-type-parameter`, or `no-assertion` inside of it.

It does not find everything:

- Results that can be `null` or `undefined`, as in `document.querySelector<HTMLInputElement>("input")`, and lists, as in `findAll<User>()`. The type of the function can be true, although the value may still be something else.
- Functions where the type is also in an argument that says nothing about the value, or only in what a callback gets, as in `listen<User>("login", user => ...)`.
- Values that a method of the result gives later, as in `http.get<User>(url).subscribe(...)` in Angular.
- What is more than four steps inside of the result.

### Wider types

TypeScript accepts a `Dog[]` where a function takes an `Animal[]`. That is right for a function that only reads the list, and wrong for one that puts a cat in it. Two rules find the calls where it goes wrong, by looking at what the function does, and at the functions that it calls.

`no-unsafe-mutation` reports a value that gets a wider type in code that changes it:

```ts
const count = (animals: Animal[]) => animals.length;
const addCat = (animals: Animal[]) => { animals.push(cat) };

count(dogs); // Fine
addCat(dogs); // Error: `animals.push(cat)` can put something in `dogs[…]` that its own type does not allow.
addCat([...dogs]); // Fine, since nothing else has this list
```

The same goes for objects, `Map` and `Set`, for `delete`, for tuples that get more items or other places for them, for props of components, and for a variable with a type, as in `const animals: Animal[] = dogs`.

Some functions cannot be followed, such as those of a library without an [effect file](#effect-files), or one that was passed as an argument. If such a function takes a list, `Map` or `Set` with a wider type, that is an error too, unless the type is `readonly`, as in `readonly Animal[]`. For a function that is passed as an argument, the [tag](#tags) `@noMutation` works as well. If it takes an object of which only a property has a wider type, that is accepted: most such functions only read it. On the code of 19 popular packages, reporting those too gave more than 900 further errors.

`no-unsafe-spread` reports a call that hides a property which a spread then copies over another one:

```ts
const configure = (options: { name?: string }) => ({ retries: 3, ...options });

const input = { name: "Ann", retries: "many" };
configure(input); // Error: `input` also has `retries`, which the type `{ name?: string }` does not show.
configure({ name: input.name }); // Fine
```

`Object.assign` and spreads in JSX count too. A hidden property that replaces nothing is fine.

Neither rule finds everything:

- A function that [keeps the list](#known-exceptions), or returns it, and code that changes it after that.
- A wider type that comes from elsewhere: the type of what a function returns, a property that is assigned, or a type assertion.
- Properties that no type shows, such as those of what a library returns, or of parsed JSON.
- Spreads in functions that cannot be followed.
- What a template passes to a component, as in Vue.
- Places that are more than four steps inside of a value.

### Checks that a function or an `await` undoes

After a check, TypeScript believes that a value stays the same until something is assigned to it right there. It does not notice when a function changes the value:

```ts
const clearName = (user: User) => { user.name = undefined };

if (user.name !== undefined) {
  clearName(user);
  user.name.length; // TypeScript accepts this, but it fails
}
```

`no-unsafe-narrowing` reports the last line, and says which call changed the value, where, and what to do:

```
`clearName(user)` (line 4) may have changed `user.name`, in `user.name = undefined` (src/user.ts:1), so the check on line 3 no longer counts. Here, `user.name` can be `string | undefined`. Check `user.name` again after the call, or save it before the call and use that: `const name = user.name`.
```

There are two ways to fix it:

```ts
// Check again, if you want the name as it is after the call. Any kind of check works.
clearName(user);
user.name?.length;

// Save it first, if you want the name from before the call.
const { name } = user;
if (name !== undefined) {
  clearName(user);
  name.length;
}
```

After such a call, `no-unnecessary-condition` accepts the second check too.

The call itself is fine, and so is a function that only changes other properties, or that puts a value of the type that was checked. The rule also finds:

- methods, such as `this.logout()` after `if (this.user)`, and `list.shift()` after `if (list[0])`
- functions that change a variable outside of them, and callbacks that run right away, as in `forEach`
- properties that tell the type of an object, such as `shape.kind`
- what an `await` waits for, if that is the call that changes the value

#### During an `await`

While a function waits, other code can run, such as a click handler. So the same goes for a check before an `await` and a use after it:

```ts
const logOut = () => { session.user = undefined };

if (session.user !== undefined) {
  await save();
  session.user.name; // `logOut` could have run
}
```

The fixes are the same: check again after the `await`, or save the value in a `const` before it. The rule reports this if some code in the project sets the variable or property to a value that the check ruled out. It does not matter if that code can really run at that moment, since nobody can know. These are fine:

- a `const`, and a variable that only the waiting function itself sets
- an object that was created in the function, and that nothing else got before the `await`
- a property that no code in the project changes in that way

For that last one, something else could still change it, such as a library. On the code of 14 packages with about 8,000 uses of `await`, reporting that too would give about 60 errors instead of 11. But `no-unnecessary-condition` accepts it if you check such a property again after an `await`, as in `if (signal.aborted) return`.

#### What it does not find

It does not find everything:

- **Functions that cannot be followed**, such as those of a library. On the code of 25 popular packages, reporting those too gave about 190 further errors, and nearly all of the functions only read the value.
- **The same function running twice at once**, if only that function changes the value.
- **Generators**, where other code runs during a `yield`.
- **Code that runs later**, as in `setTimeout`, if there is no `await` in between.
- **Another name for the same object**, as in `const same = user; clearName(same)`.
- **Getters and setters** that change something.
- **Refs in templates of Vue**, as in `v-if="user"`. In scripts, `user.value` is checked. With `--tsc`, nothing in [files that a content mapper reads](#vue-svelte-and-others) is.

It also cannot know that a result tells whether something changed. If `remove(user)` returns `false` when it changed nothing, a use of `user.name` after `if (!remove(user))` is still an error.

### Methods that accept too little

TypeScript checks that a function in a property accepts everything that its type says. For a method, it does not. `no-unsafe-method` does:

```ts
interface Handler { handle(animal: Animal): void }

const handler: Handler = {
  handle(dog: Dog) { dog.bark(); }, // Error: `handle` of `Handler` can get a value of the type `Animal`, but this only accepts `Dog`.
};
handler.handle(cat); // This would crash
```

The same goes for a class that `implements` or `extends` another type, for an interface that `extends` one, and for a value that gets the type later, as in `const handler: Handler = dogHandler` or `use(dogHandler)`. Values inside of other objects, lists, `Map`, `Set` and promises count too, and so do optional parameters: `set(name: string)` is an error where the type says `set(name?: string)`.

TypeScript leaves this out so that a `Dog[]` can be an `Animal[]`, although its `push` only accepts dogs. That is still fine here, because [`no-unsafe-mutation`](#wider-types) reports the code that puts a cat in it. For your own types, such as a `Cage<Dog>` that is used as a `Cage<Animal>`, it is an error if they have a method such as `set(value: T)`. If the code only reads, give it a type without that method.

It does not find everything:

- Methods with a parameter of the type `this`, or of a type parameter of the method itself.
- A type of a library that does not fit to another type of a library, since you cannot change those. `Box<Dog>` as `Box<Animal>` is still checked.
- Constructors, and what a function passes to a callback.
- What is more than four steps inside of a value. Of what its functions return, only the first 100 properties are compared.

### Values that do not fit their property

TypeScript does not check a value whose key is only known when the code runs. `no-unsafe-property-value` does:

```ts
type Form = { name: string; age: number };

const update = (form: Form, key: keyof Form, value: string): Form =>
  ({ ...form, [key]: value }); // Error: `key` can be `age`, which has the type `number`, but this value has the type `string`.

update(form, "age", "old").age.toFixed(); // This would crash
```

Tie the type of the value to the key instead:

```ts
const update = <K extends keyof Form>(form: Form, key: K, value: Form[K]): Form =>
  ({ ...form, [key]: value });

update(form, "age", "old"); // TypeScript reports this
```

There is no error if the value fits every property that the key can name, if it comes from the same place as the key (`[key]: other[key]`, or `[change.key]: change.value` where each part of the type of `change` has both), or if a later property always replaces it. A key of the type `string` can name every property, unless the type has an index signature such as `[name: string]: Style`: then it is taken to be another name.

The same rule checks `Object.assign`, where TypeScript does not compare the types at all:

```ts
Object.assign(form, { age: "old" }); // Error: This gives `age` a value of the type `string`, but it has the type `number`.
```

It does not find everything:

- A call that passes a key and a value that do not belong together, see [Known exceptions](#known-exceptions).
- An object such as `{ [key]: value }` that is first kept in a variable, and gets its type later.
- Keys with a template type, such as `` `on${string}` ``.
- `Object.assign` with a list of arguments (`...sources`), or with a value of a type such as `Record<string, string>` for an object with other properties.

### Known exceptions

Some mistakes are not reported on purpose, because they are rare, or because a rule would also report much correct code.

**Fields that are used before they are set.** Fields get their values from top to bottom, and those of a parent class come first. TypeScript reports `total = this.names.length` here, but not when a method reads the field:

```ts
class Shop {
  total = this.count(); // This would crash: `names` is not set yet
  names = ["a"];
  count() { return this.names.length; }
}
```

The same happens if the constructor of a parent class calls a method that reads a field of the child class. Set the fields first, or do not call methods while the object is being created.

**Lists that are kept, and changed later.** [`no-unsafe-mutation`](#wider-types) looks at one call at a time. Here, the call that gets `dogs` changes nothing, and the call that changes something does not get `dogs`:

```ts
class Kennel {
  constructor(private animals: Animal[]) {}
  add(animal: Animal) { this.animals.push(animal); }
}

const kennel = new Kennel(dogs);
kennel.add(cat); // Now `dogs` has a cat
```

If the class should share the list, let it remember the type:

```ts
class Kennel<T extends Animal> {
  constructor(private animals: T[]) {}
  add(animal: T) { this.animals.push(animal); }
}

const kennel = new Kennel(dogs); // A `Kennel<Dog>`
kennel.add(cat); // Error: a cat is not a `Dog`
```

`new Kennel<Animal>(dogs)` still gets around that. If the class should have a list of its own, copy it: `this.animals = [...animals]`. If it only reads the list, take a `readonly Animal[]`.

**A key and a value that do not belong together.** With the `update` from [above](#values-that-do-not-fit-their-property), TypeScript reports `update(form, "age", "old")`, but not a call where the key can be one of several names:

```ts
const onChange = (key: keyof Form, value: string | number) =>
  update(form, key, value); // `key` can be `age` while `value` is a text
```

If that can happen, pass the two as one pair, which TypeScript checks together:

```ts
type Change = { key: "name"; value: string } | { key: "age"; value: number };

const update = (form: Form, change: Change): Form =>
  ({ ...form, [change.key]: change.value });

update(form, { key, value }); // TypeScript reports this
```

**Rare ones.** Each of these can crash too:

```ts
// The order or the length of a tuple changes
const pair: [string, number] = ["a", 1];
pair.reverse();
pair[0].toUpperCase();

// A list with empty places
for (const name of new Array<string>(3)) name.toUpperCase();

// A `.d.ts` file is wrong: `globals.d.ts` has `declare const VERSION: string`, but nothing sets it
VERSION.toUpperCase();

// A hidden property is read: `stored` is `{ ann: 41, note: "guess" }`
const ages: { ann: number } = stored;
const all: Record<string, number> = ages;
Object.values(all).map((age) => age.toFixed());

// A getter returns something else the second time
class Queue {
  #items = ["a"];
  get next() { return this.#items.shift(); }
}
const queue = new Queue();
if (queue.next !== undefined) queue.next.toUpperCase();
```

### Options of TypeScript

Some mistakes are only found with the right options in `tsconfig.json`. A project without them gets the error `typescript-options`, which lists all that are missing. To add them later, turn it off with `"typescript-options": false`. If that entry has `files`, those are about the `tsconfig.json`. In ESLint, it is a rule, which reports it in each file.

| Option | Why |
| --- | --- |
| `"strict": true`, with everything that it turns on | Without it, `null` and `any` are accepted almost everywhere |
| `"noUncheckedIndexedAccess": true` | `list[0]` can be `undefined` |
| `"exactOptionalPropertyTypes": true` | For `{ name?: string }`, `{ name: undefined }` is something else than `{}`, such as when it is spread over another object |
| `"noImplicitReturns": true` | A function that returns a value in one branch can forget it in another |
| `"noImplicitOverride": true` | A method can replace one of its parent class by accident, or stop doing so when that gets another name |
| `"noFallthroughCasesInSwitch": true` | A forgotten `break` runs the next `case` too |
| `"allowUnreachableCode": false` | Code after a `return` never runs. If this is not set, only editors show it |
| `"allowUnusedLabels": false` | `{ a: 1 }` can be a block with a label instead of an object |

Three others are on by default, and may not be turned off: `noUncheckedSideEffectImports`, `forceConsistentCasingInFileNames`, and type checking itself, with `noCheck`.

Not required are options that are only about style (`noUnusedLocals`, `noUnusedParameters` and `noPropertyAccessFromIndexSignature`), about how code is built (`isolatedDeclarations`, `verbatimModuleSyntax` and `erasableSyntaxOnly`), and `skipLibCheck`, which is about the types of libraries.

## What counts as pure

A function is **impure** if it, or anything it calls:

- calls a function that is listed as impure, such as `console.log`, `Math.random` or `fetch`,
- assigns to a variable outside the function,
- changes an object, array, `Map` or the like that it did not create itself,
- [throws an error](#errors), or returns a promise that is rejected,
- [reads something from outside that can change](#values-that-change).

The error shows the calls that lead to the side effect:

```
This function must be `@pure`, but it calls `discountedTotal` → `discountFactor` → `console.log` (src/pricing.ts:17)
```

It is **unknown** if it calls something that cannot be traced, or a library function of which nothing is known. You can [say what it does](#what-you-take-on-trust). This is an error too where purity is required. Otherwise it is **pure**. What the functions of JavaScript itself do is in [a catalog](packages/builtins/README.md) of all of them: their effects, and what they change, keep, return and call.

### Changing objects

There is one rule for functions, blocks and the top level of modules: **code may change what was created during the same run, and nothing else.** A run is one call of the function, with everything it calls, or one import of the module.

```ts
const total = (items: Item[]) => {
  const names: string[] = [];
  for (const item of items) names.push(item.name); // Fine: `names` was created in this call
  items.sort(); // Error: `items` was not
};
```

If it cannot be shown where an object comes from, changing it is an error. For example, `groups[key].push(item)` is one for a plain object, because `groups["__proto__"]` is an object that everything shares. With `new Map()` or `Object.create(null)`, it is fine.

For each function, the checker also works out which of its arguments it changes, and whether it changes `this`. That is passed on through calls: with `const add = (list: Item[]) => { list.push(item); }`, `add([])` is fine, and `add(items)` is an error for whoever does not own `items`.

Methods of a regular expression with the flag `g` or `y`, such as `test`, change the position where it goes on. So a function may use them on a regular expression that it created, but not on one it shares.

### Errors

A type does not tell that a function can throw. So an error that can leave the function makes it impure, also if another function throws it, or a promise is rejected with it. An error that is caught inside does not count:

```ts
const parse = (text: string) => JSON.parse(text); // Impure: throws if `text` is not JSON

const parse = (text: string) => { // Pure: the return type has all results
  try {
    return { value: JSON.parse(text) };
  } catch {
    return { error: "This is not JSON" };
  }
};
```

An error that is thrown in `catch` or `finally` does leave the function. In an `async` function, `try` only catches errors of promises that it waits for with `await`. That also goes for promises that a called function starts: if `save` starts one and drops it, `try { save(); } catch {}` does not make up for that.

A function that you pass is followed too. If `attempt` only calls it inside `try`, `attempt(parse)` cannot throw. If it also calls it elsewhere, or keeps it for later, it can.

#### Promises

A function can throw right away, or return a promise that is rejected later. Those are two things, because `try` around a call only catches the first. Inside a function, both are followed:

```ts
/** @effects network */
const loadName = async (id: string) => {
  const user = loadUser(id); // Fine: nothing can go wrong before the `await`
  try {
    return (await user).name;
  } catch {
    return "Unknown";
  }
};
```

The first thing that happens with such a promise has to handle it, or nothing may wait for it when it is rejected. So after `const a = load(); const b = load();`, use `await Promise.all([a, b])` instead of `await a; await b`.

In a tag, `throws` stands for both. A function with `@effects network` does not throw, and its promise is never rejected.

A promise that comes from elsewhere, such as an argument or a property, can be rejected as far as anyone knows. A function that waits for it can throw, unless it catches that. To ask your callers for a promise that is never rejected, put a tag in front of the parameter:

```ts
const show = async (/** @pure */ user: Promise<User>) => { output.textContent = (await user).name; };

show(loadUser("1")); // Error: it can be rejected
show(loadUser("1").catch(() => nobody)); // Fine
```

For [functions of others](#functions-of-others), a promise has `effects` of its own. That list can only have `"throws"`:

```ts
// Does not throw, but the promise can be rejected
loadUser: { effects: ["network"], returns: { promise: { effects: ["throws"] } } },
// Needs a promise that is never rejected
show: { effects: ["dom"], params: { 0: { promise: { effects: [] } } } },
```

Without `promise`, `"throws"` in the list of the function stands for both, and a list without it for neither.

#### Errors that cannot happen

Throwing is allowed where TypeScript has proven that the code never runs, because a value there has the type `never`:

```ts
const assertNever = (value: never): never => { throw new Error(`Not expected: ${value}`); };

switch (shape.kind) {
  case "circle": return shape.radius;
  case "square": return shape.side;
  default: return assertNever(shape); // Fine. An error as soon as there is another kind
}
```

A cast to `never` does not count as proof.

#### Functions of JavaScript

Many functions of JavaScript itself only throw for some values. Whether such a call counts depends on what the arguments show:

| Call | Counts as throwing |
| --- | --- |
| `JSON.parse(text)`, `new RegExp(text)`, `decodeURIComponent(text)` | Yes, unless the text is in the code, and is valid |
| `encodeURIComponent(text)` | The same. It throws for half of an emoji |
| `JSON.stringify(value)` | Only if the type allows a `bigint`, `any`, or an object that can contain itself |
| `price.toFixed(digits)`, `text.repeat(count)` | Unless the number is in the code, and in range |
| `new Array(length)` | The same, but `list.length` is fine too |
| `new Intl.NumberFormat(locale)`, `date.toLocaleString(locale)` | Unless there is no locale, or it is in the code and valid |
| `list.reduce(f)` | Yes, without a first value: the list can be empty |
| `date.toISOString()` | Yes, for an invalid date |
| `a / b`, `a % b` | Only for a `bigint`, unless `b` is in the code and not zero |
| `fetch(url)` | Yes, besides its side effect |

These do not count: arguments of the wrong type, writing to a frozen object, reading a property of `null`, and running out of memory. TypeScript finds the first and the third.

### Values that change

What a function reads from outside is not in its type either. That is fine for something that stays the same. It is an error for a variable that some code assigns to later, for an object, list or class that some code changes, in any file of the project, and for values of the browser such as `window.innerWidth`. Pass the value as an argument instead.

Reactive values, such as refs in Vue, are errors for `@pure` too. Only rules made for it, such as [`pure-computed`](#rules-about-effects), allow reading them.

These are missed:

- an object that is only changed through another variable,
- a variable that is only changed in the template of a Vue component,
- `process.env`, which counts as something that does not change.

### Functions that return functions

In `const isTexts = arrayOf(isText)`, the function in `isTexts` is the one that was written in `arrayOf`, and it keeps `isText`. So calling `isTexts` is pure if both are. A callback only counts where it can be called: `memo(isText)` does not call `isText`, but calling its result can.

## What it cannot promise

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

Some standard functions depend on the machine, such as `toLocaleString` on its language. The catalog lists which, but no rule reports it.

Anyone who can write code can also write `// eslint-disable`. If the checker has to hold for code that you do not trust, run ESLint with `--no-inline-config`, and keep the config out of reach of that code. Trust can only be given in the config, never in the code itself. For hostile code, use this next to a sandbox, not instead of one.

## Packages

| Path | What it is |
| --- | --- |
| `crates/core` | The analyzer, in Rust: the lazily filled purity map, and the inference |
| `crates/correctness` | The rules about [correctness](#correctness), in Rust, on the types of TypeScript 7.1 |
| `crates/typescript` | Syntax, types and symbols: from tsrs, a port of TypeScript 7.1 that is built in, or from the official TypeScript, which then runs next to it |
| `crates/analysis` | Finds out what TypeScript code and the JavaScript of libraries does. `packages/analysis` does the first for ESLint |
| `crates/checker` | The program behind `pure-program check`, with its rules, comments and config, and behind `pure-program generate` |
| `crates/wasm` | Makes `crates/core` callable from JavaScript |
| `packages/core` | `@pure-program/core`: the WebAssembly build with TypeScript types |
| `packages/builtins` | `@pure-program/builtins`: what each function of standard JavaScript does |
| `packages/pure-program` | `pure-program`: the command that [checks a project](#checking-without-eslint) and makes [effect files](#effect-files), and `defineConfig` |
| `packages/checker` | `@pure-program/checker`: reads the config, and runs the program from `crates/checker`. The packages `checker-linux-x64` and so on have that program, one for each system |
| `packages/typescript` | `@pure-program/typescript`: the parts of TypeScript that the analysis uses, from version 6, or from the API of version 7.1 |
| `packages/analysis` | `@pure-program/analysis`: finds out what TypeScript code does, for the ESLint plugin. The command only reads its config with it |
| `packages/presets` | `@pure-program/presets`: settings for React and Vue. The only place that knows about a library |
| `packages/eslint-utils` | `@pure-program/eslint-utils`: for writing ESLint rules that use the purity map |
| `packages/eslint-plugin` | `@pure-program/eslint-plugin`: the rules `require-pure`, which also checks [tags](#tags), `allowed-effects`, `pure-modules`, and those about [correctness](#correctness) |
| `packages/example-rules` | Four example rules, used by the playground and the Vue example |
| `packages/oxlint-plugin` | `@pure-program/oxlint-plugin`: the same rule for Oxlint, very limited for now |
| `packages/effects` | `@repo/effects`: the effect files for the libraries that the example apps use |
| `apps/libraries` | [120 popular packages](#popular-packages), and what importing them does |
| `apps/playground` | A small Vite app to try the plugins on |
| `apps/react-example` | A React app with working components, and mistakes for each of the rules |
| `apps/shop-example` | The core and the edge of a small shop, with `@pure`, `@effects` and mistakes in both |
| `apps/stress-test` | Generates a large React app, and [measures](#performance) what linting it takes |
| `apps/vue-example` | A Vue app where computed properties may only read reactive values, with mistakes in a template. Its tests have code for each rule in a template |
| `e2e` | A small monorepo that installs what would be published, and uses it as you would |

## How it works

1. A rule asks whether a function is pure.
2. If the map has no answer, the analyzer asks its *host* for facts about the function: which functions it calls and [what else it does](#effects).
3. It does the same for each function that is called, then combines the answers and stores the result.

The analyzer never sees code or types, only numbers for functions and plain data about them. This is the `Host` and `Analyzer` interface in [`packages/core/src/index.ts`](packages/core/src/index.ts), and it allows both sides to be replaced:

- **The core in another language**, such as Go or Haskell: implement `createAnalyzer`, and pass the cases in [`packages/core/test/cases.json`](packages/core/test/cases.json).
- **Another version of TypeScript**: the analysis only uses [`packages/typescript`](packages/typescript/src), which gives the functions of TypeScript 6, or the same ones on top of the API of 7.1. The command uses 7.1. The ESLint plugin uses 6, because typescript-eslint requires a version below 6.1 today. The tests run on both.

## Performance

The app `apps/stress-test` generates React apps and lints them with and without pure-program. The times below are from one run each, on 4 cores of an Intel Xeon at 2.80 GHz with 16 GB, with Node.js 22. Runs of the same setup differ by up to 25%, so read them as rough figures.

"Untyped" and "typed" are the configs `recommended` and `recommendedTypeChecked` of typescript-eslint:

| Files | Lines | Untyped | Typed | Typed + `configs.react` | Typed + `configs.react` and `pure-modules` |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 250 | 22,152 | 3.4 s | 11.5 s | 19.4 s | 21.3 s |
| 1,000 | 88,512 | 9.0 s | 42.9 s | 72.8 s | 66.3 s |
| 2,000 | 176,992 | | 88.1 s | 137.0 s | |

For 1,000 files, memory use is about 2.0 GB with "typed", and 2.2 GB with pure-program.

TypeScript finds types when a rule first asks for them, and remembers them. So the first rule that asks pays for the others. This is the time in the rules alone, on the app with 1,000 files, when the types that typescript-eslint asks for are already loaded. It was measured once:

| Rules | Seconds |
| --- | ---: |
| All of `recommendedTypeChecked` | 9.7 |
| All of pure-program | 32.0 |
| `pure-program/allowed-effects` | 28.5 |
| `pure-program/pure-modules` | 2.3 |
| `pure-program/require-pure` | 1.2 |

The app has no tags. How long `require-pure` takes with many of them was not measured.

So loading types is not what makes pure-program slower than typescript-eslint. In a profile of an older version, 59% of the time in its rules was spent on questions to TypeScript, over four times as many as typescript-eslint asks. Another 40% was its own TypeScript code. The core in Rust, with passing data to and from WebAssembly, took less than 1%.

Measure it again with `pnpm stress-test`, per rule with `pnpm --filter stress-test measure-rules`, and with the types loaded with `pnpm --filter stress-test measure-warm`.

### Next to other tools

These are times for `tsc`, Oxlint, ESLint and `pure-program check`, each on its own, on the same React app with 1,041 files and 88,792 lines. They are medians of 3 runs, on a slower machine than the tables above, so only compare these with each other:

| Tool | Types | Unsafe code | Purity | 1 core | 4 cores |
| --- | --- | --- | --- | ---: | ---: |
| `tsc` 6 | Yes | | | 14.5 s | 10.1 s |
| `tsc` 7.1 | Yes | | | 1.9 s | 0.7 s |
| Oxlint, rules without types | | Partly | | 0.1 s | 0.1 s |
| Oxlint, type-aware, with tsgolint | | Yes | | 3.7 s | 1.1 s |
| Oxlint, type-aware, with tsrs | | Yes | | 1.2 s | 0.5 s |
| Oxlint, type-aware and `--type-check`, with tsgolint | Yes | Yes | | 4.3 s | 1.5 s |
| Oxlint, type-aware and `--type-check`, with tsrs | Yes | Yes | | 1.1 s | 0.5 s |
| ESLint, type-aware | | Yes | | 43.9 s | 21.0 s |
| ESLint, type-aware, and our plugin | | Yes | Yes | 80.6 s | 62.5 s |
| `pure-program check`, without purity | Yes | Yes | | 2.3 s | 1.4 s |
| `pure-program check` | Yes | Yes | Yes | 6.4 s | 2.2 s |

So with four cores, the command takes about a thirtieth of the 73 s that `tsc` 6 and ESLint with our plugin take together. Without purity, it takes about as long as Oxlint with tsgolint, and two to three times as long as Oxlint with tsrs, which it uses itself.

What each of them ran:

- **Rules without types**: the 24 rules of `recommended` in typescript-eslint. **Type-aware**: the 47 of `recommendedTypeChecked`. Oxlint got the same lists as ESLint, instead of its own defaults.
- **`pure-program check`, without purity**: type errors and [`correctness`](#correctness). That has most of those 47 rules and some stricter ones, so the work is similar, but not the same.
- **Our plugin, and purity**: `allowed-effects`, `require-pure` and `pure-modules`.
- **Cores**: with one core, no process can use a second one. With four, ESLint ran with `--concurrency 4`, Oxlint with `--threads 4` and our command with `--workers 3`, which is four threads. `tsc` 6 has no such setting, but Node.js cleans up memory on other cores.
- **Backends of Oxlint**: tsgolint uses TypeScript 7 in Go, and tsrs is a port of it to Rust. Oxlint uses tsrs if it is installed.

The versions were TypeScript 6.0.3 and 7.1.2, Oxlint 1.99.0, tsgolint 7.1.2000, tsrs 7.1.0, ESLint 10.17.0 and typescript-eslint 8.77.0.

Measure it again with `pnpm benchmark`, which takes about 5 minutes, or 15 with `pnpm benchmark --eslint`. Without that, it leaves out ESLint. There are mistakes in each folder of the app, and it stops if a tool does not find exactly those that it should. Run nothing else meanwhile: the slowest run of a tool took up to 50% longer than its fastest. On macOS, it cannot limit a tool to one core, so there only the settings of the tools differ.

The table is about the program that `pnpm build` makes. The published one is built with the profile `dist` in [`Cargo.toml`](Cargo.toml), which optimizes it together with tsrs. In a comparison of the two, it took 7 to 12% less time. To measure that one, run `pnpm --filter @pure-program/checker build:dist` first, which takes about 4 minutes.

### tsrs and the official TypeScript

The same runs of `pure-program check`, with [tsrs](#checking-without-eslint), and with the official TypeScript 7.1.2 (`--tsc`):

| | 1 core | 4 cores |
| --- | ---: | ---: |
| Without purity | 2.3 s | 1.4 s |
| Without purity, `--tsc` | 15.6 s | 6.2 s |
| All rules | 6.4 s | 2.2 s |
| All rules, `--tsc` | 19.5 s | 8.4 s |

tsrs is a part of the program, so all threads share one project, and the rules read types from memory. The official TypeScript is another process, one for each thread, which has to be asked about each thing.

### Correctness in ESLint

The rules about [correctness](#correctness) check all files at once when ESLint asks for the second one. If a file is linted again, as in an editor, only that one is checked. These are the seconds for ESLint on the same app, on another machine and in one run, so only compare them with each other:

| Rules | 1,000 files | 4 threads | One file |
| --- | ---: | ---: | ---: |
| None, only the parser | 6.6 | | 0.6 |
| `configs.correctness` | 11.0 | 7.9 | 0.9 |
| `strictTypeChecked` of typescript-eslint | 57.4 | 27.1 | 3.3 |

The last one has about 70 rules, also about style, so the work is not the same.

## Effect files

An effect file says what the functions of a package do, as a `.d.ts` file does for types. It is read instead of the code of the package, which would take too long each time.

### Effects during a check

`pure-program check` makes effect files itself for the libraries that it needs to know about, unless the config already has one that fits. It reads the JavaScript that is installed, not the `.d.ts` files. An error in a library is never reported, only what it means for your code. What a package from npm says about its own effects is ignored, because then a package could turn off the check for itself. To trust it anyway, name its file [in the config](#what-you-take-on-trust).

The files go to a cache in the `node_modules` folder of the package where the command runs, so that no package changes files of another one or of the root. Each has a digest of all code that was read. If that is different, for instance because someone patched the library, the check reads it again.

To commit the files instead, name a folder in [`pure-program.config.ts`](#pure-programconfigts):

```ts
export default defineConfig({ effectsFolder: "./effects" });
```

Then `pure-program check --frozen` makes sure in CI that they are up to date: what is missing or old is an error, and nothing is written.

### Libraries from npm

ESLint only reads effect files that the config has. They also save time in a repository with many packages, because `check` would read a library once for each package that uses it. When a file imports a library without an effect file, the error names the command to run. The first time, say where the files go:

```sh
pnpm pure-program generate dayjs --out packages/effects
```

```
packages/effects/index.json      What the functions of each library do, by import path
packages/effects/index.d.ts      Its types
packages/effects/package.json    An ordinary package, `@repo/effects`
```

You can give the package another name. Import it in [`pure-program.config.ts`](#pure-programconfigts), in the root or in each package that needs it, as you would share a config of ESLint:

```ts
import effects from "@repo/effects";
import { defineConfig } from "pure-program";

export default defineConfig({ effects });
```

In a repository with one package, use `--out effects`, and name the file instead, from the folder of the config:

```ts
export default defineConfig({ effects: "./effects/index.json" });
```

The command then finds the folder through the config, so it does not need `--out` again:

```sh
pnpm pure-program generate dayjs        # One library, or an import path such as react-dom/client
pnpm pure-program generate --all        # Every library in `dependencies` that your code imports, if it has no entry or an old one
```

`--all` looks at the packages in `pnpm-workspace.yaml`, or under `workspaces` in `package.json`, and at the root. For each of them, it takes what the code imports and `dependencies` lists. So one run fills the file for the whole repository.

Commit the files. The JSON names a [JSON Schema](https://json-schema.org), which comes with `pure-program`, so that an editor explains the fields and marks mistakes. Nothing depends on how the file is made: `effects` takes any object of the type `Effects`, which `pure-program` exports, with `LibraryEffects` for one library, or the path of a JSON file. A mistake in it is an error.

In the config of ESLint itself, which Node.js runs, the import needs `import effects from "@repo/effects" with { type: "json" }`.

**Old JavaScript.** The command runs on TypeScript 7, which has no types for classes in the style from before `class`: `function Box() {}` with `Box.prototype.open = ...`. What uses them is unknown in the file. Write the effects of such a library by hand, as below.

**Yarn Plug'n'Play.** TypeScript 7 cannot find packages in it [yet](https://github.com/microsoft/TypeScript/issues/63769), so `generate` and `check` need `nodeLinker: node-modules`. The ESLint plugin works with both, also with files that were made with the other setting.

**Versions.** A file has the exact version of the library and of the packages it uses, and whether [only production counts](#development-and-production). It also has a digest of the files that the analysis read, in the library and in those packages. If the installed version or the contents of those files differ, the file does not count, and the error says so. So a library that was patched or linked needs `pure-program generate` again too, although its version is the same. After an update, run `pure-program generate --all`: it renews what is out of date and leaves the rest.

**Several versions.** If packages of the repository have different versions of a library, its entry is a list with one declaration for each version. The one that is installed where the import is counts. The same goes for one version that is installed twice, with other versions of what it uses. A package can also have files of its own: run the command in its folder with `--out effects`, and name them in a config there.

**Corrections.** If the file has a function as unknown and you know better, say so [in the config](#what-you-take-on-trust). You can also change the entry itself, and add the version that you looked at:

```json
"format": { "effects": [], "reviewed": "1.11.13" }
```

The command keeps those entries, and writes what it found next to them, under `generated`. That is used for what your entry leaves out. They stop counting when the version changes, so that someone looks again. With `reviewed: "*"`, they count for every version.

### `.d.pts` files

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

After `⊨`, which means "satisfies", come the [same fields](#what-you-take-on-trust) as in the JSON. Only what the signature shows is not in the block:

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
| `globals { Math.random() ⊨ { ... } }` | [`globals`](#effects) |
| `module "x" ⊨ false` | `false` for a library |

Several versions of a library are blocks with the same path, each with its own `version`: `module "x" ⊨ { version: "1.0.0" } { ... }`.

### Packages in your repository

A package that exports its source needs nothing: ESLint reads that. A package with a build step names its effect files in `exports`, before `default`:

```json
"exports": {
  ".": {
    "types": "./dist/index.d.ts",
    "effects": "./dist/index.effects.json",
    "default": "./dist/index.js"
  }
},
"scripts": { "build": "tsc && pure-program generate ." }
```

A path instead of the name of a library stands for a package of your own. The command writes the files that its `exports` name, from `src/index.ts` in this example. If the source is somewhere else, add `"source": "./lib/main.ts"`. They are output of the build, so do not commit them.

Each file has a digest of the source files that it depends on, and of the libraries that those use. If any of them changed since the build, the check says to build the package again. Only packages whose code is in your repository can do this. Where the files are decides that, not the name of the package.

### `pure-program.config.ts`

This file is optional. The command and ESLint both read it. [`check`](#checking-without-eslint) says which rules `pure-program check` runs. Which rules ESLint runs stays in the config of ESLint, where you can also add settings under `settings["pure-program"]`.

```ts
import effects from "@repo/effects";
import { defineConfig, react } from "pure-program";

export default defineConfig({
  extends: [react],
  effects: { ...effects, "some-library": { import: { effects: [] } } },
});
```

All settings are listed under [Options](#options).

The file can import other files and packages, in TypeScript, JavaScript or JSON. The nearest one counts, from the folder where ESLint runs, so there can be one in the root or one in each package.

ESLint never analyzes libraries, because that would take time in each run. `pure-program check` [does it once](#effects-during-a-check). In ESLint, if your code needs to know what a library does and nothing says so, that is an error, which names the command to run:

```
No effects are known for `dayjs` 1.11.13. Run `pure-program generate dayjs`. The code here calls `format` → `dayjs` (src/dates.ts:3).
```

Each rule reports it once for each library in a file, and not at every function that uses it. In a file with an `eslint-disable` comment, it is there every time, so that the comment cannot hide more than it seems to. A library that is only used where any effect is allowed needs no file.

For each thing that an entry can say, ESLint looks in this order: what a person wrote in `effects`, what `pure-program generate` made, and otherwise the function is unknown.

### Development and production

Many libraries have extra checks and warnings for development. Bundlers leave those out of a production build, by looking at `process.env.NODE_ENV`. pure-program does the same with the code of npm packages: a branch that cannot run if `NODE_ENV` is `"production"` is skipped, and of the conditions in `exports`, `production` counts and `development` does not. It is the same for every package.

Replacements for what every browser has had since 2020 are skipped too: with `typeof Map === "undefined" ? OwnMap : Map`, only `Map` counts.

Set `productionOnly: false` to look at the development build. Then code for both counts, and `development` is the condition that is followed. Run `pure-program generate` after changing this, since the old effect files stop counting.

In your own code, both branches always count.

### Turborepo

- Add `pure-program.config.ts` to `globalDependencies` in `turbo.json`, or a change to it does not run lint again.
- Let packages that import the effects package list it in `devDependencies`, so that a change to it runs lint again.
- Let `lint` depend on `^build`, so that the effect files of internal packages are there. For packages without a build step, use a `transit` task, which the documentation of Turborepo describes for type checks.

## What you take on trust

Finding out what a library does works well for small functions in plain JavaScript, such as `clsx`. It often fails for code that relies on `any` values, that creates its functions with other functions, or that is wrapped for old module systems. Such functions are unknown. A function can also be called impure for changing an object that it did create, but in a way that could not be followed.

For those, write in `effects` what is true, in the same format as the files. This applies to every rule that uses the purity map, and wins over what was made:

```ts
const PURE = { effects: [] };

effects: {
  ...effects,
  // Only importing it.
  "some-library": { import: { effects: [] } },
  // Importing it, and everything in it.
  "chroma-js": { import: { effects: [] }, functions: { "*": PURE } },
  // Functions by name. A method has the name of its class, and a class stands for its constructor.
  dayjs: { import: { effects: [] }, functions: { default: PURE, "Dayjs.add": PURE } },
},
```

An entry is an object with these fields. [What you leave out](#functions-of-others) is filled in from what was generated, and is unknown if there is nothing:

| Field | Meaning |
| --- | --- |
| `effects` | [The list of everything that it does](#functions-of-others) besides returning a value, such as `["network", "throws", { mutates: 0 }]`. It is empty for a pure function |
| `params` | [What it does with functions](#functions-of-others) that are passed to it |
| `returns` | [What it returns](#functions-of-others): a function, a promise, an object with functions inside, or one of its arguments |
| `reviewed` | The version that you looked at |
| `optional: true` | Not every version of the library has this function |

These also mean something in `effects`:

| Notation | Meaning |
| --- | --- |
| `"*"` instead of the name of a function | All others |
| `"*.css"`, `"react-dom/*"` | Every import that fits |
| `false` for a library | Takes back what came before, such as from `extends` |
| A list for a library | [Several versions](#libraries-from-npm), each with its `version` |
| `globals` | [Functions of JavaScript and the browser](#effects), and not a library |

A field that is misspelled is an error, and so is an entry that [does not fit the types](#functions-of-others) of the library, so neither can make a function pure by accident.

An import path is exactly what you import, so `react/jsx-runtime` is another one than `react`. A function with the same name somewhere else is not accepted. What you write is taken at its word, but functions that are passed are still checked: `sortBy(items, log)` is impure if `log` is.

This replaces the whole entry of a library, with what was generated for it. To change some functions and keep the others, use `withChanges`. Then you only have to write what is different:

```ts
import { defineConfig, withChanges } from "pure-program";

effects: { ...effects, "fp-ts/function": withChanges(effects["fp-ts/function"], { functions: { flow: { effects: [] } } }) },
```

Some functions change what is passed to them, and do nothing else. Give the positions of the arguments that they change, or `"this"` for the object that a method is called on:

```ts
"gl-matrix": { functions: { "vec3.add": { effects: [{ mutates: 0 }] } } },
```

Then `vec3.add(result, a, b)` is fine if the code that calls it created `result`, and an error otherwise. All fields are explained in [`effects.ts`](packages/analysis/src/effects.ts).

For a function of your own, use the path of its file, from the folder of the config. It is an error if that file does not exist. One use is a function that remembers results, which is impure to the checker because it writes to its cache:

```ts
"src/memo.ts": { functions: { memo: { effects: [], returns: { effects: [] } } } },
```

This accepts calling `memo(f)`, and calling the function that it returns, as long as `f` is pure. The rest, such as that the result calls `f`, comes from the code of `memo`.

You can have the same map in the config of ESLint, under `settings["pure-program"].effects`. If you import an effects package there, Node.js has to load TypeScript itself, which it does since 22.18.

### Popular packages

`apps/libraries` has 120 popular packages with fixed versions, and `results.json` there says what importing each of them does, with nothing trusted. A test compares that with what the checker finds, so a package that stops passing is noticed, and so is one that starts to. `pnpm --filter libraries check-more` does the same for 163 more, which it installs in a folder of their own first.

| Result | Packages |
| --- | --- |
| Pure (79) | @babel/runtime/helpers/extends, @floating-ui/core, @floating-ui/dom, @mobily/ts-belt, @preact/signals-core, @standard-schema/spec, @tanstack/query-core, @tanstack/react-query, ansi-regex, big.js, clone, clsx, color-name, colord, cookie, css-what, d3-array, d3-color, date-fns, dayjs, deepmerge, dequal, entities, es-toolkit, escape-string-regexp, eventemitter3, fast-deep-equal, fast-json-stable-stringify, hash-wasm, hoist-non-react-statics, hono, immer, inherits, internmap, invariant, is-plain-object, jotai, json-stringify-safe, kleur, lodash.debounce, lru-cache, mitt, ms, nanoid, neverthrow, object-assign, optics-ts, p-limit, path-to-regexp, picocolors, picomatch, preact, prop-types, proxy-compare, pure-parse, purify-ts, radash, rambda, react, react-is, remeda, reselect, robust-predicates, rxjs, safe-buffer, strip-ansi, superstruct, supports-color, tiny-invariant, tiny-warning, true-myth, ts-pattern, tslib, use-sync-external-store/shim, uuid, valibot, xstate, yallist, zustand |
| A real effect (28) | @reduxjs/toolkit: redux calls Math.random; redux: calls Math.random to name its first action; minimatch: calls Math.random; axios: calls Math.random; three: calls Math.random; lodash: reads the clock; lodash.merge: reads the clock; lodash-es: reads the clock; d3-scale: d3-time reads the clock with `new Date`; luxon: formats the current time to find out whether a time zone exists; scheduler: reads the clock, and opens a message channel; express: depd changes Error.prepareStackTrace; vue: sets global variables; pinia: imports vue, which sets global variables; vue-router: imports vue, which sets global variables; zod: keeps its registry in a global variable; arktype: keeps its registry in a global variable; nanostores: sets a global variable; lit: sets global variables; regenerator-runtime: sets a global variable; react-router: sets window.__reactRouterVersion; react-dom: calls the React DevTools if they are there; semver: calls console.error, depending on the environment variable NODE_DEBUG; color-convert: sets a property on functions of another module; culori: fills a list in another module; solid-js: sets variables of other modules; debug: reads which names to log from the browser's storage or the environment; lodash.isequal: calls process.binding |
| Not proven (13) | yup: property-expr has a class in the old style of JavaScript, for which TypeScript 7 has no types; fp-ts: functions that behave differently for each number of arguments, with functions inside of what they get; ramda: calls methods that it looks up by name, on arguments without a type; effect: runs its own schemas and layers on import, through functions that are looked up by name; io-ts: what TypeScript writes for `export *` could read a getter; d3-interpolate: turns an argument into a number, which could be a color with a `toString`; decimal.js: creates numbers through a constructor that it makes with a function; @noble/hashes/sha2.js: writes to lists that it shares between calls; marked: builds regular expressions with an object that returns itself; mutative: its iterators call functions that it looks up by name; qs: get-intrinsic looks up functions of JavaScript by name, and can create one from text; ky: creates a request to see what the browser supports; graphql: runs functions that it looks up by name in a list |

We also really imported each package that passes in Node.js, and watched the clock, `Math.random`, the console, timers, `globalThis` and the built-in objects. Only tslib did something, because Node.js loads another file than the one that is checked, see below.

Run it again with `pnpm --filter libraries check`, or add the names of some packages.

**Which file is checked.** A package can have separate files for browsers and for Node.js. The checker takes the file that Vite would put in a browser bundle: it follows the conditions `browser`, `module` and `import` in `exports`, and otherwise the fields `browser`, `module` and `main`. tslib is an example: bundlers get `tslib.es6.mjs`, which is pure, and Node.js gets `tslib.js`, which sets global variables. If your code runs in Node.js without a bundler for browsers, set `platform: "node"`. Then the condition is `node` instead of `browser`, and the field `browser` is ignored. Run `pure-program generate` after changing this.

This is for [production](#development-and-production). With `productionOnly: false`, fewer pass. React fails then, because its development build calls the React extension, and so do packages that import it.

**Hidden functions.** A library can create an object with a `toString` or a getter that has an effect. Importing it is pure as long as nothing in the library runs that function. The effect file then lists its name under `hidden`, and code that uses such an object, or a function that could give you one, is an error where purity is required.

If you accept what importing a package does, add it to [`allow`](#accepting-effects) of the rule.

### Time limit

The analysis may take 10 seconds for each file that is linted. What is not known by then is an error, which says so. Set `timeLimit` to another number of milliseconds if you need to. `pure-program generate` has 2 minutes for each library.

## Options

These go in `pure-program.config.ts`, or in the config of ESLint under `settings["pure-program"]`. All of them are optional. If both have settings, they are added together, and those of ESLint win. In `effects`, what a person wrote wins over what was made, wherever it is. A mistake in a name or value is an error.

| Option | Default | What it does |
| --- | --- | --- |
| `effects` | `{}` | What libraries do, by import path: from an [effects package](#libraries-from-npm), and [what you take on trust](#what-you-take-on-trust): `{ ...effects, "some-library": { import: { effects: [] } } }`. Under `globals`, [what functions of JavaScript do](#effects). It can also be the path of a `.json` file, from the folder of the config, or a list of paths and objects, of which the last one counts most |
| `productionOnly` | `true` | Whether to skip code of npm packages that [only runs in development](#development-and-production) |
| `platform` | `"browser"` | Where the code runs, `"browser"` or `"node"`. It decides [which file of a package](#popular-packages) is checked |
| `timeLimit` | `10_000` | How many [milliseconds](#time-limit) ESLint may spend on each file. After that, the rest is unknown. For `pure-program check`, the default is `300_000` |
| `reactive.types` | `{}` | [Types of reactive values](#rules-about-effects), such as refs: `{ vue: ["Ref"] }` |
| `reactive.functions` | `{}` | Functions that read a reactive value and do nothing else |
| `mutable` | `{}` | [Types of objects that can change at any time](#react): `{ react: ["RefObject"] }` |
| `react` | `false` | Whether to trust that hooks from packages follow the rules of React: they have no side effects while rendering, and call their callbacks later |
| `jsx` | none | The module with the function `jsx` that [JSX stands for](#jsx), such as `react/jsx-runtime` |
| `contentMappers` | `{}` | What [content mappers](#vue-svelte-and-others) do not tell: which files need them, and which code does not run on import |
| `effectsFolder` | A cache in `node_modules` | Where `pure-program check` keeps [what it found out about libraries](#effects-during-a-check). The ESLint plugin does not read it |
| `runExternalCode` | `false` | Whether TypeScript may run [content mappers](#vue-svelte-and-others), as with the option `--runExternalCode` of the command |
| `extends` | `[]` | Settings to start from, such as `react` and `vue` from `pure-program`, or [your own](#adopting-it-step-by-step). Only in `pure-program.config.ts` |
| `check` | `[]` | [Which rules `pure-program check` runs, and where](#checking-without-eslint). Only in `pure-program.config.ts`. ESLint does not use it |

`configs.react` and `configs.vue` of the ESLint plugin contain the same settings as `react` and `vue`, and turn on the rules about [correctness](#correctness).

The rules have options of their own, in the config of ESLint:

| Rule | Option | Default | What it does |
| --- | --- | --- | --- |
| `require-pure` | none | | Checks functions with a [tag](#tags), and functions that are passed for a parameter with one |
| `allowed-effects` | Objects with `selector`, `allow` and `message` | none | [Which effects some functions may have](#allowing-some-effects). Without options, it only checks what is passed to [functions with `effects` on a parameter](#functions-of-others), also [with JSX](#jsx) |
| `pure-modules` | `allow` and `scripts` | none | Checks [what importing a file does](#pure-modules), besides [what you accept](#accepting-effects) |

Each entry of `check` has:

| Option | Default | What it does |
| --- | --- | --- |
| `files` | All files | A pattern or a list of them, such as `src/**/*.test.ts`. The name of a folder stands for everything in it |
| `ignores` | None | Files that the entry is not about, written in the same way |
| `rules` | Required | [Rules by name](#checking-without-eslint), each with `true` or `false`. `pure-modules` can also have [`allow` and `scripts`](#accepting-effects). `allowed-effects` can also have a list of objects with `allow`, and optionally `functions`, a regular expression for their names, `wrappers`, such as `["memo"]` for `const Todo = memo(() => ...)`, and `message` |

The command `pure-program check` takes folders and `tsconfig.json` files, and:

| Argument | What it does |
| --- | --- |
| `--workers <number>` | How many threads to use besides the first one. The default depends on the number of files and the computer |
| `--runExternalCode` | Lets TypeScript run the [content mappers](#vue-svelte-and-others) that a `tsconfig.json` names. That runs code of these packages |
| `--tsc` | Uses the official TypeScript 7.1 in the place of [tsrs](#checking-without-eslint), which is slower |
| `--frozen` | [Effects of libraries](#effects-during-a-check) that are missing or out of date are errors |
| `--no-ignores` | [Comments that turn off errors](#forbidding-ignores) are errors |
| `--format sarif` | Prints the problems in the standard format [SARIF](https://sarifweb.azurewebsites.net), which GitHub and other tools can show |
| `--help` | Explains this |

The command `pure-program convert` takes effect files, and writes them as [`.d.pts` files](#dpts-files), which are easier to read. With `--out <file>`, you choose where one goes.

The command `pure-program strip` takes files or folders with [`.pts` files](#pts-files), and writes TypeScript. Without one, it looks in the folder that it runs in.

The command `pure-program generate` needs to know what to describe:

| Argument | What it does |
| --- | --- |
| A path, such as `.` | Writes the files that the [`exports` of that package](#packages-in-your-repository) name |
| Names, such as `dayjs react-dom/client` | Writes an entry for each of these [libraries](#libraries-from-npm) |
| `--all` | Writes one for each library that your code uses, and renews what is out of date |
| `--out <folder>` | Where the file for libraries goes, if the config does not use it yet |
| `--tsc` | Uses the official TypeScript 7.1 in the place of [tsrs](#checking-without-eslint), which is slower |
| `--help` | Explains this |

## Writing your own rules

```ts
import { createPurityRule } from "@pure-program/eslint-utils";

export const pureReducers = createPurityRule({
  meta: {
    type: "problem",
    messages: { notPure: "A reducer must be pure, but this {{reason}}." },
    schema: [],
  },
  create: (context, purity) => ({
    "CallExpression[callee.name='createReducer'] > :function": (node) => {
      const reason = purity.reason(node);
      if (reason) context.report({ node, messageId: "notPure", data: { reason } });
    },
  }),
});
```

This is an ordinary ESLint rule with one more argument, which has:

| Method | Answer |
| --- | --- |
| `purityOf(node)` | `"pure"`, `"impure"` or `"unknown"`, for a function or a reference to one |
| `purityOfCall(node)` | The same for a call, including the functions that are passed to it |
| `effectsOf(node)` | Everything that a function does, see [Effects](#effects) |
| `effectsBesides(node, allowed)` | The effects that are not in this list, each with its reason |
| `namedEffects` | The names that effects have by default or in the settings, such as `react:hook` |
| `restrictedIn(call)` | The functions that a call, or JSX, passes to where only some effects are [allowed](#functions-of-others) |
| `promiseProblem(node)` | How a [promise](#promises) can be rejected. Undefined if it never is |
| `reason(node, effect?)` | Why a function is not pure, or has this effect, as text for a message. Undefined if it is pure, or does not have it |
| `explain(node, effect?)` | The same as data |
| `importReason(statement)` | Why a statement at the top level of a module is not pure, as text for a message |
| `isFunction(node)` | Whether an expression is a function |
| `refersTo(node, functions)` | Whether an expression is one of these functions, by package: `{ react: ["useMemo"] }` |
| `tagProblem(node, tag)` | Why a function is not what a [tag](#tags) says. Undefined if it is |

In an existing rule, `getPurityServices(context)` returns the same object. See [`packages/example-rules`](packages/example-rules/src) for four complete rules.

### Rules about effects

If `allowed-effects` is not enough, a rule of your own can allow some [effects](#effects) and report the others with `effectsBesides`. That is better than a list of effects to forbid, because the settings can add new names.

The example rule [`pure-computed`](packages/example-rules/src/pure-computed.ts) uses this for Vue. A computed property may read reactive values, but nothing else that changes, because Vue would not update it:

```ts
const total = computed(() => items.value.length); // Fine
const label = computed(() => `${clicks} clicks`); // Reads `clicks`, which can change
```

**Reactive values** are recognized by their type: refs, computed properties, props, and the results of `reactive` and the like. This also works in a function with a parameter of type `Ref<number>`. Vue's types are in `configs.vue`. For another library, list its types, and any functions that only read such a value:

```js
settings: {
  "pure-program": {
    reactive: {
      types: { "@preact/signals-core": ["Signal", "ReadonlySignal"] },
    },
  },
},
```

## Development

Requires [Rust](https://rustup.rs), Node.js 22.13 or later, and pnpm.

```sh
pnpm install
pnpm build            # The programs in Rust, then the TypeScript packages
pnpm test             # after a build
pnpm test:heavy       # the slow tests, including the next one
pnpm e2e              # installs the packed packages elsewhere, with pnpm, npm and Yarn
pnpm benchmark        # `pure-program check`, `tsc`, Oxlint and ESLint on 1,000 files. Takes 5 minutes, or 15 with ESLint (`--eslint`). Run nothing else meanwhile
pnpm generate         # the effect files for the example apps
pnpm playground:lint  # reports the deliberate mistakes
pnpm playground:dev   # the other apps have the same commands, such as vue-example:dev
```

### Releases

Pull requests are checked when they are ready for review, not while they are drafts. They end with a dry run of publishing. The heavy tests only run before a release.

Each merge to `main` is published to npm by [release.yml](.github/workflows/release.yml) as the next beta, such as `0.1.0-beta.3`, under the tag `next`. The version before `-beta` is the one in the `package.json` of this folder. If a release fails, start it again with "Run workflow" on the Actions tab.

It only publishes when the repository is public and the repository variable `NPM_PUBLISH` is `true`. Until then a merge publishes nothing, and "Run workflow" does everything, including the heavy tests, with a dry run at the end. There is no npm token: npm trusts the workflow. `node scripts/set-up-npm.mjs` sets that up, and is needed again when a package is added.

## Requirements

- Purity is inferred. A function that only uses pure functions is pure.
- Errors appear only where purity is required, with a tag or in the config of a rule.
- Existing TypeScript projects can adopt it without new syntax or a new compiler.
- The core is written in Rust, and can be replaced by one in another language.
- The ESLint and Oxlint plugins share the core.
- Other ESLint plugins can use the purity map.

## Left to design

- **React class components** are not checked, and neither are functions that a component calls during its render, but gets as a prop.
- **Refs that are filled when first needed**, as in `if (ref.current === null) ref.current = create()`, are reported. React allows them.
- **Fields of own objects**: in a class, `this.list.push(item)` is only accepted for a private field, `#list`, that always holds a list of its own.
- **Oxlint.** Its plugins get no type information yet, so calls cannot be followed there.

## Thanks to

The rules about [correctness](#correctness) follow those of [typescript-eslint](https://github.com/typescript-eslint/typescript-eslint), and were compared with them on the examples in its tests. Copyright (c) 2019 typescript-eslint and other contributors, [MIT license](https://github.com/typescript-eslint/typescript-eslint/blob/main/LICENSE).
