# Use it in ESLint

The command `pure-program check` has no support for editors yet. The ESLint plugin has the same rules, and shows problems while you type. If you only want to check a project, for instance before a commit, use [the command](./checking.md): it is [much faster](../reference/performance.md#next-to-other-tools).

```sh
pnpm add -D @pure-program/eslint-plugin @typescript-eslint/parser eslint
```

It needs ESLint 9 or 10, and TypeScript 5.9 or 6.0, since typescript-eslint does not support a newer one.

```js
// eslint.config.js
import purity from "@pure-program/eslint-plugin";
import parser from "@typescript-eslint/parser";

export default [
  {
    files: ["src/**/*.ts"],
    languageOptions: {
      parser,
      parserOptions: { projectService: true, tsconfigRootDir: import.meta.dirname },
    },
    plugins: { "pure-program": purity },
    rules: {
      ...purity.configs.correctness.rules,
      "pure-program/require-pure": "error",
      "pure-program/pure-modules": "error",
    },
  },
  // The entry point is there to do something.
  { files: ["src/main.ts"], rules: { "pure-program/pure-modules": "off" } },
];
```

`projectService` lets the rules about effects follow calls to other files.

- For React, use [`configs.react`](../frameworks/react.md#in-eslint). For Vue, there is `configs.vue`.
- [`pure-program.config.ts`](../reference/config.md) counts here too, except for `check`: which rules ESLint runs is only in the config of ESLint.
- ESLint does not look into libraries by itself. It needs [effect files](../libraries/index.md#libraries-from-npm).

## The rules

| Rule | What it finds |
| --- | --- |
| `pure-program/require-pure` | Functions that are not what their [tag](./tags.md) says |
| `pure-program/allowed-effects` | [Effects that some functions may not have](#allow-some-effects) |
| `pure-program/pure-modules` | Files that [do something when they are imported](./pure-modules.md) |
| `pure-program/typescript-options` | [Options of TypeScript](../correctness/typescript-options.md) that the project needs |
| `pure-program/no-any` and the others about [correctness](../correctness/index.md) | Code that TypeScript accepts, but that is probably a mistake |

## Allow some effects

The rule `allowed-effects` picks functions with a selector here, and not by name as in [the command](./effects.md#allow-some-effects):

```js
"pure-program/allowed-effects": ["error",
  { selector: "FunctionDeclaration[id.name=/^load/]", allow: ["network", "throws"] },
  { selector: "Property[key.name='reducer'] > :function", allow: [], message: "Reducers run more than once." },
  { selector: "MethodDefinition > :function", allow: [{ mutates: "this" }] },
],
```

- `selector` is a [selector of ESLint](https://eslint.org/docs/latest/extend/selectors), which has to pick functions. One that picks nothing is not noticed.
- `allow` and `message` are the same as in the command.

## Rules about correctness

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

If you have rules with these names from typescript-eslint, turn those off, or you get each error twice. In ESLint, these rules run in the checker of the command, with its own TypeScript 7.1. So typed linting does not have to be set up for them, and they are [much faster](../reference/performance.md#correctness-in-eslint). They do not run on Alpine Linux or with Yarn Plug'n'Play yet, where one error in each file says so.

You can also [write your own rules](../reference/eslint-rules.md).
