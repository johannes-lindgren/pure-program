import { createPurityRule } from "@pure-program/eslint-utils";
import { AST_NODE_TYPES, type TSESTree } from "@typescript-eslint/utils";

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
      for (const { reason } of purity.effectsBesides(getter, ["readsReactive"])) {
        context.report({ node: getter, messageId: "notPure", data: { reason } });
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
