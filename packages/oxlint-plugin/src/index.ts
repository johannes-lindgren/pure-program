/**
 * Runs `pure-program check` in Oxlint. Oxlint gives plugins no types, so the checker of the command finds the
 * errors, with a TypeScript of its own. There is only one rule, because `pure-program.config.ts` says what to
 * check, and the command and Oxlint must not disagree about that.
 */
import { existsSync, readFileSync } from "node:fs";
import { dirname, extname } from "node:path";
import type { LinterProblem } from "@pure-program/checker";
import type { Context, Plugin, Rule } from "@oxlint/plugins";
import { blockIn, type Block } from "./blocks.js";
import { checkProject, nearestProject, slashed, type Checked } from "./problems.js";

interface Project {
  checked?: Checked;
  /** Why it could not be checked. */
  failure?: string;
}

/** What to report, with places in the text that Oxlint gives. */
type Report = Pick<LinterProblem, "message" | "start" | "end">;

/**
 * An editor asks about a file again and again, with a text that may not be saved, so only that file is checked.
 * The command asks once about each file, most of them are in the same project, and checking all at once is faster.
 */
const isInEditor = process.argv.includes("--lsp");

/** Those that were checked as a whole. */
const projects = new Map<string, Project>();
/** What was reported, if that is about more than one file. */
const told = new Set<string>();

const outcomeOf = (check: () => Checked): Project => {
  try {
    return { checked: check() };
  } catch (error) {
    return { failure: (error as Error).message };
  }
};

const wholeProject = (folder: string, tsconfig: string): Project => {
  const project = projects.get(tsconfig) ?? outcomeOf(() => checkProject({ folder, tsconfig }));
  projects.set(tsconfig, project);
  return project;
};

const atStart = (message: string): Report => ({ message, start: 0, end: 0 });

/** Something that is about more than one file. The command says it once, and an editor in each file. */
const once = (tsconfig: string, message: string): Report[] => {
  const key = JSON.stringify([tsconfig, message]);
  if (told.has(key) && !isInEditor) return [];
  told.add(key);
  return [atStart(message)];
};

/** Oxlint shows the name of its own rule, which is the same for all errors. */
const textOf = ({ message, rule }: LinterProblem): string => `${message} [${rule}]`;

/** Moves the places from the file to the script in it. */
const inBlock = ({ text, start, isFirst, isInScript }: Block, length: number, problems: readonly LinterProblem[]): Report[] =>
  problems.flatMap((problem) => {
    const isInside = problem.start >= start && problem.start < start + length;
    if (isInside) return [{ message: textOf(problem), start: problem.start - start, end: Math.min(problem.end - start, length) }];
    if (!isFirst || isInScript(problem.start)) return [];
    // Oxlint can only show places in scripts.
    const lines = text.slice(0, problem.start).split("\n");
    return [atStart(`Line ${lines.length}, column ${lines.at(-1)!.length + 1}: ${textOf(problem)}`)];
  });

const unread = (extension: string): string =>
  `The \`tsconfig.json\` does not include this file, so nothing checks it. For \`${extension}\` files, it needs a content mapper, and \`runExternalCode: true\` in \`pure-program.config.ts\`. [types]`;

const find = ({ physicalFilename, sourceCode, cwd }: Context): Report[] => {
  // A file with only types has no code, and the command leaves it out too.
  if (/\.d\.(?:[^.]+\.)?[cm]?ts$/.test(physicalFilename)) return [];
  const tsconfig = nearestProject(dirname(physicalFilename));
  if (tsconfig === undefined) return [];

  const name = slashed(physicalFilename);
  const isWhole = /\.[cm]?[jt]sx?$/.test(name);
  // A new file in an editor. Only its script is known, and not the rest.
  if (!isWhole && !existsSync(physicalFilename)) return [];
  const file = isWhole ? sourceCode.text : readFileSync(physicalFilename, "utf8").replace(/^\uFEFF/, "");
  const block = isWhole ? undefined : blockIn(file, sourceCode.text);
  const text = block?.text ?? file;

  const { checked, failure } = isInEditor ? outcomeOf(() => checkProject({ folder: cwd, tsconfig }, { name, text })) : wholeProject(cwd, tsconfig);
  if (!checked) return once(tsconfig, `This could not be checked. ${failure}`);
  const problems = checked.files.get(name);
  if (!problems) {
    // The project chooses its files. But if it has none like this, something is missing.
    const extension = extname(name);
    const isRead = isWhole || [...checked.files.keys()].some((other) => other.endsWith(extension));
    return isRead ? [] : once(tsconfig, unread(extension));
  }
  return [
    ...(block?.isFirst === false ? [] : checked.ofProject.flatMap((problem) => once(tsconfig, textOf(problem)))),
    ...(block ? inBlock(block, sourceCode.text.length, problems) : problems.map((problem) => ({ ...problem, message: textOf(problem) }))),
  ];
};

const check: Rule = {
  meta: {
    type: "problem",
    docs: { description: "Report what `pure-program check` finds, apart from type errors" },
    messages: { found: "{{message}}" },
    schema: [],
  },
  create: (context) => ({
    Program: () => {
      const { sourceCode } = context;
      for (const { message, start, end } of find(context)) {
        context.report({ loc: { start: sourceCode.getLocFromIndex(start), end: sourceCode.getLocFromIndex(end) }, messageId: "found", data: { message } });
      }
    },
  }),
};

const plugin: Plugin = {
  meta: { name: "pure-program" },
  rules: { check },
};

export default plugin;
