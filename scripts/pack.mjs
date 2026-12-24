// Gives all packages the next beta version, and packs them: node scripts/pack.mjs <folder>
// It changes every package.json, so only run it in a copy that is thrown away, as in the release workflow.
import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync, renameSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { nextBeta } from "./next-version.mjs";
import { publishedPackages, publishedVersions, readJson, ROOT } from "./packages.mjs";

const [folder] = process.argv.slice(2);
if (folder === undefined) throw new Error("Say where to put the packages: node scripts/pack.mjs <folder>");
const target = resolve(folder);
mkdirSync(target, { recursive: true });

const packages = publishedPackages();
const published = await Promise.all(packages.map(({ manifest }) => publishedVersions(manifest.name)));
const version = nextBeta(readJson(join(ROOT, "package.json")).version, published.flat());

// All of them first: packing replaces `workspace:*` with the version of the other package.
for (const { folder, manifest } of packages) {
  writeFileSync(join(folder, "package.json"), `${JSON.stringify({ ...manifest, version }, null, 2)}\n`);
}
// What npm shows on the page of the main package.
const main = packages.find(({ manifest }) => manifest.name === "pure-program");
copyFileSync(join(ROOT, "README.md"), join(main.folder, "README.md"));

for (const [index, { folder, manifest }] of packages.entries()) {
  const output = execFileSync("pnpm", ["pack", "--json", "--pack-destination", target], { cwd: folder, encoding: "utf8" });
  const file = `${String(index).padStart(2, "0")}-${manifest.name.replace("@", "").replace("/", "-")}.tgz`;
  renameSync(JSON.parse(output).filename, join(target, file));
  console.log(`${manifest.name}@${version}`);
}
