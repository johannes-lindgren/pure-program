# Contributing

This guide covers local development, the packages in the repository, and the design of the checker.

## Development

Requires [Rust](https://rustup.rs), Node.js 22.13 or later, and pnpm.

```sh
pnpm install
pnpm build            # The programs in Rust, then the TypeScript packages
pnpm test             # builds what is needed first
pnpm turbo run format:rust lint:rust
pnpm test:heavy       # the slow tests, including the next one
pnpm e2e              # installs the packed packages elsewhere, with pnpm, npm and Yarn
pnpm e2e:basic        # the same for a small project, with npm. Before a release, it also runs on Windows and macOS
pnpm build:wasm       # the checker as WebAssembly, which pnpm build leaves out
pnpm e2e:wasm         # installs that, and checks a small project
pnpm docs:dev         # the documentation, in `docs`
pnpm benchmark        # `pure-program check` and Oxlint on 1,000 files, and ESLint with `--eslint`. Takes 3 minutes, or 15 with ESLint. Run nothing else meanwhile
pnpm generate         # the effect files for the example apps
pnpm playground:lint  # reports the deliberate mistakes
pnpm playground:dev   # the other apps have the same commands, such as vue-example:dev
```

### Turborepo

These commands run with [Turborepo](https://turborepo.dev), which skips each task for which nothing changed since it last passed, and shows its old output. To run it anyway, add `--force`, such as `pnpm test --force`. For one package, use `pnpm turbo run test --filter pure-program`. A command such as `pnpm --filter pure-program test` does without Turborepo, and needs a build first.

[`turbo.json`](turbo.json) says what each task reads. By default, that is its own package and what the packages it depends on have built. When a test or a build starts to read something else, add it to `inputs`, or the task is not run again when that changes. For the same reason, the root `package.json` must not depend on packages of this repository: Turborepo runs every task again when one of those changes.

On GitHub, the results are kept in the cache of GitHub Actions. Pull requests start with those of `main`.

### Documentation

The documentation is in `docs`, with one Markdown file for each page. `pnpm docs:dev` previews it. Changes on `main` are published to <https://johannes-lindgren.github.io/pure-program/>.

- Add new pages to the sidebar in `docs/.vitepress/config.mts`.
- Every rule needs an entry in `docs/correctness/index.md`, and either a page or an incorrect and a correct example.
- `pnpm --filter docs test` builds the site, checks the links, and runs the command on the examples of the rules.
- Begin each section with a sentence, not with a list, a table, code, or another heading. The tests check this.
- Headings use sentence case. Headings of tasks begin with a verb, such as "Generate effect files".
- The playground needs the checker as WebAssembly. `pnpm --filter docs build:checker` compiles it, which takes several minutes, and `pnpm --filter docs test:playground` runs it on the examples in `docs/.vitepress/playground/examples.js`. Without it, the page shows an error, and the rest of the documentation works. A browser cannot start content mappers, so the page runs the one for Vue itself (`docs/.vitepress/playground/vue.ts`), and the checker parses the code for it (`crates/typescript/src/tsrs/page.rs`).
- The tables on the page about performance show the newest results of [benchmark.yml](.github/workflows/benchmark.yml), which runs every week. A build outside GitHub shows `docs/reference/benchmark.json` instead. To update that file, run `pnpm benchmark --eslint --json docs/reference/benchmark.json`.
- Write concisely, in British English with Oxford spelling (`-ize`) and the serial comma. To check the wording, install [Vale](https://vale.sh), and run `vale .` in `docs`.

### Releases

Pull requests are checked when they are ready for review, not while they are drafts. The tests run on several machines at the same time, and there is a dry run of publishing. Only the job `Code Inspection`, which needs all others, is required for a merge. The heavy tests only run before a release, and for updates by Dependabot. They include `pnpm e2e:basic` on Windows and macOS, which installs the packages and checks a small project, and the tests of the checker as WebAssembly. All other tests run on Linux.

Each merge to `main` is published to npm by [release.yml](.github/workflows/release.yml) as the next beta, such as `0.1.0-beta.3`, under the tag `next`. The version before `-beta` is the one in the `package.json` of this folder. If a release fails, start it again with "Run workflow" on the Actions tab.

It only publishes when the repository is public and the repository variable `NPM_PUBLISH` is `true`. Until then a merge publishes nothing, and "Run workflow" does everything, including the heavy tests, with a dry run at the end. There is no npm token: npm trusts the workflow. `node scripts/set-up-npm.mjs` sets that up, and is needed again when a package is added.

## Packages

The analysis is written in Rust, in `crates`. The npm packages are in `packages`, and the example apps are in `apps`.

| Path | What it is |
| --- | --- |
| `crates/core` | The analyzer, in Rust: the lazily filled purity map, and the inference |
| `crates/correctness` | The rules about [correctness](docs/correctness/index.md), in Rust, on the types of TypeScript 7.1 |
| `crates/typescript` | Syntax, types and symbols: from tsrs, a port of TypeScript 7.1 that is built in, or from the official TypeScript, which then runs next to it |
| `crates/analysis` | Finds out what TypeScript code and the JavaScript of libraries does. `packages/analysis` does the first for ESLint |
| `crates/checker` | The program behind `pure-program check`, with its rules, comments and config, and behind `pure-program generate` |
| `crates/wasm` | Makes `crates/core` callable from JavaScript |
| `packages/core` | `@pure-program/core`: the WebAssembly build with TypeScript types |
| `packages/builtins` | `@pure-program/builtins`: what each function of standard JavaScript does |
| `packages/pure-program` | `pure-program`: the command that [checks a project](docs/guide/checking.md) and makes [effect files](docs/libraries/index.md), and `defineConfig` |
| `packages/checker` | `@pure-program/checker`: reads the config, and runs the program from `crates/checker`. The packages `checker-linux-x64` and so on have that program, one for each system |
| `packages/checker-wasm` | `@pure-program/checker-wasm`: the same program as [WebAssembly](docs/guide/webassembly.md), and the functions that it may call. `pnpm build:wasm` builds it |
| `packages/typescript` | `@pure-program/typescript`: the parts of TypeScript that the analysis uses, from version 6, or from the API of version 7.1 |
| `packages/analysis` | `@pure-program/analysis`: finds out what TypeScript code does, for the ESLint plugin. The command only reads its config with it |
| `packages/presets` | `@pure-program/presets`: settings for React and Vue. The only place that knows about a library |
| `packages/eslint-utils` | `@pure-program/eslint-utils`: for writing ESLint rules that use the purity map |
| `packages/eslint-plugin` | `@pure-program/eslint-plugin`: the rules `require-pure`, which also checks [tags](docs/guide/tags.md), `allowed-effects`, `pure-modules`, and those about [correctness](docs/correctness/index.md) |
| `packages/example-rules` | Four example rules, used by the playground and the Vue example |
| `packages/oxlint-plugin` | `@pure-program/oxlint-plugin`: runs the checker in [Oxlint](docs/guide/oxlint.md), as one rule |
| `packages/effects` | `@repo/effects`: the effect files for the libraries that the example apps use |
| `apps/libraries` | [120 popular packages](docs/libraries/popular.md), and what importing them does |
| `apps/playground` | A small Vite app to try the plugins on |
| `apps/react-example` | A React app with working components, and mistakes for each of the rules |
| `apps/shop-example` | The core and the edge of a small shop, with `@pure`, `@effects` and mistakes in both |
| `apps/stress-test` | Generates a large React app, and [measures](docs/reference/performance.md) what linting it takes |
| `apps/vue-example` | A Vue app where computed properties may only read reactive values, with mistakes in a template. Its tests have code for each rule in a template |
| `docs` | The documentation, a site made with [VitePress](https://vitepress.dev) |
| `e2e` | A small monorepo that installs what would be published, and uses it as you would |

## How it works

Rules ask the analyzer about functions, and the analyzer remembers its answers in a purity map:

1. A rule asks whether a function is pure.
2. If the map has no answer, the analyzer asks its *host* for facts about the function: which functions it calls and [what else it does](docs/guide/effects.md).
3. It does the same for each function that is called, then combines the answers and stores the result.

The analyzer never sees code or types, only numbers for functions and plain data about them. This is the `Host` and `Analyzer` interface in [`packages/core/src/index.ts`](packages/core/src/index.ts), and it allows both sides to be replaced:

- **The core in another language**, such as Go or Haskell: implement `createAnalyzer`, and pass the cases in [`packages/core/test/cases.json`](packages/core/test/cases.json).
- **Another version of TypeScript**: the analysis only uses [`packages/typescript`](packages/typescript/src), which gives the functions of TypeScript 6, or the same ones on top of the API of 7.1. The command uses 7.1. The ESLint plugin uses 6, because typescript-eslint requires a version below 6.1 today. The tests run on both.

## Requirements

What the design has to keep:

- Purity is inferred. A function that only uses pure functions is pure.
- Errors appear only where purity is required, with a tag or in the config of a rule.
- Existing TypeScript projects can adopt it without new syntax or a new compiler.
- The core is written in Rust, and can be replaced by one in another language.
- The Oxlint plugin reports the same as the command, and follows the same config.
- Other ESLint plugins can use the purity map.
