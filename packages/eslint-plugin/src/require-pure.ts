import { createPurityRule, tagNamesIn } from "@pure-program/eslint-utils";
import { AST_NODE_TYPES, type TSESTree } from "@typescript-eslint/utils";
import { similarTag } from "./tags.js";

export const requirePure = createPurityRule({
  meta: {
    type: "problem",
    docs: { description: "Require functions with `@pure`, `@nothrow` or `@nomutate`, or used as `Pure<F>`, to be what that says" },
    messages: {
      impure: "This function must be pure, but it {{reason}}.",
      unknown: "This function must be pure, but that cannot be determined: it {{reason}}.",
      broken: "This function must be `@{{tag}}`, but it {{reason}}.",
      unclear: "This function must be `@{{tag}}`, but that cannot be determined: it {{reason}}.",
      spread: "This must be a `@{{tag}}` function, but that cannot be determined for a list of arguments.",
      lost: "This function needs a `@{{tag}}` function, but nothing checks what it gets here. Call it directly, or add the tag to the type that is expected.",
      misspelled: "There is no tag `@{{name}}`. Did you mean `@{{tag}}`?",
      misplaced: "`@{{tag}}` does nothing here. Put it in a `/** */` comment right before a function that has code, or before a parameter that takes a function.",
    },
    schema: [],
  },
  create: (context, purity) => {
    const { sourceCode } = context;

    const check = (node: TSESTree.Node): void => {
      if (isPropertyName(node)) return;
      if (!isCallee(node)) for (const tag of purity.tagsLostAt(node)) context.report({ node, messageId: "lost", data: { tag } });
      if (!purity.requiresPure(node)) return;
      const result = purity.purityOf(node);
      if (result === "pure") return;
      context.report({ node, messageId: result, data: { reason: purity.reason(node) } });
    };

    const checkTag = (node: TSESTree.Node, tag: string, problem: ReturnType<typeof purity.tagProblem>): void => {
      if (problem) context.report({ node, messageId: problem.isCertain ? "broken" : "unclear", data: { tag, reason: problem.reason } });
    };

    const checkCall = (node: TSESTree.CallExpression | TSESTree.NewExpression | TSESTree.TaggedTemplateExpression): void => {
      for (const { tag, argument, isClear } of purity.tagsRequiredBy(node)) {
        if (isClear) checkTag(argument, tag, purity.tagProblem(argument, tag));
        else context.report({ node: argument, messageId: "spread", data: { tag } });
      }
    };

    const checkComments = (): void => {
      const written = sourceCode.getAllComments().flatMap((comment) => tagNamesIn(comment.value).map((name) => ({ comment, name })));
      if (written.length === 0) return;
      const tags = purity.tags();
      for (const { tag, checked } of tags) if (checked) checkTag(checked, tag, purity.tagProblem(checked, tag));
      for (const { comment, name } of written) {
        const tag = similarTag(name);
        if (tag === undefined) continue;
        if (tag !== name) context.report({ loc: comment.loc, messageId: "misspelled", data: { name, tag } });
        else if (!tags.some((other) => other.comment === comment.range[0] && other.tag === tag)) context.report({ loc: comment.loc, messageId: "misplaced", data: { tag } });
      }
    };

    return {
      Program: checkComments,
      ArrowFunctionExpression: check,
      CallExpression: (node) => {
        check(node);
        checkCall(node);
      },
      FunctionExpression: check,
      Identifier: check,
      MemberExpression: check,
      NewExpression: checkCall,
      TaggedTemplateExpression: checkCall,
    };
  },
});

const isPropertyName = (node: TSESTree.Node): boolean =>
  node.parent?.type === AST_NODE_TYPES.Property && node.parent.key === node && !node.parent.computed;

const isCallee = (node: TSESTree.Node): boolean =>
  (node.parent?.type === AST_NODE_TYPES.CallExpression || node.parent?.type === AST_NODE_TYPES.NewExpression) && node.parent.callee === node;
