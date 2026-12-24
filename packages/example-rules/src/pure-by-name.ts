import { createPurityRule } from "@pure-program/eslint-utils";
import { AST_NODE_TYPES, type TSESTree } from "@typescript-eslint/utils";

type Options = [{ pattern: string }];

/** Shows how to check definitions of functions, and how to use options. */
export const pureByName = createPurityRule<"notPure", Options>({
  meta: {
    type: "problem",
    docs: { description: "Require functions with certain names to be pure" },
    messages: { notPure: "`{{name}}` must be pure because of its name, but it {{reason}}." },
    schema: [
      {
        type: "object",
        properties: { pattern: { type: "string", description: "Regular expression for the names." } },
        required: ["pattern"],
        additionalProperties: false,
      },
    ],
    defaultOptions: [{ pattern: "^(calculate|format|parse)" }],
  },
  create: (context, purity) => {
    const pattern = new RegExp(context.options[0].pattern);

    const check = (name: TSESTree.Node | null, definition: TSESTree.Node | null): void => {
      if (name?.type !== AST_NODE_TYPES.Identifier || !definition || !pattern.test(name.name)) return;
      const reason = purity.reason(definition);
      if (reason) context.report({ node: name, messageId: "notPure", data: { name: name.name, reason } });
    };

    return {
      FunctionDeclaration: (node) => check(node.id, node),
      VariableDeclarator: ({ id, init }) => {
        if (init?.type === AST_NODE_TYPES.ArrowFunctionExpression || init?.type === AST_NODE_TYPES.FunctionExpression) {
          check(id, init);
        }
      },
    };
  },
});
