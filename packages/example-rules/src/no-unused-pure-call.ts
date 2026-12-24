import { createPurityRule } from "@pure-program/eslint-utils";
import { AST_NODE_TYPES, ESLintUtils } from "@typescript-eslint/utils";
import ts from "typescript";

/** Shows a use of purity where nothing has to be pure. */
export const noUnusedPureCall = createPurityRule({
  meta: {
    type: "problem",
    docs: { description: "Disallow calling a pure function without using the result" },
    messages: { unused: "This call has no effect: the function is pure, and its result is not used." },
    schema: [],
  },
  create: (context, purity) => {
    const services = ESLintUtils.getParserServices(context);

    return {
      ExpressionStatement: ({ expression: call }) => {
        if (call.type !== AST_NODE_TYPES.CallExpression || purity.purityOfCall(call) !== "pure") return;
        // Without a result, it is probably called because it can throw.
        const { flags } = services.getTypeAtLocation(call);
        if (flags & (ts.TypeFlags.Void | ts.TypeFlags.Undefined | ts.TypeFlags.Never)) return;
        context.report({ node: call, messageId: "unused" });
      },
    };
  },
});
