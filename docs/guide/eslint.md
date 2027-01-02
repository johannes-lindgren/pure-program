# ESLint

The ESLint plugin has the same rules as [`pure-program check`](./checking.md), and shows errors in the editor. To check a whole project, use the command, which is [much faster](../reference/performance.md#type-aware-linting).

```sh
pnpm add -D @pure-program/eslint-plugin @typescript-eslint/parser eslint
```

The plugin requires ESLint 9 or 10, and TypeScript 5.9 or 6.0.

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
      "pure-program/pure-modules": ["error", { scripts: [{ path: "src/main.ts" }] }],
    },
  },
];
```

The effect rules need `projectService` to follow calls into other files. The correctness rules do not.

## Differences from the command

The plugin differs from `pure-program check` in four ways:

- Rules are enabled in the ESLint config. The `check` option of [`pure-program.config.ts`](../reference/config.md) has no effect, but the other settings apply.
- Libraries are not analysed. The plugin needs [effect files](../libraries/index.md#generate-effect-files).
- [`no-wrong-declaration`](../correctness/wrong-declarations.md) and [`no-wrong-effects`](../libraries/your-packages.md#verify-effects) are missing, because they read the code of libraries.
- `allowed-effects` selects functions with an ESLint selector instead of a name.
- Mutations of outer state are reported as `sideEffect`, without [their target](./effects.md#mutations). To permit them, permit `sideEffect`. The [`forbidden-effects`](./globals.md) rule is not available.

## Configs

The plugin contains three configs:

| Config | Contents |
| --- | --- |
| `configs.correctness` | The [correctness](../correctness/index.md) rules |
| `configs.react` | The correctness rules, and the rules and settings for [React](../frameworks/react.md#eslint) |
| `configs.vue` | The correctness rules, and the settings for [Vue](../frameworks/vue.md) |

Disable the typescript-eslint rules that have the same names, or each error appears twice.

The correctness rules run in the native checker, with its own TypeScript. On Alpine Linux, they need the [WebAssembly version](./webassembly.md). They do not support Yarn Plug'n'Play, and report an error in each file there.

## Restrict effects

The `allowed-effects` rule limits the effects of the functions that a selector matches. `mutates` and `thisObject` are exported by `pure-program`:

```js
"pure-program/allowed-effects": ["error",
  { selector: "FunctionDeclaration[id.name=/^load/]", allow: ["network", "throws"] },
  { selector: "Property[key.name='reducer'] > :function", allow: [], message: "Reducers run more than once." },
  { selector: "MethodDefinition > :function", allow: [mutates(thisObject)] },
],
```

- `selector` is an [ESLint selector](https://eslint.org/docs/latest/extend/selectors) that matches functions. A selector that matches nothing is not reported.
- `allow` and `message` work as [in the command](./effects.md#restrict-effects-by-name).

To go further, [write your own rules](../reference/eslint-rules.md).
