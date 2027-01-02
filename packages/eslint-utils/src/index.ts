import {
  hasLimit,
  hasLimitInside,
  analyze,
  describe as describeIn,
  describeImport,
  distance,
  EFFECTS,
  isAboutArgument,
  isAction,
  isFunctionDefinition,
  isInSetup,
  isNamed,
  isVueFile,
  labelOf,
  mistakeIn,
  nameOfEffect,
  namesIn,
  placeOf,
  readSettings,
  taggedIn,
  tagNamesIn,
  TAGS,
  unknownEffectIn,
  type EffectNames,
  type AcceptedImport,
  type Call,
  type DeclaredEffect,
  type Effect,
  type EffectOutside,
  type Explanation,
  type FunctionList,
  type FunctionNode,
  type KnownEffect,
  type Missing,
  type NamedEffect,
  type Purity,
  type PuritySettings,
  type Requirement,
  type RestrictingCall,
  type Tag,
} from "@pure-program/analysis";
import { AST_NODE_TYPES, ESLintUtils, type TSESLint, type TSESTree } from "@typescript-eslint/utils";
import ts from "typescript";

export { distance, EFFECTS, isAboutArgument, isNamed, labelOf, nameOfEffect, placeOf, tagNamesIn, TAGS, unknownEffectIn };
export type { AcceptedImport, DeclaredEffect, EffectOutside, Requirement, Tag, Effect, Explanation, FunctionList, KnownEffect, NamedEffect, Purity, PuritySettings };

/** Why a statement at the top level of a module has effects on import. */
export interface ImportProblem {
  /** A sentence without its period, such as "`listen` runs as soon as this file is imported, and it calls `fetch` (src/setup.ts:3)". */
  reason: string;
  /** What to do about it, in whole sentences. */
  help: string;
  effects: Effect[];
}

/** Answers questions about purity. A node is a function, or refers to one. */
export interface PurityServices {
  /**
   * Purity of a function, also if it is defined in another file. It is
   * `"unknown"` for a node that is not a function.
   */
  purityOf(node: TSESTree.Node): Purity;
  /**
   * Purity of making a call: of the function that is called, and of the
   * functions that are passed to it. `run(log)` is impure if `log` is.
   */
  purityOfCall(node: CallNode): Purity;
  /**
   * Everything that a function does besides returning a value. This is more
   * than purity: it includes what the function reads.
   */
  effectsOf(node: TSESTree.Node): Effect[];
  /**
   * The effects of a function that are not among these, each with its reason. A
   * rule that allows some effects needs this instead of a list of what it forbids,
   * because the settings can add effects with names of their own.
   */
  effectsBesides(node: TSESTree.Node, allowed: readonly Effect[]): { effect: Effect; reason: string }[];
  /** The names that the settings give to effects, such as `react:hook`. */
  namedEffects: EffectNames;
  /**
   * Why a function is not pure, to use in a message after "it". For example:
   * "calls `total` → `Math.random` (src/pricing.ts:20)". With an effect, it
   * tells why the function has that effect.
   *
   * It is undefined if the function is pure, or does not have the effect.
   */
  reason(node: TSESTree.Node, effect?: Effect): string | undefined;
  /** The same as `reason`, as data. */
  explain(node: TSESTree.Node, effect?: Effect): Explanation | undefined;
  /**
   * Why importing a module has side effects, for a statement at the top level of
   * it. For example: "imports `./setup.js`, which calls `fetch` (src/setup.ts:3)".
   * Undefined if running the statement is pure.
   */
  importReason(statement: TSESTree.ProgramStatement): string | undefined;
  /**
   * The same as a sentence without its period, with all effects and what to do about them. Those that
   * are accepted do not count. The ones for `imports` are only accepted from there, also if another file has that import.
   */
  importProblem(statement: TSESTree.ProgramStatement, besides?: { accepted: readonly Effect[]; imports: readonly AcceptedImport[] }): ImportProblem | undefined;
  /**
   * The functions that a call passes to where only some effects are allowed. That
   * is what `effects` says in the settings, for a callback of the called function.
   * `others` are the effects that it has besides those, with the reasons. For JSX,
   * it is about the call that the settings say it stands for. With `promise`, the
   * argument has to be a promise, or a function that returns one, and `others` tells how it can be rejected.
   */
  restrictedIn(call: TSESTree.CallExpression | TSESTree.NewExpression | TSESTree.JSXOpeningElement): { argument: TSESTree.Node; promise?: "passed" | "returned"; allow: readonly Effect[]; others: { effect: Effect; reason: string }[] }[];
  /** Whether an expression is a function. */
  isFunction(node: TSESTree.Node): boolean;
  /**
   * Whether an expression refers to one of these functions. A function that is
   * not exported, such as a state setter in React, can be listed by the name of
   * its type, which is `Dispatch`.
   */
  refersTo(node: TSESTree.Node, functions: FunctionList): boolean;
  /** Why a function is not what a tag such as `@pure` says. Undefined if it is. For `@effects`, that includes its list. */
  tagProblem(node: TSESTree.Node, required: Requirement): { reason: string; isCertain: boolean } | undefined;
  /**
   * The tags in this file that are at a place where they mean something, with
   * where their comment starts, and what is wrong with the list of `@effects`.
   */
  tags(): (Requirement & { comment: number; checked?: TSESTree.Node; mistake?: string })[];
  /** Why a promise can be rejected. Undefined if it never is, or if it is something else than a promise. */
  promiseProblem(node: TSESTree.Node): { reason: string; isCertain: boolean } | undefined;
  /** The arguments of a call that must be functions with a tag, or with `isPromise`, promises that are never rejected. */
  tagsRequiredBy(call: CallNode): (Requirement & { argument: TSESTree.Node; isPromise?: boolean; isClear: boolean })[];
  /** The tags on parameters of a function that its callers cannot see, because of the type that is expected here. */
  tagsLostAt(node: TSESTree.Node): Requirement[];
}

export type CallNode = TSESTree.CallExpression | TSESTree.NewExpression | TSESTree.TaggedTemplateExpression;

type RuleModule<MessageIds extends string, Options extends readonly unknown[]> = TSESLint.RuleModule<MessageIds, Options>;

export interface PurityRule<MessageIds extends string, Options extends readonly unknown[]> {
  meta: RuleModule<MessageIds, Options>["meta"];
  create(
    context: Readonly<TSESLint.RuleContext<MessageIds, Options>>,
    purity: PurityServices,
  ): TSESLint.RuleListener;
}

/** Puts what says most about a function first. */
const NOT_CHECKED = "is not a function that can be checked";

const inOrder = (effects: readonly Effect[]): Effect[] => {
  const named = effects.filter(isNamed);
  return EFFECTS.flatMap((effect) => [...(effects.includes(effect) ? [effect] : []), ...(effect === "sideEffect" ? named : [])]);
};

/** Creates an ESLint rule that can ask whether functions are pure. */
export const createPurityRule = <MessageIds extends string, Options extends readonly unknown[] = []>({
  meta,
  create,
}: PurityRule<MessageIds, Options>): RuleModule<MessageIds, Options> => ({
  meta: { ...meta, messages: { ...meta.messages, [MISSING]: "{{message}} The code here {{reason}}." } },
  defaultOptions: [] as unknown as Options,
  create: (context) => {
    const missing = new Map<string, Needed>();
    return create(reportingOnce(context, missing), servicesFor(context, missing));
  },
});

/** The id of the message for a library without effects, which every rule has. */
const MISSING = "missingEffects";

/** A library without effects, and how the code comes to need them. */
interface Needed extends Missing {
  reason: string;
}

/**
 * Reports a library without effects once for each file, and not at every function
 * that uses it, since one command solves all of those. `missing` has the reasons
 * that are about this.
 */
const reportingOnce = <MessageIds extends string, Options extends readonly unknown[]>(
  context: Readonly<TSESLint.RuleContext<MessageIds, Options>>,
  missing: ReadonlyMap<string, Needed>,
): Readonly<TSESLint.RuleContext<MessageIds, Options>> => {
  const reported = new Set<string>();
  // A comment that turns off the first one would hide the others.
  const isOnce = !context.sourceCode.text.includes("eslint-disable");
  const report: typeof context.report = (descriptor) => {
    const reason = descriptor.data?.reason;
    const found = typeof reason === "string" ? missing.get(reason) : undefined;
    if (!found) return context.report(descriptor);
    if (isOnce && reported.has(found.library)) return;
    reported.add(found.library);
    context.report({ ...descriptor, messageId: MISSING as MessageIds, data: { reason: found.reason, message: found.message } });
  };
  return Object.create(context, { report: { value: report, enumerable: true } }) as typeof context;
};

/**
 * Gives an existing rule access to the purity map. All rules in a lint run
 * share one map per TypeScript program, and it is filled as they ask.
 *
 * Throws if typed linting is not set up, like `ESLintUtils.getParserServices`.
 */
export const getPurityServices = <MessageIds extends string, Options extends readonly unknown[]>(
  context: Readonly<TSESLint.RuleContext<MessageIds, Options>>,
): PurityServices => servicesFor(context, new Map());

/** `missing` gets the reasons that are about a library without effects. */
const servicesFor = <MessageIds extends string, Options extends readonly unknown[]>(
  context: Readonly<TSESLint.RuleContext<MessageIds, Options>>,
  missing: Map<string, Needed>,
): PurityServices => {
  const remember = (reason: string, explanation: Explanation): void => {
    // The message about the library already says what the problem is.
    if (explanation.missing) missing.set(reason, { ...explanation.missing, reason: describeIn({ ...explanation, problem: "" }, context.cwd) });
  };
  const describe = (explanation: Explanation): string => {
    const reason = describeIn(explanation, context.cwd);
    remember(reason, explanation);
    return reason;
  };
  const services = ESLintUtils.getParserServices(context);
  const settings = readSettings(context.settings, context.cwd);
  const analysis = analyze(services.program, settings);
  const namedEffects = namesIn(settings);
  const hasRestricted = hasLimit(settings);
  const hasRestrictedInside = hasLimitInside(settings);

  const functionNodeFor = (node: TSESTree.Node): FunctionNode | undefined => {
    const tsNode = services.esTreeNodeToTSNodeMap.get(node);
    return ts.isExpression(tsNode) || isFunctionDefinition(tsNode) ? tsNode : undefined;
  };
  const expressionFor = (node: TSESTree.Node): ts.Expression | undefined => {
    const tsNode = services.esTreeNodeToTSNodeMap.get(node);
    return ts.isExpression(tsNode) ? tsNode : undefined;
  };
  const isFunction = (node: TSESTree.Node): boolean => {
    const expression = expressionFor(node);
    return expression !== undefined && analysis.isFunction(expression);
  };
  const isFunctionOrClass = (node: TSESTree.Node): boolean => {
    const expression = expressionFor(node);
    return expression !== undefined && (analysis.isFunction(expression) || analysis.isClass(expression));
  };
  const explain = (node: TSESTree.Node, effect?: Effect): Explanation | undefined => {
    const functionNode = functionNodeFor(node);
    if (!functionNode) return undefined;
    if (effect) return analysis.explain(functionNode, effect);
    const [first] = inOrder(analysis.effectsOf(functionNode));
    return first && analysis.explain(functionNode, first);
  };
  const reason = (node: TSESTree.Node, effect?: Effect): string | undefined => {
    const explanation = explain(node, effect);
    return explanation && describe(explanation);
  };
  const effectsOf = (node: TSESTree.Node): Effect[] => {
    const functionNode = functionNodeFor(node);
    return functionNode ? analysis.effectsOf(functionNode) : ["unknown"];
  };

  /** The code of `<script setup>` runs for each component, and its imports still run once. */
  const runsOnImport = (statement: TSESTree.ProgramStatement): boolean =>
    statement.type === AST_NODE_TYPES.ImportDeclaration || !(isVueFile(context.filename) && isInSetup(context.sourceCode.text, statement.range[0]));

  /** What TypeScript reads of a `.vue` file does not start where the file does. */
  const offsetOf = (node: ts.Node): number => {
    const find = (part: ts.Node): number | undefined => {
      const found = ts.isIdentifier(part) ? services.tsNodeToESTreeNodeMap.get(part) : undefined;
      return found ? found.range[0] - part.getStart() : ts.forEachChild(part, find);
    };
    return find(node) ?? 0;
  };

  return {
    purityOf: (node) => {
      const functionNode = functionNodeFor(node);
      return functionNode ? analysis.purityOf(functionNode) : "unknown";
    },
    purityOfCall: (node) => analysis.purityOfCall(services.esTreeNodeToTSNodeMap.get(node) as Call),
    effectsOf,
    effectsBesides: (node, allowed) =>
      inOrder(effectsOf(node).filter((effect) => !allowed.includes(effect))).map((effect) => ({ effect, reason: reason(node, effect) ?? NOT_CHECKED })),
    namedEffects,
    reason,
    explain,
    importReason: (statement) => {
      if (!runsOnImport(statement)) return undefined;
      const node = services.esTreeNodeToTSNodeMap.get(statement);
      const [effect] = inOrder(analysis.effectsOfImport(node).filter(isAction));
      const explanation = effect && analysis.explainImport(node, effect);
      return explanation && describe(explanation);
    },
    importProblem: (statement, besides) => {
      if (!runsOnImport(statement)) return undefined;
      const node = services.esTreeNodeToTSNodeMap.get(statement);
      const found = besides && analysis.importEffectsBesides(node, besides.accepted, besides.imports);
      const effects = inOrder(found ? found.map(({ effect }) => effect) : analysis.effectsOfImport(node).filter(isAction));
      const [first] = effects;
      if (first === undefined) return undefined;
      const explanation = found ? found.find(({ effect }) => effect === first)?.explanation : analysis.explainImport(node, first);
      if (!explanation) return undefined;
      const { reason, help } = describeImport(explanation, effects, context.cwd);
      remember(reason, explanation);
      return { reason, help, effects };
    },
    restrictedIn: (call) => {
      if (!hasRestricted) return [];
      if (call.type === AST_NODE_TYPES.JSXOpeningElement ? settings.jsx === undefined : !(hasRestrictedInside || call.arguments.some(isFunctionOrClass))) return [];
      return analysis
        .restrictedIn(services.esTreeNodeToTSNodeMap.get(call) as RestrictingCall)
        .map(({ argument, promise, allow, found }) => ({
          ...(promise && { promise }),
          argument: services.tsNodeToESTreeNodeMap.get(argument) as TSESTree.Node,
          allow,
          others: inOrder(found.map(({ effect }) => effect)).map((effect) => {
            const explanation = found.find((item) => item.effect === effect)?.explanation;
            return { effect, reason: explanation ? describe(explanation) : NOT_CHECKED };
          }),
        }));
    },
    isFunction,
    refersTo: (node, functions) => {
      const expression = expressionFor(node);
      return expression !== undefined && analysis.refersTo(expression, functions);
    },
    tagProblem: (node, required) => {
      const functionNode = functionNodeFor(node);
      const explanation = functionNode && analysis.explainTag(functionNode, required);
      return explanation && { reason: describe(explanation), isCertain: explanation.effect !== "unknown" };
    },
    promiseProblem: (node) => {
      const expression = expressionFor(node);
      const explanation = expression && analysis.explainPromise(expression);
      return explanation && { reason: describe(explanation), isCertain: explanation.effect !== "unknown" };
    },
    tags: () => {
      const program = services.esTreeNodeToTSNodeMap.get(context.sourceCode.ast);
      return taggedIn(services.program, program).map(({ tag, list, comment, before, checked }) => {
        const mistake = list && mistakeIn(list, namedEffects);
        return {
        tag,
        ...(list && { list }),
        ...(mistake !== undefined && { mistake }),
        comment: comment + offsetOf(before),
        ...(checked && { checked: services.tsNodeToESTreeNodeMap.get(checked) }),
        };
      });
    },
    tagsRequiredBy: (call) =>
      analysis
        .tagsRequiredBy(services.esTreeNodeToTSNodeMap.get(call) as Call)
        .map(({ argument, ...required }) => ({ ...required, argument: services.tsNodeToESTreeNodeMap.get(argument) })),
    tagsLostAt: (node) => {
      const expression = expressionFor(node);
      return expression ? analysis.tagsLostAt(expression) : [];
    },
  };
};
