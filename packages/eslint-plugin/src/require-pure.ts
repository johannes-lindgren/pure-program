import { createPurityRule, labelOf, tagNamesIn, type Requirement } from "@pure-program/eslint-utils";
import { AST_NODE_TYPES, type TSESTree } from "@typescript-eslint/utils";
import { similarTag } from "./tags.js";

export const requirePure = createPurityRule({
  meta: {
    type: "problem",
    docs: { description: "Require functions with `@pure`, `@effects`, `@noThrow`, `@noMutation` or `@noEffect` to be what that says" },
    messages: {
      impure: "This function must be `@{{tag}}`, but it {{reason}}.",
      unknown: "This function must be `@{{tag}}`, but that cannot be determined: it {{reason}}.",
      rejected: "This must be a promise that is never rejected, but it {{reason}}.",
      maybeRejected: "This must be a promise that is never rejected, but that cannot be determined: it {{reason}}.",
      spread: "This must be a `@{{tag}}` function, but that cannot be determined for a list of arguments.",
      lost: "This function needs a `@{{tag}}` function, but nothing checks what it gets here. Call it directly, or add the tag to the type that is expected.",
      mistake: "{{mistake}}",
      misspelled: "There is no tag `@{{name}}`. Did you mean `@{{tag}}`?",
      misplaced: "`@{{tag}}` does nothing here. Put it in a `/** */` comment right before a function that has code, or before a parameter that takes a function. `@pure` and `@noThrow` can also go before one that takes a promise.",
    },
    schema: [],
  },
  create: (context, purity) => {
    const { sourceCode } = context;

    const checkValue = (node: TSESTree.Node): void => {
      if (isPropertyName(node) || isCallee(node)) return;
      for (const required of purity.tagsLostAt(node)) context.report({ node, messageId: "lost", data: { tag: labelOf(required) } });
    };

    const checkTag = (node: TSESTree.Node, required: Requirement): void => {
      const problem = purity.tagProblem(node, required);
      if (problem) context.report({ node, messageId: problem.isCertain ? "impure" : "unknown", data: { tag: labelOf(required), reason: problem.reason } });
    };

    const checkPromise = (node: TSESTree.Node): void => {
      const problem = purity.promiseProblem(node);
      if (problem) context.report({ node, messageId: problem.isCertain ? "rejected" : "maybeRejected", data: { reason: problem.reason } });
    };

    const checkCall = (node: TSESTree.CallExpression | TSESTree.NewExpression | TSESTree.TaggedTemplateExpression): void => {
      for (const { argument, isClear, isPromise, ...required } of purity.tagsRequiredBy(node)) {
        if (isPromise) checkPromise(argument);
        else if (isClear) checkTag(argument, required);
        else context.report({ node: argument, messageId: "spread", data: { tag: labelOf(required) } });
      }
    };

    const checkComments = (): void => {
      const written = sourceCode.getAllComments().flatMap((comment) => tagNamesIn(comment.value).map((name) => ({ comment, name })));
      if (written.length === 0) return;
      const tags = purity.tags();
      for (const { checked, comment, mistake, ...required } of tags) {
        const loc = written.find(({ comment: { range } }) => range[0] === comment)?.comment.loc;
        if (mistake !== undefined && loc) context.report({ loc, messageId: "mistake", data: { mistake } });
        else if (checked) checkTag(checked, required);
      }
      for (const { comment, name } of written) {
        const tag = similarTag(name);
        if (tag === undefined) continue;
        if (tag !== name) context.report({ loc: comment.loc, messageId: "misspelled", data: { name, tag } });
        else if (!tags.some((other) => other.comment === comment.range[0] && other.tag === tag)) context.report({ loc: comment.loc, messageId: "misplaced", data: { tag } });
      }
    };

    return {
      Program: checkComments,
      ArrowFunctionExpression: checkValue,
      CallExpression: (node) => {
        checkValue(node);
        checkCall(node);
      },
      FunctionExpression: checkValue,
      Identifier: checkValue,
      MemberExpression: checkValue,
      NewExpression: checkCall,
      TaggedTemplateExpression: checkCall,
    };
  },
});

const isPropertyName = (node: TSESTree.Node): boolean =>
  node.parent?.type === AST_NODE_TYPES.Property && node.parent.key === node && !node.parent.computed;

const isCallee = (node: TSESTree.Node): boolean =>
  (node.parent?.type === AST_NODE_TYPES.CallExpression || node.parent?.type === AST_NODE_TYPES.NewExpression) && node.parent.callee === node;
