import { createPurityRule } from "@pure-program/eslint-utils";
import { AST_NODE_TYPES, type TSESTree } from "@typescript-eslint/utils";

export const requirePure = createPurityRule({
  meta: {
    type: "problem",
    docs: { description: "Require functions used as `Pure<F>` to be pure" },
    messages: {
      impure: "This function must be pure, but it {{reason}}.",
      unknown: "This function must be pure, but that cannot be determined: it {{reason}}.",
    },
    schema: [],
  },
  create: (context, purity) => {
    const check = (node: TSESTree.Node): void => {
      if (isPropertyName(node) || !purity.requiresPure(node)) return;
      const result = purity.purityOf(node);
      if (result === "pure") return;
      context.report({ node, messageId: result, data: { reason: purity.reason(node) } });
    };

    return {
      ArrowFunctionExpression: check,
      CallExpression: check,
      FunctionExpression: check,
      Identifier: check,
      MemberExpression: check,
    };
  },
});

const isPropertyName = (node: TSESTree.Node): boolean =>
  node.parent?.type === AST_NODE_TYPES.Property && node.parent.key === node && !node.parent.computed;
