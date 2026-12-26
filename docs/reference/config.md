# Configuration

Settings go in `pure-program.config.ts`. This file is optional. The command and ESLint both read it. [`check`](../guide/checking.md) says which rules `pure-program check` runs. Which rules ESLint runs stays in the config of ESLint, where you can also add settings under `settings["pure-program"]`.

```ts
import effects from "@repo/effects";
import { defineConfig, react } from "pure-program";

export default defineConfig({
  extends: [react],
  effects: { ...effects, "some-library": { import: { effects: [] } } },
});
```

The file can import other files and packages, in TypeScript, JavaScript or JSON. The nearest one counts, from the folder where ESLint runs, so there can be one in the root or one in each package.

## Libraries in ESLint

ESLint never analyzes libraries, because that would take time in each run. `pure-program check` [does it once](../libraries/index.md#effects-during-a-check). In ESLint, if your code needs to know what a library does and nothing says so, that is an error, which names the command to run:

```
No effects are known for `dayjs` 1.11.13. Run `pure-program generate dayjs`. The code here calls `format` → `dayjs` (src/dates.ts:3).
```

Each rule reports it once for each library in a file, and not at every function that uses it. In a file with an `eslint-disable` comment, it is there every time, so that the comment cannot hide more than it seems to. A library that is only used where any effect is allowed needs no file.

For each thing that an entry can say, ESLint looks in this order: what a person wrote in `effects`, what `pure-program generate` made, and otherwise the function is unknown.

## Options

These go in `pure-program.config.ts`, or in the config of ESLint under `settings["pure-program"]`. All of them are optional. If both have settings, they are added together, and those of ESLint win. In `effects`, what a person wrote wins over what was made, wherever it is. A mistake in a name or value is an error.

| Option | Default | What it does |
| --- | --- | --- |
| `effects` | `{}` | What libraries do, by import path: from an [effects package](../libraries/index.md#libraries-from-npm), and [what you take on trust](../libraries/trust.md): `{ ...effects, "some-library": { import: { effects: [] } } }`. Under `globals`, [what functions of JavaScript do](../guide/effects.md). It can also be the path of a `.json` file, from the folder of the config, or a list of paths and objects, of which the last one counts most |
| `productionOnly` | `true` | Whether to skip code of npm packages that [only runs in development](../libraries/index.md#development-and-production) |
| `platform` | `"browser"` | Where the code runs, `"browser"` or `"node"`. It decides [which file of a package](../libraries/index.md#which-file-is-checked) is checked |
| `timeLimit` | `10_000` | How many [milliseconds](../libraries/index.md#time-limit) ESLint may spend on each file. After that, the rest is unknown. For `pure-program check`, the default is `300_000` |
| `reactive.types` | `{}` | [Types of reactive values](../frameworks/vue.md#reactive-values), such as refs: `{ vue: ["Ref"] }` |
| `reactive.functions` | `{}` | Functions that read a reactive value and do nothing else |
| `mutable` | `{}` | [Types of objects that can change at any time](../frameworks/react.md): `{ react: ["RefObject"] }` |
| `react` | `false` | Whether to trust that hooks from packages follow the rules of React: they have no side effects while rendering, and call their callbacks later |
| `jsx` | none | The module with the function `jsx` that [JSX stands for](../frameworks/react.md#how-jsx-is-followed), such as `react/jsx-runtime` |
| `contentMappers` | `{}` | What [content mappers](../frameworks/vue.md) do not tell: which files need them, and which code does not run on import |
| `effectsFolder` | A cache in `node_modules` | Where `pure-program check` keeps [what it found out about libraries](../libraries/index.md#effects-during-a-check). The ESLint plugin does not read it |
| `runExternalCode` | `false` | Whether TypeScript may run [content mappers](../frameworks/vue.md), as with the option `--runExternalCode` of the command |
| `extends` | `[]` | Settings to start from, such as `react` and `vue` from `pure-program`, or [your own](../guide/adopting.md). Only in `pure-program.config.ts` |
| `check` | `[]` | [Which rules `pure-program check` runs, and where](../guide/checking.md). Only in `pure-program.config.ts`. ESLint does not use it |

`configs.react` and `configs.vue` of the ESLint plugin contain the same settings as `react` and `vue`, and turn on the rules about [correctness](../correctness/index.md).

## Entries of `check`

Each entry of `check` has:

| Option | Default | What it does |
| --- | --- | --- |
| `files` | All files | A pattern or a list of them, such as `src/**/*.test.ts`. The name of a folder stands for everything in it |
| `ignores` | None | Files that the entry is not about, written in the same way |
| `rules` | Required | [Rules by name](../guide/checking.md), each with `true` or `false`. `pure-modules` can also have [`allow` and `scripts`](../guide/pure-modules.md#accept-effects). `allowed-effects` can also have a list of objects with `allow`, and optionally `functions`, a regular expression for their names, `wrappers`, such as `["memo"]` for `const Todo = memo(() => ...)`, and `message` |

## Options of the rules in ESLint

The rules have options of their own, in the config of ESLint:

| Rule | Option | Default | What it does |
| --- | --- | --- | --- |
| `require-pure` | none | | Checks functions with a [tag](../guide/tags.md#the-four-tags-and-effects), and functions that are passed for a parameter with one |
| `allowed-effects` | Objects with `selector`, `allow` and `message` | none | [Which effects some functions may have](../guide/effects.md#allow-some-effects). Without options, it only checks what is passed to [functions with `effects` on a parameter](../libraries/callbacks.md), also [with JSX](../frameworks/react.md#how-jsx-is-followed) |
| `pure-modules` | `allow` and `scripts` | none | Checks [what importing a file does](../guide/pure-modules.md), besides [what you accept](../guide/pure-modules.md#accept-effects) |
