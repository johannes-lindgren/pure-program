# Packages in a monorepo

A package that exports its source needs no configuration. A package with a build step names its effect files in `exports`, before `default`:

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

`pure-program generate .` writes the files named in `exports`. It assumes that the source of `./dist/index.js` is `src/index.ts`. For another location, add `"source": "./lib/main.ts"`. The files are build output, so do not commit them.

Each file contains a digest of the source files and libraries that it depends on. If any of them has changed since the build, the check reports that the package must be built again.

Only packages in the same repository can provide their own effects. This depends on the location of the files, not on the package name.

## Turborepo

To cache checks correctly with Turborepo:

- Add `pure-program.config.ts` to `globalDependencies` in `turbo.json`, so that a change invalidates the lint cache.
- List the effects package in `devDependencies` of the packages that import it.
- Make `lint` depend on `^build`, so that the effect files of internal packages exist. For packages without a build step, use a [transit task](https://turborepo.com/docs).
