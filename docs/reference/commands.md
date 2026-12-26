# Commands

## `pure-program check`

[Checks a project](../guide/checking.md). It takes folders and `tsconfig.json` files, and:

| Argument | What it does |
| --- | --- |
| `--workers <number>` | How many threads to use besides the first one. The default depends on the number of files and the computer |
| `--runExternalCode` | Lets TypeScript run the [content mappers](../frameworks/vue.md) that a `tsconfig.json` names. That runs code of these packages |
| `--tsc` | Uses the official TypeScript 7.1 in the place of [tsrs](../guide/checking.md#which-typescript-it-uses), which is slower |
| `--frozen` | [Effects of libraries](../libraries/index.md#effects-during-a-check) that are missing or out of date are errors |
| `--no-ignores` | [Comments that turn off errors](../guide/adopting.md#forbid-ignores) are errors |
| `--format sarif` | Prints the problems in the standard format [SARIF](https://sarifweb.azurewebsites.net), which GitHub and other tools can show |
| `--help` | Explains this |

The exit code is 1 if there are problems, and 2 if it could not check.

## `pure-program generate`

Makes [effect files](../libraries/index.md). It needs to know what to describe:

| Argument | What it does |
| --- | --- |
| A path, such as `.` | Writes the files that the [`exports` of that package](../libraries/your-packages.md) name |
| Names, such as `dayjs react-dom/client` | Writes an entry for each of these [libraries](../libraries/index.md#libraries-from-npm) |
| `--all` | Writes one for each library that your code uses, and renews what is out of date |
| `--out <folder>` | Where the file for libraries goes, if the config does not use it yet |
| `--tsc` | Uses the official TypeScript 7.1 in the place of [tsrs](../guide/checking.md#which-typescript-it-uses), which is slower |
| `--help` | Explains this |

## `pure-program convert`

It takes effect files, and writes them as [`.d.pts` files](./d-pts-files.md), which are easier to read. With `--out <file>`, you choose where one goes.

## `pure-program strip`

It takes files or folders with [`.pts` files](./pts-files.md), and writes TypeScript. Without one, it looks in the folder that it runs in.
