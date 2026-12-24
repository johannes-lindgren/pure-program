// Sets up npm once, so that release.yml may publish without a token: node scripts/set-up-npm.mjs
//
// npm can only trust a workflow for a package that exists. So this publishes an empty 0.0.0 of each package that
// is missing, and then says that release.yml in this repository may publish it. It can run again after an error.
// The trust ends by itself unless something is published within two days.
import { spawnSync } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { publishedPackages, publishedVersions } from "./packages.mjs";

const REPOSITORY = "johannes-lindgren/pure-program";
const WORKFLOW = "release.yml";
const isDryRun = process.argv.includes("--dry-run");

/** Runs npm 11, whatever is installed, because older ones do not know `npm trust`. It asks for the second factor itself. */
const npm = (args, { cwd = tmpdir(), isQuiet = false } = {}) => {
  // One string with a shell: on Windows npx is a script, which can't be started otherwise. No argument has a space.
  const { status } = spawnSync(`npx --yes npm@11 ${args.join(" ")}`, { cwd, shell: true, stdio: isQuiet ? "ignore" : "inherit" });
  return status === 0;
};
const mustRun = (args, options) => {
  if (!npm(args, options)) throw new Error(`npm ${args.join(" ")} failed. Fix it and run this again`);
};

if (!isDryRun && !npm(["whoami"])) mustRun(["login"]);

for (const { manifest } of publishedPackages()) {
  const { name } = manifest;
  if ((await publishedVersions(name)).length > 0) {
    console.log(`${name} exists`);
    continue;
  }
  const folder = mkdtempSync(join(tmpdir(), "set-up-npm-"));
  try {
    const repository = { type: "git", url: `git+https://github.com/${REPOSITORY}.git` };
    writeFileSync(join(folder, "package.json"), JSON.stringify({ name, version: "0.0.0", description: manifest.description, repository }));
    writeFileSync(join(folder, "README.md"), `# ${name}\n\nThis version is empty. Install \`${name}@next\` instead.\n`);
    mustRun(["publish", "--access", "public", ...(isDryRun ? ["--dry-run"] : [])], { cwd: folder });
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
}

for (const { manifest } of publishedPackages()) {
  const { name } = manifest;
  const args = ["trust", "github", name, "--repo", REPOSITORY, "--file", WORKFLOW, "--allow-publish", "--yes"];
  if (isDryRun) {
    console.log(`npm ${args.join(" ")}`);
    continue;
  }
  mustRun(args);
  // npm limits how fast this may go.
  await new Promise((done) => setTimeout(done, 2000));
}
