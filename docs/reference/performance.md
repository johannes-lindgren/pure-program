# Performance

All measurements use a generated React app from `apps/stress-test`. Figures from different sections were measured on different machines, so compare them only within a section.

## Comparison with other tools

Median of three runs on 1,041 files with 88,792 lines:

| Tool | Types | Unsafe code | Effects | 1 core | 4 cores |
| --- | --- | --- | --- | ---: | ---: |
| `tsc` 6 | Yes | | | 14.5 s | 10.1 s |
| `tsc` 7.1 | Yes | | | 1.9 s | 0.7 s |
| Oxlint, rules without types | | Partly | | 0.1 s | 0.1 s |
| Oxlint, type-aware, with tsgolint | | Yes | | 3.7 s | 1.1 s |
| Oxlint, type-aware, with tsrs | | Yes | | 1.2 s | 0.5 s |
| Oxlint, type-aware and `--type-check`, with tsgolint | Yes | Yes | | 4.3 s | 1.5 s |
| Oxlint, type-aware and `--type-check`, with tsrs | Yes | Yes | | 1.1 s | 0.5 s |
| ESLint, type-aware | | Yes | | 43.9 s | 21.0 s |
| ESLint, type-aware, with `@pure-program/eslint-plugin` | | Yes | Yes | 80.6 s | 62.5 s |
| `pure-program check`, without effect rules | Yes | Yes | | 2.3 s | 1.4 s |
| `pure-program check` | Yes | Yes | Yes | 6.4 s | 2.2 s |

On four cores, `pure-program check` takes about a thirtieth of the 73 s that `tsc` 6 and ESLint with the plugin take together. Without the effect rules, it takes about as long as Oxlint with tsgolint, and two to three times as long as Oxlint with tsrs.

- **Rules.** "Without types" means the 24 rules of typescript-eslint's `recommended` config, and "type-aware" the 47 rules of `recommendedTypeChecked`. ESLint and Oxlint ran the same rules. `pure-program check` ran its own [correctness rules](../correctness/index.md), which include most of these and some stricter ones.
- **Effect rules.** `allowed-effects`, `require-pure`, and `pure-modules`.
- **Threads.** On four cores, ESLint ran with `--concurrency 4`, Oxlint with `--threads 4`, and `pure-program` with `--workers 3`, which gives four threads.
- **Backends.** tsgolint uses the Go implementation of TypeScript 7. tsrs is a Rust port of it, which `pure-program` also uses.
- **Versions.** TypeScript 6.0.3 and 7.1.2, Oxlint 1.99.0, tsgolint 7.1.2000, tsrs 7.1.0, ESLint 10.17.0, and typescript-eslint 8.77.0.

To repeat the measurement, run `pnpm benchmark`, which takes about 5 minutes, or `pnpm benchmark --eslint`, which takes about 15. Do not run other programs at the same time: the slowest run of a tool took up to 50% longer than its fastest. The benchmark fails if a tool does not find exactly the errors that the app contains. On macOS, it cannot restrict a tool to one core.

The published program is built with the `dist` profile, which was 7 to 12% faster than the build measured here. To measure it, first run `pnpm --filter @pure-program/checker build:dist`.

## tsrs and the official compiler

`pure-program check` on the same app, with tsrs and with the official TypeScript 7.1.2:

| | 1 core | 4 cores |
| --- | ---: | ---: |
| Without effect rules | 2.3 s | 1.4 s |
| Without effect rules, `--tsc` | 15.6 s | 6.2 s |
| All rules | 6.4 s | 2.2 s |
| All rules, `--tsc` | 19.5 s | 8.4 s |

tsrs runs in the same process, so all threads share one project. The official compiler runs in a separate process for each thread.

## Correctness rules in ESLint

Time in seconds for a single run of ESLint on the app:

| Rules | 1,000 files | 4 threads | One file |
| --- | ---: | ---: | ---: |
| None, only the parser | 6.6 | | 0.6 |
| `configs.correctness` | 11.0 | 7.9 | 0.9 |
| `strictTypeChecked` of typescript-eslint | 57.4 | 27.1 | 3.3 |

`strictTypeChecked` has about 70 rules, including stylistic ones. The correctness rules check all files at once when ESLint requests the second file. In an editor, only the changed file is checked again.

## Effect rules in ESLint

Single runs on four cores of an Intel Xeon at 2.80 GHz with 16 GB of memory. Repeated runs differ by up to 25%. "Untyped" and "typed" are the `recommended` and `recommendedTypeChecked` configs of typescript-eslint:

| Files | Lines | Untyped | Typed | Typed + `configs.react` | Typed + `configs.react` and `pure-modules` |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 250 | 22,152 | 3.4 s | 11.5 s | 19.4 s | 21.3 s |
| 1,000 | 88,512 | 9.0 s | 42.9 s | 72.8 s | 66.3 s |
| 2,000 | 176,992 | | 88.1 s | 137.0 s | |

For 1,000 files, ESLint uses about 2.0 GB of memory with "typed", and 2.2 GB with the plugin.

Time in the rules alone for 1,000 files, with all types already loaded:

| Rules | Seconds |
| --- | ---: |
| All of `recommendedTypeChecked` | 9.7 |
| All of pure-program | 32.0 |
| `pure-program/allowed-effects` | 28.5 |
| `pure-program/pure-modules` | 2.3 |
| `pure-program/require-pure` | 1.2 |

The app contains no tags, so the figure for `require-pure` does not include checking them.

To repeat these measurements, run `pnpm stress-test`, `pnpm --filter stress-test measure-rules`, or `pnpm --filter stress-test measure-warm`.
