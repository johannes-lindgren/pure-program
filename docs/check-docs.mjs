// VitePress finds links to pages that do not exist, but not links to headings that do not. Run it after a build.
import { readFileSync, globSync } from "node:fs";
import { dirname, join } from "node:path";
import { DESCRIPTIONS } from "@pure-program/checker";

const BASE = "/pure-program/";
const DIST = join(import.meta.dirname, ".vitepress/dist");
const pages = new Map(globSync("**/*.html", { cwd: DIST }).map((file) => [join("/", file).replaceAll("\\", "/"), readFileSync(join(DIST, file), "utf8")]));

const pageOf = (path) => pages.get(path.endsWith("/") ? `${path}index.html` : `${path}.html`);
const problems = [];

for (const [name, html] of pages) {
  for (const [, link] of html.matchAll(/href="([^"]*#[^"]+)"/g)) {
    if (/^[a-z]+:/.test(link)) continue;
    const [path, id] = link.split("#");
    const target = path === "" ? html : pageOf(path.startsWith(BASE) ? path.slice(BASE.length - 1) : join(dirname(name), path));
    if (!target?.includes(`id="${decodeURIComponent(id)}"`)) problems.push(`${name}: nothing has the address ${link}`);
  }
}

const errors = readFileSync(join(import.meta.dirname, "correctness/index.md"), "utf8");
for (const name of Object.keys(DESCRIPTIONS)) {
  if (!errors.includes(`\`${name}\``)) problems.push(`correctness/index.md: \`${name}\` is missing`);
}

for (const problem of problems) console.error(problem);
if (problems.length > 0) process.exit(1);
console.log(`${pages.size} pages, and all links to headings work`);
