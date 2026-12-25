import { EFFECTS, type DeclaredEffect, type Effect } from "@pure-program/analysis";
import ts from "@pure-program/typescript";
import { isFunctionNode, nameOf, type FunctionWithName } from "../names.js";
import type { Purity } from "../purity.js";
import { on, visitor, type Rule } from "../rule.js";

/** Which functions this is about, and the only effects that those may have. */
export interface Allowed {
  /** Functions with these names. Without it, all of them. */
  functions?: RegExp;
  /**
   * Functions that give the function that they get, or one like it. In
   * `const Todo = memo(() => ...)`, the inner function has the name `Todo` if `memo` is listed.
   */
  wrappers?: readonly string[];
  /** The names of effects, and `{ mutates: 0 }` or `{ escapes: 0 }` for an argument that may be changed or kept. */
  allow: readonly DeclaredEffect[];
  /** Why, for the error. Without this, it lists what is allowed. */
  message?: string;
}

/** Limits what certain functions may do, and what is passed to a function that the settings say needs a pure one. */
export const allowedEffects: Rule<readonly Allowed[]> = {
  name: "allowed-effects",
  mistakeIn: (options, purity) => {
    if (!Array.isArray(options)) return "it needs a list, such as [{ functions: /^use/, allow: [] }]";
    const known = new Set<string>([...EFFECTS, ...purity.namedEffects]);
    for (const { functions, wrappers, allow } of options as Allowed[]) {
      if (functions !== undefined && !isRegExp(functions)) return "`functions` must be a regular expression, such as /^use/";
      if (wrappers !== undefined && !(Array.isArray(wrappers) && wrappers.every((name) => typeof name === "string"))) return "`wrappers` must be a list of names";
      if (!Array.isArray(allow)) return "`allow` must be a list of effects";
      const place = allow.find((effect) => typeof effect !== "string" && !isPlace(effect));
      if (place !== undefined) return `\`allow\` has ${JSON.stringify(place)}, but it can only have names of effects, and places such as { mutates: 0 } and { escapes: "this" }`;
      const unknown = allow.find((effect) => typeof effect === "string" && !known.has(effect));
      if (unknown !== undefined) return `it allows the effect "${String(unknown)}", but nothing in the settings has it. These exist: ${[...known].join(", ")}`;
    }
    return undefined;
  },
  create: ({ file, purity, report }, options) => {
    /** What was reported, since more than one entry can be about a function. */
    const reported = new Map<ts.Node, Set<string>>();
    const checkFunction = (node: FunctionWithName): void => {
      // The first ones of an overload have no code.
      if (!node.body) return;
      for (const { functions, wrappers = [], allow, message } of options) {
        if (functions && !isNamed(node, functions, wrappers)) continue;
        const seen = reported.get(node) ?? new Set();
        reported.set(node, seen);
        const name = nameOf(node);
        for (const { effect, reason } of problemsOf(purity, node, allow)) {
          if (seen.has(effect)) continue;
          seen.add(effect);
          report(name ?? node, `${name ? `\`${name.getText(file)}\`` : "This"} ${reason}. ${message ?? listed(effect, allow)}`, reason);
        }
      }
    };

    const checkPassed = (call: ts.CallExpression | ts.NewExpression): void => {
      for (const { argument, promise, allow, others: [first] } of purity.restrictedIn(call)) {
        if (!first) continue;
        const callee = `\`${call.expression.getText(file)}\` needs ${promise ? `${promise === "returned" ? "a function that returns " : ""}a promise that is never rejected` : neededFor(allow)}`;
        report(argument, first.effect === "unknown" ? `${callee}, but that cannot be determined: this ${first.reason}.` : `${callee}, but this ${first.reason}.`, first.reason);
      }
    };

    /** JSX stands for a call. */
    const checkRendered = (element: ts.JsxOpeningElement | ts.JsxSelfClosingElement): void => {
      const seen = new Set<string>();
      for (const { allow, others: [first] } of purity.restrictedIn(element)) {
        // More than one function of a class can be to blame.
        if (!first || seen.has(first.reason)) continue;
        seen.add(first.reason);
        report(element.tagName, `\`${element.tagName.getText(file)}\` is used in JSX here, which needs ${neededFor(allow)}, but it ${first.reason}.`, first.reason);
      }
    };

    const { ArrowFunction, CallExpression, Constructor, FunctionDeclaration, FunctionExpression, GetAccessor, JsxOpeningElement, JsxSelfClosingElement, MethodDeclaration, NewExpression, SetAccessor } = ts.SyntaxKind;
    return visitor(on([ArrowFunction, Constructor, FunctionDeclaration, FunctionExpression, GetAccessor, MethodDeclaration, SetAccessor], checkFunction), on([CallExpression, NewExpression], checkPassed), on([JsxOpeningElement, JsxSelfClosingElement], checkRendered));
  },
};

const isPlace = (value: unknown): boolean => {
  if (typeof value !== "object" || value === null) return false;
  const [[name, place] = [], ...others] = Object.entries(value);
  return others.length === 0 && (name === "mutates" || name === "escapes") && (place === "this" || (Number.isInteger(place) && (place as number) >= 0));
};

/** The config runs in another context, which has a `RegExp` of its own. */
const isRegExp = (value: unknown): value is RegExp => Object.prototype.toString.call(value) === "[object RegExp]";

const isNamed = (node: ts.Node, names: RegExp, wrappers: readonly string[]): boolean => {
  const has = (name: ts.Node | undefined): boolean => name !== undefined && ts.isIdentifier(name) && name.text.search(names) >= 0;
  if (isFunctionNode(node) && has(node.name)) return true;
  const { parent } = node;
  if (ts.isVariableDeclaration(parent)) return parent.initializer === node && has(parent.name);
  if (ts.isParenthesizedExpression(parent) || ts.isAsExpression(parent) || ts.isNonNullExpression(parent) || ts.isSatisfiesExpression(parent)) return isNamed(parent, names, wrappers);
  if (!ts.isCallExpression(parent) || parent.expression === node) return false;
  const callee = ts.isPropertyAccessExpression(parent.expression) ? parent.expression.name : parent.expression;
  return ts.isIdentifier(callee) && wrappers.includes(callee.text) && isNamed(parent, names, wrappers);
};

const neededFor = (allow: readonly Effect[]): string => (allow.length === 0 ? "a pure function" : `a function with no other effects than ${namesOf(allow)}`);

const namesOf = (effects: readonly string[]): string => effects.map((name) => `\`${name}\``).join(", ");

/** Without places, any change of an argument is a side effect. With them, each argument is looked at. */
const problemsOf = (purity: Purity, node: ts.Node, allow: readonly DeclaredEffect[]): { effect: string; reason: string }[] => {
  const names = allow.filter((effect): effect is Effect => typeof effect === "string");
  if (names.length === allow.length) return purity.effectsBesides(node, names);
  const mutates = allow.flatMap((effect) => (typeof effect === "object" && "mutates" in effect ? [effect.mutates] : []));
  const escapes = allow.flatMap((effect) => (typeof effect === "object" && "escapes" in effect ? [effect.escapes] : []));
  const problem = purity.tagProblem(node, { tag: "effects", list: { text: "", names, mutates, escapes } });
  // It can be about an argument instead of an effect.
  return problem ? [{ effect: "", reason: problem.reason }] : [];
};

const textOf = (effect: DeclaredEffect): string => (typeof effect === "string" ? effect : "mutates" in effect ? `mutates(${effect.mutates})` : `escapes(${effect.escapes})`);

const listed = (effect: string, allow: readonly DeclaredEffect[]): string => {
  const allowed = namesOf(allow.map(textOf));
  if (effect === "") return `Only ${allowed} is allowed here.`;
  return `The effect \`${effect}\` is not allowed here${allow.length > 0 ? `, only ${allowed}` : ""}.`;
};
