/** Code that TypeScript accepts, but that is probably a mistake. The checker of `pure-program check` finds it, with a TypeScript of its own. */
import { existsSync } from "node:fs";
import { dirname, join } from "node:path";
import { CORRECTNESS_ERRORS, correctnessOf, DESCRIPTIONS, mayRunExternalCode, OFF_BY_DEFAULT, TYPESCRIPT_OPTIONS, type CorrectnessError, type LinterProblem } from "@pure-program/checker";
import type { TSESLint } from "@typescript-eslint/utils";

/** These read the code of libraries, which only the command does. */
const OF_COMMAND = ["no-wrong-declaration", "no-wrong-effects"] as const;

type RuleName = Exclude<CorrectnessError, (typeof OF_COMMAND)[number]> | typeof TYPESCRIPT_OPTIONS;
type MessageId = "found";
type Context = Readonly<TSESLint.RuleContext<MessageId, []>>;

const nearestProject = (folder: string): string | undefined => {
  const file = join(folder, "tsconfig.json");
  if (existsSync(file)) return file;
  const parent = dirname(folder);
  return parent === folder ? undefined : nearestProject(parent);
};

/** The project that the parser found, if it reads types. */
const projectOf = ({ sourceCode, physicalFilename }: Context): string | undefined => {
  const path = sourceCode.parserServices?.program?.getCompilerOptions()["configFilePath"];
  return typeof path === "string" ? path : nearestProject(dirname(physicalFilename));
};

interface Found {
  problems: readonly LinterProblem[];
  /** Why the file could not be checked. The first rule reports it. */
  failure?: string | undefined;
}

const NO_PROJECT = "This file is in no project of TypeScript, so its correctness cannot be checked. Add it to a `tsconfig.json`, or leave it out in the config of ESLint";

/** All rules for a file share this. */
const known = new WeakMap<object, Found>();

const find = (context: Context): Found => {
  const { physicalFilename, sourceCode } = context;
  // Without types, everything would be `any`. A file with only types has no code, and the command leaves it out too.
  if (/\.[cm]?jsx?$/.test(physicalFilename) || /\.d\.(?:[^.]+\.)?[cm]?ts$/.test(physicalFilename)) return { problems: [] };
  try {
    const project = projectOf(context);
    const problems = project === undefined ? undefined : correctnessOf(physicalFilename, sourceCode.text, project, mayRunExternalCode(context.settings, context.cwd));
    return problems === undefined ? { problems: [], failure: NO_PROJECT } : { problems };
  } catch (error) {
    return { problems: [], failure: `The correctness of this file could not be checked. ${(error as Error).message}` };
  }
};

const START = { line: 1, column: 0 };

const createRule = (name: RuleName): TSESLint.RuleModule<MessageId> => ({
  defaultOptions: [],
  meta: {
    type: "problem",
    docs: { description: DESCRIPTIONS[name]! },
    messages: { found: "{{message}}" },
    schema: [],
  },
  create: (context) => ({
    Program: () => {
      const { sourceCode } = context;
      const found = known.get(sourceCode) ?? find(context);
      known.set(sourceCode, found);
      if (found.failure !== undefined) {
        context.report({ loc: START, messageId: "found", data: { message: found.failure } });
        found.failure = undefined;
      }
      for (const { rule, message, start, end } of found.problems) {
        if (rule !== name) continue;
        const loc = name === TYPESCRIPT_OPTIONS ? START : { start: sourceCode.getLocFromIndex(start), end: sourceCode.getLocFromIndex(end) };
        context.report({ loc, messageId: "found", data: { message } });
      }
    },
  }),
});

const NAMES = [...Object.keys(CORRECTNESS_ERRORS).filter((name) => !OF_COMMAND.some((other) => other === name)), TYPESCRIPT_OPTIONS] as RuleName[];

export const correctnessRules = Object.fromEntries(NAMES.map((name) => [name, createRule(name)])) as Record<RuleName, TSESLint.RuleModule<MessageId>>;

/** Turns on all that are on by default. */
export const correctness = {
  rules: Object.fromEntries(NAMES.filter((name) => !OFF_BY_DEFAULT.has(name)).map((name) => [`pure-program/${name}`, "error"])) as Record<`pure-program/${RuleName}`, "error">,
};
