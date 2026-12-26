/** Checks small components, all in one run, because each run has to read all types. */
import { execFile } from "node:child_process";
import { cp, mkdtemp, rm, writeFile } from "node:fs/promises";
import { join, relative } from "node:path";
import { fileURLToPath } from "node:url";
import purity from "@pure-program/eslint-plugin";
import typescriptParser from "@typescript-eslint/parser";
import { ESLint } from "eslint";
import vueParser from "vue-eslint-parser";

const APP = join(import.meta.dirname, "..");

/** The start of a mark, which can name a rule, or the end of one. */
const MARK = /«(?:([a-z-]+):(?=[^:]))?|»/g;

/** Where the marks are, in the text without them. */
const readMarks = (marked, rule) => {
  const [open, expected] = [[], []];
  let text = "";
  let end = 0;
  for (const mark of marked.matchAll(MARK)) {
    text += marked.slice(end, mark.index);
    end = mark.index + mark[0].length;
    if (mark[0] !== "»") {
      const problem = { rule: mark[1] ?? rule, start: text.length };
      open.push(problem);
      expected.push(problem);
      continue;
    }
    const problem = open.pop();
    if (!problem) throw new Error(`There is a » too many in ${marked}`);
    problem.end = text.length;
  }
  if (open.length > 0) throw new Error(`There is a » missing in ${marked}`);
  return { text: text + marked.slice(end), expected };
};

const positionIn = (text, line, column) => text.split("\n").slice(0, line - 1).reduce((sum, { length }) => sum + length + 1, 0) + column - 1;

/** For comparing: `no-non-null: user!`, in the order of the file. */
const listed = (text, problems) =>
  problems
    .toSorted((a, b) => a.start - b.start || a.end - b.end || a.rule.localeCompare(b.rule))
    .map(({ rule, start, end }) => `${text.slice(0, start).split("\n").length}: ${rule}: ${text.slice(start, end)}`);

const componentOf = ({ script = "", template }) => `<script setup lang="ts">\n${script.trim()}\n</script>\n\n<template>\n  ${template}\n</template>\n`;

/** What is found in each file. The `uri` is from the folder. */
const problemOf = (folder, path, problem) => ({ uri: relative(folder, path).replaceAll("\\", "/"), ...problem });

/** Runs the command. It ends with 1 if there are problems, and with 2 if it could not check. */
export const byCommand = (...args) => (folder) =>
  new Promise((resolve, reject) => {
    const command = join(APP, "node_modules/pure-program/bin/pure-program.js");
    execFile(process.execPath, [command, "check", "--runExternalCode", "--format", "sarif", ...args], { cwd: folder, maxBuffer: 2 ** 28 }, (error, output, errors) => {
      if (error && error.code !== 1) return reject(new Error(`${errors}${output}`));
      const { results } = JSON.parse(output).runs[0];
      resolve(
        results.map(({ ruleId, message, locations: [{ physicalLocation: { artifactLocation, region } }] }) =>
          problemOf(folder, fileURLToPath(artifactLocation.uri), {
            rule: ruleId,
            message: message.text,
            start: [region.startLine, region.startColumn],
            end: [region.endLine ?? region.startLine, region.endColumn],
          }),
        ),
      );
    });
  });

/** Runs the rules about correctness in ESLint. */
export const byESLint = async (folder) => {
  const config = {
    files: ["**/*.vue"],
    languageOptions: { parser: vueParser, parserOptions: { parser: typescriptParser } },
    plugins: { "pure-program": purity },
    settings: { "pure-program": { ...purity.configs.vue.settings["pure-program"], runExternalCode: true } },
    rules: purity.configs.correctness.rules,
  };
  const eslint = new ESLint({ cwd: folder, overrideConfigFile: true, overrideConfig: [config] });
  const results = await eslint.lintFiles("src/**/*.vue");
  return results.flatMap(({ filePath, messages }) =>
    messages.map(({ ruleId, message, line, column, endLine, endColumn }) =>
      problemOf(folder, filePath, { rule: ruleId?.replace("pure-program/", ""), message, start: [line, column], end: [endLine, endColumn] }),
    ),
  );
};

/**
 * Checks a component for each case, and gives what was expected and what was found.
 * A case has a `rule`, a `script` and a `template`, in which the mistakes are marked.
 */
export const checkTemplates = async (cases, check = byCommand()) => {
  // Inside of the app, so that it uses the packages and settings of the app.
  const folder = await mkdtemp(join(APP, ".templates-"));
  try {
    await cp(join(import.meta.dirname, "project"), folder, { recursive: true });
    const read = cases.map((one, index) => ({ ...readMarks(componentOf(one), one.rule), name: `src/Case${index}.vue` }));
    await Promise.all(read.map(({ name, text }) => writeFile(join(folder, name), text)));
    const byFile = Map.groupBy(await check(folder), ({ uri }) => uri);
    const known = new Set(read.map(({ name }) => name));
    return {
      others: [...byFile].flatMap(([uri, problems]) => (known.has(uri) ? [] : problems.map(({ message }) => `${uri}: ${message}`))),
      cases: read.map(({ name, text, expected }) => {
        const found = (byFile.get(name) ?? []).map(({ rule, start, end }) => ({ rule, start: positionIn(text, ...start), end: positionIn(text, ...end) }));
        const messages = (byFile.get(name) ?? []).map(({ message }) => message);
        return { text, expected: listed(text, expected), found: listed(text, found), messages };
      }),
    };
  } finally {
    await rm(folder, { recursive: true });
  }
};
