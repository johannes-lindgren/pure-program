# Commands

The package installs one program, `pure-program`, with five commands.

## `pure-program check`

[Checks projects](../guide/checking.md). The arguments are directories or `tsconfig.json` files. The default is the current directory.

| Option | Description |
| --- | --- |
| `--workers <number>` | Number of threads in addition to the first. The default depends on the number of files and the computer |
| `--no-ignores` | Reports [suppression comments](../guide/adopting.md#forbid-suppressions) as errors |
| `--frozen` | Reports missing or outdated [effect files](../libraries/index.md#analysis-during-a-check) as errors, and writes nothing |
| `--runExternalCode` | Permits [content mappers](../frameworks/content-mappers.md), which run code from packages |
| `--tsc` | Uses the [official TypeScript 7.1](../guide/checking.md#typescript-version), which is slower |
| `--format sarif` | Prints the errors as [SARIF](https://sarifweb.azurewebsites.net), a format that GitHub and other tools can display |
| `--help` | Prints the usage |

The exit code is 1 if there are problems, and 2 if the check could not run.

## `pure-program generate`

Writes [effect files](../libraries/index.md).

| Argument | Description |
| --- | --- |
| A path, such as `.` | Writes the files named in the [`exports` of that package](../libraries/your-packages.md) |
| Names, such as `dayjs react-dom/client` | Writes an entry for each [library](../libraries/index.md#generate-effect-files) |
| `--all` | Writes missing entries, and renews outdated ones |
| `--out <folder>` | Output directory, if the config does not refer to the file yet |
| `--tsc` | Uses the official TypeScript 7.1 |
| `--help` | Prints the usage |

## `pure-program validate`

Compares the [declarations of libraries](../libraries/validate.md) with their code.

| Argument | Description |
| --- | --- |
| Names, such as `dayjs react-dom/client` | The libraries to compare. The default is every library that the code imports |
| `--tsc` | Uses the official TypeScript 7.1 |
| `--help` | Prints the usage |

The exit code is 1 if there are mistakes or a library could not be found, and 2 if the command could not run.

## `pure-program convert`

Converts effect files to readable [`.d.pts` files](./d-pts-files.md). `--out <file>` sets the output path.

## `pure-program strip`

Converts [`.pts` files](./pts-files.md) to TypeScript. The arguments are files or directories. The default is the current directory.
