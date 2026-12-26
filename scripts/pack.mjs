// Gives all packages the next beta version, and packs them: node scripts/pack.mjs <folder> [--all-systems]
// Without the option, the checker for other systems is left out if it was not built here.
// It changes every package.json, so only run it in a copy that is thrown away, as in the release workflow.
import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync, renameSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { nextBeta } from "./next-version.mjs";
import { isWithoutProgram, peersOf, publishedPackages, publishedVersions, readJson, ROOT, systemOf } from "./packages.mjs";

const [folder, option] = process.argv.slice(2);
if (folder === undefined) throw new Error("Say where to put the packages: node scripts/pack.mjs <folder>");
const target = resolve(folder);
mkdirSync(target, { recursive: true });

const packages = publishedPackages();
const missing = packages.filter(isWithoutProgram).map(({ manifest }) => manifest.name);
if (option === "--all-systems" && missing.length > 0) throw new Error(`There is no program in ${missing.join(", ")}`);
const published = await Promise.all(packages.map(({ manifest }) => publishedVersions(manifest.name)));
const version = nextBeta(readJson(join(ROOT, "package.json")).version, published.flat());

// All of them first: packing replaces `workspace:*` with the version of the other package.
for (const { folder, manifest } of packages) {
  writeFileSync(join(folder, "package.json"), `${JSON.stringify({ ...manifest, ...systemOf(manifest), ...peersOf(manifest, version), version }, null, 2)}\n`);
}
// What npm shows on the page of the main package.
const main = packages.find(({ manifest }) => manifest.name === "pure-program");
copyFileSync(join(ROOT, "README.md"), join(main.folder, "README.md"));

for (const [index, { folder, manifest }] of packages.entries()) {
  if (missing.includes(manifest.name)) {
    console.log(`${manifest.name} is left out: it was not built here`);
    continue;
  }
  const output = execFileSync("pnpm", ["pack", "--json", "--pack-destination", target], { cwd: folder, encoding: "utf8" });
  const file = `${String(index).padStart(2, "0")}-${manifest.name.replace("@", "").replace("/", "-")}.tgz`;
  renameSync(JSON.parse(output).filename, join(target, file));
  console.log(`${manifest.name}@${version}`);
}
