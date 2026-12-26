# Adopt it step by step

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

## Forbid ignores

With `pure-program check --no-ignores`, no comment can turn off an error. `pure-program-ignore`, `@ts-ignore`, `@ts-expect-error` and `@ts-nocheck` are errors themselves, also in `.d.ts` files, and `pure-program-ignore` has no effect. What the three of TypeScript hide only shows up once they are gone. The config can still turn off rules, because it is in one place that you can review.

## What each rule costs

A rule that is off costs nothing. These are times for the [app with 1,041 files](../reference/performance.md#next-to-other-tools), on one core and on four, with only these rules on:

| Rules | 1 core | 4 cores |
| --- | ---: | ---: |
| None, only type errors | 0.8 s | 0.3 s |
| One that only looks at the code, such as `no-any` or `no-assertion` | 0.8 s | 0.3 s |
| One that looks at types, such as `no-floating-promises` | 0.8 to 1.1 s | 0.3 to 0.5 s |
| `no-unsafe-mutation` and `no-unsafe-spread`, or only one of them | 1.3 s | 0.6 s |
| `no-unsafe-narrowing` | 1.3 s | 0.7 s |
| All about [correctness](../correctness/index.md) | 2.2 s | 0.8 s |

Rules share what they find out, so together they take less than the sum. The three with a line of their own cost the most, because they need to know what each function changes. `require-pure` and `allowed-effects` need that only where code has to be pure, and `pure-modules` for everything that runs on import.
