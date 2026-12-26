# Gradual adoption

In an existing project, start with type errors and the rules that typescript-eslint also has. Disable the other rules in a shared config, and enable them one at a time:

```ts
// packages/config/pure-program.ts
import { defineConfig } from "pure-program";

export const shared = defineConfig({
  check: [
    {
      rules: {
        "allowed-effects": false,
        "forbidden-effects": false,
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

A project can enable a rule earlier for some of its files. Its own entries take precedence over the shared ones:

```ts
// apps/shop/pure-program.config.ts
import { browser, defineConfig } from "pure-program";
import { shared } from "@acme/config/pure-program";

export default defineConfig({
  effects: { platform: browser },
  extends: [shared],
  check: [{ files: "src/new", rules: { "no-assertion": true } }],
});
```

## Forbid suppressions

`pure-program check --no-ignores` ignores every `pure-program-ignore` comment and reports it as an error. It also reports `@ts-ignore`, `@ts-expect-error`, and `@ts-nocheck`, including those in `.d.ts` files. The errors that these three hide appear once the comments are removed.

Rules can still be disabled in the config.

## Cost of each rule

A disabled rule takes no time. These times are for an [app with 1,041 files](../reference/performance.md#comparison-with-other-tools), with only the listed rules enabled:

| Rules | 1 core | 4 cores |
| --- | ---: | ---: |
| None, only type errors | 0.8 s | 0.3 s |
| A syntactic rule, such as `no-any` or `no-assertion` | 0.8 s | 0.3 s |
| A typed rule, such as `no-floating-promises` | 0.8 to 1.1 s | 0.3 to 0.5 s |
| `no-unsafe-mutation`, `no-unsafe-spread`, or both | 1.3 s | 0.6 s |
| `no-unsafe-narrowing` | 1.3 s | 0.7 s |
| All [correctness](../correctness/index.md) rules | 2.2 s | 0.8 s |

Rules share their analysis, so together they take less than the sum. `no-unsafe-mutation`, `no-unsafe-spread`, and `no-unsafe-narrowing` cost the most, because they need to know what each function mutates. `require-pure` and `allowed-effects` need this only for code that must be pure, and `pure-modules` for all code that runs on import.
