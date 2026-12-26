import { mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, relative } from "node:path";
import { afterAll, expect, test } from "vitest";
import { findLibrary, libraryOptions } from "../src/index.js";

const directory = realpathSync.native(mkdtempSync(join(tmpdir(), "resolve-")));
afterAll(() => rmSync(directory, { recursive: true }));

let count = 0;

/** The file that `import "library"` leads to, for a package with this `package.json` and these files. */
const fileOf = (content: object, files: readonly string[], { environment = "browser", specifier = "library" }: { environment?: "browser" | "node" | "cloudflare"; specifier?: string } = {}): string | undefined => {
  const folder = join(directory, String(count++));
  const root = join(folder, "node_modules/library");
  for (const [path, text] of [["package.json", JSON.stringify({ name: "library", version: "1.0.0", ...content })], ...files.map((path) => [path, ""])]) {
    mkdirSync(dirname(join(root, path!)), { recursive: true });
    writeFileSync(join(root, path!), text!);
  }
  const found = findLibrary(specifier, join(folder, "main.js"), libraryOptions({ productionOnly: true, environment: [environment] }))?.resolvedFileName;
  return found && relative(root, found).replaceAll("\\", "/");
};

test.each([
  ["main", { main: "main.js" }, "main.js", "main.js"],
  ["`module` before `main`", { main: "main.js", module: "module.js" }, "module.js", "main.js"],
  ["`browser` before `module`", { main: "main.js", module: "module.js", browser: "browser.js" }, "browser.js", "main.js"],
  ["`jsnext:main`", { main: "main.js", "jsnext:main": "module.js" }, "module.js", "main.js"],
  ["`browser` that replaces a file", { main: "main.js", browser: { "./main.js": "./browser.js" } }, "browser.js", "main.js"],
  ["`browser` that replaces a file without extension", { main: "main", browser: { "./main": "./browser" } }, "browser.js", "main.js"],
  ["`browser` that leaves the file out", { main: "main.js", browser: { "./main.js": false } }, "__empty__.js", "main.js"],
  ["the condition `browser`", { main: "main.js", exports: { browser: "./browser.js", default: "./main.js" } }, "browser.js", "main.js"],
  ["the condition `module`", { exports: { module: "./module.js", default: "./main.js" } }, "module.js", "main.js"],
  ["the condition `node`", { exports: { node: "./main.js", default: "./browser.js" } }, "browser.js", "main.js"],
  ["`exports` before `browser` and `module`", { browser: "browser.js", module: "module.js", exports: "./main.js" }, "main.js", "main.js"],
  ["`typesVersions`, which is for types", { main: "main.js", typesVersions: { ">=3.1": { "*": ["types/*"] } } }, "main.js", "main.js"],
])("follows %s", (_, content, browser, node) => {
  const files = ["main.js", "module.js", "browser.js"];
  expect(fileOf(content, files)).toBe(browser);
  expect(fileOf(content, files, { environment: "node" })).toBe(node);
});

test("takes the JavaScript of a package that also has TypeScript", () => {
  expect(fileOf({ main: "main.js" }, ["index.ts", "main.ts", "main.js"])).toBe("main.js");
});

test("reads the package.json of a folder in the package", () => {
  expect(fileOf({ main: "main.js" }, ["main.js", "folder/index.js"], { specifier: "library/folder" })).toBe("folder/index.js");
});
