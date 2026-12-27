/** Whether each rule works in templates of Vue. The code to check is in `template-tests`. */
import assert from "node:assert/strict";
import { describe, test } from "node:test";
import purity from "@pure-program/eslint-plugin";
import { byCommand, byESLint, checkTemplates } from "../template-tests/check.js";
import { effectCases, missing } from "../template-tests/effect-cases.js";
import { typeCases } from "../template-tests/type-cases.js";

const listOf = (byRule) => Object.entries(byRule).flatMap(([rule, cases]) => cases.map((one) => ({ rule, ...one })));

/** Rules that are about something that cannot be in a template, or that Vue does not allow there. */
const NOT_IN_TEMPLATES = {
  "typescript-options": "is about the `tsconfig.json`",
  "no-implied-eval": "`setTimeout` and `Function` are type errors in a template",
  "switch-exhaustiveness-check": "a template has no statements, and the function of an event is short",
  "prefer-promise-reject-errors": "`Promise` is a type error in a template",
};

/** With the official TypeScript, these need a changed copy of the file, which a content mapper does not allow. */
const NEEDS_COPY = ["no-unsafe-type-guard", "no-unsafe-narrowing"];

const cases = [...listOf(typeCases), ...listOf(effectCases)];

const nameOf = ({ template }) => template.replaceAll(/\s+/g, " ");

/** One run for all cases, and a test for each. */
const testAll = (name, all, check, only = () => true) =>
  describe(name, async () => {
    const { others, cases: results } = await checkTemplates(all, check);
    test("finds nothing in the code around it", () => assert.deepEqual(others, []));
    for (const [index, { expected, found, messages, text }] of results.entries()) {
      test(`${all[index].rule}: ${nameOf(all[index])}`, () => {
        assert.deepEqual(found.filter(only), expected.filter(only), text);
        // What the content mapper makes is not what somebody wrote. TypeScript itself names it sometimes.
        assert.deepEqual(messages.filter((message) => message.includes("__VLS") && !/\(TS\d+\)/.test(message)), []);
      });
    }
  });

testAll("in templates", cases, byCommand());

testAll("in templates, with the official TypeScript", cases.filter(({ rule }) => !NEEDS_COPY.includes(rule)), byCommand("--tsc"));

// ESLint does not show type errors, and its rules about effects do not read what the content mapper makes.
// It also does not know that comments in HTML can hide type errors in there, which it does not show anyway.
const isInESLint = (problem) => purity.rules[problem.split(": ")[1]] !== undefined && !problem.includes("no-ts-comment: <!--");
testAll("in templates, in ESLint", listOf(typeCases), byESLint, isInESLint);

test("knows which mistakes nothing finds", async () => {
  const { cases: results } = await checkTemplates(listOf(missing));
  for (const { found, text } of results) assert.deepEqual(found, [], `This is found now, so it belongs to the other cases:\n${text}`);
});

test("has code for each rule about correctness", () => {
  const rules = Object.keys(purity.configs.correctness.rules).map((rule) => rule.replace("pure-program/", ""));
  const tested = new Set([...cases, ...listOf(missing)].map(({ rule }) => rule));
  assert.deepEqual(rules.filter((rule) => !tested.has(rule) && !(rule in NOT_IN_TEMPLATES)), []);
  assert.deepEqual(Object.keys(NOT_IN_TEMPLATES).filter((rule) => tested.has(rule) || !rules.includes(rule)), []);
});
