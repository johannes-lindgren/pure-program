# Editors

`pure-program lsp` is a language server. It shows the errors of [`pure-program check`](./checking.md) in any editor that supports the [Language Server Protocol](https://microsoft.github.io/language-server-protocol/), without an extension for pure-program.

The server is part of the `pure-program` package, so an editor uses the same version, config, and rules as the command.

## What the server checks

The server finds the `tsconfig.json` nearest to each open file, and checks that project and the projects it references. It runs two kinds of check:

- After you open or save a file, it checks the whole project, and shows errors in all files, including those that are not open.
- While you type, it checks only the open files, with their unsaved text. The effect of a change on other files appears after you save.

Each check starts after a pause of 0.3 seconds. On four cores, checking one open file in a project of 1,000 files then takes about 0.7 seconds, and the whole project about 2.5 seconds.

The server does nothing in projects without a `pure-program.config.ts`.

## Type errors

The server does not show type errors, because the TypeScript support of the editor already does. Run both servers side by side.

`pure-program check` reports type errors as well, so use it in CI.

## Set up Neovim

This configuration requires Neovim 0.11 or later:

```lua
-- init.lua
vim.lsp.config("pure_program", {
  cmd = { "npx", "--no-install", "pure-program", "lsp" },
  filetypes = { "typescript", "typescriptreact", "vue" },
  root_markers = { "pure-program.config.ts" },
  workspace_required = true,
})
vim.lsp.enable("pure_program")
```

Neovim runs `npx` in its own working directory, so start it inside the project.

## Set up Helix

Add the server after the default one for each language:

```toml
# .helix/languages.toml
[language-server.pure-program]
command = "npx"
args = ["--no-install", "pure-program", "lsp"]

[[language]]
name = "typescript"
language-servers = ["typescript-language-server", "pure-program"]

[[language]]
name = "tsx"
language-servers = ["typescript-language-server", "pure-program"]
```

This configuration replaces the list of servers for these languages, so include any others that you use.

## Set up IntelliJ IDEA

Version 2026.3 or later can start language servers without a plugin:

1. Open **Settings | Languages & Frameworks | Language Servers**, and click **Add LSP Server**.
2. Set the executable path to `node_modules/.bin/pure-program` in your project, or to `pure-program.cmd` in the same directory on Windows.
3. Set the arguments to `lsp`.
4. Add the file name patterns `*.ts` and `*.tsx`, and `*.vue` if you use Vue.

The [documentation of IntelliJ IDEA](https://www.jetbrains.com/help/idea/language-servers.html) describes the other settings.

## VS Code

VS Code only starts language servers through extensions, and there is no extension for pure-program. Use the [Oxlint plugin](./oxlint.md) with the Oxlint extension instead. It shows the same errors, but only in open files.

## Vue and other file types

An editor cannot pass `--runExternalCode`. To check `.vue` files and others that need a [content mapper](../frameworks/content-mappers.md), permit it in the config:

```ts
// pure-program.config.ts
import { browser, defineConfig, vue } from "pure-program";

export default defineConfig({
  effects: { platform: browser },
  extends: [vue],
  runExternalCode: true,
});
```

## Limits

The server has these limits:

- It runs `pure-program.config.ts`, as the command does. Open only projects that you trust.
- It does not notice when packages are installed. Save any file to check again.
- It has no quick fixes.
- Files that no `tsconfig.json` includes are not checked.
