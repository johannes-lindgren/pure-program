import { createPurityRule, EFFECTS, type Effect } from "@pure-program/eslint-utils";
import { AST_NODE_TYPES, type TSESTree } from "@typescript-eslint/utils";

/** Which functions this is about, as a selector of ESLint, and the only effects that those may have. */
export interface Allowed {
  selector: string;
  allow: string[];
  /** Why, for the error. Without this, it lists what is allowed. */
  message?: string;
}

export const allowedEffects = createPurityRule<"notAllowed" | "notFunction" | "impure" | "unknown", Allowed[]>({
  meta: {
    type: "problem",
    docs: { description: "Allow certain functions to have only certain effects" },
    messages: {
      notAllowed: "{{name}} {{reason}}. {{message}}",
      impure: "`{{callee}}` needs {{needed}}, but this {{reason}}.",
      unknown: "`{{callee}}` needs {{needed}}, but that cannot be determined: this {{reason}}.",
      notFunction: "The effects of this cannot be checked, because it is not a function. Change the selector in the config: {{selector}}",
    },
    schema: {
      type: "array",
      items: {
        type: "object",
        properties: {
          selector: { type: "string", minLength: 1 },
          allow: { type: "array", items: { type: "string" } },
          message: { type: "string" },
        },
        required: ["selector", "allow"],
        additionalProperties: false,
      },
    },
    defaultOptions: [],
  },
  create: (context, purity) => {
    const known = new Set<string>([...EFFECTS, ...purity.namedEffects]);
    // Otherwise, a typing error would only show as an error about something else, or not at all.
    for (const effect of context.options.flatMap(({ allow }) => allow)) {
      if (!known.has(effect)) throw new Error(`The rule allows the effect "${effect}", but nothing in the settings has it. These exist: ${[...known].join(", ")}`);
    }

    /** What was reported, since more than one selector can pick a function. */
    const reported = new Map<TSESTree.Node, Set<string>>();
    const check = (node: TSESTree.Node, { selector, allow, message }: Allowed): void => {
      if (!isFunctionNode(node) && !purity.isFunction(node)) {
        context.report({ node, messageId: "notFunction", data: { selector } });
        return;
      }
      const seen = reported.get(node) ?? new Set();
      reported.set(node, seen);
      const name = nameOf(node);
      for (const { effect, reason } of purity.effectsBesides(node, allow as Effect[])) {
        if (seen.has(effect)) continue;
        seen.add(effect);
        const data = { name: name ? `\`${context.sourceCode.getText(name)}\`` : "This", reason, message: message ?? listed(effect, allow) };
        context.report({ node: name ?? node, messageId: "notAllowed", data });
      }
    };

    /** What is passed to a function that only allows some effects, according to the settings. */
    const checkPassed = (call: TSESTree.CallExpression | TSESTree.NewExpression): void => {
      for (const { argument, allow } of purity.restrictedIn(call)) {
        const [first] = purity.effectsBesides(argument, allow);
        if (!first) continue;
        const needed = allow.length === 0 ? "a pure function" : `a function with no other effects than ${namesOf(allow)}`;
        context.report({ node: argument, messageId: first.effect === "unknown" ? "unknown" : "impure", data: { callee: context.sourceCode.getText(call.callee), needed, reason: first.reason } });
      }
    };

    // The same selector can be there twice, which has to add up as well.
    const selectors = new Set(context.options.map(({ selector }) => selector));
    const listeners = Object.fromEntries(
      [...selectors].map((selector) => [
        selector,
        (node: TSESTree.Node) => {
          for (const allowed of context.options) if (allowed.selector === selector) check(node, allowed);
        },
      ]),
    );
    // Written like this, they are other selectors than what someone would write in the options.
    return { ...listeners, ":matches(CallExpression)": checkPassed, ":matches(NewExpression)": checkPassed };
  },
});

const namesOf = (effects: readonly string[]): string => effects.map((name) => `\`${name}\``).join(", ");

const listed = (effect: string, allow: readonly string[]): string =>
  `The effect \`${effect}\` is not allowed here${allow.length > 0 ? `, only ${namesOf(allow)}` : ""}.`;

const isFunctionNode = (node: TSESTree.Node): node is TSESTree.FunctionDeclaration | TSESTree.FunctionExpression | TSESTree.ArrowFunctionExpression =>
  node.type === AST_NODE_TYPES.FunctionDeclaration || node.type === AST_NODE_TYPES.FunctionExpression || node.type === AST_NODE_TYPES.ArrowFunctionExpression;

/** Where the name of a function is, also for `const Todo = memo(() => ...)`. */
const nameOf = (node: TSESTree.Node): TSESTree.Node | undefined => {
  if (isFunctionNode(node) && node.id) return node.id;
  const { parent } = node;
  switch (parent?.type) {
    case AST_NODE_TYPES.VariableDeclarator:
      return parent.init === node && parent.id.type === AST_NODE_TYPES.Identifier ? parent.id : undefined;
    case AST_NODE_TYPES.MethodDefinition:
    case AST_NODE_TYPES.Property:
    case AST_NODE_TYPES.PropertyDefinition:
      return parent.value === node ? parent.key : undefined;
    case AST_NODE_TYPES.CallExpression:
      // The callback in `const total = list.reduce(...)` is not called `total`, but nothing else has that name either.
      return parent.arguments[0] === node ? nameOf(parent) : undefined;
    case AST_NODE_TYPES.TSAsExpression:
    case AST_NODE_TYPES.TSNonNullExpression:
    case AST_NODE_TYPES.TSSatisfiesExpression:
      return nameOf(parent);
    default:
      return undefined;
  }
};
