import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { test } from "node:test";

const folder = new URL("../.github/", import.meta.url);

// A tag can be moved to other code, a digest cannot. The comment is for people, and Dependabot keeps it up to date.
// zizmor checks this too, but only in CI.
test("every action has a digest, with its version in a comment", () => {
  const files = readdirSync(folder, { recursive: true }).filter((file) => /^(workflows|actions)[\\/].*\.yml$/.test(file));
  const uses = files.flatMap((file) =>
    readFileSync(new URL(file.replaceAll("\\", "/"), folder), "utf8")
      .split("\n")
      .filter((line) => /^\s*(- )?uses:/.test(line))
      .map((line) => `${file}: ${line.trim().replace(/^- /, "")}`),
  );
  assert.notEqual(uses.length, 0);
  const isOurs = (line) => /uses: \$?\.?\/\.github\//.test(line);
  const hasDigest = (line) => /@[0-9a-f]{40} # v\d+\.\d+\.\d+$/.test(line);
  assert.deepEqual(uses.filter((line) => !isOurs(line) && !hasDigest(line)), []);
});
