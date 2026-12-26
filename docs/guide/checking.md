# Check a project

```sh
pnpm pure-program check
```

This one command replaces three: `tsc --noEmit`, ESLint with [the plugin](./eslint.md), and the rules of typescript-eslint against unsafe code. It reads the project once for all of them, so it takes [about a thirtieth of the time](../reference/performance.md#next-to-other-tools). It has no rules about style.

```
src/user.ts:3:14 Nothing checks that this has the type `User`. Check it in code, or give the value the right type where it is made. [no-assertion]
src/user.ts:8:9 Type 'string' is not assignable to type 'number'. (TS2322) [types]
src/cart.ts:12:7 This function must be `@pure`, but it calls `now` → `Date.now` (src/clock.ts:1). [require-pure]

3 problems in 214 files (2.1 s)
```

Each line ends with the name of the error. They are all in [this list](../reference/errors.md).

## Which files it checks

It reads the `tsconfig.json` in the folder where it runs, with the projects that this one refers to. You can also name folders or files: `pure-program check apps/shop apps/admin/tsconfig.json`. The exit code is 1 if there are problems, and 2 if it could not check.

## The rules

| Rule | On by default | What it finds |
| --- | --- | --- |
| `types` | Always | Type errors, as `tsc` does |
| `require-pure` | Yes | Functions that are not what their [tag](./tags.md#the-four-tags-and-effects) says |
| `allowed-effects` | Yes | [Effects that some functions may not have](./effects.md#allow-some-effects) |
| `pure-modules` | No | Files that [do something when they are imported](./pure-modules.md) |
| `no-any`, `no-floating-promises` and 46 others | Yes | Code that TypeScript accepts, but that is [probably a mistake](../correctness/index.md) |
| `typescript-options` | Yes | [Options of TypeScript](../correctness/typescript-options.md) that the project needs |

## Turn rules on and off

Turn rules on and off with `check` in [`pure-program.config.ts`](../reference/config.md). The paths start from the folder of that file, and the last entry about a file and a rule counts:

```ts
import { componentsAndHooks, defineConfig, react, reactImports } from "pure-program";

export default defineConfig({
  extends: [react],
  check: [
    { rules: { "pure-modules": { allow: reactImports, scripts: [{ path: "src/main.tsx" }] }, "allowed-effects": [componentsAndHooks] } },
    { files: ["**/*.test.ts", "scripts"], ignores: "scripts/release", rules: { "no-any": false, "no-non-null": false } },
  ],
});
```

`componentsAndHooks` is what React requires of functions with the name of a component or a hook. You can [write such entries yourself](./effects.md#allow-some-effects).

## Accept one place

To accept one place, name the error in a comment, on the same line or the one before it. If there is no such error any more, that is an error too, so these comments do not outlive their reason:

```ts
// pure-program-ignore no-assertion: the server has checked this
const user = data as User;
```

`// pure-program-ignore-file no-any: generated code` does the same for a whole file. To forbid such comments, see [Forbid ignores](./adopting.md#forbid-ignores).

## Libraries

If the check needs to know what a function of a library does, it reads the JavaScript of that library, and keeps the answer. So there is nothing to set up, but the first run takes longer: 12 seconds for 120 libraries, on 4 cores. See [Effects during a check](../libraries/index.md#effects-during-a-check). ESLint does not do this: it needs [effect files](../libraries/index.md).

## Next to ESLint

The command brings its own version of TypeScript, so your project can keep TypeScript 6, which typescript-eslint needs. The two versions sort some errors in another order, but find the same effects. There is no support for editors yet: until then, the ESLint plugin shows problems while you type, with the same rules.

## Which TypeScript it uses

The command finds types and type errors with [tsrs](https://github.com/oxc-project/tsrs), a port of TypeScript 7.1 to Rust by the makers of Oxlint. It is built in, so there is nothing to install. It is [several times as fast](../reference/performance.md#tsrs-and-the-official-typescript) as asking the official TypeScript, and found exactly the same in all our tests, also in Vue files. But it is a port, so it could find something else in your code. To compare, run `pure-program check --tsc`, which uses the official TypeScript 7.1.

## Systems

The checker is a program of its own, for Linux with glibc (x64 and arm64), macOS and Windows (x64). It does not run on Alpine Linux yet.
