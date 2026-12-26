/**
 * No library is an exception. What the checker has to know about one, or takes on
 * trust, is in the presets, which a project has to choose in its config.
 */
import { describedIn } from "../../checker/test/described.js";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import ts from "typescript";
import { expect, test } from "vitest";
import { createRepo, library } from "./repo.js";

const repo = join(import.meta.dirname, "../../..");

/** Popular libraries, and everything that the packages and example apps here use. */
const LIBRARIES = [
  "@angular/core", "@emotion/react", "@reduxjs/toolkit", "@tanstack/react-query", "angular", "axios", "clsx", "d3", "d3-array", "date-fns",
  "dayjs", "effect", "es-toolkit", "express", "fp-ts", "immer", "jotai", "jquery", "lit", "lodash", "lodash-es", "mobx", "mobx-react-lite",
  "moment", "nanoid", "next", "nuxt", "pinia", "preact", "pure-parse", "ramda", "react", "react-dom", "react-native", "react-router", "redux",
  "remeda", "rxjs", "solid-js", "svelte", "tailwindcss", "three", "uuid", "valibot", "vue", "vue-router", "zod", "zustand",
];

/** These are chosen by a project too: `configs.react` and `configs.vue`. */
const CONFIGS = ["packages/eslint-plugin/src/react.ts", "packages/eslint-plugin/src/vue.ts"];

const isLibrary = (text: string): boolean => LIBRARIES.some((name) => text === name || text.startsWith(`${name}/`) || text.includes(`node_modules/${name}`) || text === `@types/${name}`);

const filesIn = (folder: string): string[] => readdirSync(join(repo, folder), { recursive: true, encoding: "utf8" }).map((name) => join(folder, name).replaceAll("\\", "/"));

const mentionsIn = (file: string): string[] => {
  const text = readFileSync(join(repo, file), "utf8");
  const found: string[] = [];
  if (file.endsWith(".rs")) {
    // The method of an iterator has the name of a library.
    const code = text.split("#[cfg(test)]")[0]!.replace(/"throw",\s*"next",|"next",\s*"return",|takes\("next"\)/g, "");
    for (const [, string = ""] of code.matchAll(/"((?:[^"\\]|\\.)*)"/g)) if (isLibrary(string)) found.push(`${file}: ${string}`);
    return found;
  }
  const visit = (node: ts.Node): void => {
    const isText = ts.isStringLiteralLike(node) || (ts.isPropertyAssignment(node) && ts.isIdentifier(node.name)) || ts.isRegularExpressionLiteral(node);
    const value = ts.isStringLiteralLike(node) ? node.text : ts.isRegularExpressionLiteral(node) ? node.text.slice(1).replace(/\W+$|^\W+/g, "") : ts.isPropertyAssignment(node) ? node.name.getText() : "";
    if (isText && isLibrary(value)) found.push(`${file}: ${value}`);
    ts.forEachChild(node, visit);
  };
  visit(ts.createSourceFile(file, text, ts.ScriptTarget.Latest, true));
  return found;
};

test("no library is named in the code of the checker", () => {
  const files = ["packages/analysis/src", "packages/builtins", "packages/core/src", "packages/eslint-plugin/src", "packages/eslint-utils/src", "packages/oxlint-plugin/src", "packages/pure-program/src", "crates"]
    .flatMap(filesIn)
    .filter((file) => /\.(js|ts|rs)$/.test(file) && !/node_modules|\/(dist|target|test|tests|pkg)\//.test(file) && !CONFIGS.includes(file));
  expect(files.length).toBeGreaterThan(20);
  expect(files.flatMap(mentionsIn)).toEqual([]);
});

test.each(LIBRARIES)("without settings, %s is checked like any other library", async (name) => {
  const files = {
    "index.js": `console.log("loaded"); export const ref = () => Math.random(); export const memo = ref, useState = ref, computed = ref, defineComponent = ref, createElement = ref, object = ref;`,
    "index.d.ts": `declare const f: (value?: unknown) => number; export { f as ref, f as memo, f as useState, f as computed, f as defineComponent, f as createElement, f as object };`,
  };
  const names = ["ref", "memo", "useState", "computed", "defineComponent", "createElement", "object"];
  const { lint, root } = createRepo({
    "package.json": { name: "app" },
    "src/main.ts": [`import { ${names.join(", ")} } from "${name}";`, ...names.map((name) => `${name}();`)].join("\n"),
    ...library(name, "1.0.0", files),
  });
  const lines = (problems: string[]): string[] => problems.map((problem) => problem.split(":")[0]!);
  const all = ["1", ...names.map((_, index) => String(index + 2))];
  expect(await lint("src/main.ts")).toEqual([expect.stringContaining(`No effects are known for \`${name}\` 1.0.0.`)]);
  expect(lines(await lint("src/main.ts", { effects: { packages: describedIn(root, [name]) } }))).toEqual(all);
}, 60_000);
