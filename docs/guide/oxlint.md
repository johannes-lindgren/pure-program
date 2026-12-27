# Oxlint

The Oxlint plugin runs `pure-program check` as part of [Oxlint](https://oxc.rs/docs/guide/usage/linter), and shows its errors in editors with an Oxlint extension.

```sh
pnpm add -D @pure-program/oxlint-plugin pure-program oxlint
```

Add the plugin to the Oxlint config:

```json
{
  "jsPlugins": ["@pure-program/oxlint-plugin"],
  "rules": { "pure-program/check": "error" }
}
```

The plugin has a single rule, `pure-program/check`. The file [`pure-program.config.ts`](../reference/config.md) selects what it reports, including the rules in `check`, so the command and Oxlint report the same errors. Each message ends with the name of the rule, such as `[no-assertion]`.

## Differences from the command

The plugin differs from `pure-program check` in these ways:

- Type errors are not reported. Use `tsc`, or Oxlint with `--type-aware --type-check`.
- Each file belongs to the nearest `tsconfig.json`, including the projects that it references. Files outside these projects are not checked.
- The nearest `pure-program.config.ts` is found from the directory of that `tsconfig.json`, not from the working directory.
- Errors in the markup of `.vue` and similar files appear at the start of the first script. See [Vue](../frameworks/vue.md#oxlint).

## Suppress an error

Prefer a [`pure-program-ignore` comment](./checking.md#suppress-an-error), which names a rule and also applies to the command. The comment `oxlint-disable-next-line pure-program/check` suppresses all errors of the plugin in a line, and only in Oxlint.

## Editors

The errors come from the language server of Oxlint, so any editor that [Oxlint supports](https://oxc.rs/docs/guide/usage/linter/editors.html) shows them, also for text that is not saved. In scripts of `.vue` files, unsaved changes to the template count only after saving.

Each change checks the open file again. In an app with 1,000 files, this took 0.3 to 0.8 seconds. If typing becomes slow, configure the Oxlint extension to lint on save.

## Speed

On the command line, the plugin checks each project as a whole, with the same checker as the command. [Stored results](./checking.md#repeated-checks) apply here too. The table shows the median of three runs on four cores, for an app with about 1,000 files and common libraries:

| Run | `pure-program check` | Oxlint with the plugin |
| --- | ---: | ---: |
| First run, including the analysis of libraries | 6.7 s | 6.3 s |
| After a change | 3.0 s | 4.0 s |
| Without changes | 0.1 s | 0.9 s |

Oxlint alone took 0.1 seconds. The command also reports type errors in this time.

## Limitations

Plugins in JavaScript are an [alpha feature of Oxlint](https://oxc.rs/docs/guide/usage/linter/js-plugins), and can change between its versions. The checker does not support Yarn Plug'n'Play.
