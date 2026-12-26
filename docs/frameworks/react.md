# React

The `react` preset supports components, hooks, and the callbacks passed to them. Add it to the config:

```ts
// pure-program.config.ts
import { browser, componentsAndHooks, defineConfig, react } from "pure-program";

export default defineConfig({
  effects: { platform: browser },
  extends: [react],
  check: [{ rules: { "allowed-effects": [componentsAndHooks] } }],
});
```

`react` describes the effects of the React API. `componentsAndHooks` contains the restrictions on components and hooks.

## Callbacks

Functions passed to `useMemo`, `useReducer`, `useState`, and state setters must be pure. This includes mutations of state:

```ts
useMemo(() => todos.sort(), [todos]); // Error: mutates `todos`
useMemo(() => todos.toSorted(), [todos]); // OK
setTodos((old) => { old.push(todo); return old; }); // Error: mutates `old`
```

Event handlers and effects may be impure, so `todos.push(todo)` is not reported there.

## Components and hooks

During rendering, components and hooks may call other hooks. They may not have other effects, throw, or read a ref or other mutable state. Functions that cannot be followed are errors.

As in React's own ESLint plugin, a component is any function whose name starts with a capital letter, and a hook is any function whose name starts with `use` and a capital letter. The rule therefore also matches unrelated functions, such as the `GET` and `POST` handlers of Next.js. Disable it for those files:

```ts
{ files: "src/app/**/route.ts", rules: { "allowed-effects": false } },
```

## Rendered components

`<Profile />` is an error if `Profile` has effects that a component may not have, regardless of its name or origin:

```tsx
const Clock = () => <p>{Date.now()}</p>;

export const Page = () => <Clock />; // Error: `Clock` calls `Date.now`
```

The two checks overlap, but each covers cases that the other misses:

| | Checked by name | Checked where rendered |
| --- | --- | --- |
| Exported component that is not rendered in this project | Yes | No |
| Hook | Yes | Only as part of a component |
| Component with a lower-case name, such as `ui.button`, or no name | No | Yes |
| Class component | No | Yes: its constructor, `render`, and `shouldComponentUpdate` |
| Component from a package | No | Yes, if its [effects are described](../libraries/callbacks.md) |
| Component from props, such as `as={Link}` | No | Always an error, because it cannot be followed |
| Other function with a capital letter, such as `GET` | Yes | No |

## Permit more effects

For functions that are checked by name, extend `componentsAndHooks`:

```ts
"allowed-effects": [{ ...componentsAndHooks, allow: [...componentsAndHooks.allow, "log"] }],
```

For rendered components, change the description of `jsx`:

```ts
effects: {
  packages: {
    "react/jsx-runtime": { functions: { jsx: { params: { 0: { effects: ["react:hook", "readsReactive", "log"] } } } } },
  },
},
```

## JSX

Compilers turn `<Profile name="Ada" />` into `jsx(Profile, { name: "Ada" })`. The `jsx` setting names the module that exports this function, and `effects.packages` describes it like any other function. The `react` settings contain, in shortened form:

```ts
jsx: "react/jsx-runtime",
effects: {
  packages: {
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
},
```

If a library runs components immediately, use `runs: "now"`. The effects of the component then belong to the function that contains the JSX. Without the `jsx` setting, JSX has no effects.

- **HTML elements**, such as `<div>`, and variables that contain a string are ignored.
- **`memo`, `forwardRef`, and context** are followed. A class in `memo` is not.
- **`lazy`** checks the component that its `import()` returns, at the call to `lazy`.
- **Classes** are called with `new`. `effects` applies to the constructor, and `inside` of `returns` to the methods.
- **A component passed as a parameter** is an error unless the parameter has a [tag](../guide/tags.md#tag-a-parameter), as in `(/** @effects react:hook */ Inner: ComponentType) => ...`. Components inside props cannot be tagged.
- **A component from a package** is an error until its effects are described. To accept all components of a package, use `"my-ui-library": { functions: { "*": { effects: [] } } }`.
- **Functions in props** are not checked against `effects`.

## Other libraries

The [`react` settings](https://github.com/johannes-lindgren/pure-program/blob/main/packages/presets/src/react.ts) are ordinary settings: the checker has no built-in knowledge of React. Describe other libraries in the same way:

```ts
export default defineConfig({
  extends: [react],
  effects: {
    platform: browser,
    packages: {
      "my-library": { functions: { onIdle: { effects: ["react:hook"], params: { 0: { runs: "later" } } } } },
    },
  },
  // Types of objects that can change at any time, such as refs
  mutable: { "my-library": ["Box"] },
});
```

## ESLint

The ESLint config `configs.react` contains the same settings and restrictions:

```js
import purity from "@pure-program/eslint-plugin";
import parser from "@typescript-eslint/parser";

export default [
  {
    files: ["src/**/*.{ts,tsx}"],
    languageOptions: {
      parser,
      parserOptions: { projectService: true, tsconfigRootDir: import.meta.dirname },
    },
    plugins: { "pure-program": purity },
    ...purity.configs.react,
  },
];
```

To permit more effects:

```js
const [level, components] = purity.configs.react.rules["pure-program/allowed-effects"];

{ rules: { "pure-program/allowed-effects": [level, { ...components, allow: [...components.allow, "log"] }] } },
```

Use the plugin together with `eslint-plugin-react-hooks`, which has rules that are not available here, such as `rules-of-hooks`, `exhaustive-deps`, and `set-state-in-render`. Its rules `purity`, `globals`, and `refs` (version 7.1.1) overlap with `allowed-effects`. In our tests, they mostly found effects in the component itself, whereas `allowed-effects` also follows calls into other functions and files.
