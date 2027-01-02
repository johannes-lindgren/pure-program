# Commands

The package installs one program, `pure-program`, with five commands.

## `pure-program check`

[Checks projects](../guide/checking.md). The arguments are directories or `tsconfig.json` files. The default is the current directory.

| Option | Description |
| --- | --- |
| `--workers <number>` | Number of threads in addition to the first. The default depends on the number of files and the computer |
| `--no-ignores` | Reports [suppression comments](../guide/adopting.md#forbid-suppressions) as errors |
| `--frozen` | Reports missing or outdated [effect files](../libraries/index.md#check-the-files-in-ci) as errors, and writes nothing |
| `--no-cache` | Checks all projects, including those with a [stored result](../guide/checking.md#repeated-checks) |
| `--runExternalCode` | Permits [content mappers](../frameworks/content-mappers.md), which run code from packages |
| `--tsc` | Uses the [official TypeScript 7.1](../guide/checking.md#typescript-version), which is slower |
| `--pretty` | Shows the [code of each error](../guide/checking.md#output), in colour. The default in a terminal. `--pretty false` prints one line for each error |
| `--format sarif` | Prints the errors as [SARIF](https://sarifweb.azurewebsites.net), a format that GitHub and other tools can display |
| `--help` | Prints the usage |

The exit code is 1 if there are problems, and 2 if the check could not run.

## `pure-program lsp`

Starts a [language server](../guide/editors.md) on the standard input and output. Editors run this command themselves. `--stdio` is accepted, and has no effect.

## `pure-program generate`

Writes [effect files](../libraries/index.md).

| Argument | Description |
| --- | --- |
| A path, such as `.` | Writes the files named in the [`exports` of that package](../libraries/your-packages.md) |
| Names, such as `dayjs react-dom/client` | Writes files for each [library](../libraries/index.md#generate-effect-files) |
| `--all` | Writes missing files, replaces outdated ones, and deletes [unused ones](../libraries/index.md#generate-effect-files) |
| `--out <folder>` | Output directory, if the config does not name it yet |
| `--tsc` | Uses the official TypeScript 7.1 |
| `--help` | Prints the usage |

## `pure-program convert`

Converts effect files to readable [`.d.pts` files](./d-pts-files.md). `--out <file>` sets the output path.

## `pure-program strip`

Converts [`.pts` files](./pts-files.md) to TypeScript. The arguments are files or directories. The default is the current directory.
