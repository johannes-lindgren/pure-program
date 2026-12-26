<script setup>
import { data } from "./benchmark.data.mjs";
import BenchmarkTable from "../.vitepress/components/BenchmarkTable.vue";

const sameRules = [
  { tool: "Oxlint, same rules (tsrs)", label: "Oxlint, with tsrs", cells: ["Rust"] },
  { tool: "`pure-program check`, same rules", label: "pure-program check", cells: ["Rust"] },
  { tool: "Oxlint, same rules (tsgolint)", label: "Oxlint, with tsgolint", cells: ["Go"] },
  { tool: "`pure-program check --tsc`, same rules", label: "pure-program check --tsc", cells: ["Go"] },
  { tool: "ESLint, same rules", label: "ESLint", cells: ["JavaScript"] },
];
const effects = [
  { tool: "`pure-program check`, same rules", label: "pure-program check", cells: ["No"] },
  { tool: "`pure-program check`, same rules with effects", label: "pure-program check", cells: ["Yes"] },
  { tool: "ESLint, same rules", label: "ESLint", cells: ["No"] },
  { tool: "ESLint, same rules with effects", label: "ESLint, with @pure-program/eslint-plugin", cells: ["Yes"] },
];
const compilers = [
  { tool: "TypeScript 7.1", label: "tsc, only type errors" },
  { tool: "`pure-program check`, without purity", label: "pure-program check, without effect rules" },
  { tool: "`pure-program check --tsc`, without purity", label: "pure-program check --tsc, without effect rules" },
  { tool: "`pure-program check`", label: "pure-program check" },
  { tool: "`pure-program check --tsc`", label: "pure-program check --tsc" },
];
</script>

# Performance

All measurements use a generated React app from `apps/stress-test`. Figures from different sections were measured on different machines, so compare them only within a section.

## Type-aware linting

These are the median times of {{ data.repetitions }} runs on {{ data.files.toLocaleString("en") }} files with {{ data.lines.toLocaleString("en") }} lines, measured on {{ new Date(data.date).toLocaleDateString("en-GB", { dateStyle: "long", timeZone: "UTC" }) }}. All tools apply the same {{ data.rules.same }} rules of typescript-eslint, and `pure-program check` runs without effect rules and without the {{ data.rules.ownOnly }} rules that only it has:

<BenchmarkTable :headings="['TypeScript']" :rows="sameRules" />

The column "TypeScript" shows which implementation provides the types: tsrs in Rust, the official TypeScript 7 in Go, or the official TypeScript 6 in JavaScript. Oxlint runs the rules that need types in tsgolint, a linter in Go that contains TypeScript 7, or in tsrs. With `--tsc`, `pure-program check` sends its questions about types to a separate process of TypeScript 7, which takes longer.

Oxlint and `pure-program check` also report type errors in this time. ESLint does not, so a project also needs `tsc`.

### Cost of the effect rules

This table adds the effect rules to the same {{ data.rules.same }} rules, in the command and in ESLint. The difference between the two rows of a tool is the cost of the effect rules:

<BenchmarkTable :headings="['Effect rules']" :rows="effects" />

### Setup

The tools ran with these settings:

- **Rules.** The {{ data.rules.same }} rules are those of `recommendedTypeChecked` that `pure-program check` also has, some of them under [another name](../correctness/index.md).
- **Effect rules.** `allowed-effects`, `require-pure`, and `pure-modules`.
- **Threads.** On four cores, ESLint ran with `--concurrency 4`, Oxlint with `--threads 4`, and `pure-program` with `--workers 3`, which gives four threads.
- **Versions.** TypeScript {{ data.versions.typescript7 }}, Oxlint {{ data.versions.oxlint }}, tsgolint {{ data.versions["oxlint-tsgolint"] }}, tsrs {{ data.versions.tsrs }}, ESLint {{ data.versions.eslint }}, and typescript-eslint {{ data.versions["typescript-eslint"] }}.
- **Computer.** {{ data.machine.cpu }}, {{ data.machine.cores }} cores, {{ data.machine.memory }} GB of memory, and Node.js {{ data.machine.node }}.

The benchmark fails if a tool does not find exactly the errors that the app contains.

GitHub Actions runs the [benchmark](https://github.com/johannes-lindgren/pure-program/actions/workflows/benchmark.yml) every week and publishes the results here. The runners of GitHub are shared computers, so the times vary from week to week. All tools run on the same computer, and take turns.

To run it yourself, use `pnpm benchmark`, which takes about 4 minutes, or `pnpm benchmark --eslint`, which takes about 15. Do not run other programs at the same time. On macOS, the benchmark cannot restrict a tool to one core.

## tsrs and the official compiler

These are the times of `pure-program check` with all of its rules, in the same benchmark. It uses tsrs by default, and the official TypeScript {{ data.versions.typescript7 }} with `--tsc`:

<BenchmarkTable :rows="compilers" />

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
