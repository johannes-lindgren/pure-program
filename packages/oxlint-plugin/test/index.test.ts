import { spawnSync } from "node:child_process";
import { createRequire } from "node:module";
import { dirname, join } from "node:path";
import { expect, test } from "vitest";

const oxlint = join(dirname(createRequire(import.meta.url).resolve("oxlint/package.json")), "bin/oxlint");

// Tests the built plugin, because Oxlint loads it itself.
test("runs in Oxlint and reports only the function that must be pure", () => {
  const { stdout } = spawnSync(
    process.execPath,
    [oxlint, "-c", ".oxlintrc.json", "--format", "json", "fixture.ts"],
    { cwd: import.meta.dirname, encoding: "utf8" },
  );
  const { diagnostics } = JSON.parse(stdout);
  expect(diagnostics).toHaveLength(1);
  expect(diagnostics[0]).toMatchObject({
    code: "pure-program(require-pure)",
    labels: [{ span: { line: 2 } }],
  });
});
