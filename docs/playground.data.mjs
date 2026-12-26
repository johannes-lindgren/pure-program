// The files of the libraries that code in the playground can import, and the page of each rule.
import { existsSync, readdirSync, readFileSync, realpathSync } from "node:fs";
import { join, posix } from "node:path";
import { LIBRARIES } from "./.vitepress/playground/examples.js";

/** What the checker reads. */
const IS_USED = /^package\.json$|(?<!\.min)\.(js|json|mjs|d\.ts|d\.mts)$/;

/** Adds the files of a package, and of those that it depends on. */
const add = (files, name, modules) => {
  if (Object.keys(files).some((path) => path.startsWith(`${name}/`))) return;
  const folder = realpathSync(join(modules, name));
  for (const entry of readdirSync(folder, { recursive: true, withFileTypes: true })) {
    const path = join(entry.parentPath, entry.name).slice(folder.length + 1).replaceAll("\\", "/");
    if (entry.isFile() && IS_USED.test(entry.name) && !/(^|\/)(node_modules|tests?)\//.test(path)) files[`${name}/${path}`] = readFileSync(join(folder, path), "utf8");
  }
  // pnpm installs dependencies next to the package.
  const around = folder.slice(0, -name.length - 1);
  for (const dependency of Object.keys(JSON.parse(files[`${name}/package.json`]).dependencies ?? {})) {
    const own = join(folder, "node_modules");
    add(files, dependency, existsSync(join(own, dependency)) ? own : around);
  }
};

export default {
  watch: ["./correctness/index.md"],
  load: () => {
    const files = {};
    for (const name of LIBRARIES) add(files, name, join(import.meta.dirname, "node_modules"));
    const rows = readFileSync(join(import.meta.dirname, "correctness/index.md"), "utf8").matchAll(/^\| \[`([a-z-]+)`\]\((\S+?)\.md(#\S+)?\)/gm);
    const pages = Object.fromEntries([...rows].map(([, rule, page, heading = ""]) => [rule, posix.join("/correctness", page) + heading]));
    return { files, pages };
  },
};
