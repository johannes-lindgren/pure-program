# Configuration

`pure-program check` and the plugins for Oxlint and ESLint read `pure-program.config.ts`. The file is required, because it names the [platform](../guide/platforms.md) of the code.

```ts
import { browser, defineConfig, react } from "pure-program";

export default defineConfig({
  extends: [react],
  effects: {
    platform: browser,
    globals: { "console.debug": { effects: [] } },
    packages: ["@repo/effects", { "some-library": { import: { effects: [] } } }],
  },
});
```

The nearest file applies, starting from the working directory, so a monorepo can have one in the root or one in each package. It can import other files and packages in TypeScript, JavaScript, or JSON.

## Options

All options except `effects.platform` are optional. Invalid names and values are errors.

| Option | Default | Description |
| --- | --- | --- |
| `effects.platform` | Required | [What the code runs on](../guide/platforms.md): `browser`, `node`, `cloudflare`, a [platform of your own](../guide/platforms.md#change-a-platform), or an object with one entry for each `tsconfig.json` |
| `effects.globals` | `{}` | [Effects of global functions](../guide/effects.md#custom-effects), by name |
| `effects.packages` | `{}` | [Effects of libraries](../libraries/trust.md), by import path. An object, a directory with [effect files](../libraries/index.md#generate-effect-files), the path of a `.json` file with such an object, or an array of these, of which the last takes precedence. A directory is the name of a package, or a path that starts with `.` |
| `extends` | `[]` | Settings to extend, such as `react` and `vue` from `pure-program`, or [your own](../guide/adopting.md) |
| `check` | `[]` | [Rules](#entries-of-check) for `pure-program check`. Not used by ESLint |
| `effectsFolder` | A cache in `node_modules` | Directory for [generated effect files](../libraries/index.md#analysis-during-a-check). Not used by ESLint |
| `productionOnly` | `true` | Whether to skip [development code](../libraries/index.md#development-code) in packages |
| `timeLimit` | `10_000` | Time limit in milliseconds: for each file in ESLint, and for the whole run of `pure-program check`, where the default is `300_000` |
| `jsx` | None | Module that exports the [`jsx` function](../frameworks/react.md#jsx), such as `react/jsx-runtime` |
| `react` | `false` | Whether to assume that hooks from packages follow the rules of React: no side effects during rendering, and callbacks that run later |
| `reactive.types` | `{}` | [Types of reactive values](../frameworks/content-mappers.md#reactive-values), such as `{ vue: ["Ref"] }` |
| `reactive.functions` | `{}` | Functions that only read a reactive value |
| `mutable` | `{}` | [Types of objects](../frameworks/react.md#other-libraries) that can change at any time, such as `{ react: ["RefObject"] }` |
| `contentMappers` | `{}` | Settings for [content mappers](../frameworks/content-mappers.md#settings) |
| `runExternalCode` | `false` | Whether TypeScript may run [content mappers](../frameworks/content-mappers.md) |

## Entries of `check`

If several entries match a file, the last one that sets a rule applies.

| Option | Default | Description |
| --- | --- | --- |
| `files` | All files | A pattern or an array of patterns, such as `src/**/*.test.ts`. A directory name includes its contents |
| `ignores` | None | Files to exclude, in the same format |
| `rules` | Required | [Rules](../correctness/index.md) by name, each `true`, `false`, or options |

Three rules have options:

- `pure-modules`: an object with [`allow` and `scripts`](../guide/pure-modules.md#permit-effects).
- `forbidden-effects`: an array of [mutations of global objects](../guide/globals.md#choose-what-is-forbidden).
- `allowed-effects`: an array of objects with [`functions`, `allow`, and `message`](../guide/effects.md#restrict-effects-by-name), and `wrappers`. The latter names functions that wrap another one, such as `["memo"]` for `const Todo = memo(() => ...)`.

## ESLint

Settings can also be placed in the ESLint config, under `settings["pure-program"]`, except for `extends`, `check`, and `effectsFolder`. They are merged with those of `pure-program.config.ts`, and take precedence.

| Rule | Options |
| --- | --- |
| `pure-program/allowed-effects` | [Objects with `selector`, `allow`, and `message`](../guide/eslint.md#restrict-effects). Without options, the rule checks only callbacks whose [effects are restricted](../libraries/callbacks.md#parameters) |
| `pure-program/pure-modules` | [`allow` and `scripts`](../guide/pure-modules.md#permit-effects) |

If the effects of a library are not known, ESLint reports it once for each rule and file:

```
No effects are known for `dayjs` 1.11.13. Run `pure-program generate dayjs`. The code here calls `format` → `dayjs` (src/dates.ts:3).
```

In a file with an `eslint-disable` comment, the error is repeated at every use, so that the comment cannot hide other errors.
