/**
 * Everything that knows about the TypeScript compiler API. Supporting
 * TypeScript 7 means writing another version of this file.
 */
import { createAnalyzer, EFFECTS, isAction, isNamed, type Effect, type FunctionFacts, type Host, type Purity } from "@pure-program/core";
import { isBuiltin } from "node:module";
import ts from "@pure-program/typescript";
import { createAcceptedSearch, type AcceptedImport } from "./accepted.js";
import type { Missing, Problem } from "./effect-files.js";
import { covers, effectsAllowedBy, type EffectList, type Requirement, type Tag } from "./effect-list.js";
import { hasEscapedBefore, keptBy } from "./escapes.js";
import { checkShapes } from "./shape.js";
import {
  callsWhatItGets,
  calleeOf,
  callsInside,
  changes,
  classOf,
  environmentOf,
  type Environment,
  functionsInside,
  functionsOf,
  hiddenValue,
  isCallable,
  isGlobalGetter,
  isRunInPlace,
  functionsRun,
  hasGiven,
  insideRun,
  scopedTo,
  keepsArguments,
  laterValue,
  directCallee,
  nameOf,
  givenToCallbacks,
  evaluate,
  isGuessed,
  listChangedBy,
  isNameOfProperty,
  mayHoldObject,
  mayBeFunction,
  passedBy,
  type Value,
  type Target,
  all as functionsIn,
  constructorOf,
  extendedBy,
  functionsInProps,
  isClass,
  renderedBy,
  restrictedIn,
  replacingDecorator,
  restrictedInJsx,
  passedAt,
  usesWhatItGets,
} from "./callees.js";
import { builtinIn, builtinOf, effectsIn, isInherits, isStatelessRegExp, objectsAt } from "./builtins.js";
import type { Place } from "./catalog.js";
import { createContext, type Context } from "./context.js";
import { effectsOfEntry, isInsideRunAt, isRunAt, mutatedBy } from "./effects.js";
import { mayReplaceThis, givesNewPrototypes, hasPrototypeOfOwner, mayChangeSharedPrototype, isDeferred, isModuleExports, isPrimitive, objectOfCall, ownersOf, referencesTo, type Run } from "./ownership.js";
import { assetEffect, importOf, isInert, topLevelStatement } from "./modules.js";
import { hiddenFunctionsIn, implicitCallsIn, iteratorsUsedIn, usesUpIterator } from "./implicit.js";
import { outerPromiseOf, isForeignPromise, cannotRun, handledForCallback, handledForCallee, handledForKept, isPlainAsync, isErrorCaught, isHandledFor, isRejectionCaught, mayBePromise, mayReject, type ErrorUnit } from "./errors.js";
import { accessOf, isBrowserVariable, isReactive, readsMutable, readsMutableObject } from "./reads.js";
import { canDivisionThrow, canThrow } from "./throws.js";
import { isOutOfTime, withTimeLimit } from "./time-limit.js";
import { isHookName, nameNodeOf } from "./react.js";
import {
  argumentsOf,
  assignmentTargets,
  bodyOf,
  isFunctionLiteral,
  isIndirect,
  isJavaScript,
  isPropertyOrElement,
  isStandardLibrary,
  isWithin,
  symbolOf,
  unwrap,
  type Call,
  decoratorsOf,
  mistakenForGlobal,
} from "./syntax.js";
import { callbackBeyond, changeOfArgument, givesBackArgument, isInsideArgument, isInsideThis, isTagged, mayUseInherited, outerCallbackIn, tagsLostAt, tagsOf, tagsRequiredBy, takesObjects, type RequiredTag } from "./tags.js";
import { isListed, type FunctionList, type Settings } from "./trust.js";
import { isPlainDefinition, isSetupCode, isUntyped, isVueFile, readVueFile, resolveVueFile } from "./vue.js";

/** JSX stands for a call, see `jsx` in the settings. */
export type RestrictingCall = ts.CallExpression | ts.NewExpression | ts.JsxOpeningLikeElement;

const isJsx = (node: ts.Node): node is ts.JsxOpeningLikeElement => ts.isJsxOpeningElement(node) || ts.isJsxSelfClosingElement(node);

export interface ProgramAnalysis {
  /** Purity of the function that the node defines or refers to. */
  purityOf(node: FunctionNode): Purity;
  /**
   * Purity of making a call: of the function that is called, and of the
   * functions that are passed to it.
   */
  purityOfCall(call: Call): Purity;
  /** Why a function does not do what a tag such as `@pure` says, or undefined if it does. */
  explainTag(node: FunctionNode, required: Requirement): Explanation | undefined;
  /** Why this promise can be rejected, or undefined if it never is. */
  explainPromise(expression: ts.Expression): Explanation | undefined;
  /** The arguments that must be functions with these tags, because the function that is called has them on its parameters. */
  tagsRequiredBy(call: Call): RequiredTag[];
  /** What a call passes that may only have some effects, because the settings limit it, and what else it does. */
  restrictedIn(call: RestrictingCall): { argument: ts.Expression; promise?: "passed" | "returned"; allow: readonly Effect[]; found: { effect: Effect; explanation: Explanation | undefined }[] }[];
  /** The tags on parameters that get lost, because the type that is expected of this function does not have them. */
  tagsLostAt(expression: ts.Expression): Requirement[];
  /** Everything that function does besides returning a value. */
  effectsOf(node: FunctionNode): Effect[];
  /** Whether the expression is a function. */
  isFunction(expression: ts.Expression): boolean;
  /** Whether the expression is a class. */
  isClass(expression: ts.Expression): boolean;
  /** Whether the expression, or the name of its type, refers to one of these. */
  refersTo(expression: ts.Expression, functions: FunctionList): boolean;
  /** Why that function has an effect, or undefined if it does not. */
  explain(node: FunctionNode, effect: Effect): Explanation | undefined;
  /** The same for the top-level statement around a node, which runs when its file is imported. */
  explainImport(node: ts.Node, effect: Effect): Explanation | undefined;
  /** Everything that this statement does. */
  effectsOfImport(node: ts.Node): Effect[];
  /**
   * What this statement does besides what is accepted: for all of it, and for some
   * imports. An import can also be further away, in a file that this one imports.
   */
  importEffectsBesides(node: ts.Node, accepted: readonly Effect[], imports: readonly AcceptedImport[]): { effect: Effect; explanation: Explanation | undefined }[];
}

export interface Explanation {
  effect: Effect;
  /** For code that runs on import, the imports that come before the calls. */
  imports?: string[];
  /** The calls that lead to the cause, as written in the code. */
  calls: string[];
  /** Whether the first of those calls, or the cause without one, is in a function that is passed on, and can run later. */
  isInCallback?: boolean;
  /** What the last function does, if it is not the last call itself. */
  cause?: {
    effect: Effect;
    code: string;
    isImport?: boolean;
    /** Whether a function changes the object, instead of the code itself. */
    isChange?: boolean;
    /** Whether it was not analyzed because of the time limit. */
    isOutOfTime?: boolean;
  };
  /** Why it is not known what a package does, as text to go after "which". */
  problem?: string;
  /** If that is because nothing is known about a library. There can be many functions with the same one, so an app can report it once. */
  missing?: Missing;
  /** Whether `problem` says where the effect of a library happens, so that the place of its import matters less. */
  isPlaced?: true;
  /** Where the last call or the cause is. */
  location?: { fileName: string; line: number; column: number };
}

/** An expression, or the definition of a function that is not an expression. */
export type FunctionNode = ts.Expression | FunctionDefinition;

type FunctionDefinition =
  | ts.FunctionDeclaration
  | ts.MethodDeclaration
  | ts.AccessorDeclaration
  | ts.ConstructorDeclaration;

export const isFunctionDefinition = (node: ts.Node): node is FunctionDefinition =>
  ts.isFunctionDeclaration(node) ||
  ts.isMethodDeclaration(node) ||
  ts.isAccessor(node) ||
  ts.isConstructorDeclaration(node);

const analyses = new WeakMap<ts.Program, Map<string, ProgramAnalysis>>();
const keys = new WeakMap<Settings, string>();

/** The settings as text. Each rule asks for each file, mostly with the same object. */
const keyOfSettings = (settings: Settings): string => {
  const key = keys.get(settings) ?? JSON.stringify(settings);
  keys.set(settings, key);
  return key;
};

/**
 * Rules run once per file; the analysis is shared by all files of a program
 * that have the same settings.
 */
export const analyze = (program: ts.Program, settings: Settings): ProgramAnalysis => {
  const bySettings = analyses.get(program) ?? new Map<string, ProgramAnalysis>();
  analyses.set(program, bySettings);

  const key = keyOfSettings(settings);
  const known = bySettings.get(key);
  if (known) return known;
  checkShapes(program, settings);
  const analysis = createAnalysis(createContext(program, settings));
  bySettings.set(key, analysis);
  return analysis;
};

const createAnalysis = (context: Context): ProgramAnalysis => {
  const { checker } = context;
  const { host, idOf, sitesOf, reachedFrom } = createHost(context);
  const analyzer = createAnalyzer(host);

  const targetsOf = (node: FunctionNode): readonly Target[] =>
    isFunctionDefinition(node) ? [{ kind: "function", declaration: node, isCreated: false }] : functionsOf(context, node);

  /** With `mayChangeArguments`, only what else it does counts, which includes changing `this`, unless that is fine too. */
  const targetId = (target: Extract<Target, { kind: "function" }>, mayChangeArguments: MayChange): number => {
    if (!mayChangeArguments) return idOf(target.declaration, target);
    const mayChangeThis = mayChangeArguments === "also this";
    const isOnOwnObject = !bodyOf(target.declaration) && (mayChangeThis || !builtinOf(context, target.declaration)?.mutates?.includes("this"));
    return idOf(target.declaration, { ...target, isOnOwnObject, mayChange: true, mayChangeInside: true, mayChangeThis });
  };

  const effectsOf = (target: Target, mayChangeArguments: MayChange = false): Effect[] => {
    if (target.kind === "function") return analyzer.effectsOf(targetId(target, mayChangeArguments));
    const allowed = target.kind === "parameter" && !target.isInside ? effectsAllowedBy(tagsOf(context, target.declaration)) : undefined;
    if (allowed) return [...allowed];
    return target.kind === "unresolved" || target.kind === "parameter" ? ["unknown"] : [];
  };

  const purityOfAll = (targets: readonly Target[]): Purity => purityOf(targets.flatMap((target) => effectsOf(target)));

  const purityOf = (found: readonly Effect[]): Purity => {
    if (found.length === 0) return "pure";
    return found.every((effect) => effect === "unknown") ? "unknown" : "impure";
  };

  const explain = (id: number, effect: Effect): Explanation | undefined => {
    const path = Array.from(analyzer.explain(id, effect));
    return path.length === 0 ? undefined : explainPath(path, effect, sitesOf(path.at(-1)!).effects.get(effect));
  };

  /** The path is from a function to the one that has the effect by itself, because of `cause`. */
  const explainPath = (path: readonly number[], effect: Effect, cause: ts.Node | undefined): Explanation => {
    const sites = path.slice(1).flatMap((callee, index) => {
      const site = sitesOf(path[index]!).calls.get(callee)!;
      // From a module to one of its statements is not a step in the code.
      return ts.isStatement(site) ? [] : [site];
    });
    const imports = sites.filter(isImported).map(codeOf);
    const called = cause && effect === "sideEffect" ? calledWith(cause) : undefined;
    if (called) sites.push(called);
    const { isOutOfTime: isLate } = sitesOf(path.at(-1)!);
    const site = cause ?? sites.at(-1);
    const isPromise = cause !== undefined && effect === "throws" && foreignPromises.has(cause);
    const first = sites[0] ?? cause;
    const { text: problem, missing, isPlaced }: Partial<Problem> = isPromise ? { text: `uses \`${codeOf(cause)}\`, a promise that can be rejected` } : ((effect === "unknown" || (cause && isImported(cause))) && !isLate && site && ts.isExpression(site) ? context.contextOf(site.getSourceFile()).problemOf(site, effect) : undefined) ?? {};
    return {
      effect,
      ...(problem !== undefined && { problem }),
      ...(missing && { missing }),
      ...(isPlaced && { isPlaced }),
      ...(imports.length > 0 && { imports }),
      calls: sites.filter((site) => !isImported(site)).map(codeOf),
      ...(first && ts.findAncestor(first.parent, ts.isFunctionLike) && { isInCallback: true }),
      ...(cause && !isPromise && { cause: { effect, code: codeOf(cause), ...(isImported(cause) && { isImport: true }), ...((isPassed(cause) || isUsedUp(cause)) && { isChange: true }), ...(isLate && { isOutOfTime: true }) } }),
      ...(site && { location: locationOf(site) }),
    };
  };

  const explainFunction = (node: FunctionNode, effect: Effect, mayChangeArguments: MayChange = false): Explanation | undefined => explainTargets(node, targetsOf(node), effect, mayChangeArguments);

  /** The same, if it is already known which functions it can be. */
  const explainTargets = (node: FunctionNode, targets: readonly Target[], effect: Effect, mayChangeArguments: MayChange = false): Explanation | undefined => {
    const target = targets.find((target) => effectsOf(target, mayChangeArguments).includes(effect));
    const problem = effect === "unknown" && !isFunctionDefinition(node) ? context.problemOf(node) : undefined;
    if (problem !== undefined && target && !(target.kind === "function" && bodyOf(target.declaration))) {
      return { effect, calls: [codeOf(node)], problem: problem.text, ...(problem.missing && { missing: problem.missing }), location: locationOf(node) };
    }
    // The code of a function that is passed is not known, so its tag tells.
    if (target?.kind === "parameter" && effect !== "unknown") return about(target.declaration, `may have the effect \`${effect}\`, according to the tag of \`${target.declaration.name.getText()}\``, effect);
    if (target?.kind !== "function") return target && { effect, calls: [], cause: { effect, code: codeOf(node), ...(isOutOfTime() && { isOutOfTime: true }) } };
    const explanation = explain(targetId(target, mayChangeArguments), effect);
    // For `arrayOf(isText)`, tell which of the two it is about.
    const isKept = !ts.isFunctionLike(node) && targets[0] !== target;
    const name = isKept ? nameNodeOf(target.declaration)?.getText() : undefined;
    return explanation && name !== undefined ? { ...explanation, calls: [name, ...explanation.calls] } : explanation;
  };

  const about = (site: ts.Node, problem: string, effect: Effect = "sideEffect"): Explanation => ({ effect, calls: [], problem, location: locationOf(site) });

  const changeAt = ({ site, isCertain }: { site: ts.Node; isCertain: boolean }): Explanation => {
    const code = codeOf(site);
    if (!isCertain) return about(site, `may change an argument with \`${code}\``, "unknown");
    const effect = "sideEffect";
    return { effect, calls: [], cause: { effect, code, isChange: true }, location: locationOf(site) };
  };

  /** What only a tag with a list asks for: that it does not change, or keep, any other arguments than those in the list. */
  const explainPlaces = (node: FunctionNode, target: Target, list: EffectList, mayChange: MayChange): Explanation | undefined => {
    if (target.kind === "parameter") {
      const lists = tagsOf(context, target.declaration).flatMap(({ list }) => list ?? []);
      return target.isInside || covers(tagsOf(context, target.declaration), { tag: "effects", list }) || lists.length === 0 ? undefined : about(target.declaration, `may change or keep other arguments, according to the tag of \`${target.declaration.name.getText()}\``);
    }
    if (target.kind !== "function") return undefined;
    const { declaration } = target;
    const parameters = declaration.parameters.filter(({ name }) => name.getText() !== "this");
    const at = (places: readonly Place[]): ts.ParameterDeclaration[] => (target.isBound ? [] : parameters.filter((parameter, index) => {
      // `(...both) => {}` for a function with two parameters gets both of them.
      const last = parameter.dotDotDotToken ? Math.max(index + 1, list.count ?? 0) : index + 1;
      return Array.from({ length: last - index }, (_, offset) => index + offset).every((place) => places.includes(place));
    }));
    if (!bodyOf(declaration)) {
      const { mutates = [], stores = [], escapes = [] } = builtinOf(context, declaration) ?? {};
      const isListed = (places: readonly Place[]) => (place: Place): boolean => !target.isBound && places.includes(place);
      if (!mutates.every(isListed(list.mutates))) return about(node, `may change an argument with \`${codeOf(node)}\``, "unknown");
      return (mutates.length > 0 ? [...stores, ...escapes] : escapes).every(isListed(list.escapes)) ? undefined : about(node, `may keep an argument with \`${codeOf(node)}\``, "unknown");
    }
    const effects = effectsOf(target);
    if (!effects.some(isAction)) return undefined;
    const reached = reachedFrom(targetId(target, mayChange));
    const change = changeOfArgument(context, declaration, () => reached, at(list.mutates), list.mutates.includes("this"));
    if (change) return changeAt(change);
    const mayKeep = new Set<ts.Node>([...at(list.escapes), ...(list.escapes.includes("this") ? [declaration] : [])]);
    for (const [source, site] of keptBy(context, declaration, reached, effectsOf(target, mayChange))) {
      if (!mayKeep.has(source)) return about(site, `keeps \`${ts.isParameter(source) ? codeOf(source.name) : "this"}\` after the call`);
    }
    return undefined;
  };

  const explainList = (node: FunctionNode, targets: readonly Target[], list: EffectList): Explanation | undefined => {
    // This stands for every change of something that the function did not create.
    const isAnyChangeFine = list.names.includes("sideEffect");
    const mayChange = isAnyChangeFine ? false : list.mutates.includes("this") ? "also this" : true;
    const found = new Set(targets.flatMap((target) => effectsOf(target, mayChange)).filter((effect) => !list.names.includes(effect)));
    const [first] = [...EFFECTS.filter((effect) => effect !== "unknown"), ...[...found].filter(isNamed), "unknown" as const].filter((effect) => found.has(effect));
    if (first) return explainFunction(node, first, mayChange);
    return isAnyChangeFine ? undefined : targets.map((target) => explainPlaces(node, target, list, mayChange)).find((explanation) => explanation);
  };

  const explainTag = (node: FunctionNode, required: Requirement): Explanation | undefined => {
    const { tag, list } = required;
    // A function that was passed in was checked where it was passed, if its parameter has the tag too.
    const targets = targetsOf(node).filter((target) => !(target.kind === "parameter" && !target.isInside && isTagged(context, target.declaration, required)));
    if (targets.length === 0) return undefined;
    for (const target of targets) {
      const outer = target.kind === "function" ? outerCallbackIn(context, target.declaration, required, node) : undefined;
      if (outer) return about(outer, `calls \`${outer.name.getText()}\`, a parameter without \`@${tag}\``, "unknown");
      const callback = target.kind === "function" ? callbackBeyond(context, target.declaration, required) : undefined;
      if (callback) return { ...about(callback, "may do more than that, according to its own tag"), calls: [callback.name.getText()] };
    }
    // A constructor does change `this`, but that is new.
    if (ts.isConstructorDeclaration(node) && !list) return explainForbidden(node, targets, true) ?? explainChange(node, targets);
    return list ? explainList(node, targets, list) : explainForbidden(node, targets, false);
  };

  /** How a function changes an argument. */
  const explainChange = (node: FunctionNode, targets: readonly Target[]): Explanation | undefined => {
    for (const target of targets) {
      if (target.kind !== "function") continue;
      if (!bodyOf(target.declaration) && builtinOf(context, target.declaration)?.mutates?.length) return about(node, `may change an argument with \`${codeOf(node)}\``, "unknown");
      const effects = effectsOf(target);
      const isHarmless = !effects.includes("sideEffect") && !effects.includes("unknown");
      const change = isHarmless ? undefined : changeOfArgument(context, target.declaration, () => reachedFrom(idOf(target.declaration, target)));
      if (change) return changeAt(change);
    }
    // Without objects, there is nothing to change.
    return targets.every((target) => target.kind === "function" && !takesObjects(context, target.declaration)) ? undefined : explainFunction(node, "unknown", false);
  };

  /** What makes a function not pure, with what says most about it first. */
  const explainForbidden = (node: FunctionNode, targets: readonly Target[], mayChange: MayChange): Explanation | undefined => {
    // An effect with a name is a side effect, whatever it stands for.
    const named = targets.flatMap((target) => effectsOf(target, mayChange)).filter(isNamed);
    for (const effect of new Set(EFFECTS.flatMap((effect) => (effect === "sideEffect" ? [effect, ...named] : [effect])))) {
      const explanation = explainFunction(node, effect, mayChange);
      if (explanation) return explanation;
    }
    return undefined;
  };

  /** Why a promise can be rejected. A value of another type cannot. */
  const explainPromise = (expression: ts.Expression): Explanation | undefined => {
    const type = checker.getTypeAtLocation(expression);
    if (!mayBePromise(checker, type) && (type.flags & (ts.TypeFlags.Any | ts.TypeFlags.Unknown | ts.TypeFlags.Instantiable)) === 0) return undefined;
    const id = idOf(unwrap(expression), { isThrowCaught: true });
    const explanation = explain(id, "throws") ?? explain(id, "unknown");
    return explanation ?? (mayBePromise(checker, type) ? undefined : about(expression, `is \`${codeOf(expression)}\`, of which the type does not tell whether it is a promise`, "unknown"));
  };

  /** Why functions throw right away, or why the promise that they return can be rejected. That is not told apart for each function without source. */
  const explainPart = (node: FunctionNode, targets: readonly Target[], part: "throws" | "rejects"): Explanation | undefined => {
    for (const target of targets) {
      if (target.kind === "function" && bodyOf(target.declaration)) {
        const id = idOf(target.declaration, { ...target, ...(part === "throws" ? { isPromiseCaught: true } : { isThrowCaught: true }) });
        const explanation = explain(id, "throws") ?? (part === "rejects" ? explain(id, "unknown") : undefined);
        if (explanation) return explanation;
        continue;
      }
      if (target.kind === "function" && builtinOf(context, target.declaration)?.errors?.[part] === false) continue;
      const explanation = explainTargets(node, [target], "throws") ?? (part === "rejects" ? explainTargets(node, [target], "unknown") : undefined);
      if (explanation) return explanation;
    }
    return undefined;
  };

  const limited = <T extends ts.Node, Rest extends unknown[], R>(answer: (node: T, ...rest: Rest) => R) =>
    (node: T, ...rest: Rest): R => withTimeLimit(node.getSourceFile(), context.settings.timeLimit, () => answer(node, ...rest));

  /** The function that stands for a statement at the top level, if it does anything. */
  const importIdOf = (node: ts.Node): number | undefined => {
    const statement = topLevelStatement(node);
    return statement && !isInert(statement) ? idOf(statement) : undefined;
  };

  const searchBesides = createAcceptedSearch({
    effectsOf: (id) => analyzer.effectsOf(id),
    factsOf: (id) => {
      const { effects } = host.facts(id);
      const { calls, effects: causes, imported = [], besidesImports = new Map() } = sitesOf(id);
      return { calls, effects, causes, imported, besidesImports };
    },
    importedBy: (node) => (isImported(node) ? (node as ts.StringLiteral) : undefined),
    isMissing: (specifier) => context.contextOf(specifier.getSourceFile()).problemOf(specifier)?.missing !== undefined,
  });

  return {
    purityOf: limited((node: FunctionNode) => purityOfAll(targetsOf(node))),
    purityOfCall: limited((call: Call) => {
      const callee = calleeOf(context, call);
      const passed = passedBy(context, call, callee).flatMap((passed) => [
        ...passed.methods.map(({ target }) => target),
        ...functionsRun(context, call, callee, passed),
        ...insideRun(context, call, callee, passed),
      ]);
      const given = givenToCallbacks(context, call, callee).flatMap(({ targets, by }) => (by === "callback" ? targets : []));
      return purityOf([
        ...callee.targets.flatMap((target) =>
          target.kind === "function"
            ? analyzer.effectsOf(idOf(target.declaration, { isCreated: true, isCalled: true, cannotThrow: !canThrow(context, builtinIn(context, call, target.declaration), call) }))
            : effectsOf(target),
        ),
        ...[...callee.captured, ...passed, ...given].flatMap((target) => effectsOf(target)),
      ]);
    }),
    isFunction: (expression) => isCallable(checker, expression),
    isClass: (expression) => isClass(checker, expression),
    refersTo: (expression, functions) => {
      const { aliasSymbol } = checker.getTypeAtLocation(expression);
      return (
        context.refersTo(expression, functions) || (aliasSymbol !== undefined && isListed(checker, aliasSymbol, functions))
      );
    },
    effectsOf: limited((node: FunctionNode) => [...new Set(targetsOf(node).flatMap((target) => effectsOf(target)))]),
    explain: limited((node: FunctionNode, effect: Effect) => explainFunction(node, effect)),
    explainTag: limited(explainTag),
    explainPromise: limited(explainPromise),
    tagsRequiredBy: (call) => tagsRequiredBy(context, call),
    restrictedIn: limited((call: RestrictingCall) =>
      (isJsx(call) ? restrictedInJsx(context, call) : restrictedIn(context, call)).map(({ argument, targets, created, promise, isPromiseApart, allow }) => {
        if (promise) {
          const explanation = allow.includes("throws") ? undefined : targets.length > 0 ? explainPart(argument, targets, "rejects") : explainPromise(argument);
          return { argument, promise: targets.length > 0 ? "returned" : "passed", allow, found: explanation ? [withEffect(explanation)] : [] };
        }
        const id = created && idOf(created, { isCreation: true });
        const all = id === undefined ? targets.flatMap((target) => effectsOf(target)) : analyzer.effectsOf(id);
        const isRejectedOnly = isPromiseApart && all.includes("throws") && !explainPart(argument, targets, "throws");
        const effects = new Set(all.filter((effect) => !allow.includes(effect) && !(isRejectedOnly && effect === "throws")));
        return { argument, allow, found: [...effects].map((effect) => ({ effect, explanation: id === undefined ? explainTargets(argument, targets, effect) : explain(id, effect) })) };
      }),
    ),
    tagsLostAt: (expression) => tagsLostAt(context, expression),
    explainImport: limited((node: ts.Node, effect: Effect) => {
      const id = importIdOf(node);
      return id === undefined ? undefined : explain(id, effect);
    }),
    effectsOfImport: limited((node: ts.Node) => {
      const id = importIdOf(node);
      return id === undefined ? [] : analyzer.effectsOf(id);
    }),
    importEffectsBesides: limited((node: ts.Node, accepted: readonly Effect[], imports: readonly AcceptedImport[]) => {
      const id = importIdOf(node);
      return id === undefined ? [] : searchBesides(id, accepted, imports).map(({ effect, path, cause }) => ({ effect, explanation: explainPath(path, effect, cause) }));
    }),
  };
};

const withEffect = (explanation: Explanation): { effect: Effect; explanation: Explanation } => {
  const { effect } = explanation;
  return { effect, explanation };
};

/** Whether changing what was passed to a function is fine, and changing `this`. */
type MayChange = boolean | "also this";

/** Whether this is the text in `import "text"`. */
const isImported = (node: ts.Node): boolean =>
  ts.isStringLiteral(node) &&
  (ts.isImportDeclaration(node.parent) ||
    ts.isExportDeclaration(node.parent) ||
    ts.isExternalModuleReference(node.parent) ||
    requiredBy(node.parent) === node);

/** What a function gets that runs without a call: `item` in `item instanceof Box`, and in `box.item = item` with a setter. */
const valueGivenTo = (node: ts.Node): ts.Expression | undefined => {
  if (ts.isBinaryExpression(node)) return node.operatorToken.kind === ts.SyntaxKind.InstanceOfKeyword ? node.left : undefined;
  const { parent } = node;
  return ts.isBinaryExpression(parent) && parent.left === node && parent.operatorToken.kind === ts.SyntaxKind.EqualsToken ? parent.right : undefined;
};

/** Whether this is an iterator that is used up here, as in `[...items]`. */
const isUsedUp = (node: ts.Node): boolean =>
  ((ts.isSpreadElement(node.parent) || ts.isForOfStatement(node.parent) || ts.isYieldExpression(node.parent)) && node.parent.expression === node) ||
  (ts.isNewExpression(node.parent) && node.parent.arguments?.some((argument) => argument === node) === true) ||
  (ts.isVariableDeclaration(node.parent) && node.parent.initializer === node) ||
  (ts.isBinaryExpression(node.parent) && node.parent.right === node);

const isPassed = (node: ts.Node): boolean =>
  ts.isCallExpression(node.parent) && !ts.isFunctionLike(node) && (node.parent.arguments.some((argument) => argument === node) || node.parent.expression === node);

/** What is called, for one of the arguments of a call. */
const calledWith = (node: ts.Node): ts.Expression | undefined =>
  (ts.isCallExpression(node.parent) || ts.isNewExpression(node.parent)) && node.parent.expression !== node && !ts.isFunctionLike(node) ? node.parent.expression : undefined;

const codeOf = (node: ts.Node): string => {
  if (isImported(node)) return (node as ts.StringLiteral).text;
  if (ts.isFunctionLike(node)) return "callback";
  const code = node.getText().replace(/\s+/g, " ");
  return code.length > 40 ? `${code.slice(0, 39)}…` : code;
};

const locationOf = (node: ts.Node): NonNullable<Explanation["location"]> => {
  const file = node.getSourceFile();
  const { line, character } = file.getLineAndCharacterOfPosition(node.getStart());
  return { fileName: file.fileName, line: line + 1, column: character + 1 };
};

export const createHost = (context: Context) => {
  const ids = new Map<Unit, Map<string, number>>();
  const functions: Variant[] = [];
  const sites = new Map<number, Sites>();

  const idOf: IdOf = (declaration, { isOnOwnObject = false, cannotThrow = false, isThrowCaught = false, isPromiseCaught = false, isExcepted = false, isCreated = false, isCalled = false, mayChange = false, mayChangeInside = false, mayChangeThis = false, isCreation = false, run, env } = {}) => {
    // These only matter to some functions. The others are analyzed once.
    const isFunction = ts.isFunctionLike(declaration) && hasBody(declaration);
    const isVariable = isFunction && callsInside(context.contextOf(declaration.getSourceFile()), declaration);
    const variant: Variant = {
      declaration,
      isOnOwnObject: isOnOwnObject && !hasBody(declaration),
      cannotThrow: cannotThrow && !hasBody(declaration),
      isThrowCaught: isThrowCaught && ((isFunction && !isPlainAsync(declaration)) || isPromiseUnit(declaration)),
      isPromiseCaught: isPromiseCaught && isFunction,
      isExcepted: isExcepted && !hasBody(declaration),
      isCreated: isCreated && isVariable,
      isCalled: isCalled && isVariable,
      mayChange: mayChange && isFunction,
      mayChangeInside: mayChangeInside && isFunction,
      mayChangeThis: mayChangeThis && isFunction,
      isCreation: isCreation && ts.isClassLike(declaration),
      ...(run && isFunction && { run }),
      ...(env && isFunction && { env }),
    };
    const { isOnOwnObject: isOwn, isExcepted: d, isCreated: a, isCalled: b, mayChange: c } = variant;
    const key = [isOwn, a, b, c, d, variant.mayChangeInside, variant.mayChangeThis, variant.isCreation, variant.cannotThrow, variant.isThrowCaught, variant.isPromiseCaught, variant.run ? `${variant.run.pos}-${variant.run.end}` : "", variant.env ? numberOf(variant.env) : ""].join();
    const known = ids.get(declaration) ?? new Map<string, number>();
    ids.set(declaration, known);
    let id = known.get(key);
    if (id === undefined) {
      id = functions.push(variant) - 1;
      known.set(key, id);
    }
    return id;
  };

  const answers = new Map<number, FunctionFacts>();
  const active = new Set<number>();
  const environments = new Map<Environment, number>();
  const numberOf = (env: Environment): number => {
    const number = environments.get(env) ?? environments.size;
    environments.set(env, number);
    return number;
  };
  /** While the facts are being looked for, nothing is known. */
  const isUnclear: IsUnclear = (id) => {
    const isOwn = (id: number): boolean => !active.has(id) && host.facts(id).effects.some(isAction);
    return isOwn(id) || (!active.has(id) && host.facts(id).callees.some(isOwn));
  };

  const host: Host = {
    facts: (id) => {
      const known = answers.get(id);
      if (known) return known;
      const called = functions[id];
      if (!called) throw new Error(`No function has the id ${id}`);
      active.add(id);
      try {
        const { facts, ...found } = factsOrUnknown(context.contextOf(called.declaration.getSourceFile()), idOf, isUnclear, called);
        sites.set(id, found);
        answers.set(id, facts);
        return facts;
      } finally {
        active.delete(id);
      }
    },
  };
  /** Only for functions that the host has given facts about. */
  const sitesOf = (id: number): Sites => sites.get(id)!;
  /** Everything that can run when this runs, which includes itself. */
  const reachedFrom = (id: number): ts.Node[] => {
    const reached = new Set([id]);
    // A set also goes through what is added on the way.
    for (const next of reached) {
      const { callees, caught = [] } = host.facts(next);
      for (const callee of [...callees, ...caught]) reached.add(callee);
    }
    return [...new Set([...reached].map((id) => functions[id]!.declaration))];
  };
  return { host, idOf, sitesOf, reachedFrom };
};

/**
 * Something that runs as a whole. For the core, these are all functions: a
 * module is a function that calls each of its statements.
 */
type Unit = ts.SignatureDeclaration | ts.SourceFile | ts.Statement | ts.ClassExpression | ts.Expression;

/** Whether this is about a promise that is passed to something, and not about a function. */
const isPromiseUnit = (unit: Unit): unit is ts.Expression => ts.isExpression(unit) && !ts.isFunctionLike(unit) && !ts.isClassLike(unit);

/** Where a promise is used that nothing is known about. */
const foreignPromises = new WeakSet<ts.Node>();

const hasBody = (unit: Unit): boolean => !ts.isFunctionLike(unit) || bodyOf(unit) !== undefined;

/** Whether this is `new` with a class of the language that has such a name. */
const isNewOf = ({ checker, program }: Context, expression: ts.Expression, names: RegExp): boolean => {
  const node = unwrap(expression);
  if (!ts.isNewExpression(node) || !ts.isIdentifier(node.expression) || !names.test(node.expression.text)) return false;
  const declarations = checker.getSymbolAtLocation(node.expression)?.declarations ?? [];
  return declarations.length > 0 && declarations.every((declaration) => isStandardLibrary(program, declaration));
};

interface Circumstances {
  /**
   * For functions without source: `push` on an own array is another function to
   * the core than `push` on any other.
   */
  isOnOwnObject?: boolean;
  /** For functions without source: `JSON.parse` can throw, but not for every argument. */
  cannotThrow?: boolean;
  /** For functions with source: whether errors that leave it are caught. Those of promises that nothing waits for are not. */
  isThrowCaught?: boolean;
  /** Whether it is handled if the promise that it returns is rejected. */
  isPromiseCaught?: boolean;
  /** For functions without source: `new Date()` reads the clock, and `new Date(0)` does not. */
  isExcepted?: boolean;
  /** Whether the functions inside objects that were passed to the functions around it are reported by their callers. */
  isCreated?: boolean;
  /** The same for what is passed to this function itself. */
  isCalled?: boolean;
  /** Whether this function may change the objects that are passed to it, because the caller created those. */
  mayChange?: boolean;
  /** To find what a function does besides changing its arguments: it may change what is inside of them too, but not `this`. */
  mayChangeInside?: boolean;
  /** Together with that, it may change `this` as well, and what is inside of it. */
  mayChangeThis?: boolean;
  /** What its parameters are in this call. */
  env?: Environment;
  /** For a class: this is about creating an object with it, instead of defining it. */
  isCreation?: boolean;
  /** What this call is a part of, if the function is defined in there and so can use its variables. */
  run?: Run;
}

interface Variant extends Required<Omit<Circumstances, "run" | "env">> {
  declaration: Unit;
  env?: Environment;
  run?: Run;
}

const isSameTarget = (a: Target, b: Target): boolean => a === b || (a.kind === "function" && b.kind === "function" && a.declaration === b.declaration);

/** Whether a function, or one that it calls itself, does something that is unknown or a side effect. */
type IsUnclear = (id: number) => boolean;

type IdOf = (declaration: Unit, circumstances?: Circumstances) => number;

/** What makes a function run: it is called, or something that is called runs it. */
interface Use {
  call: Call;
  as: "callee" | "callback";
  /** For a function that is kept by the one that is called, or passed: which functions those can be. */
  holders?: readonly Target[];
}

/** Where in a function the facts about it were found, to explain them. */
interface Sites {
  /** The first place where each callee is called or passed along. */
  calls: Map<number, ts.Node>;
  /** The first cause of each effect of the function itself. */
  effects: Map<Effect, ts.Node>;
  /** All effects that are from importing a library, each with that import. There can be more than one `require`. */
  imported?: { effect: Effect; specifier: ts.StringLiteral }[];
  /** If the first cause of an effect is such an import, the first one that is not. */
  besidesImports?: Map<Effect, ts.Node>;
  /** Whether it was left out because of the time limit. */
  isOutOfTime?: boolean;
}

/** TypeScript can fail on the JavaScript of a package. That should not stop linting, nor make a function pure. */
const factsOrUnknown = (context: Context, idOf: IdOf, isUnclear: IsUnclear, variant: Variant): { facts: FunctionFacts } & Sites => {
  try {
    // Reading an effect file takes no time.
    const isDescribed = ts.isFunctionLike(variant.declaration) && effectsIn(variant.declaration) !== undefined;
    const found = isOutOfTime() && !isDescribed ? undefined : factsOf(context, idOf, isUnclear, variant);
    if (found && (isDescribed || !isOutOfTime())) return found;
  } catch {
    // Handled below.
  }
  const facts: FunctionFacts = { callees: [], effects: ["unknown"] };
  return { facts, calls: new Map(), effects: new Map([["unknown", variant.declaration]]), isOutOfTime: isOutOfTime() };
};

const factsOf = (
  context: Context,
  idOf: IdOf,
  isUnclear: IsUnclear,
  { declaration: unit, isOnOwnObject, cannotThrow, isThrowCaught, isPromiseCaught, isExcepted, isCreated, isCalled, mayChange, mayChangeInside, mayChangeThis, isCreation, run: outerRun, env }: Variant,
): { facts: FunctionFacts } & Sites => {
  const { program, checker } = context;
  if (ts.isSourceFile(unit)) {
    const isTrustedName = (specifier: string, name: string): boolean => {
      const written = context.findWrittenFor(specifier, name, unit.fileName);
      return written?.effects.length === 0;
    };
    const isRun = (statement: ts.Statement): boolean =>
      !isInert(statement) && !(isUntyped(unit) && isPlainDefinition(statement, isTrustedName)) && !isSetupCode(statement);
    const calls = new Map(unit.statements.filter(isRun).map((statement) => [idOf(statement), statement]));
    return { facts: { callees: [...calls.keys()], effects: [] }, calls, effects: new Map() };
  }
  /** Where the variables are that belong to what runs. */
  const declaration = ts.isFunctionLike(unit) || (isCreation && ts.isClassLike(unit)) ? unit : unit.getSourceFile();
  if (ts.isFunctionLike(declaration) && !bodyOf(declaration)) {
    const builtin = builtinOf(context, declaration);
    const own = (isExcepted ? builtin?.unless?.find(({ effects }) => effects)?.effects : undefined) ?? builtin?.effects ?? ["unknown"];
    const facts: FunctionFacts = { callees: [], effects: [...own, ...(builtin?.mutates && !isOnOwnObject ? ["sideEffect" as const] : []), ...(canThrow(context, builtin) && !cannotThrow ? ["throws" as const] : [])] };
    return { facts, calls: new Map(), effects: new Map() };
  }

  let errorUnit: ErrorUnit = { node: unit, throws: isThrowCaught, rejects: isPromiseCaught };
  const calls = new Map<number, ts.Node>();
  /** The callees of which all errors are caught. */
  const caught = new Set<number>();
  const effects = new Map<Effect, ts.Node>();
  const imported: NonNullable<Sites["imported"]> = [];
  const besidesImports = new Map<Effect, ts.Node>();
  /** What this is a part of. Everything that was created since that began may be changed. */
  let run: Run = outerRun ?? declaration;
  const isOwn = (expression: ts.Expression): boolean => {
    const owners = ownersOf(context, run, expression, env);
    if (!owners) return mayChangeInside && ts.isFunctionLike(declaration) && (isInsideArgument(context, declaration, expression) || (mayChangeThis && isInsideThis(context, declaration, expression)));
    // Something outside may keep it by now.
    if (owners.size === 0 && ts.isFunctionLike(run) && hasEscapedBefore(context, run, expression)) return false;
    const mayChangeOwn = mayChange && (!mayChangeInside || mayChangeThis || ts.isConstructorDeclaration(declaration));
    return [...owners].every((source) => (source === declaration ? mayChangeOwn : mayChange && source.parent === declaration));
  };
  /** Whether changing an object is fine. For some, there is nothing that can be changed. */
  const isChangeable = (object: ts.Expression): boolean => isOwn(object) || (isPrimitive(checker, object) && !mayHoldObject(context, object) && !isGuessed(context, object)) || isStatelessRegExp(checker, object);
  /** Whether a function only changes objects that this run created, of those that a call passes. */
  const passesOwn = (call: Call, called: ts.SignatureDeclaration, isBound = false): boolean => {
    const calledContext = context.contextOf(called.getSourceFile());
    // A function of a package can change the prototype of what it gets.
    if (calledContext !== context && !givesNewPrototypes(context) && argumentsOf(call).some((argument) => mayBeFunction(context, argument)) && [...called.parameters].some((source) => changes(calledContext, called, source))) return false;
    if (isBound) return [called, ...called.parameters].every((source) => !changes(calledContext, called, source));
    // `new Box()` creates what is `this` in `function Box() { ... }`.
    const receiver = objectOfCall(call);
    if (changes(calledContext, called, called) && !ts.isNewExpression(call) && !(receiver && isOwn(receiver))) return false;
    return called.parameters.every((parameter, index) => {
      if (parameter.dotDotDotToken || !changes(calledContext, called, parameter)) return true;
      return passedAt(call, index)?.every((argument) => isChangeable(argument) && !mayChangeSharedPrototype(context, argument, calledContext, parameter)) === true;
    });
  };

  /** Whether nothing else has what is inside of the arguments, as in `sums([[1, 2], [3]])`. */
  const passesOnlyNew = (call: Call): boolean => {
    if (!ts.isCallExpression(call) || !ts.isIdentifier(unwrap(call.expression)) || isIndirect(call)) return false;
    const isFixed = (value: ts.Expression): boolean => isPrimitive(checker, value) && !mayHoldObject(context, value) && !isGuessed(context, value);
    const isNew = (value: ts.Expression): boolean => {
      const node = unwrap(value);
      if (ts.isArrayLiteralExpression(node)) return node.elements.every(isNew);
      if (ts.isObjectLiteralExpression(node)) return node.properties.every((property) => ts.isPropertyAssignment(property) && !ts.isComputedPropertyName(property.name) && property.name.text !== "__proto__" && isNew(property.initializer));
      if (ts.isNewExpression(node)) return isNewOf(context, node, /^(Map|Set)$/) && (node.arguments ?? []).every(isNew);
      const called = ts.isCallExpression(node) && ts.isIdentifier(unwrap(node.expression)) ? calleeOf(context, node).targets : [];
      if (called.length === 1) return called[0]!.kind === "function" && !called[0]!.isBound && bodyOf(called[0]!.declaration) !== undefined && givesBackArgument(context, called[0]!.declaration) && argumentsOf(node as ts.CallExpression).every(isNew);
      return isFixed(node);
    };
    // Most calls pass nothing with something inside, and then this does not matter.
    const hasInside = (value: ts.Expression): boolean => {
      const node = unwrap(value);
      const parts = ts.isArrayLiteralExpression(node) ? node.elements : ts.isObjectLiteralExpression(node) ? node.properties.flatMap((property) => (ts.isPropertyAssignment(property) ? [property.initializer] : [])) : [];
      return parts.some((part) => ts.isArrayLiteralExpression(unwrap(part)) || ts.isObjectLiteralExpression(unwrap(part)));
    };
    return call.arguments.some(hasInside) && call.arguments.every(isNew);
  };

  const addEffect = (effect: Effect, site: ts.Node): void => {
    if (isImported(site)) imported.push({ effect, specifier: site as ts.StringLiteral });
    else if (imported.some((other) => other.effect === effect) && !besidesImports.has(effect)) besidesImports.set(effect, site);
    if (!effects.has(effect)) effects.set(effect, site);
  };

  /** What happens to the errors of a function that is used in this way. */
  const handledFor = (called: ts.SignatureDeclaration, site: ts.Node, use: Use | undefined): Pick<ErrorUnit, "throws" | "rejects"> => {
    if (!use) {
      // `await` calls `then` later, and rejects its promise with the error.
      if (ts.isMethodDeclaration(called) && called.name.getText() === "then") return { throws: ts.isExpression(site) && isRejectionCaught(context, site, errorUnit), rejects: false };
      return { throws: isErrorCaught(context, site, errorUnit), rejects: ts.isGetAccessor(called) && isPropertyOrElement(site) && isRejectionCaught(context, site, errorUnit) };
    }
    if (!ts.isTaggedTemplateExpression(use.call) && cannotRun(context, use.call)) return { throws: true, rejects: true };
    const { call, as, holders } = use;
    if (!holders) return as === "callee" ? handledForCallee(context, call, called, errorUnit) : handledForCallback(context, call, site, called, errorUnit);
    return handledForKept(context, holders, as === "callee" ? handledForCallee(context, call, undefined, errorUnit) : handledForCallback(context, call, site, undefined, errorUnit));
  };

  /**
   * A function that calls what it gets can do something that is not known. Then
   * it is looked at again for this call, with the functions that are passed here.
   */
  const specificId = (called: ts.SignatureDeclaration, circumstances: Circumstances, use: Use | undefined): number | undefined => {
    // Within such a call, others are not looked at in this way, since functions that call each other could go on forever.
    if (env || use?.as !== "callee" || !circumstances.isCalled || !bodyOf(called)) return undefined;
    const specific = isUnclear(idOf(called, circumstances)) ? environmentOf(context, use.call, called) : undefined;
    const id = specific && idOf(called, { ...circumstances, env: specific });
    return id !== undefined && !isUnclear(id) ? id : undefined;
  };

  /**
   * For a function that another one returned: whether it does nothing else than
   * calling others, with what was passed to that other function. What it keeps
   * and calls is then a part of it, together with what those functions get.
   */
  const isKnownWithKept = ({ targets, captured }: Value, call: Call): boolean => {
    const [target] = targets;
    if (captured.length === 0 || env || targets.length !== 1 || target?.kind !== "function" || !target.env || target.isBound || !bodyOf(target.declaration)) return false;
    const isPart = isWithin(target.declaration, run) && !isDeferred(target.declaration);
    const handled = handledFor(target.declaration, call, { call, as: "callee" });
    const id = idOf(target.declaration, { isCalled: true, env: target.env, isThrowCaught: handled.throws, isPromiseCaught: handled.rejects, ...(isPart && { run }) });
    if (isUnclear(id)) return false;
    calls.set(id, call);
    return true;
  };

  /** Whether this is a function that was passed to one around the unit, or that calls one. */
  const isFromCaller = (target: Target, unit: ts.Expression): boolean => {
    if (target.kind === "parameter") return !isWithin(target.declaration, unit) && !isTagged(context, target.declaration, { tag: "noThrow" }, true);
    return target.kind === "function" && outerCallbackIn(context, target.declaration, { tag: "noThrow" }, unit) !== undefined;
  };

  /** Assumes that what was passed to this function is pure, if the function that passes it reports it. */
  const addTarget = (target: Target, site: ts.Node, circumstances: Circumstances, use?: Use): void => {
    if (target.kind === "unresolved") addEffect("unknown", site);
    // Nothing checks what a function that was passed does to this promise, unless its parameter has a tag.
    if (isPromiseUnit(unit) && isFromCaller(target, unit) && !(use && (use.as === "callee" ? isRejectionCaught(context, use.call, errorUnit) : handledForCallback(context, use.call, site, undefined, errorUnit).rejects))) addEffect("unknown", site);
    if (target.kind === "parameter" && target.isInside && !target.isElement) {
      const isOwn = target.declaration.parent === declaration;
      const isReported = isOwn ? isCalled : isCreated && !isWithin(target.declaration, declaration);
      if (!isReported) addEffect("unknown", site);
    }
    if (target.kind !== "function") return;
    // As a part of this function, it can change this function's variables.
    const scoped = scopedTo(target.declaration, target.env);
    const given = hasGiven(scoped) ? scoped : undefined;
    if (!given && isRunInPlace(target.declaration) && isWithin(target.declaration, declaration)) {
      visitFunction(target.declaration);
      return;
    }
    // A function that is defined in this one gets what this one gets.
    const isShared = isCreated && isCalled;
    const isPart = isWithin(target.declaration, run) && !isDeferred(target.declaration);
    const handled = handledFor(target.declaration, site, use);
    const all: Circumstances = { ...circumstances, isThrowCaught: handled.throws, isPromiseCaught: handled.rejects, isCreated: target.isCreated || isShared, ...(given && { env: given }), ...(isPart && run !== target.declaration && { run }) };
    const id = specificId(target.declaration, all, use) ?? idOf(target.declaration, all);
    if (calls.has(id) && !caught.has(id)) return;
    if (!bodyOf(target.declaration) && (use ? isHandledFor(context, use.call, target.declaration, handled) : handled.throws)) caught.add(id);
    else if (caught.delete(id)) calls.set(id, site);
    if (!calls.has(id)) calls.set(id, site);
  };

  /** Adds everything that can run when this expression is called. */
  const addCallees = (targets: readonly Target[], site: ts.Expression, circumstances: Circumstances = {}, use?: Use): void => {
    const { reactive, react } = context.settings;
    const isTracked = reactive?.functions && context.refersTo(site, reactive.functions);
    if (isTracked || (react && isTrustedHook(site, targets))) addEffect("readsReactive", site);
    else for (const target of targets) addTarget(target, site, circumstances, use);
  };

  /** What a person wrote about a hook says more than its name. */
  const isTrustedHook = (expression: ts.Expression, targets: readonly Target[]): boolean => isForeignHook(expression, targets) && context.findWritten(expression) === undefined;

  const addImport = (specifier: ts.StringLiteral, hasNames: boolean): void => {
    const module = context.findModule(specifier);
    const written = context.findWrittenImport(specifier, module);
    if (written) {
      for (const effect of effectsOfEntry(written)) addEffect(effect, specifier);
      return;
    }
    const described = context.findImportEffects(specifier);
    if (described) {
      for (const effect of described) addEffect(effect, specifier);
      return;
    }
    if (module) {
      if (!module.fileName.endsWith(".json")) calls.set(idOf(module), specifier);
      return;
    }
    // Modules that come with a platform only do something when they are used.
    if (isBuiltin(specifier.text) || specifier.text.startsWith("cloudflare:")) return;
    const effect = assetEffect(specifier.text, hasNames);
    if (effect !== "none") addEffect(effect, specifier);
  };

  /** `set run(f) { f(); }`: nothing passes the function on in a call, so nothing else reports what it does. */
  const callsGiven = (called: ts.SignatureDeclaration): boolean => bodyOf(called) !== undefined && called.parameters.length > 0 && callsWhatItGets(context.contextOf(called.getSourceFile()), called);

  const addImplicitCalls = (node: ts.Node): void => {
    for (const found of hiddenFunctionsIn(context, node)) {
      const { targets, captured } = hiddenValue(context, found);
      for (const target of [...targets, ...captured]) {
        // The object is new, but what a setter gets may not be.
        const mayChange =
          target.kind === "function" &&
          target.declaration.parameters.every((parameter) => !changes(context.contextOf(target.declaration.getSourceFile()), target.declaration, parameter));
        // There is no telling what a setter gets. `then` gets functions that JavaScript makes.
        if (target.kind === "function" && found.name !== "then" && callsGiven(target.declaration)) addEffect("unknown", found.site);
        addTarget(target, found.site, { mayChange });
      }
    }
    for (const { declaration: called, object } of implicitCallsIn(context, node)) {
      const site = object ?? node;
      if (!called || keepsArguments(context, node, called)) {
        addTarget({ kind: "unresolved" }, site, {});
        continue;
      }
      if (!ts.isAwaitExpression(node) && callsGiven(called)) addEffect("unknown", site);
      const target: Target = { kind: "function", declaration: called, isCreated: false };
      const calledContext = context.contextOf(called.getSourceFile());
      const given = valueGivenTo(node);
      const mayChange =
        (!changes(calledContext, called, called) || (object !== undefined && isOwn(object))) &&
        called.parameters.every((parameter) => !changes(calledContext, called, parameter) || (given !== undefined && isChangeable(given)));
      addTarget(target, isPropertyOrElement(node) ? node : site, { mayChange });
    }
  };

  /** What JSX does is what the function does that it stands for, if the settings say which one that is. */
  const addJsx = (node: ts.JsxOpeningLikeElement | ts.JsxOpeningFragment): void => {
    if (context.settings.jsx === undefined) return;
    const entry = context.findJsx(node);
    const site = isJsx(node) ? node.tagName : node;
    if (!entry) return addEffect("unknown", site);
    for (const effect of effectsOfEntry(entry)) addEffect(effect, site);
    // The props are a new object.
    if (mutatedBy(entry).some((place) => place !== 1)) addEffect("sideEffect", site);
    if (!isJsx(node)) return;
    if (isRunAt(entry, 0) !== false) {
      const { targets, classes } = renderedBy(context, node, env);
      for (const target of targets) addTarget(target, site, {});
      for (const created of classes) calls.set(idOf(created, { isCreation: true }), site);
    }
    if (isRunAt(entry, 1) !== false || isInsideRunAt(entry, 1) !== false) for (const target of functionsInProps(context, node, env)) addTarget(target, site, {});
  };

  /** What `new` does with a class of the project. */
  const addCreation = (created: ts.ClassLikeDeclaration): void => {
    addDecorated(created);
    const [constructor] = created.members.filter(ts.isConstructorDeclaration).filter(bodyOf);
    const site = created.name ?? created;
    if (constructor) {
      const mayChange = constructor.parameters.every((parameter) => !changes(context, constructor, parameter));
      calls.set(idOf(constructor, { mayChange }), site);
      return;
    }
    for (const member of created.members) if (isInitializedField(member)) visitField(member, false);
    const base = extendedBy(created);
    if (!base) return;
    const found = classOf(checker, base);
    if (found && !found.getSourceFile().isDeclarationFile) calls.set(idOf(found, { isCreation: true }), base);
    else addCallees(functionsIn(constructorOf(context, base)), base);
  };

  /** For a function, class or field that runs: a decorator can have put something else there. */
  const addDecorated = (node: ts.Node): void => {
    const decorator = replacingDecorator(context, node);
    if (decorator) addEffect("unknown", decorator.expression);
  };

  const visited = new Set<ts.Node>();
  const visitFunction = (node: ts.SignatureDeclaration): void => {
    if (visited.has(node)) return;
    visited.add(node);
    const current = run;
    // The import of a module does not wait for these.
    if (ts.isSourceFile(run) && ts.isFunctionLike(node) && isDeferred(node)) run = node;
    for (const parameter of node.parameters) visit(parameter);
    const body = bodyOf(node);
    if (body) visit(body);
    run = current;
  };

  /** For a class without a constructor. An object can be created in more than one place, and errors may only be caught in some. */
  const visitField = (field: ts.PropertyDeclaration & { initializer: ts.Expression }, isCaught: boolean): void => {
    if (visited.has(field) || (isCaught && visited.has(field.initializer))) return;
    visited.add(isCaught ? field.initializer : field);
    addDecorated(field);
    const outer = errorUnit;
    errorUnit = { node: field, throws: isCaught, rejects: false };
    visit(field.initializer);
    errorUnit = outer;
  };

  const file = unit.getSourceFile();
  const mistaken = isVueFile(file.fileName) ? new Set<string>() : mistakenForGlobal(program, file);
  const visit = (node: ts.Node): void => {
    // Defining a function does not run it. It gets its own facts when called.
    if (ts.isFunctionLike(node)) {
      decoratorsOf(node).forEach(visit);
      if (node.name && ts.isComputedPropertyName(node.name)) visit(node.name);
      return;
    }
    // The same goes for a class, except for its static parts.
    if (isInitializedField(node)) {
      decoratorsOf(node).forEach(visit);
      visit(node.name);
      return;
    }
    if (ts.isIdentifier(node) && mistaken.has(node.text) && !isNameOfProperty(node)) addEffect("unknown", node);
    if (isJsx(node) || ts.isJsxOpeningFragment(node)) addJsx(node);
    if (ts.isPropertyDeclaration(node)) addDecorated(node);
    // `class Box extends Base {}`, with a decorator that gives another `Base`.
    const extended = ts.isClassLike(node) ? extendedBy(node) : undefined;
    const base = extended && classOf(checker, extended);
    if (base) addDecorated(base);
    if (ts.isDecorator(node)) addCallees(functionsOf(context, node.expression), node.expression);
    const required = requiredBy(node);
    if (required) {
      addImport(required, true);
      return;
    }
    if ((ts.isCallExpression(node) || ts.isNewExpression(node) || ts.isTaggedTemplateExpression(node)) && !(ts.isExpression(node) && isGlobalGetter(node))) {
      const callee = ts.isTaggedTemplateExpression(node) ? node.tag : node.expression;
      // Only what a described function gives has to be followed here. The callers report the rest.
      const given = hasGiven(env) ? env : undefined;
      // Rules look at this call without knowing that a function in it may only have some effects.
      if (given && !ts.isTaggedTemplateExpression(node) && restrictedIn(context, node, given).length > restrictedIn(context, node).length) addEffect("unknown", callee);
      const literal = unwrap(callee);
      const value = calleeOf(context, node, env);
      const created = ts.isNewExpression(node) ? node.expression : node.kind === ts.SyntaxKind.CallExpression && callee.kind === ts.SyntaxKind.SuperKeyword ? extendedBy(ts.findAncestor(node, ts.isClassLike)) : undefined;
      const fields = created && fieldsWithoutConstructor(checker, created);
      const createdClass = fields && classOf(checker, created);
      if (createdClass) addDecorated(createdClass);
      if (isFunctionLiteral(literal)) visitFunction(literal);
      else if (fields) for (const field of fields) visitField(field, isErrorCaught(context, node, errorUnit));
      else {
        for (const target of value.targets) {
          const mayChange =
            target.kind === "function" && bodyOf(target.declaration) !== undefined && passesOwn(node, target.declaration, target.isBound);
          const isGivingParent = target.kind === "function" && isInherits(context, target.declaration);
          const isAllowed = (places: readonly Place[] = [], rest?: number): boolean =>
            objectsAt(node, places, rest).every((object) => object && isChangeable(object) && (!isGivingParent || hasPrototypeOfOwner(context, run, object, node)));
          const changedList = target.kind === "data" ? listChangedBy(node as Call) : undefined;
          if (changedList && !isChangeable(changedList)) addEffect("sideEffect", callee);
          const builtin = target.kind === "function" && !target.isBound ? builtinIn(context, node, target.declaration) : undefined;
          // Name what it changes, and not only the function that does.
          if (builtin?.described) for (const object of objectsAt(node, builtin.mutates ?? [], builtin.rest)) if (!object || !isChangeable(object)) addEffect("sideEffect", object ?? callee);
          const isOnOwnObject = builtin !== undefined && isAllowed(builtin.mutates, builtin.rest);
          addCallees([target], callee, { isOnOwnObject, cannotThrow: !canThrow(context, builtin, node), isExcepted: target.kind === "function" && builtin !== undefined && builtin.effects !== builtinOf(context, target.declaration)?.effects, isCalled: true, mayChange, mayChangeInside: mayChange && target.kind === "function" && !target.isBound && passesOnlyNew(node) && !mayUseInherited(context, target.declaration) }, { call: node, as: "callee" });
        }
        // What it keeps was looked at together with it, if that was possible.
        const isSeen = isKnownWithKept(value, node) ? isOnlyCalledBy(context, value.targets[0]!) : () => false;
        addCallees(value.captured.filter((target) => !isSeen(target)), callee, {}, { call: node, as: "callee", holders: value.targets });
      }

      const { react, reactive } = context.settings;
      // For the hooks in the settings, such as `useMemo`, their entry tells it.
      const isLater = react && isTrustedHook(callee, value.targets) && !context.refersTo(callee, reactive?.functions ?? {});
      const asCallback: Use = { call: node, as: "callback" };
      if (!isLater) {
        for (const { data, targets, by } of givenToCallbacks(context, node, value)) if (by === "callback") for (const target of targets) addTarget(target, data, {}, asCallback);
      }
      for (const passed of isLater ? [] : passedBy(context, node, value, given)) {
        const { argument, isCalled, methods } = passed;
        for (const { target, object } of methods) {
          const mayChange = object !== undefined && isChangeable(object);
          // It is not known here what the method gets from the function that calls it.
          if (target.kind === "function" && usesWhatItGets(context.contextOf(target.declaration.getSourceFile()), target.declaration)) addTarget(target, argument, {}, asCallback);
          else addTarget(target, argument, { isCalled: true, isOnOwnObject: mayChange, mayChange }, asCallback);
        }
        const { targets: holders } = evaluate(context, argument);
        /** `run(arrayOf(isText))` also runs `isText`, but not by itself. */
        const useOf = (target: Target): Use => (holders.length === 0 || holders.some((holder) => isSameTarget(holder, target)) ? asCallback : { ...asCallback, holders });
        for (const target of insideRun(context, node, value, passed, given)) addTarget(target, argument, {}, asCallback);
        if (!isCalled) continue;
        const literal = unwrap(argument);
        const functions = functionsRun(context, node, value, passed, given);
        if (isFunctionLiteral(literal)) visitFunction(literal);
        for (const target of functions) if (target.kind !== "function" || target.declaration !== literal) addCallees([target], argument, {}, useOf(target));
      }
    }
    if (ts.isThrowStatement(node) && !cannotRun(context, node) && !isErrorCaught(context, node, errorUnit)) addEffect("throws", node.expression);
    if (ts.isBinaryExpression(node) && canDivisionThrow(checker, node) && !isErrorCaught(context, node, errorUnit)) addEffect("throws", node);
    if (ts.isNewExpression(node) && !isRejectionCaught(context, node, errorUnit) && mayReject(context, node)) addEffect("throws", node);
    if ((ts.isIdentifier(node) || isPropertyOrElement(node)) && isForeignPromise(context, node, errorUnit)) {
      foreignPromises.add(node);
      addEffect("throws", node);
    }
    const promise = isPromiseUnit(unit) && ts.isIdentifier(node) ? outerPromiseOf(context, node, errorUnit) : undefined;
    if (promise) calls.set(idOf(promise, { isThrowCaught: true }), node);
    // Every name in it can be a property of the object, with a getter.
    if (ts.isWithStatement(node)) addEffect("unknown", node.expression);
    addImplicitCalls(node);
    // `class Box extends Base { size = 1 }`, with a base that gives an object that was there already.
    if (ts.isClassLike(node) && node.members.some((member) => ts.isPropertyDeclaration(member) && !(ts.getCombinedModifierFlags(member) & ts.ModifierFlags.Static)) && mayReplaceThis(context, node)) addEffect("sideEffect", node);
    for (const target of assignmentTargets(node)) {
      const node = unwrap(target);
      const isExport = ts.isSourceFile(declaration) && isJavaScript(declaration) && isModuleExports(node);
      const isInside =
        isExport || (isPropertyOrElement(node) ? isOwn(node.expression) : isLocalVariable(checker, node, run) || isOwnReplacement(context, node));
      if (!isInside) addEffect("sideEffect", target);
    }
    for (const iterator of iteratorsUsedIn(context, node)) if (!isChangeable(iterator)) addEffect("sideEffect", iterator);
    // There is no telling whose iterator that is.
    if (usesUpIterator(context, node)) addEffect("unknown", node);
    if (isHiddenLeftIn(context, node)) addEffect("unknown", node);
    if (isPropertyOrElement(node) && isReactive(context, node.expression)) addEffect("readsReactive", node);
    if (ts.isIdentifier(node) && readsMutable(context, node, run)) addEffect("readsMutable", isBrowserVariable(context, node) ? accessOf(node) : node);
    if (ts.isPropertyAccessExpression(node) && readsMutableObject(context, node)) addEffect("readsMutable", node);
    ts.forEachChild(node, visit);
  };
  if (ts.isFunctionLike(unit)) {
    addDecorated(unit);
    if (ts.isClassLike(unit.parent)) addDecorated(unit.parent);
    visitFunction(unit);
    if (ts.isConstructorDeclaration(unit)) {
      // These run too, but are not part of the constructor's body.
      for (const member of unit.parent.members.filter(isInitializedField)) {
        addDecorated(member);
        visit(member.initializer);
      }
    }
  } else if (isCreation && ts.isClassLike(unit)) {
    addCreation(unit);
  } else {
    const isTyped = !isUntyped(unit.getSourceFile());
    const imported = ts.isStatement(unit) ? importOf({ ...(isTyped && { checker }), options: program.getCompilerOptions() }, unit) : undefined;
    if (imported) addImport(imported.specifier, imported.hasNames);
    else if (!isTyped) addEffect("unknown", unit);
    else if (!ts.isImportDeclaration(unit) && !ts.isExportDeclaration(unit)) visit(unit);
  }

  const facts: FunctionFacts = {
    callees: [...calls.keys()].filter((id) => !caught.has(id)),
    caught: [...caught],
    effects: [...effects.keys()],
  };
  return { facts, calls, effects, ...(imported.length > 0 && { imported, besidesImports }) };
};

/**
 * What `new C()` runs if neither `C` nor the classes that it extends have a
 * constructor. Undefined if there is one, or if a class is not found.
 */
const fieldsWithoutConstructor = (checker: ts.TypeChecker, expression: ts.Expression): (ts.PropertyDeclaration & { initializer: ts.Expression })[] | undefined => {
  const node = unwrap(expression);
  const declaration = classOf(checker, expression);
  if (!declaration || declaration.getSourceFile().isDeclarationFile) return undefined;
  if (declaration.members.some(ts.isConstructorDeclaration)) return undefined;
  const own = declaration.members.filter(isInitializedField);
  const base = extendedBy(declaration);
  if (!base) return own;
  const inherited = fieldsWithoutConstructor(checker, base);
  return inherited && [...inherited, ...own];
};

/**
 * Whether this is an object of a library that can have a `toString` or getter
 * with an effect. A function of a library has an entry of its own.
 */
const isHiddenLeftIn = (context: Context, node: ts.Node): boolean => {
  if ((!ts.isIdentifier(node) && !ts.isPropertyAccessExpression(node)) || ts.isPartOfTypeNode(node)) return false;
  const { parent } = node;
  // Only the whole of `library.colors.red` counts.
  if (ts.isPropertyAccessExpression(parent)) return false;
  if ((ts.isCallExpression(parent) || ts.isNewExpression(parent)) && parent.expression === node) return false;
  return isLeftIn(context, node);
};

const isLeftIn = (context: Context, node: ts.Expression): boolean => {
  if (context.hiddenIn(node).length > 0) return true;
  // `const { red } = colors`
  const variable = ts.isIdentifier(node) ? symbolOf(context.checker, node)?.valueDeclaration : undefined;
  const definition = variable && ts.findAncestor(variable, (part) => (ts.isVariableDeclaration(part) ? true : ts.isBindingElement(part) || ts.isObjectBindingPattern(part) || ts.isArrayBindingPattern(part) ? false : "quit"));
  const value = definition && ts.isVariableDeclaration(definition) && definition.initializer && !isWithin(node, definition) ? unwrap(definition.initializer) : undefined;
  return value !== undefined && (ts.isIdentifier(value) || ts.isPropertyAccessExpression(value)) && isLeftIn(context, value);
};

/** The module in `require("module")`, in JavaScript. */
const requiredBy = (node: ts.Node): ts.StringLiteral | undefined => {
  if (!ts.isCallExpression(node) || !ts.isIdentifier(node.expression) || node.expression.text !== "require") return undefined;
  const [specifier] = node.arguments;
  return specifier && ts.isStringLiteral(specifier) && isJavaScript(node.getSourceFile()) ? specifier : undefined;
};

/** Whether this is a hook that is not part of the project, so that others have to make sure that it is pure. */
const isForeignHook = (expression: ts.Expression, [target]: readonly Target[]): boolean => {
  const node = unwrap(expression);
  const name = ts.isPropertyAccessExpression(node) ? node.name : node;
  if (!ts.isIdentifier(name) || !isHookName(name.text)) return false;
  if (target?.kind !== "function" || effectsIn(target.declaration)) return true;
  const file = target.declaration.getSourceFile();
  return file.isDeclarationFile || file.fileName.includes("/node_modules/");
};

const isLocalVariable = (
  checker: ts.TypeChecker,
  target: ts.Expression,
  declaration: Run,
): boolean => {
  const node = unwrap(target);
  if (!ts.isIdentifier(node)) return false;
  // What is assigned is the variable, also if it held a module: `let React = require("react")`.
  const symbol = checker.getSymbolAtLocation(node);
  const variable = symbol?.declarations?.find(ts.isVariableDeclaration);
  return ts.findAncestor(variable ?? symbolOf(checker, node)?.valueDeclaration, (ancestor) => ancestor === declaration) !== undefined;
};

/**
 * Whether a function that was passed to the one around a closure is only called
 * there, and not passed on, so that the calls of it tell everything.
 */
const isOnlyCalledBy = (context: Context, closure: Target): ((kept: Target) => boolean) => {
  const env = closure.kind === "function" ? closure.env : undefined;
  const isCalled = (reference: ts.Identifier): boolean => {
    // A function inside of the closure does not know what was passed.
    if (ts.findAncestor(reference, ts.isFunctionLike) !== (closure as { declaration?: ts.Node }).declaration) return false;
    let node: ts.Node = reference;
    for (;;) {
      const { parent } = node;
      const isPart = ts.isParenthesizedExpression(parent) || (isPropertyOrElement(parent) && parent.expression === node) || (ts.isBinaryExpression(parent) && parent.operatorToken.kind === ts.SyntaxKind.CommaToken && parent.right === node);
      if (!isPart) break;
      node = parent;
    }
    const { parent } = node;
    if (!ts.isCallExpression(parent)) return false;
    if (parent.expression === node) return true;
    // `var __getOwnPropNames = Object.getOwnPropertyNames`, which bundlers write, only gives names too.
    const callee = node === reference ? directCallee(context.contextOf(parent.getSourceFile()), parent) : undefined;
    return callee !== undefined && isStandardLibrary(context.program, callee) && /^ObjectConstructor\.(keys|getOwnPropertyNames)$/.test(nameOf(context.checker, callee));
  };
  return (kept) => {
    if (kept.kind !== "function" || !env) return false;
    const isKept = (target: Target): boolean => target.kind === "function" && target.declaration === kept.declaration;
    const parameters = [...env].filter(([, { value, inside }]) => [...value.targets, ...value.captured, ...inside].some(isKept)).map(([parameter]) => parameter);
    return parameters.length > 0 && parameters.every((parameter) => ts.isIdentifier(parameter.name) && referencesTo(context.contextOf(parameter.getSourceFile()), parameter).every((reference) => reference.parent === parameter || isCalled(reference)));
  };
};

/** Whether a function replaces itself here by one that does the same. */
const isOwnReplacement = (context: Context, target: ts.Expression): boolean => {
  const declaration = ts.isIdentifier(target) ? symbolOf(context.checker, target)?.valueDeclaration : undefined;
  return declaration !== undefined && (ts.isVariableDeclaration(declaration) || ts.isFunctionDeclaration(declaration)) && laterValue(context, declaration) !== undefined;
};

const isInitializedField = (member: ts.Node): member is ts.PropertyDeclaration & { initializer: ts.Expression } =>
  ts.isPropertyDeclaration(member) && member.initializer !== undefined && !member.modifiers?.some((modifier) => modifier.kind === ts.SyntaxKind.StaticKeyword);

