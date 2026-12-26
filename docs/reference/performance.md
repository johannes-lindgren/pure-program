# Performance

The app `apps/stress-test` generates React apps and lints them with and without pure-program. The times below are from one run each, on 4 cores of an Intel Xeon at 2.80 GHz with 16 GB, with Node.js 22. Runs of the same setup differ by up to 25%, so read them as rough figures.

"Untyped" and "typed" are the configs `recommended` and `recommendedTypeChecked` of typescript-eslint:

| Files | Lines | Untyped | Typed | Typed + `configs.react` | Typed + `configs.react` and `pure-modules` |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 250 | 22,152 | 3.4 s | 11.5 s | 19.4 s | 21.3 s |
| 1,000 | 88,512 | 9.0 s | 42.9 s | 72.8 s | 66.3 s |
| 2,000 | 176,992 | | 88.1 s | 137.0 s | |

For 1,000 files, memory use is about 2.0 GB with "typed", and 2.2 GB with pure-program.

TypeScript finds types when a rule first asks for them, and remembers them. So the first rule that asks pays for the others. This is the time in the rules alone, on the app with 1,000 files, when the types that typescript-eslint asks for are already loaded. It was measured once:

| Rules | Seconds |
| --- | ---: |
| All of `recommendedTypeChecked` | 9.7 |
| All of pure-program | 32.0 |
| `pure-program/allowed-effects` | 28.5 |
| `pure-program/pure-modules` | 2.3 |
| `pure-program/require-pure` | 1.2 |

The app has no tags. How long `require-pure` takes with many of them was not measured.

So loading types is not what makes pure-program slower than typescript-eslint. In a profile of an older version, 59% of the time in its rules was spent on questions to TypeScript, over four times as many as typescript-eslint asks. Another 40% was its own TypeScript code. The core in Rust, with passing data to and from WebAssembly, took less than 1%.

Measure it again with `pnpm stress-test`, per rule with `pnpm --filter stress-test measure-rules`, and with the types loaded with `pnpm --filter stress-test measure-warm`.

## Next to other tools

These are times for `tsc`, Oxlint, ESLint and `pure-program check`, each on its own, on the same React app with 1,041 files and 88,792 lines. They are medians of 5 runs, on a slower machine than the tables above, so only compare these with each other. The two rows with ESLint are from an earlier run:

| Tool | Types | Unsafe code | Purity | 1 core | 4 cores |
| --- | --- | --- | --- | ---: | ---: |
| `tsc` 6 | Yes | | | 15.3 s | 12.5 s |
| `tsc` 7.1 | Yes | | | 2.0 s | 0.7 s |
| Oxlint, rules without types | | Partly | | 0.1 s | 0.1 s |
| Oxlint, type-aware, with tsgolint | | Yes | | 3.4 s | 1.2 s |
| Oxlint, type-aware, with tsrs | | Yes | | 1.1 s | 0.5 s |
| Oxlint, type-aware and `--type-check`, with tsgolint | Yes | Yes | | 4.5 s | 1.5 s |
| Oxlint, type-aware and `--type-check`, with tsrs | Yes | Yes | | 1.1 s | 0.4 s |
| ESLint, type-aware | | Yes | | 43.9 s | 21.0 s |
| ESLint, type-aware, and our plugin | | Yes | Yes | 80.6 s | 62.5 s |
| `pure-program check`, without purity | Yes | Yes, with stricter rules | | 2.4 s | 0.8 s |
| `pure-program check` | Yes | Yes, with stricter rules | Yes | 6.4 s | 2.0 s |

With only the rules that Oxlint and `pure-program check` both have, and type errors:

| Tool | 1 core | 4 cores |
| --- | ---: | ---: |
| Oxlint, with tsgolint | 4.3 s | 1.5 s |
| Oxlint, with tsrs | 1.0 s | 0.4 s |
| `pure-program check` | 1.5 s | 0.5 s |

So with four cores, the command takes about a thirtieth of the 75 s that `tsc` 6 and ESLint with our plugin take together. With the same rules, it takes about a third as long as Oxlint with tsgolint, and up to 1.5 times as long as Oxlint with tsrs, which it uses itself. The rules that Oxlint does not have, such as `no-unsafe-mutation` and `no-unsafe-narrowing`, take another 0.3 s.

What each of them ran:

- **Rules without types**: the 24 rules of `recommended` in typescript-eslint. **Type-aware**: the 47 of `recommendedTypeChecked`. Oxlint got the same lists as ESLint, instead of its own defaults.
- **`pure-program check`, without purity**: type errors and [`correctness`](../correctness/index.md). That has 25 rules for 29 of those 47, and 23 of its own.
- **The same rules**: those 29 in Oxlint, and those 25 in our command, with everything else off.
- **Our plugin, and purity**: `allowed-effects`, `require-pure` and `pure-modules`.
- **Cores**: with one core, no process can use a second one. With four, ESLint ran with `--concurrency 4`, Oxlint with `--threads 4` and our command with `--workers 3`, which is four threads. `tsc` 6 has no such setting, but Node.js cleans up memory on other cores.
- **Backends of Oxlint**: tsgolint uses TypeScript 7 in Go, and tsrs is a port of it to Rust. Oxlint uses tsrs if it is installed.

The versions were TypeScript 6.0.3 and 7.1.2, Oxlint 1.99.0, tsgolint 7.1.2000, tsrs 7.1.0, ESLint 10.17.0 and typescript-eslint 8.77.0.

Measure it again with `pnpm benchmark`, which takes about 6 minutes, or 15 with `pnpm benchmark --eslint`. Without that, it leaves out ESLint. There are mistakes in each folder of the app, and it stops if a tool does not find exactly those that it should. Run nothing else meanwhile: the slowest run of a tool took up to 50% longer than its fastest. On macOS, it cannot limit a tool to one core, so there only the settings of the tools differ.

The table is about the program that `pnpm build` makes. The published one is built with the profile `dist` in [`Cargo.toml`](https://github.com/johannes-lindgren/pure-program/blob/main/Cargo.toml), which optimizes it together with tsrs. In a comparison of the two, it took 7 to 12% less time. To measure that one, run `pnpm --filter @pure-program/checker build:dist` first, which takes about 4 minutes.

## tsrs and the official TypeScript

The same runs of `pure-program check`, with [tsrs](../guide/checking.md), and with the official TypeScript 7.1.2 (`--tsc`):

| | 1 core | 4 cores |
| --- | ---: | ---: |
| Without purity | 2.4 s | 0.8 s |
| Without purity, `--tsc` | 15.7 s | 5.7 s |
| All rules | 6.4 s | 2.0 s |
| All rules, `--tsc` | 23.7 s | 8.6 s |

tsrs is a part of the program, so all threads share one project, and the rules read types from memory. The official TypeScript is another process, one for each thread, which has to be asked about each thing.

## Correctness in ESLint

The rules about [correctness](../correctness/index.md) check all files at once when ESLint asks for the second one. If a file is linted again, as in an editor, only that one is checked. These are the seconds for ESLint on the same app, on another machine and in one run, so only compare them with each other:

| Rules | 1,000 files | 4 threads | One file |
| --- | ---: | ---: | ---: |
| None, only the parser | 6.6 | | 0.6 |
| `configs.correctness` | 11.0 | 7.9 | 0.9 |
| `strictTypeChecked` of typescript-eslint | 57.4 | 27.1 | 3.3 |

The last one has about 70 rules, also about style, so the work is not the same.
