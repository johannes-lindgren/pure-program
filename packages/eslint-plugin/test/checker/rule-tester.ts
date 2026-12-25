/** Stands in for the rule tester of typescript-eslint. See `eslint.ts`. */
import { join } from "node:path";
import { expect } from "vitest";
import plugin from "../../src/index.js";
import { check } from "./eslint.js";

type Languages = { parserOptions: { tsconfigRootDir: string; project: string; ecmaFeatures?: { jsx?: boolean } } };
interface Case {
  name?: string;
  code: string;
  filename?: string;
  options?: unknown[];
  settings?: Record<string, unknown>;
  languageOptions?: Languages;
  errors?: number | { messageId?: string; data?: Record<string, string>; line?: number }[];
}

const escape = (text: string): string => text.replace(/[\\^$.|?*+()[\]{}]/g, "\\$&");

/** What the message with an id looks like, of which the test may leave out some data. */
const patternFor = (template: string, data: Record<string, string> = {}): RegExp =>
  new RegExp(`^${template.split(/\{\{(\w+)\}\}/).map((part, index) => (index % 2 === 0 ? escape(part) : data[part] === undefined ? "[^]*" : escape(data[part]))).join("")}$`);

export class RuleTester {
  static afterAll: unknown;
  static describe: (name: string, run: () => void) => void;
  static it: (name: string, run: () => void) => void;
  constructor(private readonly config: { languageOptions: Languages; settings?: Record<string, unknown>; defaultFilenames?: { ts: string; tsx: string } }) {}

  run(name: string, rule: unknown, { valid, invalid }: { valid: (Case | string)[]; invalid: Case[] }): void {
    const [id] = Object.entries(plugin.rules).find(([, other]) => other === rule)!;
    const { messages } = (rule as { meta: { messages: Record<string, string> } }).meta;
    const checkCase = (item: Case): { message: string; line: number }[] => {
      const languageOptions = item.languageOptions ?? this.config.languageOptions;
      const { tsconfigRootDir } = languageOptions.parserOptions;
      const fileName = item.filename ?? this.config.defaultFilenames?.ts ?? "file.ts";
      return check(item.code, join(tsconfigRootDir, fileName), { languageOptions, rules: { [id]: ["error", ...(item.options ?? [])] }, settings: { ...this.config.settings, ...item.settings } }, "/");
    };
    RuleTester.describe(name, () => {
      for (const each of valid) {
        const item = typeof each === "string" ? { code: each } : each;
        RuleTester.it(item.name ?? item.code, () => expect(checkCase(item).map(({ message }) => message)).toEqual([]));
      }
      for (const item of invalid) {
        RuleTester.it(item.name ?? item.code, () => {
          const found = checkCase(item);
          const { errors = [] } = item;
          expect(found.map(({ message }) => message)).toHaveLength(typeof errors === "number" ? errors : errors.length);
          if (typeof errors === "number") return;
          for (const [index, { messageId, data, line }] of errors.entries()) {
            if (messageId) expect(found[index]!.message).toMatch(patternFor(messages[messageId]!, data));
            if (line !== undefined) expect(found[index]!.line).toBe(line);
          }
        });
      }
    });
  }
}
