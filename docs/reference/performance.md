<script setup>
import { data } from "./benchmark.data.mjs";
import BenchmarkTable from "../.vitepress/components/BenchmarkTable.vue";

const tools = [
  { tool: "TypeScript 6", label: "tsc 6", cells: ["Yes", "", ""] },
  { tool: "TypeScript 7.1", label: "tsc 7.1", cells: ["Yes", "", ""] },
  { tool: "Oxlint, rules without types", label: "Oxlint, rules without types", cells: ["", "Partly", ""] },
  { tool: "Oxlint, type-aware (tsgolint)", label: "Oxlint, type-aware, with tsgolint", cells: ["", "Yes", ""] },
  { tool: "Oxlint, type-aware (tsrs)", label: "Oxlint, type-aware, with tsrs", cells: ["", "Yes", ""] },
  { tool: "Oxlint, type-aware and type errors (tsgolint)", label: "Oxlint, type-aware and --type-check, with tsgolint", cells: ["Yes", "Yes", ""] },
  { tool: "Oxlint, type-aware and type errors (tsrs)", label: "Oxlint, type-aware and --type-check, with tsrs", cells: ["Yes", "Yes", ""] },
  { tool: "ESLint, type-aware", label: "ESLint, type-aware", cells: ["", "Yes", ""] },
  { tool: "ESLint, type-aware and our plugin", label: "ESLint, type-aware, with @pure-program/eslint-plugin", cells: ["", "Yes", "Yes"] },
  { tool: "`pure-program check`, without purity", label: "pure-program check, without effect rules", cells: ["Yes", "Yes", ""] },
  { tool: "`pure-program check`", label: "pure-program check", cells: ["Yes", "Yes", "Yes"] },
];
const sameRules = [
  { tool: "Oxlint, same rules (tsgolint)", label: "Oxlint, with tsgolint" },
  { tool: "Oxlint, same rules (tsrs)", label: "Oxlint, with tsrs" },
  { tool: "`pure-program check`, same rules", label: "pure-program check" },
];
const compilers = [
  { tool: "`pure-program check`, without purity", label: "Without effect rules" },
  { tool: "`pure-program check --tsc`, without purity", label: "Without effect rules, --tsc" },
  { tool: "`pure-program check`", label: "All rules" },
  { tool: "`pure-program check --tsc`", label: "All rules, --tsc" },
];
</script>

# Performance

All measurements use a generated React app from `apps/stress-test`. Figures from different sections were measured on different machines, so compare them only within a section.

## Comparison with other tools

These are the median times of {{ data.repetitions }} runs on {{ data.files.toLocaleString("en") }} files with {{ data.lines.toLocaleString("en") }} lines, measured on {{ new Date(data.date).toLocaleDateString("en-GB", { dateStyle: "long", timeZone: "UTC" }) }}. In the first table, each tool reports type errors and applies the {{ data.rules.same }} rules that both Oxlint and `pure-program check` support:

<BenchmarkTable :rows="sameRules" />

In the second table, each tool applies its own set of rules. `pure-program check` then has {{ data.rules.ownOnly }} rules that the other tools do not apply here:

<BenchmarkTable :headings="['Types', 'Unsafe code', 'Effects']" :rows="tools" />

- **Rules.** "Without types" means the {{ data.rules.untyped }} rules of typescript-eslint's `recommended` config, and "type-aware" the {{ data.rules.typed }} rules of `recommendedTypeChecked`. ESLint and Oxlint ran the same rules. `pure-program check` ran its own [correctness rules](../correctness/index.md).
- **Effect rules.** `allowed-effects`, `forbidden-effects`, `require-pure`, and `pure-modules`.
- **Threads.** On four cores, ESLint ran with `--concurrency 4`, Oxlint with `--threads 4`, and `pure-program` with `--workers 3`, which gives four threads.
- **Backends.** tsgolint uses the Go implementation of TypeScript 7. tsrs is a Rust port of it, which `pure-program` also uses.
- **Versions.** TypeScript {{ data.versions.typescript }} and {{ data.versions.typescript7 }}, Oxlint {{ data.versions.oxlint }}, tsgolint {{ data.versions["oxlint-tsgolint"] }}, tsrs {{ data.versions.tsrs }}, ESLint {{ data.versions.eslint }}, and typescript-eslint {{ data.versions["typescript-eslint"] }}.
- **Computer.** {{ data.machine.cpu }}, {{ data.machine.cores }} cores, {{ data.machine.memory }} GB of memory, and Node.js {{ data.machine.node }}.

The benchmark fails if a tool does not find exactly the errors that the app contains.

GitHub Actions runs the [benchmark](https://github.com/johannes-lindgren/pure-program/actions/workflows/benchmark.yml) every week and publishes the results here. The runners of GitHub are shared computers, so the times vary from week to week. All tools run on the same computer, and take turns.

To run it yourself, use `pnpm benchmark`, which takes about 6 minutes, or `pnpm benchmark --eslint`, which takes about 15. Do not run other programs at the same time. On macOS, the benchmark cannot restrict a tool to one core.

## tsrs and the official compiler

These are the times of `pure-program check` in the same benchmark, with tsrs and with the official TypeScript {{ data.versions.typescript7 }}:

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
