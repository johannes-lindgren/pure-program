import { createPurityRule } from "@pure-program/eslint-utils";
import { AST_NODE_TYPES } from "@typescript-eslint/utils";

const METHODS = new Set(["every", "filter", "find", "findIndex", "flatMap", "map", "reduce", "some", "sort", "toSorted"]);

/** Shows how to check functions in certain places, without `Pure<F>`. */
export const pureArrayCallbacks = createPurityRule({
  meta: {
    type: "suggestion",
    docs: { description: "Disallow side effects in callbacks of `map`, `filter` and the like" },
    messages: {
      impure: "Use a loop for side effects, not `{{method}}`: this callback {{reason}}.",
      unknown: "Callbacks of `{{method}}` must be pure, but that cannot be determined: this one {{reason}}.",
    },
    schema: [],
  },
  create: (context, purity) => ({
    CallExpression: ({ callee, arguments: [callback] }) => {
      if (callee.type !== AST_NODE_TYPES.MemberExpression || callee.property.type !== AST_NODE_TYPES.Identifier) return;
      const method = callee.property.name;
      if (!callback || !METHODS.has(method) || !purity.isFunction(callback)) return;
      const result = purity.purityOf(callback);
      if (result === "pure") return;
      context.report({ node: callback, messageId: result, data: { method, reason: purity.reason(callback) } });
    },
  }),
});
