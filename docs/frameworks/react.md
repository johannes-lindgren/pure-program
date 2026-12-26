# React

```ts
// pure-program.config.ts
import { componentsAndHooks, defineConfig, react } from "pure-program";

export default defineConfig({
  extends: [react],
  check: [{ rules: { "allowed-effects": [componentsAndHooks] } }],
});
```

`react` says what the functions of React do. `componentsAndHooks` is what React requires of components and hooks. Together, they find three things.

## What is passed to hooks

What is passed to `useMemo`, `useReducer`, `useState` and state setters has to be pure. A pure function cannot change what it did not create, so this also finds changes to state:

```ts
useMemo(() => todos.sort(), [todos]); // Error: changes `todos`
useMemo(() => todos.toSorted(), [todos]); // Fine
setTodos((old) => { old.push(todo); return old; }); // Error: changes `old`
```

Event handlers and effects may be impure, so `todos.push(todo)` is not reported there.

## What components and hooks do

While they render, components and hooks may use other hooks, but may not have other effects, throw an error, or read a ref or another value that can change. Functions that cannot be traced are reported too.

Components and hooks go by their name, as in React's own plugin: a function whose name starts with a capital letter, or with `use` and then a capital letter. What it returns does not matter. So other functions with such a name are checked too. For example, turn the rule off for the files with route handlers of Next.js, which have to be called `GET` and `POST`:

```ts
{ files: "src/app/**/route.ts", rules: { "allowed-effects": false } },
```

## What is rendered

`<Profile />` is an error if `Profile` does more than a component may, whatever its name is, and wherever it comes from:

```tsx
const Clock = () => <p>{Date.now()}</p>;

export const Page = () => <Clock />; // Error: `Clock` is used in JSX here, but it calls `Date.now`
```

### How the two compare

The two checks of components overlap, and each finds something that the other one misses:

| | By name | Where it is rendered |
| --- | --- | --- |
| A component that this code exports, but does not render | Yes | No |
| A hook | Yes | Only as a part of the component |
| A component with a name in lower case, such as `ui.button`, or without a name | No | Yes |
| A class | No | Yes, its constructor, `render` and `shouldComponentUpdate` |
| A component of a package | No | Yes. It needs [an entry in `effects`](../libraries/callbacks.md) |
| A component that comes from props, as in `as={Link}` | No | Always an error, because it cannot be followed |
| Another function with a capital letter, such as `GET` | Yes, by mistake | No |

## Allow more

To allow more for the functions that go by their name, change what `componentsAndHooks` has:

```ts
"allowed-effects": [{ ...componentsAndHooks, allow: [...componentsAndHooks.allow, "log"] }],
```

For what is rendered, the list is in the settings:

```ts
effects: {
  "react/jsx-runtime": { functions: { jsx: { params: { 0: { effects: ["react:hook", "readsReactive", "log"] } } } } },
},
```

## Other libraries

What the rule knows about React is in [`packages/presets`](https://github.com/johannes-lindgren/pure-program/blob/main/packages/presets/src/react.ts), as ordinary settings. The checker itself makes no exception for any library, so without `react`, React is checked like every other package. Add your own for other libraries:

```ts
export default defineConfig({
  extends: [react],
  effects: {
    "my-library": { functions: { onIdle: { effects: ["react:hook"], params: { 0: { runs: "later" } } } } },
  },
  // Types of objects that can change at any time, such as refs.
  mutable: { "my-library": ["Box"] },
});
```

## Next to React's own plugin

React has its own plugin, `eslint-plugin-react-hooks`. Version 7.1.1 has rules for some of the same mistakes, such as `purity`, `globals` and `refs`. In our tests, those mostly found what happens directly in one component, while the rules here also follow calls to other functions and files. React's plugin has rules that are missing here, such as `rules-of-hooks`, `exhaustive-deps` and `set-state-in-render`, so use both.

## How JSX is followed

JSX is a short notation for a call: compilers turn `<Profile name="Ada" />` into `jsx(Profile, { name: "Ada" })`. The setting `jsx` says in which module that function is, and `effects` says what it does, as for every other function. This is in `react`, somewhat shortened:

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
- **A component that is a parameter** is an error, unless the parameter has [a tag](../guide/tags.md#the-four-tags-and-effects): `const withBorder = (/** @effects react:hook */ Inner: ComponentType) => ...`. The rule `require-pure` then checks what is passed for it. There is no tag for a component inside of props.
- **A component of a package** is an error until `effects` says what it does. To accept all of them: `"my-ui-library": { functions: { "*": { effects: [] } } }`.
- In JSX, `effects` of a parameter only work for what is rendered, and not for props.

## In ESLint

`configs.react` has all of this, and turns on the rules about [correctness](../correctness/index.md) too:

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

Its options are those of [`allowed-effects` in ESLint](../guide/eslint.md#allow-some-effects). To allow more:

```js
const [level, components] = purity.configs.react.rules["pure-program/allowed-effects"];

{ rules: { "pure-program/allowed-effects": [level, { ...components, allow: [...components.allow, "log"] }] } },
```
