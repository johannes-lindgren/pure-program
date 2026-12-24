import { createPurityRule, type Effect } from "@pure-program/eslint-utils";
import { AST_NODE_TYPES, type TSESTree } from "@typescript-eslint/utils";

/** Reading a reactive value is left out: that is what a computed property is for. */
const FORBIDDEN: readonly Effect[] = ["sideEffect", "throws", "readsMutable", "unknown"];

/** Shows how to allow some effects and forbid others. */
export const pureComputed = createPurityRule({
  meta: {
    type: "problem",
    docs: { description: "Require that Vue's computed properties only read reactive values" },
    messages: { notPure: "A computed property may only read reactive values, but this {{reason}}." },
    schema: [],
  },
  create: (context, purity) => ({
    CallExpression: ({ callee, arguments: [argument] }) => {
      if (!argument || !purity.refersTo(callee, { vue: ["computed"] })) return;
      const getter = getterOf(argument);
      if (!getter) return;
      for (const effect of FORBIDDEN) {
        const reason = purity.reason(getter, effect);
        if (reason !== undefined) context.report({ node: getter, messageId: "notPure", data: { reason } });
      }
    },
  }),
});

/** The getter in `computed(getter)` and `computed({ get, set })`. A setter may have side effects. */
const getterOf = (argument: TSESTree.CallExpressionArgument): TSESTree.Node | undefined => {
  if (argument.type !== AST_NODE_TYPES.ObjectExpression) return argument;
  for (const property of argument.properties) {
    if (property.type !== AST_NODE_TYPES.Property || property.key.type !== AST_NODE_TYPES.Identifier) continue;
    if (property.key.name === "get") return property.value;
  }
  return undefined;
};
