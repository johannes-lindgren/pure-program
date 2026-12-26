# Packages in your repository

A package that exports its source needs nothing: ESLint reads that. A package with a build step names its effect files in `exports`, before `default`:

```json
"exports": {
  ".": {
    "types": "./dist/index.d.ts",
    "effects": "./dist/index.effects.json",
    "default": "./dist/index.js"
  }
},
"scripts": { "build": "tsc && pure-program generate ." }
```

A path instead of the name of a library stands for a package of your own. The command writes the files that its `exports` name, from `src/index.ts` in this example. If the source is somewhere else, add `"source": "./lib/main.ts"`. They are output of the build, so do not commit them.

Each file has a digest of the source files that it depends on, and of the libraries that those use. If any of them changed since the build, the check says to build the package again. Only packages whose code is in your repository can do this. Where the files are decides that, not the name of the package.

## Turborepo

- Add `pure-program.config.ts` to `globalDependencies` in `turbo.json`, or a change to it does not run lint again.
- Let packages that import the effects package list it in `devDependencies`, so that a change to it runs lint again.
- Let `lint` depend on `^build`, so that the effect files of internal packages are there. For packages without a build step, use a `transit` task, which the documentation of Turborepo describes for type checks.
