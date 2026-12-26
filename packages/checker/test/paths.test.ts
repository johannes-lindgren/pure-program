import { mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterAll, expect, test } from "vitest";
import { runChecker } from "../src/index.js";

const folder = realpathSync.native(mkdtempSync(join(tmpdir(), "paths-")));
afterAll(() => rmSync(folder, { recursive: true }));

test("takes paths with `\\`, as Windows writes them", () => {
  writeFileSync(join(folder, "tsconfig.json"), JSON.stringify({ compilerOptions: { strict: true, types: [] }, include: ["*"] }));
  writeFileSync(join(folder, "main.ts"), "");
  const windows = (path: string): string => path.replaceAll("/", "\\");
  const file = windows(join(folder, "main.ts"));
  const config = { settings: {}, check: [{ files: "main.ts", rules: { correctness: true } }], folder: windows(folder) };
  const { output } = runChecker([], { folder: windows(folder), config, isForLinter: true, texts: { [file]: "export const a = JSON.parse(\"\") as string;" }, files: [file] }, "pipe");
  const { problems } = JSON.parse(output) as { problems: { rule: string }[] };
  expect(problems.map(({ rule }) => rule)).toContain("no-assertion");
});
