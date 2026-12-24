/** Checks functions that have to be pure, in a project of these files. */
import { join } from "node:path";
import parser from "@typescript-eslint/parser";
import { Linter } from "eslint";
import plugin from "../src/index.js";

const setup = `
import type { Pure } from "@pure-program/types";
declare function need<T>(f: Pure<() => T>): void;
`;

/** Why a function is not pure. */
export const reasonsFor = (code: string, settings: object = {}): string[] => {
  const messages = new Linter({ cwd: import.meta.dirname }).verify(
    // A reference to a library only counts at the start.
    code.startsWith("///") ? code.replace("\n", setup) : setup + code,
    {
      files: ["**/*.ts"],
      languageOptions: { parser, parserOptions: { project: "./tsconfig.json", tsconfigRootDir: import.meta.dirname } },
      plugins: { "pure-program": plugin },
      rules: { "pure-program/require-pure": "error" },
      settings: { "pure-program": settings },
    } as unknown as Linter.Config,
    join(import.meta.dirname, "file.ts"),
  );
  for (const { ruleId, message } of messages) if (!ruleId) throw new Error(message);
  return messages.map(({ message }) => message);
};
