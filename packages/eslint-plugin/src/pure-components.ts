import { createPurityRule, type Effect } from "@pure-program/eslint-utils";
import type { TSESTree } from "@typescript-eslint/utils";

type Options = [{ reportUnknown?: boolean }];

export const pureComponents = createPurityRule<"notPure", Options>({
  meta: {
    type: "problem",
    docs: { description: "Require React components and hooks to be pure, apart from event handlers and effects" },
    messages: { notPure: "`{{name}}` is a {{kind}}, so it must be pure, but it {{reason}}." },
    schema: [{ type: "object", properties: { reportUnknown: { type: "boolean" } }, additionalProperties: false }],
    defaultOptions: [{}],
  },
  create: (context, purity) => {
    const { reportUnknown = true } = context.options[0];
    const forbidden: Effect[] = ["sideEffect", "throws", "readsMutable", ...(reportUnknown ? ["unknown" as const] : [])];

    const check = (node: TSESTree.Node): void => {
      const found = purity.reactName(node);
      if (!found) return;
      const { name, kind } = found;
      for (const effect of forbidden) {
        const reason = purity.reason(node, effect);
        if (reason !== undefined) context.report({ node: found.node, messageId: "notPure", data: { name, kind, reason } });
      }
    };

    return { ArrowFunctionExpression: check, FunctionDeclaration: check, FunctionExpression: check };
  },
});
