/** What rules can ask about effects, in the words that they report. */
import {
  analyze,
  describe,
  EFFECTS,
  hasLimit,
  hasLimitInside,
  isAction,
  isFunctionDefinition,
  isNamed,
  mistakeIn,
  namesIn,
  taggedIn,
  type Call,
  type Effect,
  type Explanation,
  type FunctionNode,
  type Missing,
  type RequiredTag,
  type Requirement,
  type RestrictingCall,
  type Settings,
  type Tagged,
} from "@pure-program/analysis";
import ts from "@pure-program/typescript";

export interface Reason {
  effect: Effect;
  /** To use after "it", such as "calls `total` → `Math.random` (src/pricing.ts:20)". */
  reason: string;
}

/** Why something is not what it has to be. If it is not certain, the checker could not tell. */
export interface Doubt {
  reason: string;
  isCertain: boolean;
}

export interface Restricted {
  argument: ts.Expression;
  promise?: "passed" | "returned";
  allow: readonly Effect[];
  /** The effects that it has besides those. */
  others: Reason[];
}

export interface Purity {
  /** The library without effects that a reason is about, if there is one, and what to do about it. */
  missingFor(reason: string): Missing | undefined;
  /** The names that the settings give to effects, such as `react:hook`. */
  readonly namedEffects: ReadonlySet<string>;
  isFunction(node: ts.Node): boolean;
  /** The effects of a function that are not among these. */
  effectsBesides(node: ts.Node, allowed: readonly Effect[]): Reason[];
  /** Why importing a module has effects, for a statement at the top level of it. */
  importReason(statement: ts.Statement): string | undefined;
  /** What a call or JSX passes to where only some effects are allowed. */
  restrictedIn(call: RestrictingCall): Restricted[];
  /** Why a function is not what a tag such as `@noThrow` says. */
  tagProblem(node: ts.Node, required: Requirement): Doubt | undefined;
  /** Why a promise can be rejected. */
  promiseProblem(node: ts.Expression): Doubt | undefined;
  /** The tags in a file that are at a place where they mean something. */
  tags(file: ts.SourceFile): (Tagged & { mistake?: string })[];
  /** The arguments of a call that must be functions with a tag, or promises that are never rejected. */
  tagsRequiredBy(call: Call): RequiredTag[];
  /** The tags on parameters of a function that its callers cannot see, because of the type that is expected here. */
  tagsLostAt(node: ts.Expression): Requirement[];
}

const NOT_CHECKED = "is not a function that can be checked";

/** Puts what says most about a function first. */
const inOrder = (effects: readonly Effect[]): Effect[] => {
  const named = effects.filter(isNamed);
  return EFFECTS.flatMap((effect) => [...(effects.includes(effect) ? [effect] : []), ...(effect === "sideEffect" ? named : [])]);
};

/** With `folder`, reasons name files from there. */
export const createPurity = (program: ts.Program, settings: Settings, folder: string): Purity => {
  const analysis = analyze(program, settings);
  const namedEffects = namesIn(settings);
  const hasRestricted = hasLimit(settings);
  const hasRestrictedInside = hasLimitInside(settings);

  const functionFor = (node: ts.Node): FunctionNode | undefined => (ts.isExpression(node) || isFunctionDefinition(node) ? node : undefined);
  const isFunction = (node: ts.Node): boolean => ts.isExpression(node) && analysis.isFunction(node);
  const isFunctionOrClass = (node: ts.Expression): boolean => analysis.isFunction(node) || analysis.isClass(node);
  const missing = new Map<string, Missing>();
  const told = (explanation: Explanation): string => {
    const reason = describe(explanation, folder);
    if (explanation.missing) {
      const { library, message } = explanation.missing;
      // The message already says what the problem is.
      missing.set(reason, { library, message: `${message} The code here ${describe({ ...explanation, problem: "" }, folder)}.` });
    }
    return reason;
  };
  const doubt = (explanation: Explanation | undefined): Doubt | undefined => explanation && { reason: told(explanation), isCertain: explanation.effect !== "unknown" };

  return {
    missingFor: (reason) => missing.get(reason),
    namedEffects,
    isFunction,
    effectsBesides: (node, allowed) => {
      const found = functionFor(node);
      const effects = found ? analysis.effectsOf(found) : (["unknown"] as const);
      return inOrder(effects.filter((effect) => !allowed.includes(effect))).map((effect) => {
        const explanation = found && analysis.explain(found, effect);
        return { effect, reason: explanation ? told(explanation) : NOT_CHECKED };
      });
    },
    importReason: (statement) => {
      const [effect] = inOrder(analysis.effectsOfImport(statement).filter(isAction));
      const explanation = effect && analysis.explainImport(statement, effect);
      return explanation && told(explanation);
    },
    restrictedIn: (call) => {
      if (!hasRestricted) return [];
      const isWorthIt = ts.isCallExpression(call) || ts.isNewExpression(call) ? hasRestrictedInside || call.arguments?.some(isFunctionOrClass) : settings.jsx !== undefined;
      if (!isWorthIt) return [];
      return analysis.restrictedIn(call).map(({ argument, promise, allow, found }) => ({
        argument,
        ...(promise && { promise }),
        allow,
        others: inOrder(found.map(({ effect }) => effect)).map((effect) => {
          const explanation = found.find((item) => item.effect === effect)?.explanation;
          return { effect, reason: explanation ? told(explanation) : NOT_CHECKED };
        }),
      }));
    },
    tagProblem: (node, required) => {
      const found = functionFor(node);
      return doubt(found && analysis.explainTag(found, required));
    },
    promiseProblem: (node) => doubt(analysis.explainPromise(node)),
    tags: (file) =>
      taggedIn(program, file).map((tagged) => {
        const mistake = tagged.list && mistakeIn(tagged.list, namedEffects);
        return { ...tagged, ...(mistake !== undefined && { mistake }) };
      }),
    tagsRequiredBy: (call) => analysis.tagsRequiredBy(call),
    tagsLostAt: (node) => analysis.tagsLostAt(node),
  };
};
