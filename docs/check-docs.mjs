// Checks what VitePress does not: links to headings, the list of rules, and the structure of pages. Run it after a build.
import { readFileSync, globSync } from "node:fs";
import { join, posix } from "node:path";
import { DESCRIPTIONS } from "@pure-program/checker";

const BASE = "/pure-program/";
const DIST = join(import.meta.dirname, ".vitepress/dist");
const pages = new Map(globSync("**/*.html", { cwd: DIST }).map((file) => [posix.join("/", file.replaceAll("\\", "/")), readFileSync(join(DIST, file), "utf8")]));

const pageOf = (path) => pages.get(path.endsWith("/") ? `${path}index.html` : `${path}.html`);
const problems = [];

for (const [name, html] of pages) {
  for (const [, link] of html.matchAll(/href="([^"]*#[^"]+)"/g)) {
    if (/^[a-z]+:/.test(link)) continue;
    const [path, id] = link.split("#");
    const target = path === "" ? html : pageOf(path.startsWith(BASE) ? path.slice(BASE.length - 1) : posix.join(posix.dirname(name), path));
    if (!target?.includes(`id="${decodeURIComponent(id)}"`)) problems.push(`${name}: nothing has the address ${link}`);
  }
}

const errors = readFileSync(join(import.meta.dirname, "correctness/index.md"), "utf8");
for (const name of Object.keys(DESCRIPTIONS)) {
  if (!errors.includes(`\`${name}\``)) problems.push(`correctness/index.md: \`${name}\` is missing`);
}

// Each heading introduces its section with a sentence, before any subheading, list, table, or code
const sources = [...globSync("**/*.md", { cwd: import.meta.dirname, exclude: ["node_modules/**", ".vitepress/**"] }), "../README.md", "../CONTRIBUTING.md"];
for (const source of sources) {
  const file = readFileSync(join(import.meta.dirname, source), "utf8");
  const text = file.replace(/^---\r?\n.*?\r?\n---\r?\n/s, "");
  // Comments in a shell script look like headings
  const blocks = text.replace(/^(\s*)(`{3,}).*?^\1\2$/gms, "$1$2").split(/\r?\n(?:\s*\r?\n)+/);
  // The layout of the start page has the title
  let level = /^layout: home$/m.test(file) ? 1 : 0;
  for (const [index, block] of blocks.entries()) {
    const heading = /^(#+) .+$/m.exec(block);
    if (heading === null) continue;
    const next = blocks[index + 1]?.trim() ?? "";
    if (next === "" || /^(#+ |[-*] |\d+\. |\||```|:::)/.test(next)) problems.push(`${source}: no text after the heading "${heading[0]}"`);
    if (heading[1].length > level + 1) problems.push(`${source}: the heading "${heading[0]}" skips a level`);
    if (heading[1].length === 1 && level > 0) problems.push(`${source}: "${heading[0]}" is a second title`);
    level = heading[1].length;
  }
}

// The README starts with the text of the start page
const start = readFileSync(join(import.meta.dirname, "index.md"), "utf8").replaceAll("\r\n", "\n");
const readme = readFileSync(join(import.meta.dirname, "../README.md"), "utf8").replaceAll("\r\n", "\n");
const withoutLinks = (text) => text.replace(/\]\([^)]*\)/g, "]");
const shared = {
  slogan: /^  text: (.+)$/m.exec(start)?.[1].replace("<br>", " "),
  description: /^  tagline: (.+)$/m.exec(start)?.[1],
  list: /<SpeedChart>\n\n(.+?)\n\n<\/SpeedChart>/s.exec(start)?.[1],
};
for (const [name, text] of Object.entries(shared)) {
  if (text === undefined || !withoutLinks(readme).includes(withoutLinks(text))) problems.push(`README.md: the ${name} differs from the one in docs/index.md`);
}

for (const problem of problems) console.error(problem);
if (problems.length > 0) process.exit(1);
console.log(`${pages.size} pages, and all links to headings work`);
