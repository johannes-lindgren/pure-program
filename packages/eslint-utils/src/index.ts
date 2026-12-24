import {
  analyze,
  describe,
  isComponent,
  isFunctionDefinition,
  isHook,
  isInSetup,
  isVueFile,
  nameNodeOf,
  readSettings,
  taggedIn,
  tagNamesIn,
  TAGS,
  type Call,
  type Effect,
  type Explanation,
  type FunctionList,
  type FunctionNode,
  type Purity,
  type PuritySettings,
  type Tag,
} from "@pure-program/analysis";
import { AST_NODE_TYPES, ESLintUtils, type TSESLint, type TSESTree } from "@typescript-eslint/utils";
import ts from "typescript";

export { tagNamesIn, TAGS };
export type { Tag, Effect, Explanation, FunctionList, Purity, PuritySettings };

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
  /** Whether an expression is a function. */
  isFunction(node: TSESTree.Node): boolean;
  /**
   * Whether an expression refers to one of these functions. A function that is
   * not exported, such as a state setter in React, can be listed by the name of
   * its type, which is `Dispatch`.
   */
  refersTo(node: TSESTree.Node, functions: FunctionList): boolean;
  /**
   * The name of a function that is a React component or hook, as a node.
   * Undefined if it is neither.
   */
  reactName(node: TSESTree.Node): { kind: "component" | "hook"; name: string; node: TSESTree.Node } | undefined;
  /** Whether the code around a function expects a `Pure<F>`. */
  requiresPure(node: TSESTree.Node): boolean;
  /** Why a function is not what a tag such as `@nothrow` says. Undefined if it is. */
  tagProblem(node: TSESTree.Node, tag: Tag): { reason: string; isCertain: boolean } | undefined;
  /** The tags in this file that are at a place where they mean something, with where their comment starts. */
  tags(): { tag: Tag; comment: number; checked?: TSESTree.Node }[];
  /** The arguments of a call that must be functions with a tag. */
  tagsRequiredBy(call: CallNode): { tag: Tag; argument: TSESTree.Node; isClear: boolean }[];
  /** The tags on parameters of a function that its callers cannot see, because of the type that is expected here. */
  tagsLostAt(node: TSESTree.Node): Tag[];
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

/** What makes a function not pure, with what says most about it first. */
const EFFECTS: readonly Effect[] = ["sideEffect", "throws", "readsMutable", "readsReactive", "unknown"];

/** Creates an ESLint rule that can ask whether functions are pure. */
export const createPurityRule = <MessageIds extends string, Options extends readonly unknown[] = []>({
  meta,
  create,
}: PurityRule<MessageIds, Options>): RuleModule<MessageIds, Options> => ({
  meta,
  defaultOptions: [] as unknown as Options,
  create: (context) => create(context, getPurityServices(context)),
});

/**
 * Gives an existing rule access to the purity map. All rules in a lint run
 * share one map per TypeScript program, and it is filled as they ask.
 *
 * Throws if typed linting is not set up, like `ESLintUtils.getParserServices`.
 */
export const getPurityServices = <MessageIds extends string, Options extends readonly unknown[]>(
  context: Readonly<TSESLint.RuleContext<MessageIds, Options>>,
): PurityServices => {
  const services = ESLintUtils.getParserServices(context);
  const analysis = analyze(services.program, readSettings(context.settings, context.cwd));

  const functionNodeFor = (node: TSESTree.Node): FunctionNode | undefined => {
    const tsNode = services.esTreeNodeToTSNodeMap.get(node);
    return ts.isExpression(tsNode) || isFunctionDefinition(tsNode) ? tsNode : undefined;
  };
  const expressionFor = (node: TSESTree.Node): ts.Expression | undefined => {
    const tsNode = services.esTreeNodeToTSNodeMap.get(node);
    return ts.isExpression(tsNode) ? tsNode : undefined;
  };
  const explain = (node: TSESTree.Node, effect?: Effect): Explanation | undefined => {
    const functionNode = functionNodeFor(node);
    if (!functionNode) return undefined;
    if (effect) return analysis.explain(functionNode, effect);
    for (const effect of EFFECTS) {
      const explanation = analysis.explain(functionNode, effect);
      if (explanation) return explanation;
    }
    return undefined;
  };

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
    effectsOf: (node) => {
      const functionNode = functionNodeFor(node);
      return functionNode ? analysis.effectsOf(functionNode) : ["unknown"];
    },
    reason: (node, effect) => {
      const explanation = explain(node, effect);
      return explanation && describe(explanation, context.cwd);
    },
    explain,
    importReason: (statement) => {
      const { text } = context.sourceCode;
      // This code runs for each component, and its imports still run once.
      const isSetup = isVueFile(context.filename) && isInSetup(text, statement.range[0]);
      if (isSetup && statement.type !== AST_NODE_TYPES.ImportDeclaration) return undefined;
      const node = services.esTreeNodeToTSNodeMap.get(statement);
      const explanation = analysis.explainImport(node, "sideEffect") ?? analysis.explainImport(node, "unknown");
      return explanation && describe(explanation, context.cwd);
    },
    isFunction: (node) => {
      const expression = expressionFor(node);
      return expression !== undefined && analysis.isFunction(expression);
    },
    refersTo: (node, functions) => {
      const expression = expressionFor(node);
      return expression !== undefined && analysis.refersTo(expression, functions);
    },
    reactName: (node) => {
      const tsNode = services.esTreeNodeToTSNodeMap.get(node);
      if (!ts.isFunctionLike(tsNode)) return undefined;
      const component = isComponent(tsNode);
      const name = component ?? isHook(tsNode);
      const nameNode = nameNodeOf(tsNode);
      if (name === undefined || !nameNode) return undefined;
      return {
        kind: component === undefined ? "hook" : "component",
        name,
        node: services.tsNodeToESTreeNodeMap.get(nameNode),
      };
    },
    requiresPure: (node) => {
      const functionNode = functionNodeFor(node);
      return functionNode !== undefined && analysis.requiresPure(functionNode);
    },
    tagProblem: (node, tag) => {
      const functionNode = functionNodeFor(node);
      const explanation = functionNode && analysis.explainTag(functionNode, tag);
      return explanation && { reason: describe(explanation, context.cwd), isCertain: explanation.effect !== "unknown" };
    },
    tags: () => {
      const program = services.esTreeNodeToTSNodeMap.get(context.sourceCode.ast);
      return taggedIn(services.program, program).map(({ tag, comment, before, checked }) => ({
        tag,
        comment: comment + offsetOf(before),
        ...(checked && { checked: services.tsNodeToESTreeNodeMap.get(checked) }),
      }));
    },
    tagsRequiredBy: (call) =>
      analysis
        .tagsRequiredBy(services.esTreeNodeToTSNodeMap.get(call) as Call)
        .map(({ tag, argument, isClear }) => ({ tag, argument: services.tsNodeToESTreeNodeMap.get(argument), isClear })),
    tagsLostAt: (node) => {
      const expression = expressionFor(node);
      return expression ? analysis.tagsLostAt(expression) : [];
    },
  };
};
