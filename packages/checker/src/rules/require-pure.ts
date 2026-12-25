import { distance, labelOf, tagNamesIn, TAGS, type Requirement, type Tag } from "@pure-program/analysis";
import ts from "@pure-program/typescript";
import { on, visitor, type Rule } from "../rule.js";

/** Functions with `@pure`, `@effects`, `@noThrow`, `@noMutation` or `@noEffect` must be what that says. */
export const requirePure: Rule = {
  name: "require-pure",
  create: ({ file, purity, comments, report }) => {
    const checkValue = (node: ts.Expression): void => {
      if (isPropertyName(node) || isCallee(node)) return;
      for (const required of purity.tagsLostAt(node)) report(node, `This function needs a \`@${labelOf(required)}\` function, but nothing checks what it gets here. Call it directly, or add the tag to the type that is expected.`);
    };

    const checkTag = (node: ts.Node, required: Requirement): void => {
      const problem = purity.tagProblem(node, required);
      if (problem) report(node, `This function must be \`@${labelOf(required)}\`, but ${problem.isCertain ? "" : "that cannot be determined: "}it ${problem.reason}.`, problem.reason);
    };

    const checkPromise = (node: ts.Expression): void => {
      const problem = purity.promiseProblem(node);
      if (problem) report(node, `This must be a promise that is never rejected, but ${problem.isCertain ? "" : "that cannot be determined: "}it ${problem.reason}.`, problem.reason);
    };

    const checkCall = (node: ts.CallExpression | ts.NewExpression | ts.TaggedTemplateExpression): void => {
      for (const { argument, isClear, isPromise, ...required } of purity.tagsRequiredBy(node)) {
        if (isPromise) checkPromise(argument);
        else if (isClear) checkTag(argument, required);
        else report(argument, `This must be a \`@${labelOf(required)}\` function, but that cannot be determined for a list of arguments.`);
      }
    };

    const checkComments = (): void => {
      if (!file.text.includes("@")) return;
      const written = comments().flatMap((comment) => tagNamesIn(contentOf(comment.text)).map((name) => ({ comment, name })));
      if (written.length === 0) return;
      const tags = purity.tags(file);
      for (const { checked, comment, mistake, before: _, ...required } of tags) {
        const place = written.find(({ comment: { start } }) => start === comment)?.comment;
        if (mistake !== undefined && place) report(place, mistake);
        else if (checked) checkTag(checked, required);
      }
      for (const { comment, name } of written) {
        const tag = similarTag(name);
        if (tag === undefined) continue;
        if (tag !== name) report(comment, `There is no tag \`@${name}\`. Did you mean \`@${tag}\`?`);
        else if (!tags.some((other) => other.comment === comment.start && other.tag === tag)) {
          report(comment, `\`@${tag}\` does nothing here. Put it in a \`/** */\` comment right before a function that has code, or before a parameter that takes a function. \`@pure\` and \`@noThrow\` can also go before one that takes a promise.`);
        }
      }
    };

    const { ArrowFunction, CallExpression, ElementAccessExpression, FunctionExpression, Identifier, NewExpression, PropertyAccessExpression, TaggedTemplateExpression } = ts.SyntaxKind;
    return {
      file: checkComments,
      ...visitor(
        on([ArrowFunction, CallExpression, ElementAccessExpression, FunctionExpression, Identifier, PropertyAccessExpression], checkValue),
        on([CallExpression, NewExpression, TaggedTemplateExpression], checkCall),
      ),
    };
  },
};

const contentOf = (comment: string): string => (comment.startsWith("//") ? comment.slice(2) : comment.slice(2, -2));

const isPropertyName = (node: ts.Node): boolean => ts.isPropertyAssignment(node.parent) && node.parent.name === node;

const isCallee = (node: ts.Node): boolean => (ts.isCallExpression(node.parent) || ts.isNewExpression(node.parent)) && node.parent.expression === node;

/** Tags of other tools that look like ours. */
const OTHERS = new Set(["pre"]);

/** The tag that was meant. Undefined if this is about something else, such as `@param`. */
const similarTag = (name: string): Tag | undefined => {
  if (OTHERS.has(name)) return undefined;
  const simple = name.toLowerCase().replace(/[-_]/g, "");
  const distanceTo = (tag: Tag): number => distance(simple, tag.toLowerCase());
  const [closest] = TAGS.toSorted((a, b) => distanceTo(a) - distanceTo(b));
  return TAGS.find((tag) => tag === name) ?? (distanceTo(closest!) <= Math.floor(closest!.length / 3) ? closest : undefined);
};
