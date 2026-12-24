import { createPurityRule, type CallNode, type FunctionList } from "@pure-program/eslint-utils";
import { AST_NODE_TYPES } from "@typescript-eslint/utils";

/** By package and function, the positions of the arguments that must be pure. */
type Options = [Record<string, Record<string, number[]>>];

export const pureArguments = createPurityRule<"impure" | "unknown", Options>({
  meta: {
    type: "problem",
    docs: { description: "Require functions passed to certain other functions to be pure" },
    messages: {
      impure: "`{{callee}}` needs a pure function, but this {{reason}}.",
      unknown: "`{{callee}}` needs a pure function, but that cannot be determined: this {{reason}}.",
    },
    schema: [
      {
        type: "object",
        additionalProperties: {
          type: "object",
          additionalProperties: { type: "array", items: { type: "integer", minimum: 0 } },
        },
      },
    ],
    defaultOptions: [{}],
  },
  create: (context, purity) => {
    const requirements = Object.entries(context.options[0]).flatMap(([packageName, functions]) =>
      Object.entries(functions).map(([name, positions]) => ({
        functions: { [packageName]: [name] } satisfies FunctionList,
        positions,
      })),
    );

    const check = (node: Exclude<CallNode, { type: AST_NODE_TYPES.TaggedTemplateExpression }>): void => {
      // Later arguments have no fixed position after `...list`.
      const spread = node.arguments.findIndex(({ type }) => type === AST_NODE_TYPES.SpreadElement);
      const passed = spread < 0 ? node.arguments : node.arguments.slice(0, spread);
      const isFunctionPassed = passed.some((argument) => purity.isFunction(argument));
      if (!isFunctionPassed) return;

      const positions = requirements
        .filter(({ functions }) => purity.refersTo(node.callee, functions))
        .flatMap(({ positions }) => positions);
      for (const position of new Set(positions)) {
        const argument = passed[position];
        if (!argument || !purity.isFunction(argument)) continue;
        const result = purity.purityOf(argument);
        if (result === "pure") continue;
        const callee = context.sourceCode.getText(node.callee);
        context.report({ node: argument, messageId: result, data: { callee, reason: purity.reason(argument) } });
      }
    };

    return { CallExpression: check, NewExpression: check };
  },
});
