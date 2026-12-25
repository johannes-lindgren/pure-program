import { createPurityRule, EFFECTS, type DeclaredEffect, type Effect, type PurityServices } from "@pure-program/eslint-utils";
import { AST_NODE_TYPES, type JSONSchema, type TSESTree } from "@typescript-eslint/utils";

/** Which functions this is about, as a selector of ESLint, and the only effects that those may have. */
export interface Allowed {
  selector: string;
  /** The names of effects, and `{ mutates: 0 }` or `{ escapes: 0 }` for an argument that may be changed or kept. */
  allow: DeclaredEffect[];
  /** Why, for the error. Without this, it lists what is allowed. */
  message?: string;
}

const placeSchema = (name: "mutates" | "escapes"): JSONSchema.JSONSchema4 => ({
  type: "object",
  properties: { [name]: { anyOf: [{ type: "integer", minimum: 0 }, { type: "string", enum: ["this"] }] } },
  required: [name],
  additionalProperties: false,
});

export const allowedEffects = createPurityRule<"notAllowed" | "notFunction" | "impure" | "unknown" | "rendered", Allowed[]>({
  meta: {
    type: "problem",
    docs: { description: "Allow certain functions to have only certain effects" },
    messages: {
      notAllowed: "{{name}} {{reason}}. {{message}}",
      impure: "`{{callee}}` needs {{needed}}, but this {{reason}}.",
      unknown: "`{{callee}}` needs {{needed}}, but that cannot be determined: this {{reason}}.",
      rendered: "`{{name}}` is used in JSX here, which needs {{needed}}, but it {{reason}}.",
      notFunction: "The effects of this cannot be checked, because it is not a function. Change the selector in the config: {{selector}}",
    },
    schema: {
      type: "array",
      items: {
        type: "object",
        properties: {
          selector: { type: "string", minLength: 1 },
          allow: { type: "array", items: { anyOf: [{ type: "string" }, placeSchema("mutates"), placeSchema("escapes")] } },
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
      if (typeof effect === "string" && !known.has(effect)) throw new Error(`The rule allows the effect "${effect}", but nothing in the settings has it. These exist: ${[...known].join(", ")}`);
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
      for (const { effect, reason } of problemsOf(purity, node, allow)) {
        if (seen.has(effect)) continue;
        seen.add(effect);
        const data = { name: name ? `\`${context.sourceCode.getText(name)}\`` : "This", reason, message: message ?? listed(effect, allow) };
        context.report({ node: name ?? node, messageId: "notAllowed", data });
      }
    };

    /** What is passed to a function that only allows some effects, according to the settings. */
    const checkPassed = (call: TSESTree.CallExpression | TSESTree.NewExpression): void => {
      for (const { argument, promise, allow, others: [first] } of purity.restrictedIn(call)) {
        if (!first) continue;
        context.report({ node: argument, messageId: first.effect === "unknown" ? "unknown" : "impure", data: { callee: context.sourceCode.getText(call.callee), needed: promise ? `${promise === "returned" ? "a function that returns " : ""}a promise that is never rejected` : neededFor(allow), reason: first.reason } });
      }
    };

    /** The same for JSX, which stands for a call. */
    const checkRendered = (element: TSESTree.JSXOpeningElement): void => {
      const reported = new Set<string>();
      for (const { allow, others } of purity.restrictedIn(element)) {
        const [first] = others;
        // More than one function of a class can be to blame.
        if (!first || reported.has(first.reason)) continue;
        reported.add(first.reason);
        context.report({ node: element.name, messageId: "rendered", data: { name: context.sourceCode.getText(element.name), needed: neededFor(allow), reason: first.reason } });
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
    return { ...listeners, ":matches(CallExpression)": checkPassed, ":matches(NewExpression)": checkPassed, ":matches(JSXOpeningElement)": checkRendered };
  },
});

const neededFor = (allow: readonly Effect[]): string => (allow.length === 0 ? "a pure function" : `a function with no other effects than ${namesOf(allow)}`);

const namesOf = (effects: readonly string[]): string => effects.map((name) => `\`${name}\``).join(", ");

/** Without places, any change of an argument is a side effect. With them, each argument is looked at. */
const problemsOf = (purity: PurityServices, node: TSESTree.Node, allow: readonly DeclaredEffect[]): { effect: string; reason: string }[] => {
  const names = allow.filter((effect): effect is Effect => typeof effect === "string");
  if (names.length === allow.length) return purity.effectsBesides(node, names);
  const mutates = allow.flatMap((effect) => (typeof effect === "object" && "mutates" in effect ? [effect.mutates] : []));
  const escapes = allow.flatMap((effect) => (typeof effect === "object" && "escapes" in effect ? [effect.escapes] : []));
  const problem = purity.tagProblem(node, { tag: "effects", list: { text: "", names, mutates, escapes } });
  // It can be about an argument instead of an effect.
  const effect = "";
  return problem ? [{ effect, reason: problem.reason }] : [];
};

const textOf = (effect: DeclaredEffect): string => (typeof effect === "string" ? effect : "mutates" in effect ? `mutates(${effect.mutates})` : `escapes(${effect.escapes})`);

const listed = (effect: string, allow: readonly DeclaredEffect[]): string => {
  const allowed = namesOf(allow.map(textOf));
  if (effect === "") return `Only ${allowed} is allowed here.`;
  return `The effect \`${effect}\` is not allowed here${allow.length > 0 ? `, only ${allowed}` : ""}.`;
};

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
