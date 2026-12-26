/**
 * Finds out which functions an expression can stand for.
 *
 * That includes functions that are returned by other functions. In
 * `const isTexts = arrayOf(isText)`, the variable holds a function that was
 * written in `arrayOf`, and that function keeps `isText`. So calling `isTexts`
 * can run both.
 */
import type { Effect } from "@pure-program/core";
import ts from "@pure-program/typescript";
import { codeFilesOf } from "./program-files.js";
import { isOfFile } from "./scopes.js";
import { isOutdated, startsEmpty } from "./checker.js";
import { builtinIn, builtinOf, declarationFor, effectsIn, isAt, isCallbackAt, isInherits, isStatelessRegExp, objectsAt } from "./builtins.js";
import type { Place } from "./catalog.js";
import type { Context } from "./context.js";
import { givenAt, hasLimitIn, insideAt, isFunctionValue, isInsideRun as isInsideRunOf, isInsideRunAt, isRunAt, nameOfEffect, parameterAt, resultOf, returnedOf, UNDESCRIBED, type FunctionEffects, type ParameterEffects, type PromiseEffects, type ValueEffects } from "./effects.js";
import { hiddenFunctionsIn, implicitCallsIn, iteratorsUsedIn, type HiddenFunction } from "./implicit.js";
import { isPatternTarget, mayBeInherited, mayReplaceThis, assignmentsIn, callInPlace, isDeferred, isExports, isFixedList, isModuleExports, isPrimitive, objectOfCall, ownersOf, receiverOf, referencesTo, valuesOf, writtenBy, type Source } from "./ownership.js";
import { installedAt } from "./library-source.js";
import { isOutOfTime } from "./time-limit.js";
import { hiddenNameOf } from "./hidden-names.js";
import {
  accessedName,
  argumentsOf,
  assignedVariables,
  assignmentTargets,
  bodyOf,
  changedObject,
  constantName,
  decoratorsOf,
  isAssignmentOperator,
  isFunctionLiteral,
  isIndirect,
  isJavaScript,
  isMutatorName,
  isPropertyOrElement,
  isStandardLibrary,
  isWithin,
  isAssignedVariable,
  keepsFunction,
  keepsInitialValue,
  outermost,
  returnedBy,
  rootOf,
  symbolOf,
  unwrap,
  type Call,
  isEmpty,
  isCalled,
  addTo,
} from "./syntax.js";

/** Something that an expression can evaluate to, if that is a function. */
export type Target =
  | {
      kind: "function";
      declaration: ts.SignatureDeclaration;
      /**
       * Whether the code that created this function reports what is in the objects
       * that were passed to the functions around it.
       */
      isCreated: boolean;
      /** Whether it got arguments before this call, from `bind`. */
      isBound?: boolean;
      /** What the parameters of the functions around it stand for, as far as known. */
      env?: Environment;
    }
  /** It gives the global object, and does nothing else. */
  | { kind: "pure" }
  /**
   * It was passed to the function that is being analyzed, or to one around it.
   * With `isInside`, it was in an object or list that was passed. With
   * `isElement`, it is what a method such as `map` takes from that list. The
   * `name` is that of the method, if one is called: `go` in `robot.go()`. With
   * `isFromResult`, it is a method of what such a method gave, as `trim` in
   * `text.slice(1).trim()`. That is only known if `text` is a text or a list of those. With `isNew`,
   * that is a new list, which may be changed.
   */
  | { kind: "parameter"; declaration: ts.ParameterDeclaration; isInside: boolean; isElement?: boolean; name?: string; /** Whether the name is called on the parameter itself. */ isDirect?: boolean; isFromResult?: boolean; isNew?: boolean }
  /** A method that every text, number or list has, of a value that is nothing more than that. */
  | { kind: "data" }
  | { kind: "unresolved" };

export interface Value {
  /** The functions that this can be. */
  targets: readonly Target[];
  /** The functions that those keep and may call. */
  captured: readonly Target[];
}

/** What was passed for a parameter: the function that it is, or the functions inside of it. */
interface Binding {
  value: Value;
  inside: readonly Target[];
  /** The argument itself, if the parameter always is that. */
  argument?: { expression: ts.Expression; context: Context; env?: Environment };
  /** For a parameter of a callback: what the function that calls it says about it. */
  given?: readonly Given[];
}

/** What the parameters of functions stand for in one call. */
export type Environment = ReadonlyMap<ts.ParameterDeclaration, Binding>;

const NOTHING: Value = { targets: [], captured: [] };
const DATA: Value = { targets: [{ kind: "data" }], captured: [] };
const UNRESOLVED: Value = { targets: [{ kind: "unresolved" }], captured: [] };

const valueOf = (declaration: ts.SignatureDeclaration): Value => ({
  targets: [{ kind: "function", declaration, isCreated: false }],
  captured: [],
});

const merge = (...values: Value[]): Value => ({
  targets: values.flatMap(({ targets }) => targets),
  captured: unique(values.flatMap(({ captured }) => captured)),
});

/** Without those that would be analyzed in the same way. */
const unique = (targets: readonly Target[]): Target[] => {
  const byKey = new Map<unknown, Target>();
  const inside = new Map<ts.Node, Map<string | undefined, object>>();
  const keyOfInside = ({ declaration, name: method, isFromResult, isDirect }: Extract<Target, { kind: "parameter" }>): object => {
    const name = isFromResult ? `${method ?? ""} of a result` : isDirect ? `${method} of itself` : method;
    const names = inside.get(declaration) ?? new Map<string | undefined, object>();
    inside.set(declaration, names);
    if (!names.has(name)) names.set(name, {});
    return names.get(name)!;
  };
  for (const target of targets) {
    const key = target.kind === "function" ? target.declaration : target.kind !== "parameter" ? target.kind : target.isInside ? keyOfInside(target) : target.declaration;
    const known = byKey.get(key);
    if (!known || (known.kind === "function" && target.kind === "function" && !target.isCreated)) byKey.set(key, target);
  }
  return [...byKey.values()];
};

/** Everything that can run when the function that an expression stands for is called. */
export const functionsOf = (context: Context, expression: ts.Expression, env?: Environment): readonly Target[] => all(evaluate(context, expression, env));

export const all = ({ targets, captured }: Value): readonly Target[] => (captured.length === 0 ? targets : unique([...targets, ...captured]));

export const hiddenValue = (context: Context, { value, targets }: HiddenFunction): Value =>
  targets ? { targets, captured: [] } : !value ? UNRESOLVED : ts.isFunctionLike(value) ? valueOf(value) : evaluate(context, value as ts.Expression);

/** What a call runs, without the arguments of this call. */
export const calleeOf = (context: Context, call: Call, env?: Environment): Value =>
  env ? evaluateCallee(context, call, env) : answerOnce(context, stateOf(context).callees, call, () => evaluateCallee(context, call));

/**
 * Finds an answer about code once. It is not kept if something was left out of
 * it, to end a circle or because of the time limit, as it can be better later.
 */
export const answerOnce = <Key extends object, Answer extends object>(context: Context, answers: WeakMap<Key, Answer>, key: Key, find: () => Answer): Answer => {
  const known = answers.get(key);
  if (known) return known;
  const state = stateOf(context);
  const { cuts } = state;
  const answer = find();
  if (state.cuts === cuts && !isOutOfTime()) answers.set(key, answer);
  return answer;
};

/**
 * What the parameters of a function are in one call, if functions that can be
 * read are passed to it: `create` in `const create = (build) => build().add(1)`
 * does more with some functions than with others.
 */
export const environmentOf = (context: Context, call: Call, declaration: ts.SignatureDeclaration): Environment | undefined => {
  const known = environments.get(call) ?? new Map<ts.SignatureDeclaration, Environment | undefined>();
  environments.set(call, known);
  if (!known.has(declaration)) known.set(declaration, findEnvironment(context, call, declaration));
  return known.get(declaration);
};

const environments = new WeakMap<Call, Map<ts.SignatureDeclaration, Environment | undefined>>();

const findEnvironment = (context: Context, call: Call, declaration: ts.SignatureDeclaration): Environment | undefined => {
  if (!ts.isCallExpression(call) || isIndirect(call) || call.arguments.some(ts.isSpreadElement)) return undefined;
  const isMeant = ({ value }: Binding): boolean => value.targets.length > 0 && value.targets.every((target) => target.kind === "function" && bodyOf(target.declaration) !== undefined);
  const passed = call.arguments.map((argument): Binding => ({ value: mayBePassedFunction(context, argument) ? evaluate(context, argument) : NOTHING, inside: functionsInside(context, argument) }));
  if (!passed.some(isMeant)) return undefined;
  const calledContext = context.contextOf(declaration.getSourceFile());
  const known = declaration.parameters.flatMap((parameter, index): [ts.ParameterDeclaration, Binding][] => {
    const binding = bindingFor(calledContext, parameter, index, passed, -1);
    return isMeant(binding) ? [[parameter, binding]] : [];
  });
  return known.length > 0 ? new Map(known) : undefined;
};

/** An argument of a call, and what the function that is called can call of it. */
interface Passed {
  argument: ts.Expression;
  /** Whether it calls the argument itself. */
  isCalled: boolean;
  /** Whether it calls functions inside the object or list that the argument is. */
  isInsideCalled: boolean;
  /** Whether it only uses what is inside to describe properties, so that it only runs getters and setters. */
  isDescription: boolean;
  /** The methods of the object that it can call. */
  methods: readonly PassedMethod[];
}

/**
 * Tells which arguments of a call are functions that run during the call. If the
 * function that is called cannot be read, assume that it calls all of them.
 */
export const passedBy = (context: Context, call: Call, callee: Value, env?: Environment): Passed[] => {
  const { targets } = callee;
  let receivers: Receivers | undefined;
  const receivedBy = (): Receivers => (receivers ??= receiversIn(context, call, callee));
  return argumentsOf(call).map((argument, index) => {
    const isKnownAndReceived = (isInside: boolean): boolean =>
      (isInside && isJavaScript(argument.getSourceFile()) && receivedBy() === "certain" && functionsInside(context, argument, env).some(({ kind }) => kind === "unresolved")) || (isKnownFunction(isInside) && receivedBy() !== "harmless");
    const isKnownFunction = (isInside: boolean): boolean => {
      if (ts.isSpreadElement(argument)) return holdsFunctions(context.checker, context.checker.getTypeAtLocation(argument.expression), false);
      if (!isInside && !mayBePassedFunction(context, argument, env)) return false;
      return (isInside ? functionsInside(context, argument, env) : functionsOf(context, argument, env)).some(({ kind }) => kind !== "unresolved") || (!isInside && isCallable(context.checker, argument));
    };
    const isAnyCalled = (isInside: boolean): boolean =>
      targets.some((target) => {
        if (target.kind === "pure") return isInside ? isObjectOfFunctions(context.checker, argument) : isAssumedCalled(context, call, target, argument);
        const described = target.kind === "function" ? effectsIn(target.declaration) : undefined;
        if (described && isPassedAt(call, described, argument, isInside ? described.passesOnInside : described.passesOn) && isKnownAndReceived(isInside)) return true;
        if (target.kind === "function" && isInside && isCalledInside(context, call, target.declaration, argument)) return true;
        if (target.kind !== "function" || !bodyOf(target.declaration)) return !isInside && isAssumedCalled(context, call, target, argument);
        const { declaration } = target;
        if (isOnlyInArguments(target, call, index) && (usesOneOfArguments(context.contextOf(declaration.getSourceFile()), declaration) || isKnownAndReceived(isInside))) return true;
        return (target.isBound ? [...declaration.parameters] : parametersFor(declaration, call, index)).some((parameter) => {
          // The arguments that a rest parameter collects are inside a list.
          const isInList = isInside || parameter.dotDotDotToken !== undefined;
          return calls(context, declaration, keyOf(parameter, isInList)) || (passesOn(context, declaration, parameter, isInList) && isKnownAndReceived(isInside));
        });
      });
    const methods = targets.flatMap((target): PassedMethod[] => {
      if (target.kind !== "function") return [];
      const { declaration } = target;
      if (!bodyOf(declaration)) return isCalledInside(context, call, declaration, argument) ? methodsInside(context, argument, "any") : [];
      const parameters = target.isBound ? [...declaration.parameters] : parametersFor(declaration, call, index);
      const calledContext = context.contextOf(declaration.getSourceFile());
      if (parameters.some((parameter) => passesOn(calledContext, declaration, parameter, true)) && receivedBy() !== "harmless") return methodsInside(context, argument, "any");
      return methodsCalled(context, argument, declaration, parameters);
    });
    // `f.apply(object, [a, b])` passes what is in the list.
    if (ts.isSpreadElement(argument) || (isIndirect(call) && !isCallable(context.checker, argument))) return { argument, methods, isCalled: false, isInsideCalled: isAnyCalled(false) || isAnyCalled(true), isDescription: false };
    return { argument, methods, isCalled: mayBePassedFunction(context, argument, env) && isAnyCalled(false), isInsideCalled: isAnyCalled(true), isDescription: targets.every((target) => isOnlyDescribedBy(context, call, target, index)) };
  });
};

/** Whether a function only passes what is inside an argument to functions such as `Object.defineProperty`. */
const isOnlyDescribedBy = (context: Context, call: Call, target: Target, index: number): boolean => {
  if (target.kind !== "function" || !bodyOf(target.declaration) || target.isBound || isOnlyInArguments(target, call, index)) return false;
  const { declaration } = target;
  const calledContext = context.contextOf(declaration.getSourceFile());
  return parametersFor(declaration, call, index).every((parameter) => {
    const names = namesCalled(calledContext, declaration, parameter);
    return names !== "any" && [...names].every((name) => name === DESCRIBED) && !passesOn(calledContext, declaration, parameter, true);
  });
};

/** The methods of an argument that a function can call, if it gets that for one of these parameters. */
const methodsCalled = (context: Context, argument: ts.Expression, declaration: ts.SignatureDeclaration, parameters: readonly ts.ParameterDeclaration[]): PassedMethod[] => {
  const calledContext = context.contextOf(declaration.getSourceFile());
  return parameters.flatMap((parameter): PassedMethod[] => {
    if (!calls(calledContext, declaration, keyOf(parameter, true))) return [];
    const names = namesCalled(calledContext, declaration, parameter);
    const methods = methodsInside(context, argument, names);
    const isUnclear = calls(calledContext, declaration, resultKeyOf(parameter)) && !mayHoldOnlyData(context, argument, methods);
    return isUnclear || (methods.length === 0 && lacksMethod(context, argument, names)) ? [{ target: { kind: "unresolved" } }] : methods;
  });
};

/**
 * Whether a function calls a method that an object in JavaScript does not have here, so
 * that it has to come from code that is not understood: `copy[name] = object[name]`.
 */
const lacksMethod = (context: Context, argument: ts.Expression, names: Names): boolean => {
  const { checker } = context;
  const node = unwrap(argument);
  if (!isJavaScript(node.getSourceFile()) || functionsInside(context, node).length > 0) return false;
  if (isUnreadCollection(checker, node)) return names === "any" || ["entries", "forEach", "get", "values"].some((name) => names.has(name) || names.has(inPart(name)));
  if (isList(checker, node)) return holdsOthers(context, node);
  if (names === "any" || objectLiteralOf(context, node) || isPrimitive(checker, node) || isCallable(checker, node)) return false;
  const type = checker.getTypeAtLocation(node);
  if (type.flags & ts.TypeFlags.Any && !ts.isCallExpression(node)) return false;
  return [...names].some((name) => name !== DESCRIBED && name !== inPart(name) && !/^(apply|bind|call)$/.test(name) && checker.getPropertyOfType(type, name) === undefined);
};

/**
 * What can happen to a function that a call passes on to another function that
 * it passes, as in `pipe(random, map(isLow))`: whether one of those calls
 * what it gets. They can also be parameters of the function around the call.
 * It is "certain" if one that is known calls it.
 */
type Receivers = "harmless" | "passed in" | "harmful" | "certain";

const receiversIn = (context: Context, call: Call, { targets, captured }: Value): Receivers => {
  // A function that was made in another one can have more functions than are known here.
  const isClosed = targets.every((target) => {
    if (target.kind !== "function") return false;
    for (let outer = ts.findAncestor(target.declaration.parent, ts.isFunctionLike); outer; outer = ts.findAncestor(outer.parent, ts.isFunctionLike)) {
      if (outer.parameters.some((parameter) => !target.env?.has(parameter))) return false;
    }
    return true;
  });
  if (!isClosed) return "harmful";
  const passed = argumentsOf(call).flatMap((argument) => [
    ...(mayBePassedFunction(context, argument) && !ts.isSpreadElement(argument) ? functionsOf(context, argument) : []),
    ...functionsInside(context, argument),
  ]);
  const received = [...captured, ...passed];
  if (received.some((target) => target.kind === "function" && callsWhatItGets(context, target.declaration))) return "certain";
  if (received.some(({ kind }) => kind !== "function" && kind !== "parameter")) return "harmful";
  return received.some(({ kind }) => kind === "parameter") ? "passed in" : "harmless";
};

/** A part of a call that has functions inside, and what those can be. */
interface GivenPart {
  data: ts.Expression;
  targets: readonly Target[];
  /** Whether the callback calls them, or was passed in, so that this is up to who did that. */
  by: "callback" | "passed in";
}

/**
 * What a method such as `forEach` takes from a list and gives to a function that
 * calls it, as in `[log].forEach(run)`. For a function that is written in the
 * call itself, `listOfCallback` tells what its parameter stands for.
 */
export const givenToCallbacks = (context: Context, call: Call, { targets }: Value): GivenPart[] => {
  const { checker } = context;
  const callbacks = argumentsOf(call).filter(
    (argument) =>
      !isFunctionLiteral(unwrap(argument)) &&
      mayBeFunction(context, argument) &&
      targets.some((target) => {
        if (target.kind === "parameter") return isAssumedCalled(context, call, target, argument);
        const builtin = target.kind === "function" ? builtinIn(context, call, target.declaration) : undefined;
        return builtin !== undefined && !builtin.described && isCallbackAt(builtin, call, argument);
      }),
  );
  if (callbacks.length === 0) return [];
  const receivers = callbacks.flatMap((callback) => functionsOf(context, callback));
  const isCalled = receivers.some((target) => target.kind === "function" && callsWhatItGets(context, target.declaration));
  if (!isCalled && !receivers.some(({ kind }) => kind === "parameter")) return [];

  const receiver = isIndirect(call) ? undefined : receiverOf(call);
  return [...(receiver ? [receiver] : []), ...argumentsOf(call).filter((argument) => !callbacks.includes(argument))].flatMap((data): GivenPart[] => {
    const found = [...(data !== receiver && mayBePassedFunction(context, data) ? functionsOf(context, data) : []), ...functionsInside(context, data)];
    const known = found.filter(({ kind }) => kind !== "unresolved");
    // For data without a type, it would only be a guess that there are functions in it.
    const isTyped = isObjectOfFunctions(checker, data) || contentsOfType(checker, checker.getTypeAtLocation(data)).some((type) => isFunctionType(checker, type) || holdsFunctions(checker, type, false));
    const targets = isTyped && known.length === 0 ? UNRESOLVED.targets : known;
    return targets.length > 0 ? [{ data, targets, by: isCalled ? "callback" : "passed in" }] : [];
  });
};

/** What is in a promise, a set or a map, for which there is no property. */
const contentsOfType = (checker: ts.TypeChecker, type: ts.Type): readonly ts.Type[] =>
  type.flags & ts.TypeFlags.Object && (type as ts.ObjectType).objectFlags & ts.ObjectFlags.Reference ? checker.getTypeArguments(type as ts.TypeReference) : [];

export const callsWhatItGets = (context: Context, declaration: ts.SignatureDeclaration): boolean => {
  if (!bodyOf(declaration)) {
    const described = effectsIn(declaration);
    return !described || isRunAt(described, undefined) !== false || isInsideRunAt(described, undefined) !== false || [described.passesOn, described.passesOnInside].some((places) => places?.length);
  }
  return declaration.parameters.some((parameter) => [false, true].some((isInside) => calls(context, declaration, keyOf(parameter, isInside)) || passesOn(context, declaration, parameter, isInside)));
};

/** Whether an effect file says that a function calls what is inside this argument. */
const isCalledInside = (context: Context, call: Call, declaration: ts.SignatureDeclaration, argument: ts.Expression): boolean => {
  const described = effectsIn(declaration);
  return described !== undefined && isInsideRun(context, call, described, argument);
};

/** The position of the parameter that gets an argument. Undefined if that is not clear. */
const positionOf = (call: Call, argument: ts.Expression): number | undefined => {
  const args = argumentsOf(call);
  const index = args.indexOf(argument);
  if (isIndirect(call) || args.slice(0, index + 1).some(ts.isSpreadElement)) return undefined;
  // A tag gets the text first.
  return ts.isTaggedTemplateExpression(call) ? index + 1 : index;
};

const isRunBy = (context: Context, call: Call, entry: FunctionEffects, argument: ts.Expression): boolean => {
  const isRun = isRunAt(entry, positionOf(call, argument));
  return isRun === "maybe" ? mayBeCallback(context.checker, argument) : isRun;
};

const isInsideRun = (context: Context, call: Call, entry: FunctionEffects, argument: ts.Expression): boolean => {
  const isRun = isInsideRunAt(entry, positionOf(call, argument));
  return isRun === "maybe" ? isObjectOfFunctions(context.checker, argument) : isRun;
};

/** What is known about calling a function that has no source here. */
const entryOf = (target: Target): FunctionEffects | undefined => target.kind === "function" ? effectsIn(target.declaration) : undefined;

export interface Restricted {
  /** The argument, or a part of it. */
  argument: ts.Expression;
  /** The functions that it can be. */
  targets: readonly Target[];
  /** The class that it is instead. Then this is about creating an object with it. */
  created?: ts.ClassLikeDeclaration;
  /** For a promise instead of a function, or with functions in `targets`, for the promise that those return. */
  promise?: PromiseEffects;
  /** Whether something else is said about the promise that the functions return, so that `allow` is not about that. */
  isPromiseApart?: boolean;
  allow: readonly Effect[];
}

/** What a call passes that may only have some effects, according to the settings. */
export const restrictedIn = (context: Context, call: ts.CallExpression | ts.NewExpression, env?: Environment): Restricted[] => {
  const written = [context.findWritten(call.expression), context.findWrittenByType(call.expression)];
  const entries = new Set([...written, ...calleeOf(context, call, env).targets.map(entryOf)].filter((entry) => entry !== undefined));
  return [...entries].flatMap((entry) =>
    argumentsOf(call).flatMap((argument) => {
      const index = positionOf(call, argument);
      const parameter = index === undefined ? undefined : parameterAt(entry, index);
      if (!parameter || !hasLimitIn(parameter)) return [];
      return restrictedBy(context, argument, givenAsArgument(context, argument, env), parameter, { context, call, entry, env });
    }),
  );
};

/** What can be given to code that only allows some effects. */
interface Passable {
  targets: readonly Target[];
  classes: readonly ts.ClassLikeDeclaration[];
}

/** Without a call, there is nothing that says what the functions get. That is so for JSX. */
const restrictedBy = (context: Context, argument: ts.Expression, passed: Passable, parameter: ParameterEffects, run?: DescribedCall): Restricted[] => {
  const found: Restricted[] = [];
  const visit = (argument: ts.Expression, { targets, classes }: Passable, parameter: ParameterEffects): void => {
    if (!hasLimitIn(parameter)) return;
    const functions = targets.map((target) => (run ? withGiven(run, target, parameter) : target));
    const { returns } = parameter;
    const allow = parameter.effects?.map(nameOfEffect);
    if (parameter.promise) found.push({ argument, targets: [], promise: parameter.promise, allow: parameter.promise.effects });
    if (allow) {
      found.push({ argument, targets: functions, allow, ...(returns?.promise && { isPromiseApart: true }) });
      for (const created of classes) found.push({ argument, targets: [], created, allow });
    }
    if (returns?.promise && functions.length > 0) found.push({ argument, targets: functions, promise: returns.promise, allow: returns.promise.effects });
    if (returns && hasLimitIn(returns)) {
      const { inside } = returns;
      visit(argument, { targets: functions.flatMap((target) => returnedFrom(context, target, argument)), classes: [] }, { ...returns, inside: undefined, promise: undefined });
      // Calling a class with `new` gives an object with its methods.
      for (const [name, part] of Object.entries(inside ?? {})) {
        if (!hasLimitIn(part)) continue;
        for (const target of functions) visit(argument, insideReturned(context, target, argument, name), part);
        for (const declaration of classes) visit(argument, memberOf(context, declaration, name), part);
      }
    }
    if (!parameter.inside) return;
    if (classes.length > 0 && Object.values(parameter.inside).some(hasLimitIn)) visit(argument, UNCLEAR, { ...Object.values(parameter.inside).find(hasLimitIn), inside: undefined });
    if (classes.length === 0) visitInside(argument, parameter);
  };
  const visitInside = (argument: ts.Expression, parameter: ParameterEffects): void => {
    const env = run?.env;
    const parts = partsOf(context, argument);
    if (!parts) {
      const targets = functionsInside(context, argument, env);
      // It is not clear which of these it is about, so it is about all of them.
      if (targets.length > 0) for (const part of Object.values(parameter.inside!)) visit(argument, { targets, classes: [] }, { ...part, inside: undefined });
      return;
    }
    for (const { name, value } of parts) {
      const part = partOf(parameter, name);
      if (!part || !hasLimitIn(part)) continue;
      if (!ts.isExpression(value)) visit(argument, { targets: value.name && ts.isAccessor(value) ? UNRESOLVED.targets : valueOf(value).targets, classes: [] }, part);
      else visit(value, givenAsArgument(context, value, env), part);
    }
  };
  visit(argument, passed, parameter);
  return found.filter(({ targets, created, promise }) => targets.length > 0 || created || promise);
};

const UNCLEAR: Passable = { targets: UNRESOLVED.targets, classes: [] };
const NOBODY: Passable = { targets: [], classes: [] };

const together = (all: readonly Passable[]): Passable => ({ targets: all.flatMap(({ targets }) => targets), classes: [...new Set(all.flatMap(({ classes }) => classes))] });

/** Anything else than a function or a class is ignored here, since most functions take other values too. */
const givenAsArgument = (context: Context, argument: ts.Expression, env?: Environment): Passable =>
  isCallable(context.checker, argument) || isClass(context.checker, argument) ? passableFrom(context, argument, env) : NOBODY;

/** Whether an expression is a class, which can only be called with `new`. */
export const isClass = (checker: ts.TypeChecker, expression: ts.Expression): boolean => isClassType(checker, checker.getTypeAtLocation(expression));

const isClassType = (checker: ts.TypeChecker, type: ts.Type): boolean =>
  type.isUnion() ? type.types.some((part) => isClassType(checker, part)) : checker.getSignaturesOfType(type, ts.SignatureKind.Construct).length > 0 && checker.getSignaturesOfType(type, ts.SignatureKind.Call).length === 0;

const isText = (type: ts.Type): boolean => (type.isUnion() ? type.types.every(isText) : (type.flags & (ts.TypeFlags.StringLike | ts.TypeFlags.Undefined | ts.TypeFlags.Null)) !== 0);

/** The functions and classes that an expression can be. A text is neither. All else is unknown. */
const passableFrom = (context: Context, expression: ts.Expression, env?: Environment, seen: readonly ts.Node[] = []): Passable => {
  const { checker } = context;
  const node = unwrap(expression);
  if (isText(checker.getTypeAtLocation(node))) return NOBODY;
  if (seen.includes(node)) return UNCLEAR;
  const next = (part: ts.Expression): Passable => passableFrom(context.contextOf(part.getSourceFile()), part, env, [...seen, node]);
  if (!isWritten(context, node)) {
    const branches = branchesOf(context, node);
    if (branches) return together(branches.map(next));
    const declaration = ts.isClassExpression(node) ? node : ts.isIdentifier(node) || ts.isPropertyAccessExpression(node) ? symbolOf(checker, node)?.valueDeclaration : undefined;
    // `const Tag = isLink ? Link : "span"`
    const value = declaration && ts.isVariableDeclaration(declaration) ? initialValue(checker, declaration) : declaration && ts.isExportAssignment(declaration) ? declaration.expression : undefined;
    if (value && !isFunctionLiteral(unwrap(value)) && !ts.isCallExpression(unwrap(value))) return next(value);
    if (declaration && ts.isClassLike(declaration)) return declaration.getSourceFile().isDeclarationFile || isAssignedVariable(checker, declaration) ? UNCLEAR : { targets: [], classes: [declaration] };
  }
  const targets = functionsOf(context, node, env);
  // A class that came along another way.
  const classes = targets.flatMap((target) => (target.kind === "function" && ts.isConstructorDeclaration(target.declaration) ? [target.declaration.parent] : []));
  return { targets: targets.filter((target) => !(target.kind === "function" && ts.isConstructorDeclaration(target.declaration))), classes };
};

/** Whether a person said what a function or class does. That is then about all of a class. */
const isWritten = (context: Context, node: ts.Expression): boolean => context.findWritten(node) !== undefined;

/** The method with this name in the objects of a class. None if it does not have one. */
const memberOf = (context: Context, declaration: ts.ClassLikeDeclaration, name: string, rendered: readonly ts.ClassLikeDeclaration[] = []): Passable => {
  const own = context.contextOf(declaration.getSourceFile());
  if (rendered.includes(declaration)) return UNCLEAR;
  const chain = [...rendered, declaration];
  if (name === "*" || declaration.members.some((member) => member.name && ts.isComputedPropertyName(member.name))) return UNCLEAR;
  // Something else can be put in its place.
  if (unclearWritesIn(own).byName.get(name)?.some(({ target }) => !target || mayBeOf(own, target.expression, chain[0]!))) return UNCLEAR;
  const isStatic = (member: ts.ClassElement): boolean => ts.canHaveModifiers(member) && ts.getModifiers(member)?.some(({ kind }) => kind === ts.SyntaxKind.StaticKeyword) === true;
  const member = declaration.members.findLast((member) => member.name !== undefined && !ts.isComputedPropertyName(member.name) && member.name.text === name && !isStatic(member) && (!ts.isMethodDeclaration(member) || member.body !== undefined));
  if (member) {
    if (ts.isMethodDeclaration(member)) return { targets: valueOf(member).targets, classes: [] };
    return ts.isPropertyDeclaration(member) && member.initializer ? passableFrom(own, member.initializer) : UNCLEAR;
  }
  const base = extendedBy(declaration);
  if (!base) return NOBODY;
  const { classes } = passableFrom(own, base);
  // What a library has there is a part of what its entry says about creating an object.
  return classes.length > 0 ? together(classes.map((found) => memberOf(own, found, name, chain))) : NOBODY;
};

/** Whether an object can be one of this class, or the prototype of those. */
const mayBeOf = (context: Context, object: ts.Expression, declaration: ts.ClassLikeDeclaration): boolean => {
  const { checker } = context;
  const type = checker.getTypeAtLocation(object);
  const other = type.symbol?.valueDeclaration;
  const isOrExtends = (each: ts.ClassLikeDeclaration, seen: readonly ts.Node[] = []): boolean => {
    if (each === other) return true;
    const base = extendedBy(each);
    const found = base && !seen.includes(each) ? classOf(checker, base) : undefined;
    return found !== undefined && isOrExtends(found, [...seen, each]);
  };
  return other && ts.isClassLike(other) && !other.getSourceFile().isDeclarationFile ? isOrExtends(declaration) : checker.isTypeAssignableTo(checker.getTypeAtLocation(declaration), type);
};

export const extendedBy = (declaration: ts.ClassLikeDeclaration | undefined): ts.Expression | undefined =>
  declaration?.heritageClauses?.find(({ token }) => token === ts.SyntaxKind.ExtendsKeyword)?.types[0]?.expression;

/** What runs to create an object with a class that is not defined in place, such as one that another class extends. */
export const constructorOf = (context: Context, expression: ts.Expression): Value =>
  writtenValue(context, expression) ?? declaredValues(context, expression, declarationsOf(context.checker, context.checker.getTypeAtLocation(expression), ts.SignatureKind.Construct));

/** What has this name in the object that a function returns, or in what its promise resolves to. */
const insideReturned = (context: Context, target: Target, argument: ts.Expression, name: string): Passable => {
  if (target.kind !== "function" || !bodyOf(target.declaration) || target.isBound) {
    const type = context.checker.getTypeAtLocation(argument);
    const signatures = (type.isUnion() ? type.types : [type]).flatMap((part) => context.checker.getSignaturesOfType(part, ts.SignatureKind.Call));
    return signatures.length > 0 && signatures.every((signature) => !mayHave(context.checker, signature.getReturnType(), name)) ? NOBODY : UNCLEAR;
  }
  const own = context.contextOf(target.declaration.getSourceFile());
  if ("asteriskToken" in target.declaration && target.declaration.asteriskToken) return UNCLEAR;
  return together(returnedBy(target.declaration).map((value) => insideValue(own, value, name, target.env)));
};

const awaited = (checker: ts.TypeChecker, type: ts.Type): ts.Type => checker.getAwaitedType(type) ?? type;

/** Whether a value of this type can have a function with this name inside. */
const mayHave = (checker: ts.TypeChecker, returned: ts.Type, name: string): boolean => {
  const type = awaited(checker, returned);
  if (type.isUnion()) return type.types.some((part) => mayHave(checker, part, name));
  if (type.flags & (ts.TypeFlags.Any | ts.TypeFlags.Unknown | ts.TypeFlags.Instantiable)) return true;
  const property = name === "*" ? undefined : checker.getPropertyOfType(type, name);
  if (!property) return name === "*" || (type.getStringIndexType() !== undefined && (type.flags & ts.TypeFlags.Object) !== 0);
  const value = checker.getTypeOfSymbol(property);
  return (value.flags & (ts.TypeFlags.Any | ts.TypeFlags.Unknown | ts.TypeFlags.Instantiable)) !== 0 || isFunctionType(checker, value) || isClassType(checker, value);
};

const insideValue = (context: Context, value: ts.Expression, name: string, env?: Environment): Passable => {
  const { checker } = context;
  const node = unwrap(value);
  if (!mayHave(checker, checker.getTypeAtLocation(node), name)) return NOBODY;
  if (ts.isAwaitExpression(node)) return insideValue(context, node.expression, name, env);
  const branches = branchesOf(context, node);
  if (branches) return together(branches.map((branch) => insideValue(context, branch, name, env)));
  const parts = partsOf(context, node);
  if (parts) {
    const same = parts.filter((part) => part.name === undefined || part.name === name);
    const [part] = same;
    return same.length === 1 && part!.name !== undefined && ts.isExpression(part!.value) ? passableFrom(context, part!.value, env) : same.length === 1 && ts.isMethodDeclaration(part!.value) ? { targets: valueOf(part!.value).targets, classes: [] } : UNCLEAR;
  }
  if (!ts.isCallExpression(node)) return UNCLEAR;
  if (node.expression.kind === ts.SyntaxKind.ImportKeyword) return exportOf(context, node.arguments[0], name);
  // `import("./pages").then((pages) => ({ default: pages.Home }))`
  const method = unwrap(node.expression);
  const [callback, ...others] = node.arguments;
  if (!ts.isPropertyAccessExpression(method) || method.name.text !== "then" || !callback || others.length > 0 || !isImportCall(unwrap(method.expression))) return UNCLEAR;
  const literal = unwrap(callback);
  return isFunctionLiteral(literal) && !literal.asteriskToken ? together(returnedBy(literal).map((returned) => insideValue(context, returned, name, env))) : UNCLEAR;
};

const isImportCall = (node: ts.Expression): boolean => ts.isCallExpression(node) && node.expression.kind === ts.SyntaxKind.ImportKeyword;

/** What a module exports under a name. */
const exportOf = ({ checker, contextOf }: Context, specifier: ts.Expression | undefined, name: string): Passable => {
  const module = specifier && ts.isStringLiteralLike(specifier) ? checker.getSymbolAtLocation(specifier) : undefined;
  const exported = module && checker.getExportsOfModule(module).find((symbol) => symbol.name === name);
  const symbol = exported && exported.flags & ts.SymbolFlags.Alias ? checker.getAliasedSymbol(exported) : exported;
  const [declaration, ...others] = symbol?.declarations?.filter((each) => !ts.isInterfaceDeclaration(each) && !ts.isTypeAliasDeclaration(each)) ?? [];
  if (!declaration || others.length > 0 || declaration.getSourceFile().isDeclarationFile || isAssignedVariable(checker, declaration)) return UNCLEAR;
  if (ts.isClassLike(declaration)) return { targets: [], classes: [declaration] };
  if (ts.isFunctionDeclaration(declaration)) return { targets: valueOf(declaration).targets, classes: [] };
  const value = initialValue(checker, declaration);
  return value ? passableFrom(contextOf(value.getSourceFile()), value) : UNCLEAR;
};

/** The parts of JSX that say what is rendered: `<Profile>` and `<Profile />`. */
export type JsxElement = ts.JsxOpeningLikeElement;

/** Whether this is a name such as `div`, that stands for itself. */
const isIntrinsic = ({ tagName }: JsxElement): boolean => ts.isJsxNamespacedName(tagName) || (ts.isIdentifier(tagName) && /^[a-z]|-/.test(tagName.text));

/** What JSX renders, as far as that is a function or a class. All that cannot be followed counts. */
export const renderedBy = (context: Context, element: JsxElement, env?: Environment): Passable =>
  isIntrinsic(element) ? NOBODY : passableFrom(context, element.tagName as ts.Expression, env);

/** The same as `restrictedIn`, for the call that JSX stands for. */
export const restrictedInJsx = (context: Context, element: JsxElement, env?: Environment): Restricted[] => {
  const entry = context.findJsx(element);
  const parameter = entry && parameterAt(entry, 0);
  if (entry && Object.entries(entry.params ?? {}).some(([key, other]) => key !== "0" && hasLimitIn(other as ParameterEffects))) {
    throw new Error(`The entry for \`jsx\` of \`${context.settings.jsx}\` in \`effects\` of the config has \`effects\` for another parameter than \`0\`. In JSX, that is only checked for what is rendered`);
  }
  if (!parameter || !hasLimitIn(parameter)) return [];
  return restrictedBy(context, element.tagName as ts.Expression, renderedBy(context, element, env), parameter);
};

/** Functions in what an element passes on, such as its event handlers and its children. */
export const functionsInProps = (context: Context, element: JsxElement, env?: Environment): readonly Target[] => {
  const functionsIn = (expression: ts.Expression): readonly Target[] => (isCallable(context.checker, expression) ? functionsOf(context, expression, env) : functionsInside(context, expression, env));
  const inAttribute = (attribute: ts.JsxAttributeLike): readonly Target[] => {
    if (ts.isJsxSpreadAttribute(attribute)) return functionsIn(attribute.expression);
    const { initializer } = attribute;
    return initializer && ts.isJsxExpression(initializer) && initializer.expression ? functionsIn(initializer.expression) : [];
  };
  const children = ts.isJsxElement(element.parent) ? element.parent.children : [];
  return [
    ...element.attributes.properties.flatMap(inAttribute),
    ...children.flatMap((child) => (ts.isJsxExpression(child) && child.expression ? functionsIn(child.expression) : [])),
  ];
};

/** What is written in an object or list, with its names. Undefined if there can be more. */
const partsOf = ({ checker }: Context, expression: ts.Expression): { name: string | undefined; value: ts.Expression | ts.MethodDeclaration | ts.AccessorDeclaration }[] | undefined => {
  const node = unwrap(expression);
  if (ts.isArrayLiteralExpression(node)) return node.elements.some(ts.isSpreadElement) ? undefined : node.elements.map((value, index) => ({ name: `${index}`, value }));
  if (!ts.isObjectLiteralExpression(node) || node.properties.some(ts.isSpreadAssignment)) return undefined;
  return node.properties.flatMap((property) => {
    if (ts.isSpreadAssignment(property)) return [];
    const name = ts.isComputedPropertyName(property.name) ? constantName(checker, property.name.expression) : property.name.text;
    return [{ name, value: ts.isPropertyAssignment(property) ? property.initializer : ts.isShorthandPropertyAssignment(property) ? property.name : property }];
  });
};

/** What happens to something inside of an argument. Undefined if nothing does. */
const partOf = (parameter: ParameterEffects, name: string | undefined): ParameterEffects | undefined => {
  if (!parameter.inside) return parameter.runs === "now" ? UNDESCRIBED : undefined;
  // Without a name, it can be any of them.
  if (name === undefined && Object.keys(parameter.inside).some((key) => key !== "*")) return UNDESCRIBED;
  return insideAt(parameter.inside, name) ?? UNDESCRIBED;
};

/** A call of a function that is described, which passes a callback. */
interface DescribedCall {
  context: Context;
  call: Call;
  entry: Pick<FunctionEffects, "passesOn" | "passesOnInside" | "rest">;
  env?: Environment | undefined;
}

/** A value that a described function gives, and the call that `param` in it is about. */
interface Origin extends DescribedCall {
  given: ValueEffects;
}

/**
 * What a callback can get: a value that is described, functions that its caller
 * passed on, something that is not described, or whatever another caller passes.
 */
type Given = Origin | { passed: readonly Target[] } | "undescribed" | "other";

const isOrigin = (given: Given): given is Origin => typeof given === "object" && "given" in given;

/** What a callback gets at this position. */
const givenTo = (run: DescribedCall, parameter: ParameterEffects, index: number): Given => {
  const given = givenAt(parameter, index);
  if (given !== undefined) return { ...run, given };
  const { context, call, entry, env } = run;
  const at = (places: readonly Place[] = []): readonly (ts.Expression | undefined)[] => objectsAt(call, places, entry.rest);
  const passed = [
    ...at(entry.passesOn).flatMap((argument) => (!argument ? UNRESOLVED.targets : mayBePassedFunction(context, argument, env) ? functionsOf(context, argument, env) : [])),
    ...at(entry.passesOnInside).flatMap((argument) => (argument ? functionsInside(context, argument, env) : UNRESOLVED.targets)),
  ];
  if (passed.length > 0) return { passed: passed.map((target) => (target.kind === "parameter" && target.isInside ? { ...target, isElement: true } : target)) };
  return parameter.runs === "now" ? "undescribed" : "other";
};

/** What described functions do with a value, by where it is written. An empty place in the list stands for anything else. */
const handledBy = (context: Context, node: ts.Node, env?: Environment): ({ run: DescribedCall; parameter: ParameterEffects } | undefined)[] => {
  const { parent } = node;
  if (ts.isExpression(parent) && unwrap(parent) !== parent) return handledBy(context, parent, env);
  if (ts.isConditionalExpression(parent) && parent.condition !== node) return handledBy(context, parent, env);
  if (ts.isBinaryExpression(parent) && branchesOf(context, parent)?.includes(node as ts.Expression)) return handledBy(context, parent, env);
  if (ts.isTemplateSpan(parent) && ts.isTaggedTemplateExpression(parent.parent.parent)) return handledIn(context, parent.parent.parent, node as ts.Expression, env);
  if ((ts.isCallExpression(parent) || ts.isNewExpression(parent)) && argumentsOf(parent).includes(node as ts.Expression)) return handledIn(context, parent, node as ts.Expression, env);

  const partIn = (whole: ts.Expression, name: string | undefined) =>
    handledBy(context, whole, env).flatMap((handled) => {
      const parameter = handled && partOf(handled.parameter, name);
      return handled && parameter ? [{ ...handled, parameter }] : [undefined];
    });
  const property = ts.isPropertyAssignment(parent) ? parent : ts.isMethodDeclaration(node) ? node : undefined;
  if (property && ts.isObjectLiteralExpression(property.parent)) {
    return partIn(property.parent, ts.isComputedPropertyName(property.name) ? constantName(context.checker, property.name.expression) : property.name.text);
  }
  if (ts.isArrayLiteralExpression(parent)) {
    const index = parent.elements.indexOf(node as ts.Expression);
    return partIn(parent, parent.elements.slice(0, index).some(ts.isSpreadElement) ? undefined : `${index}`);
  }
  const outer = ts.isReturnStatement(parent) ? ts.findAncestor(parent, ts.isFunctionLike) : ts.isArrowFunction(parent) && parent.body === node ? parent : undefined;
  if (outer && (isFunctionLiteral(outer) || ts.isMethodDeclaration(outer))) {
    return handledBy(context, outer, env).map((handled) => {
      const returns = handled && returnedOf(handled.parameter);
      return returns && { ...handled, parameter: returns };
    });
  }
  return [];
};

const handledIn = (context: Context, call: Call, argument: ts.Expression, env: Environment | undefined): ({ run: DescribedCall; parameter: ParameterEffects } | undefined)[] =>
  calleeOf(context, call, env).targets.map((target) => {
    const entry = entryOf(target);
    const index = positionOf(call, argument);
    return entry && { run: { context, call, entry, env }, parameter: (index === undefined ? undefined : parameterAt(entry, index)) ?? UNDESCRIBED };
  });

/** Whether a name can stand for another value than it started with. */
const isAssigned = ({ checker }: Context, declaration: ts.Declaration): boolean => assignedVariables(checker, declaration.getSourceFile()).has(declaration);

/** What a parameter gets, if its function is passed to one that is described. Undefined if it is not. */
const givenForParameter = (context: Context, parameter: ts.ParameterDeclaration, env?: Environment): readonly Given[] | undefined => {
  const bound = env?.get(parameter);
  if (bound) return bound.given;
  const { parent: callback } = parameter;
  if (parameter.dotDotDotToken || !(isFunctionLiteral(callback) || ts.isMethodDeclaration(callback))) return undefined;
  const handled = handledBy(context, callback, env);
  if (!handled.some((item) => item)) return undefined;
  // It can be set to something else.
  if (isAssigned(context, parameter)) return ["undescribed"];
  const index = callback.parameters.indexOf(parameter);
  const found = handled.map((item): Given => (item ? givenTo(item.run, item.parameter, index) : "other"));
  // With a name, it can call itself.
  const all: Given[] = ts.isFunctionExpression(callback) && callback.name ? [...found, "other"] : found;
  return all.every((given) => given === "other") ? undefined : all;
};

/** Far more than a config needs. It ends circles. */
const MAX_PARTS = 20;

/** What is said about a value that comes from a described function. Undefined if nothing is. */
export const givenFor = (context: Context, expression: ts.Expression, env?: Environment, depth = 0): readonly Given[] | undefined => {
  const { checker } = context;
  const node = unwrap(expression);
  if (depth > MAX_PARTS) return undefined;
  const next = (part: ts.Expression): readonly Given[] | undefined => givenFor(context, part, env, depth + 1);
  if (ts.isAwaitExpression(node)) return next(node.expression);
  if (ts.isCallExpression(node)) {
    const found = calleeOf(context, node, env).targets.map((target): Given => {
      const entry = entryOf(target);
      const given = entry && resultOf(entry);
      return given === undefined ? "undescribed" : { context, call: node, entry: entry!, env, given };
    });
    return found.some(isOrigin) ? found : undefined;
  }
  if (isPropertyOrElement(node)) {
    const name = accessedName(checker, node);
    const whole = name === undefined ? undefined : next(node.expression);
    const found = whole && givenInside(whole, name!, depth);
    return found && !isRewritten(context, node.getSourceFile(), name!) ? found : undefined;
  }
  if (!ts.isIdentifier(node)) return undefined;
  const declaration = symbolOf(checker, node)?.valueDeclaration;
  if (!declaration) return undefined;
  if (ts.isParameter(declaration)) return givenForParameter(context, declaration, env);
  if (ts.isBindingElement(declaration)) return givenForBinding(context, declaration, env, depth);
  if (!ts.isVariableDeclaration(declaration) || !declaration.initializer || declaration.getSourceFile() !== node.getSourceFile() || !keepsInitialValue(checker, declaration)) return undefined;
  return next(declaration.initializer);
};

/** The same for `release` in `const { release } = lock()` and in `({ release }) => ...`. */
const givenForBinding = (context: Context, element: ts.BindingElement, env: Environment | undefined, depth: number): readonly Given[] | undefined => {
  const { parent: pattern } = element;
  if (element.dotDotDotToken || isAssigned(context, element)) return undefined;
  const key = element.propertyName ?? element.name;
  const name = ts.isArrayBindingPattern(pattern)
    ? `${pattern.elements.indexOf(element)}`
    : ts.isComputedPropertyName(key)
      ? constantName(context.checker, key.expression)
      : ts.isIdentifier(key) || ts.isStringLiteralLike(key) || ts.isNumericLiteral(key)
        ? key.text
        : undefined;
  if (name === undefined) return undefined;
  const { parent: whole } = pattern;
  // The default can be used instead.
  if (whole.initializer && !ts.isVariableDeclaration(whole)) return undefined;
  const all = ts.isBindingElement(whole)
    ? givenForBinding(context, whole, env, depth + 1)
    : ts.isParameter(whole)
      ? givenForParameter(context, whole, env)
      : whole.initializer && givenFor(context, whole.initializer, env, depth + 1);
  const found = all && givenInside(all, name, depth);
  return found && !isRewritten(context, element.getSourceFile(), name) ? found : undefined;
};

const givenInside = (all: readonly Given[], name: string, depth: number): readonly Given[] | undefined => {
  const found = all.flatMap((item): readonly Given[] => {
    if (!isOrigin(item)) return ["undescribed"];
    const { given } = item;
    const part = typeof given === "object" ? insideAt(given.inside, name) : undefined;
    if (part !== undefined) return [{ ...item, given: part }];
    if (typeof given !== "object" || given.inside || given.param === undefined || given.effects) return ["undescribed"];
    return argumentsGiven(item, [given.param]).flatMap((argument) => {
      const found = argument && givenFor(item.context, argument, item.env, depth + 1);
      return (found && givenInside(found, name, depth + 1)) ?? ["undescribed"];
    });
  });
  return found.some(isOrigin) ? found : undefined;
};

/** What the call passed at these places. It is undefined if that is not clear. */
export const argumentsGiven = ({ call, entry }: DescribedCall, places: readonly (Place | "*")[] = []): readonly (ts.Expression | undefined)[] => {
  if (places.includes("*")) return isIndirect(call) ? [undefined] : argumentsOf(call).map((argument) => (ts.isSpreadElement(argument) ? undefined : argument));
  return objectsAt(call, places as readonly Place[], entry.rest);
};

/** What calling a value does that a described function gave. */
const valueOfGiven = (item: Given, otherwise: Value): Value => {
  if (item === "undescribed") return UNRESOLVED;
  if (item === "other") return otherwise;
  if ("passed" in item) return { targets: item.passed, captured: [] };
  const { given, call, context, env } = item;
  if (typeof given !== "object") return UNRESOLVED;
  const functionsAt = (places: readonly (Place | "*")[] | undefined): readonly Target[] => argumentsGiven(item, places).flatMap((argument) => (!argument ? UNRESOLVED.targets : mayBePassedFunction(context, argument, env) ? functionsOf(context, argument, env) : isClass(context.checker, argument) ? UNRESOLVED.targets : []));
  if (isFunctionValue(given)) {
    const insides = argumentsGiven(item, given.keepsInside).flatMap((argument) => (argument ? functionsInside(context, argument, env) : UNRESOLVED.targets));
    return { targets: valueOf(declarationFor(given, call.getSourceFile())).targets, captured: unique([...functionsAt(given.keeps), ...insides]) };
  }
  const passed = given.param === undefined ? [] : argumentsGiven(item, [given.param]);
  return passed.length === 0 ? UNRESOLVED : merge(...passed.map((argument) => (argument ? evaluate(context, argument, env) : UNRESOLVED)));
};

/** The value of a name or a property that comes from a described function. */
const describedValue = (context: Context, node: ts.Expression, env?: Environment): Value | undefined => {
  if (!ts.isIdentifier(node) && !isPropertyOrElement(node)) return undefined;
  const { checker } = context;
  const declaration = ts.isIdentifier(node) ? symbolOf(checker, node)?.valueDeclaration : undefined;
  if (ts.isIdentifier(node) && !(declaration && (ts.isParameter(declaration) || ts.isBindingElement(declaration)))) return undefined;
  const found = givenFor(context, node, env);
  if (!found) return undefined;
  const parameter = declaration && ts.isParameter(declaration) ? declaration : undefined;
  const itself: Value = parameter && (isCallable(checker, node) || isGeneric(checker, node)) ? { targets: [{ kind: "parameter", declaration: parameter, isInside: false }], captured: [] } : UNRESOLVED;
  // A value of any type can only be a function that the caller of this function passed.
  const isOfAnyType = parameter !== undefined && !isCallable(checker, node) && isGeneric(checker, node);
  const value = merge(...found.map((item) => (item === "undescribed" && isOfAnyType ? itself : valueOfGiven(item, itself))));
  const initializer = declaration && (ts.isParameter(declaration) || ts.isBindingElement(declaration)) ? declaration.initializer : undefined;
  return initializer ? merge(value, evaluate(context, initializer, env)) : value;
};

/** The functions inside of a value that a described function gave. */
const insideGiven = (item: Given, type: ts.Type, checker: ts.TypeChecker, otherwise: readonly Target[]): readonly Target[] => {
  if (!isOrigin(item)) return item === "other" ? otherwise : typeof item === "object" ? item.passed : UNRESOLVED.targets;
  const { given, context, env } = item;
  if (typeof given !== "object") return UNRESOLVED.targets;
  if (!given.inside && given.param !== undefined && !given.effects) {
    return argumentsGiven(item, [given.param]).flatMap((argument) => (argument ? functionsInside(context, argument, env) : UNRESOLVED.targets));
  }
  const { inside = {} } = given;
  const named = Object.entries(inside).flatMap(([name, part]): readonly Target[] => {
    const property = type.getProperty(name);
    const own = { ...item, given: part };
    const isFunction = typeof part === "object" && (isFunctionValue(part) || part.param !== undefined);
    return [...(isFunction ? all(valueOfGiven(own, UNRESOLVED)) : []), ...(typeof part === "object" && part.inside ? insideGiven(own, property ? checker.getTypeOfSymbol(property) : type, checker, otherwise) : [])];
  });
  if ("*" in inside) return named;
  const isHeld = (part: ts.Type): boolean => isFunctionType(checker, part) || holdsFunctions(checker, part);
  const isMissing = (type.flags & ts.TypeFlags.Any) !== 0 || checker.getIndexInfosOfType(type).some((info) => isHeld(info.type)) || checker.getPropertiesOfType(type).some((property) => !Object.hasOwn(inside, property.name) && !(property.flags & ts.SymbolFlags.Method) && isHeld(checker.getTypeOfSymbol(property)));
  return isMissing ? [...named, ...UNRESOLVED.targets] : named;
};

/** Whether something in it is what a described function gives, so that it says more than nothing. */
export const hasGiven = (env: Environment | undefined): boolean => env !== undefined && [...env.values()].some(({ given }) => given !== undefined);

const callbackEnvironments = new WeakMap<Call, { parameter: ParameterEffects; declaration: ts.SignatureDeclaration; outer: Environment | undefined; env: Environment | undefined }[]>();
const depths = new WeakMap<Environment, number>();

/** Far more than normal code needs. Functions that pass themselves on would never end. */
const MAX_DEPTH = 5;

/** What the parameters of a callback are, if it is not written where it is passed. */
const environmentFor = (run: DescribedCall, declaration: ts.SignatureDeclaration, parameter: ParameterEffects): Environment | undefined => {
  const { call } = run;
  const isTooDeep = run.env !== undefined && (depths.get(run.env) ?? 0) >= MAX_DEPTH;
  // Most descriptions do not depend on what was passed.
  const outer = isTooDeep || !dependsOnCall(run.entry, parameter) ? undefined : run.env;
  const known = callbackEnvironments.get(call) ?? [];
  callbackEnvironments.set(call, known);
  const same = known.find((item) => item.parameter === parameter && item.declaration === declaration && item.outer === outer);
  if (same) return same.env;
  const own = run.context.contextOf(declaration.getSourceFile());
  const { checker } = own;
  const bindings = declaration.parameters.flatMap((item, index): [ts.ParameterDeclaration, Binding][] => {
    const itself: Target = { kind: "parameter", declaration: item, isInside: true };
    if (item.dotDotDotToken) return [];
    const given: Given = isTooDeep ? "undescribed" : givenTo({ ...run, env: outer }, parameter, index);
    if (given === "other") return [];
    const type = checker.getTypeAtLocation(item);
    const isUntyped = (type.flags & ts.TypeFlags.Any) !== 0;
    // Without a description, only a function is a problem. What is inside is reported where it is used.
    if (given === "undescribed" && !isUntyped && !isFunctionType(checker, type)) return [];
    const isReplaced = isAssigned(own, item);
    const value = isReplaced ? UNRESOLVED : item.initializer ? merge(valueOfGiven(given, UNRESOLVED), evaluate(own, item.initializer)) : valueOfGiven(given, UNRESOLVED);
    const inside = given === "undescribed" || isReplaced || getsFunctions(own, item) ? [itself] : insideGiven(given, type, checker, [itself]);
    return [[item, { value, inside, given: isReplaced ? ["undescribed"] : [given] }]];
  });
  const env = bindings.length > 0 ? new Map(bindings) : undefined;
  if (env) depths.set(env, (run.env && !isTooDeep ? (depths.get(run.env) ?? 0) : 0) + 1);
  known.push({ parameter, declaration, outer, env });
  return env;
};

const dependsOnCall = ({ passesOn, passesOnInside }: DescribedCall["entry"], { params = {} }: ParameterEffects): boolean => {
  const isAbout = (value: ValueEffects): boolean =>
    typeof value === "object" && (value.param !== undefined || (value.keeps ?? []).length > 0 || (value.keepsInside ?? []).length > 0 || Object.values(value.inside ?? {}).some(isAbout));
  return passesOn !== undefined || passesOnInside !== undefined || (Object.values(params) as ValueEffects[]).some(isAbout);
};

const scopes = new WeakMap<ts.SignatureDeclaration, Environment[]>();

/** What a function can use of what is known, so without what only another function gets. It is the same object for the same values. */
export const scopedTo = (declaration: ts.SignatureDeclaration, env: Environment | undefined): Environment | undefined => {
  if (!env) return undefined;
  const entries = [...env].filter(([parameter]) => isWithin(declaration, parameter.parent));
  if (entries.length === 0) return undefined;
  if (entries.length === env.size) return env;
  const known = scopes.get(declaration) ?? [];
  scopes.set(declaration, known);
  const same = known.find((other) => other.size === entries.length && entries.every(([parameter, binding]) => other.get(parameter) === binding));
  if (same) return same;
  const scoped = new Map(entries);
  depths.set(scoped, depths.get(env) ?? 0);
  known.push(scoped);
  return scoped;
};

const joins = new WeakMap<Environment, WeakMap<Environment, Environment>>();

/** What is known in both. It is the same object each time, by which answers are remembered. */
const joined = (outer: Environment, inner: Environment): Environment => {
  const known = joins.get(outer) ?? new WeakMap<Environment, Environment>();
  joins.set(outer, known);
  const env = known.get(inner) ?? new Map([...outer, ...inner]);
  known.set(inner, env);
  depths.set(env, depths.get(inner) ?? 0);
  return env;
};

/** A function that is passed to one that is described, with what it gets there. */
const withGiven = (run: DescribedCall, target: Target, parameter: ParameterEffects): Target => {
  if (target.kind !== "function" || !bodyOf(target.declaration) || target.isBound) return target;
  // Then its parameters tell it themselves.
  if ((isFunctionLiteral(target.declaration) || ts.isMethodDeclaration(target.declaration)) && handledBy(run.context.contextOf(target.declaration.getSourceFile()), target.declaration, run.env).some((item) => item?.run.call === run.call)) return target;
  const env = environmentFor(run, target.declaration, parameter);
  if (!env) return target;
  const around = ts.findAncestor(target.declaration.parent, ts.isFunctionLike);
  const outer = around && scopedTo(around, target.env);
  return { ...target, env: outer ? joined(outer, env) : env };
};

/** The functions that a callback returns. */
const returnedFrom = (from: Context, target: Target, argument: ts.Expression): readonly Target[] => {
  if (target.kind !== "function" || !bodyOf(target.declaration) || target.isBound) {
    const { checker } = from;
    const signatures = checker.getTypeAtLocation(argument).getCallSignatures();
    const mayReturn = signatures.length === 0 || signatures.some((signature) => {
      const type = checker.getReturnTypeOfSignature(signature);
      return (type.flags & (ts.TypeFlags.Any | ts.TypeFlags.Unknown)) !== 0 || isFunctionType(checker, type);
    });
    return mayReturn ? UNRESOLVED.targets : [];
  }
  const { declaration } = target;
  const context = from.contextOf(declaration.getSourceFile());
  if (!returnedBy(declaration).some((value) => mayBeFunction(context, value))) return [];
  if ("asteriskToken" in declaration && declaration.asteriskToken) return UNRESOLVED.targets;
  return returnedBy(declaration)
    .filter((value) => mayBeFunction(context, value))
    .flatMap((value) => functionsOf(context, value, target.env));
};

/** The functions that a callback gets, for one that cannot be read: it could call all of them. */
const givenToUnread = (run: DescribedCall, target: Target, parameter: ParameterEffects, argument: ts.Expression): readonly Target[] => {
  if (target.kind === "unresolved" || target.kind === "data" || target.kind === "pure") return [];
  if (target.kind === "function" && !target.isBound && (bodyOf(target.declaration) || !callsWhatItGets(run.context, target.declaration))) return [];
  const { params = {} } = parameter;
  const { checker } = run.context;
  const type = checker.getTypeAtLocation(argument);
  const described = (Object.values(params) as ValueEffects[]).flatMap((given) => {
    const item: Origin = { ...run, given };
    if (typeof given !== "object") return [];
    return [...(isFunctionValue(given) || given.param !== undefined ? all(valueOfGiven(item, UNRESOLVED)) : []), ...(given.inside ? insideGiven({ ...item, given: { inside: { "*": "primitive", ...given.inside } } }, type, checker, []) : [])];
  });
  if ("*" in params) return described;
  const signatures = type.getCallSignatures();
  const isMissing = signatures.length === 0 || signatures.some(({ parameters }) => parameters.some((symbol, index) => {
    if (givenAt(parameter, index) !== undefined) return false;
    return isFunctionType(checker, checker.getTypeOfSymbolAtLocation(symbol, argument)) && givenTo(run, parameter, index) === "undescribed";
  }));
  return isMissing ? [...described, ...UNRESOLVED.targets] : described;
};

const isSame = (one: Target, other: Target): boolean => {
  if (one.kind === "function") return other.kind === "function" && one.declaration === other.declaration;
  if (one.kind !== "parameter" || other.kind !== "parameter") return one.kind === other.kind;
  return one.declaration === other.declaration && one.isInside === other.isInside && one.name === other.name;
};

/** Everything that runs if a described function does this with what an argument can be. */
const runWith = (run: DescribedCall, functions: readonly Target[], parameter: ParameterEffects, argument: ts.Expression, seen: readonly Target[] = []): readonly Target[] => {
  if (parameter.runs !== "now") return [];
  const returns = returnedOf(parameter);
  return functions.flatMap((found) => {
    // One that returns itself could be called forever.
    if (parameter === UNDESCRIBED && seen.some((target) => isSame(target, found))) return [];
    const target = withGiven(run, found, parameter);
    const all = [...seen, found];
    return [target, ...givenToUnread(run, target, parameter, argument), ...(returns?.runs === "now" ? runWith(run, returnedFrom(run.context, target, argument), returns, argument, all) : [])];
  });
};

/** The functions that run because a call gets this argument, if it is one itself. */
export const functionsRun = (context: Context, call: Call, callee: Value, { argument, isCalled }: Passed, env?: Environment): readonly Target[] => {
  if (!isCalled) return [];
  const functions = functionsOf(context, argument, env);
  const index = positionOf(call, argument);
  return callee.targets.flatMap((target) => {
    const entry = entryOf(target);
    // Then it can call more than the file says.
    if (entry?.effects.includes("unknown") || (entry && isPassedAt(call, entry, argument, entry.passesOn))) return functions;
    return entry ? runWith({ context, call, entry, env }, functions, (index === undefined ? undefined : parameterAt(entry, index)) ?? UNDESCRIBED, argument) : functions;
  });
};

/** The functions inside an argument that a call can run. */
export const insideRun = (context: Context, call: Call, callee: Value, { argument, isInsideCalled, isDescription }: Passed, env?: Environment): readonly Target[] => {
  if (!isInsideCalled) return [];
  if (isDescription) return accessorsInside(context, argument);
  const index = positionOf(call, argument);
  return callee.targets.flatMap((target) => {
    const entry = entryOf(target);
    if (!entry) return functionsInside(context, argument, env);
    const run: DescribedCall = { context, call, entry, env };
    const isPassedOn = isPassedAt(call, entry, argument, entry.passesOnInside);
    if (isPassedOn || index === undefined || ts.isSpreadElement(argument)) return runWith(run, functionsInside(context, argument, env), UNDESCRIBED, argument);
    return runInside(run, argument, parameterAt(entry, index) ?? UNDESCRIBED);
  });
};

const runInside = (run: DescribedCall, argument: ts.Expression, parameter: ParameterEffects): readonly Target[] => {
  const { context, env } = run;
  const parts = partsOf(context, argument);
  if (!parts) {
    const isRun = isInsideRunOf(parameter);
    if (isRun === false) return [];
    const { inside = {} } = parameter;
    const [only, ...others] = Object.keys(inside);
    return functionsInside(context, argument, env).flatMap((target) => runWith(run, [target], only === "*" && others.length === 0 && inside["*"]!.runs === "now" ? inside["*"]! : UNDESCRIBED, argument));
  }
  return parts.flatMap(({ name, value }): readonly Target[] => {
    const part = partOf(parameter, name);
    if (!part) return [];
    if (!ts.isExpression(value)) return part.runs !== "now" ? [] : ts.isAccessor(value) ? UNRESOLVED.targets : runWith(run, valueOf(value).targets, part, argument);
    return isCallable(context.checker, value) ? runWith(run, functionsOf(context, value, env), part, value) : runInside(run, value, part);
  });
};

/** Whether an argument is passed at one of these places. If that is not clear, it is. */
const isPassedAt = (call: Call, described: { rest?: number }, argument: ts.Expression, places: readonly Place[] = []): boolean => {
  const args = argumentsOf(call);
  const index = args.indexOf(argument);
  if (places.length > 0 && (isIndirect(call) || args.slice(0, index + 1).some(ts.isSpreadElement))) return true;
  return isAt(described, ts.isTaggedTemplateExpression(call) ? index + 1 : index, places);
};

/** For a function that cannot be read. */
const isAssumedCalled = (context: Context, call: Call, target: Target, argument: ts.Expression): boolean => {
  const builtin = target.kind === "function" ? builtinIn(context, call, target.declaration) : undefined;
  // If a part of it is unknown, it can call more than the file says. That matters if the settings say what it does otherwise.
  if (builtin?.described && !builtin.described.effects.includes("unknown")) return isRunBy(context, call, builtin.described, argument);
  // `push` keeps a function that it gets, but does not call it.
  if (builtin && !(builtin.effects.length > 0 || isCallbackAt(builtin, call, argument))) return false;
  if (builtin && isHiddenCallback(context, argument)) return true;
  if (mayBeCallback(context.checker, argument)) return true;
  // In JavaScript, `list` has no type in `list.every(isText)`, so `isText` may just be data.
  const isMethod = ts.isCallExpression(call) && isPropertyOrElement(unwrap(call.expression));
  if (!isMethod || (target.kind !== "parameter" && target.kind !== "data") || !isJavaScript(argument.getSourceFile()) || !mayBeFunction(context, argument)) return false;
  return functionsOf(context, argument).every(({ kind }) => kind !== "unresolved");
};

const withArguments = new WeakMap<ts.SignatureDeclaration, boolean>();

/** Whether a function uses `arguments`, for more than its length. */
export const usesArguments = (declaration: ts.SignatureDeclaration): boolean => {
  let isUsed = withArguments.get(declaration);
  if (isUsed === undefined) {
    const visit = (node: ts.Node): boolean => {
      if (ts.isFunctionLike(node) && !ts.isArrowFunction(node) && node !== declaration) return false;
      if (ts.isIdentifier(node) && node.text === "arguments") return !(ts.isPropertyAccessExpression(node.parent) && (node.parent.name.text === "length" || node.parent.name === node));
      return ts.forEachChild(node, visit) ?? false;
    };
    isUsed = !ts.isArrowFunction(declaration) && visit(declaration);
    withArguments.set(declaration, isUsed);
  }
  return isUsed;
};

const withOneOfArguments = new WeakMap<ts.SignatureDeclaration, boolean>();

/** Whether a function has `arguments[index]` and does more with that than to return it or pass it on. */
const usesOneOfArguments = (context: Context, declaration: ts.SignatureDeclaration): boolean => {
  let isUsed = withOneOfArguments.get(declaration);
  if (isUsed === undefined) {
    const visit = (node: ts.Node): boolean => {
      if (ts.isFunctionLike(node) && !ts.isArrowFunction(node) && node !== declaration) return false;
      if (ts.isElementAccessExpression(node) && isArgumentsElement(node) && !isOnlyPassedOn(context, node)) return true;
      return ts.forEachChild(node, visit) ?? false;
    };
    isUsed = !ts.isArrowFunction(declaration) && visit(declaration);
    withOneOfArguments.set(declaration, isUsed);
  }
  return isUsed;
};

/**
 * Whether there is no parameter for an argument, but the function can pass it on
 * with `body.apply(this, arguments)`. For anything else that it does with an
 * argument from there, it is not known which function that is.
 */
const isOnlyInArguments = ({ declaration, isBound }: Extract<Target, { kind: "function" }>, call: Call, index: number): boolean =>
  usesArguments(declaration) && (isBound === true || isIndirect(call) || parametersFor(declaration, call, index).length === 0);

/**
 * What a call can pass for a parameter of a function. For `f.call(object, a, b)`,
 * the first one gets `a`. It is `object` if someone gave a method the name `call`,
 * and `b` if `f` is the `call` of another function, so this gives all of those.
 */
export const passedAt = (call: Call, index: number): readonly ts.Expression[] | undefined => {
  const args = argumentsOf(call);
  if (isIndirect(call)) {
    const method = unwrap((call as ts.CallExpression).expression) as ts.PropertyAccessExpression;
    return method.name.text === "call" && !args.some(ts.isSpreadElement) ? args.slice(index) : undefined;
  }
  // A tag gets the text first.
  const place = ts.isTaggedTemplateExpression(call) ? index - 1 : index;
  return args.slice(0, place + 1).some(ts.isSpreadElement) ? undefined : args.slice(Math.max(place, 0), place + 1);
};

/** The parameters that an argument can be passed for. */
const parametersFor = (declaration: ts.SignatureDeclaration, call: Call, index: number): ts.ParameterDeclaration[] => {
  if (isIndirect(call)) return declaration.parameters.filter((_, position) => passedAt(call, position)?.includes(argumentsOf(call)[index]!) !== false);
  // A tag gets the text first.
  const place = ts.isTaggedTemplateExpression(call) ? index + 1 : index;
  const spread = argumentsOf(call).findIndex(ts.isSpreadElement);
  const isSpread = spread >= 0 && index >= spread;
  return declaration.parameters.filter(
    (parameter, position) => position === place || (position < place && parameter.dotDotDotToken) || (isSpread && position >= place),
  );
};

/** The one function that is called, if it is known and was not created by another function. */
export const directCallee = (context: Context, call: Call): ts.SignatureDeclaration | undefined => {
  const { targets, captured } = evaluateCallee(context, call);
  const [target] = targets;
  return targets.length === 1 && captured.length === 0 && target?.kind === "function" ? target.declaration : undefined;
};

interface State {
  values: WeakMap<ts.Expression, Value>;
  /** The answers that were cut short, although nothing else was being evaluated. Asking again gives the same. */
  cutShort: WeakMap<ts.Expression, Value>;
  /** The same for one call, of which the arguments are known. These are never changed once they are used. */
  valuesFor: WeakMap<Environment, WeakMap<ts.Expression, Value>>;
  /** What each call runs, if its arguments are not known. */
  callees: WeakMap<Call, Value>;
  inside: WeakMap<ts.Expression, readonly Target[]>;
  insideFor: WeakMap<Environment, WeakMap<ts.Expression, readonly Target[]>>;
  uses: Map<ts.SignatureDeclaration, Uses>;
  calls: Map<ts.SignatureDeclaration, Map<Key | "inside", boolean>>;
  getsFunctions: WeakMap<ts.Declaration, boolean | "asked">;
  /** The expressions that are being evaluated now, to notice when that goes in circles. */
  active: Set<ts.Expression>;
  activeInside: Set<ts.Expression>;
  /** How often something was left out to end a circle. */
  cuts: number;
  /** Number of expressions since the first of the active ones. */
  steps: number;
}

const states = new WeakMap<Context, State>();

const stateOf = (context: Context): State => {
  let state = states.get(context);
  if (!state) {
    state = { values: new WeakMap(), cutShort: new WeakMap(), valuesFor: new WeakMap(), callees: new WeakMap(), inside: new WeakMap(), insideFor: new WeakMap(), uses: new Map(), calls: new Map(), getsFunctions: new WeakMap(), active: new Set(), activeInside: new Set(), cuts: 0, steps: 0 };
    states.set(context, state);
  }
  return state;
};

/** The answers for these arguments, or those that hold for any. */
const answersFor = <T extends object>(all: WeakMap<ts.Expression, T>, byEnvironment: WeakMap<Environment, WeakMap<ts.Expression, T>>, env: Environment | undefined): WeakMap<ts.Expression, T> => {
  if (!env) return all;
  const known = byEnvironment.get(env) ?? new WeakMap<ts.Expression, T>();
  byEnvironment.set(env, known);
  return known;
};

/** Far more than normal code needs. It keeps functions that return each other from taking forever. */
const MAX_STEPS = 1_000;

export const evaluate = (context: Context, expression: ts.Expression, env?: Environment): Value => {
  const state = stateOf(context);
  const node = unwrap(expression);
  const values = answersFor(state.values, state.valuesFor, env);
  const known = values.get(node);
  if (known) return known;
  const isFirst = state.active.size === 0 && state.activeInside.size === 0;
  const cutShort = isFirst && !env ? state.cutShort.get(node) : undefined;
  if (cutShort) {
    state.cuts++;
    return cutShort;
  }
  if (isFirst) state.steps = 0;
  if (state.active.has(node) || state.steps++ > MAX_STEPS || isOutOfTime()) {
    state.cuts++;
    return UNRESOLVED;
  }
  const { cuts } = state;
  state.active.add(node);
  let value = UNRESOLVED;
  try {
    value = evaluateNode(context, node, env);
  } catch {
    // TypeScript can fail on the JavaScript of a package. Do not stop linting for that.
    state.cuts++;
  } finally {
    state.active.delete(node);
  }
  if (state.cuts === cuts) values.set(node, value);
  else if (isFirst && !env && !isOutOfTime()) state.cutShort.set(node, value);
  return value;
};

const evaluateNode = (context: Context, node: ts.Expression, env?: Environment): Value => writtenValue(context, node) ?? replacedImport(context, node, env) ?? (isPropertyOrElement(node) && isOfOtherThis(context, node) ? UNRESOLVED : valueInCode(context, node, env));

/** What the code says, without what a person wrote about it. */
export const valueInCode = (context: Context, node: ts.Expression, env?: Environment): Value => {
  const { checker } = context;
  if (isPropertyOrElement(node) && isReplacedByOthers(context, node)) return UNRESOLVED;
  if (isOfAnyKey(context, node)) return UNRESOLVED;
  const described = describedValue(context, node, env);
  if (described) return described;
  if (isFunctionLiteral(node)) return { targets: [{ kind: "function", declaration: node, isCreated: false, ...(env && { env }) }], captured: [] };
  const definitions = resolveFunctions(checker, node);
  if (definitions.length > 0) return merge(...definitions.map((definition) => definedValue(context, node, definition, env)));

  const branches = branchesOf(context, node);
  if (branches) {
    const possible = branches.filter((branch) => !isUnsetExport(context, branch));
    return possible.length > 0 ? merge(...possible.map((branch) => evaluate(context, branch, env))) : UNRESOLVED;
  }
  if (isList(checker, node)) return UNRESOLVED;
  const type = checker.getTypeAtLocation(node);
  if (ts.isCallExpression(node)) {
    if (isGlobalGetter(node.expression)) return UNRESOLVED;
    return moduleValueOf(context, node) ?? evaluateResult(context, node, env);
  }

  // Methods, such as those of the standard library.
  const declared = declarationsOf(checker, type, ts.SignatureKind.Call);
  if (declared.some((each) => each) && ts.isPropertyAccessExpression(node)) {
    const value = declaredValues(context, node, declared);
    return value.targets.some(({ kind }) => kind === "unresolved") ? (methodMadeBy(context, node.expression, node.name.text) ?? value) : value;
  }

  const value = ts.isIdentifier(node)
    ? evaluateVariable(context, node, env)
    : isPropertyOrElement(node)
      ? evaluateProperty(context, node, env)
      : UNRESOLVED;
  const isResolved = value.targets.every(({ kind }) => kind !== "unresolved");
  if (isResolved || isReassignable(checker, node)) return value;

  const standard = isPropertyOrElement(node) && type.flags & ts.TypeFlags.Any ? checker.getSignaturesOfType(typeOf(context, node), ts.SignatureKind.Call)[0]?.declaration : undefined;
  if (standard && isStandardLibrary(context.program, standard)) return standardValue(context, node, standard as ts.SignatureDeclaration);
  // Covers functions without source, such as the standard library.
  return declaredValues(context, node, declared);
};

/**
 * Whether something in a class can be another function than the one that is
 * written there, because a decorator gives something else for it.
 */
export const replacingDecorator = (context: Context, node: ts.Node): ts.Decorator | undefined => {
  const givesNothing = (target: Target): boolean => target.kind === "function" && (bodyOf(target.declaration) ? returnedBy(target.declaration).length === 0 && !isDeferred(target.declaration) : builtinOf(context, target.declaration)?.returns === "primitive");
  return decoratorsOf(node).find(({ expression }) => {
    const { targets } = evaluate(context, expression);
    return targets.length === 0 || !targets.every(givesNothing);
  });
};

/** Whether this is `items[key]`, or `const { [key]: item } = items`, and the key can be that of a method that every list has, such as `push`. */
const isOfAnyKey = (context: Context, node: ts.Expression): boolean => {
  if (ts.isElementAccessExpression(node)) return accessedName(context.checker, node) === undefined && mayBeInherited(context, typeOf(context, node.expression), node.argumentExpression);
  const variable = ts.isIdentifier(node) ? symbolOf(context.checker, node)?.valueDeclaration : undefined;
  const name = variable && ts.isBindingElement(variable) ? variable.propertyName : undefined;
  return name !== undefined && ts.isComputedPropertyName(name) && constantName(context.checker, name.expression) === undefined && mayBeInherited(context, context.checker.getTypeAtLocation(variable!.parent), name.expression);
};

/**
 * Whether this is `this.__importStar` where `this` is what a CommonJS module
 * exports, and that never gets such a property. TypeScript writes this to share
 * its helpers.
 */
const isUnsetExport = (context: Context, expression: ts.Expression): boolean => {
  const node = unwrap(expression);
  const file = node.getSourceFile();
  if (ts.isBinaryExpression(node) && node.operatorToken.kind === ts.SyntaxKind.AmpersandAmpersandToken) {
    return unwrap(node.left).kind === ts.SyntaxKind.ThisKeyword && isUnsetExport(context, node.right);
  }
  if (!ts.isPropertyAccessExpression(node) || unwrap(node.expression).kind !== ts.SyntaxKind.ThisKeyword || !isJavaScript(file)) return false;
  const isInside = ts.findAncestor(node, (ancestor) => (ts.isFunctionLike(ancestor) && !ts.isArrowFunction(ancestor)) || ts.isClassLike(ancestor)) !== undefined;
  if (isInside || sharesExports(file)) return false;
  // Something could set it under a name that is not clear, but only if it has the object.
  const { byName } = propertyWritesIn(context.checker, file);
  return !byName.has(node.name.text);
};

const sharing = new WeakMap<ts.SourceFile, boolean>();

/** Whether other code can get the object with the exports of a CommonJS module while that runs. */
export const sharesExports = (file: ts.SourceFile): boolean => {
  let isShared = sharing.get(file);
  if (isShared === undefined) {
    const visit = (node: ts.Node): boolean => {
      if (!ts.isIdentifier(node) || !/^(exports|module)$/.test(node.text)) return ts.forEachChild(node, visit) ?? false;
      const { parent } = node;
      if (ts.isPropertyAccessExpression(parent)) return parent.expression === node && node.text === "module";
      // `Object.defineProperty(exports, "__esModule", { value: true })`
      return !(ts.isCallExpression(parent) && parent.expression.getText() === "Object.defineProperty" && parent.arguments[1]?.getText().slice(1, -1) === "__esModule");
    };
    isShared = visit(file);
    sharing.set(file, isShared);
  }
  return isShared;
};

/** The type of an expression, also for `Object[PROTOTYPE]` in JavaScript, where TypeScript takes any text for the name. */
const typeOf = (context: Context, expression: ts.Expression): ts.Type => {
  const { checker } = context;
  const node = unwrap(expression);
  const type = checker.getTypeAtLocation(node);
  if (!(type.flags & ts.TypeFlags.Any) || !isPropertyOrElement(node)) return type;
  const name = accessedName(checker, node);
  const property = name === undefined ? undefined : checker.getPropertyOfType(checker.getApparentType(typeOf(context, node.expression)), name);
  return property ? checker.getTypeOfSymbolAtLocation(property, node) : type;
};

/** Whether this can be a method that was bound to one object, by `this.run = this.run.bind(this)`, and then copied to another. */
const mayBeBoundCopy = (context: Context, node: ts.PropertyAccessExpression | ts.ElementAccessExpression): boolean => {
  const { checker } = context;
  const name = accessedName(checker, node);
  const { byName, copies } = unclearWritesIn(context);
  if (name === undefined || !byName.get(name)?.some(({ value }) => value && isBoundToItself(value, name))) return false;
  const mayHave = (source: ts.Expression): boolean => (checker.getTypeAtLocation(source).flags & (ts.TypeFlags.Any | ts.TypeFlags.Unknown | ts.TypeFlags.TypeParameter)) !== 0 || checker.getPropertyOfType(checker.getTypeAtLocation(source), name) !== undefined;
  return copies.some(({ names, sources }) => !names && (!sources || sources.some(mayHave)));
};

/** Whether a function can be `run.bind(box)`, which has the same type as `run`, but changes another object than the one it is called on. */
const mayBeBound = (context: Context, expression: ts.Expression, declared: ts.SignatureDeclaration): boolean => {
  if (ts.isConstructorDeclaration(declared)) return false;
  const { bound, bindsAny } = typesIn(context.program, context.checker);
  if (!bindsAny && !bound.has(declared)) return false;
  const node = unwrap(expression);
  const symbol = ts.isIdentifier(node) || ts.isPropertyAccessExpression(node) ? symbolOf(context.checker, node) : undefined;
  return !symbol?.declarations?.includes(declared);
};

const declaredValues = (context: Context, expression: ts.Expression, all: readonly (ts.SignatureDeclaration | undefined)[]): Value => {
  const values = all.map((declared) => declaredValue(context, expression, declared));
  return values.length === 1 ? values[0]! : values.includes(UNRESOLVED) ? UNRESOLVED : merge(...values);
};

const declaredValue = (context: Context, expression: ts.Expression, declared: ts.SignatureDeclaration | undefined): Value => {
  if (declared && isStandardLibrary(context.program, declared)) return standardValue(context, expression, declared);
  if (declared && bodyOf(declared)) {
    // A function that another one returns can hold any callback, which its type does not tell.
    if (ts.findAncestor(declared.parent, ts.isFunctionLike)) return UNRESOLVED;
    const value = definedValue(context, unwrap(expression), declared);
    return mayBeBound(context, expression, declared) ? { ...value, targets: value.targets.map((target) => (target.kind === "function" ? { ...target, isBound: true } : target)) } : value;
  }
  const described = context.findEffects(expression);
  if (described) {
    const method = unwrap(expression);
    const overrides = declared && ts.isPropertyAccessExpression(method) ? overridesFrom(context, declared, classDeclarationOf(context, method.expression)) : [];
    return merge(valueOf(declarationFor(described, expression.getSourceFile())), ...overrides.map(valueOf));
  }
  const value = fromLibrary(context, expression);
  return value === UNRESOLVED && declared ? valueOf(declared) : value;
};

/** The value of an expression for which TypeScript finds the definition of a function. */
const definedValue = (context: Context, node: ts.Expression, definition: ts.SignatureDeclaration, env?: Environment): Value => {
  if (isReplaceable(context, node, definition) || isReplacedElsewhere(context, node, definition) || keepsArguments(context, node, definition)) return UNRESOLVED;
  if (hasUnclearOverride(context, definition)) return UNRESOLVED;
  const object = isPropertyOrElement(node) ? node.expression : undefined;
  const isExact = object !== undefined && isExactly(context.checker, object, definition.parent);
  const alike = isExact || !ts.isMethodDeclaration(definition) ? NO_LOOKALIKES : lookalikesOf(context, definition.parent, definition.name.getText());
  if (alike.isUnclear) return UNRESOLVED;
  if (ts.isClassDeclaration(definition.parent) && isAssignedVariable(context.contextOf(definition.getSourceFile()).checker, definition.parent)) return UNRESOLVED;
  const later = ts.isFunctionDeclaration(definition) ? laterValue(context.contextOf(definition.getSourceFile()), definition) : undefined;
  if (later) return evaluate(context.contextOf(definition.getSourceFile()), later);
  const targets = [definition, ...(isExact ? inheritedOverrides(context, definition) : overridesOf(context, definition)), ...alike.functions].map(
    (declaration): Target => ({ kind: "function", declaration, isCreated: false, ...(env && { env }) }),
  );
  const isBound = isPropertyOrElement(node) && mayBeBoundCopy(context, node);
  return merge({ targets: isBound ? targets.map((target): Target => ({ ...target, isBound }) as Target) : targets, captured: [] }, ...assignedLater(context, node, definition));
};

/** What `run = ...` puts in place of `function run() { ... }`, which JavaScript allows. */
const assignedLater = (context: Context, node: ts.Expression, definition: ts.SignatureDeclaration): Value[] => {
  if (!ts.isFunctionDeclaration(definition)) return [];
  const own = context.contextOf(definition.getSourceFile());
  const values = assignmentsIn(own, definition.getSourceFile()).get(definition) ?? [];
  // `function f() { ... } var f = ...`
  if (values.length === 0 && isAssignedVariable(own.checker, definition)) return [UNRESOLVED];
  return values.map((value) => {
    if (!value) return UNRESOLVED;
    if (!mayBeFunction(own, value)) return { targets: [], captured: [] };
    const found = evaluate(own, value);
    // Inside of another function, the value can depend on what that was called with.
    const isFixed = ts.findAncestor(value, ts.isFunctionLike) === undefined || found.targets.every((target) => target.kind !== "parameter" && (target.kind !== "function" || !keepsArguments(own, node, target.declaration)));
    return isFixed ? found : UNRESOLVED;
  });
};

/** Whether a method can be another function than the one in its class or object, because something is assigned to it. */
const isReplaceable = (context: Context, node: ts.Expression, definition: ts.SignatureDeclaration): boolean =>
  ts.isMethodDeclaration(definition) &&
  ts.isPropertyAccessExpression(node) &&
  !isJavaScript(definition.getSourceFile()) &&
  isRewritten(context, node.getSourceFile(), node.name.text);

interface ReplacingWrite {
  /** Undefined if a description of the property was given instead. */
  target?: ts.PropertyAccessExpression | ts.ElementAccessExpression;
  value?: ts.Expression;
}

interface Copy {
  target: ts.Expression | undefined;
  sources?: readonly ts.Expression[];
  /** For descriptions of properties, what those are called. */
  names?: readonly string[];
}

interface UnclearWrites {
  /** The functions that a property with this name can get, of an object that TypeScript does not know or that has the property already. */
  byName: ReadonlyMap<string, readonly ReplacingWrite[]>;
  /** What objects that are written in place have under this name. */
  members: ReadonlyMap<string, readonly ts.ObjectLiteralElementLike[]>;
  /** What is put in an object under a name that is not known. */
  unnamed: readonly ReplacingWrite[];
  /** The objects that get all properties of others, and those others if they are known. */
  copies: readonly Copy[];
  /** Every name in the code, by its text. */
  names: ReadonlyMap<string, readonly ts.Identifier[]>;
  /** Where a function with this name is used in another way than calling it on its object, such as `box.run.call(other)`. */
  taken: ReadonlyMap<string, readonly Taken[]>;
  /** The methods and properties that classes and objects have under this name. */
  methods: ReadonlyMap<string, readonly (ts.ClassElement | ts.ObjectLiteralElementLike)[]>;
  /** The objects that are written in place with all properties of another one in them. */
  spreads: readonly ts.ObjectLiteralExpression[];
  /** The classes, functions and objects of which another object can get all methods, as in `Object.create(Box.prototype)`. Undefined stands for one that is not known. */
  bases: ReadonlySet<ts.Node | undefined>;
  /** Whether there is such a prototype of a class or function that is not known, as in `(Box) => Object.create(Box.prototype)`. */
  hasUnknownPrototype: boolean;
  /** What those were written as. */
  baseExpressions: readonly ts.Expression[];
  /** The same for objects of which the code takes all functions, as in `Object.values(box)`. */
  lists: ReadonlySet<ts.Node | undefined>;
  /** The same for classes that are extended. */
  parents: ReadonlySet<ts.Node | undefined>;
  /** What is written in the prototype of a class or function: `Box.prototype.run = ...`. */
  onPrototypes: ReadonlyMap<ts.Node, readonly ts.Expression[]>;
}

interface Taken {
  /** What the function gets as `this`, if that is written there. */
  receiver?: ts.Expression;
}

const unclearWrites = new WeakMap<ts.Program, UnclearWrites>();

/** How a function is used there, or undefined if that is a plain call, or no use of it as a value. */
const useOf = (expression: ts.Identifier | ts.PropertyAccessExpression | ts.ElementAccessExpression): Taken | undefined => {
  let node: ts.Expression = expression;
  while (ts.isExpression(node.parent) && unwrap(node.parent) === expression) node = node.parent;
  const { parent } = node;
  if (ts.isPropertyAccessExpression(parent) && parent.expression === node) {
    const call = parent.parent;
    if (!/^(apply|bind|call)$/.test(parent.name.text)) return undefined;
    const [receiver] = ts.isCallExpression(call) && call.expression === parent ? call.arguments : [];
    return receiver && !ts.isSpreadElement(receiver) ? { receiver } : {};
  }
  // The name of a variable says little about a method, and a method that is held by one is found where it is taken from its object.
  if (ts.isIdentifier(expression)) return undefined;
  if (!ts.isExpression(parent) && !ts.isVariableDeclaration(parent) && !ts.isPropertyAssignment(parent) && !ts.isReturnStatement(parent) && !ts.isPropertyDeclaration(parent) && !ts.isExportAssignment(parent) && !ts.isParameter(parent)) return undefined;
  if ((ts.isCallExpression(parent) || ts.isNewExpression(parent) || ts.isElementAccessExpression(parent)) && parent.expression === node) return undefined;
  if (ts.isTypeOfExpression(parent) || ts.isPrefixUnaryExpression(parent) || ts.isDeleteExpression(parent) || (ts.isConditionalExpression(parent) && parent.condition === node)) return undefined;
  if (ts.isBinaryExpression(parent)) {
    if (/^([!=]==?|in|instanceof|[<>]=?)$/.test(parent.operatorToken.getText())) return undefined;
    if (parent.left === node && (parent.operatorToken.kind === ts.SyntaxKind.AmpersandAmpersandToken || assignmentTargets(parent).length > 0)) return undefined;
  }
  return {};
};

const isDefining = ({ expression }: ts.CallExpression): boolean => /^(Object|Reflect)\.definePropert(y|ies)$/.test(expression.getText());

interface Method {
  declaration: ts.SignatureDeclaration;
  name: string;
  /** What it is put in, as in `Box.prototype.run = ...`, if it is not written in a class or an object itself. */
  target?: ts.Expression;
}

/** The function that `this` belongs to, and the name that it has in its object or class. */
const methodAround = (node: ts.Node): Method | undefined => {
  const declaration = ts.findAncestor(node, (outer): outer is ts.SignatureDeclaration => (ts.isFunctionLike(outer) && !ts.isArrowFunction(outer)) || ts.isPropertyDeclaration(outer) || ts.isClassStaticBlockDeclaration(outer));
  if (!declaration || !ts.isFunctionLike(declaration)) return undefined;
  let value: ts.Node = declaration;
  while (ts.isParenthesizedExpression(value.parent)) value = value.parent;
  const { parent } = value;
  const holder = isFunctionLiteral(declaration) ? parent : declaration;
  if (ts.isBinaryExpression(holder) && holder.right === value) {
    const target = unwrap(holder.left);
    return ts.isPropertyAccessExpression(target) ? { declaration, name: target.name.text, target: target.expression } : undefined;
  }
  // `Object.defineProperty(Box.prototype, "size", { get: function () { ... } })`
  const call = holder.parent?.parent;
  if (ts.isObjectLiteralElementLike(holder) && ts.isCallExpression(call) && call.arguments[2] === holder.parent && isDefining(call)) {
    const key = unwrap(call.arguments[1]!);
    return ts.isStringLiteralLike(key) ? { declaration, name: key.text, target: call.arguments[0]! } : undefined;
  }
  const { name } = holder as ts.NamedDeclaration;
  return name && (ts.isIdentifier(name) || ts.isStringLiteralLike(name)) ? { declaration, name: name.text } : undefined;
};

/** Whether a node is `this`, or a variable for that: `const self = this`. */
const isThis = (checker: ts.TypeChecker, expression: ts.Expression): boolean => {
  const node = unwrap(expression);
  if (node.kind === ts.SyntaxKind.ThisKeyword) return true;
  const variable = ts.isIdentifier(node) ? symbolOf(checker, node)?.valueDeclaration : undefined;
  return variable !== undefined && ts.isVariableDeclaration(variable) && variable.initializer !== undefined && unwrap(variable.initializer).kind === ts.SyntaxKind.ThisKeyword;
};

/**
 * Whether `this.name` can be a method of another object than the one that the
 * function around it is written in: `box.run.call(other)`, or `run: box.run` in
 * another object. That only matters if something else has such a method.
 */
const isOfOtherThis = (context: Context, node: ts.PropertyAccessExpression | ts.ElementAccessExpression): boolean => {
  const { checker } = context;
  if (!isThis(checker, node.expression)) return false;
  const name = accessedName(checker, node);
  const around = name === undefined ? undefined : methodAround(node);
  if (!around || name === undefined) return false;
  const { bases, byName, hasUnknownPrototype, lists, methods, parents, taken, spreads } = unclearWritesIn(context);
  const container = isFunctionLiteral(around.declaration) ? around.declaration.parent.parent : around.declaration.parent;
  const isOwn = (member: ts.Node): boolean => member.parent === container;
  const has = (object: ts.Expression, property: string): boolean => checker.getPropertyOfType(checker.getTypeAtLocation(object), property) !== undefined;
  const isMixed = spreads.some(({ properties }) => {
    const parts = properties.filter(ts.isSpreadAssignment).filter(({ expression }) => has(expression, around.name));
    return parts.length > 0 && properties.some((property) => (ts.isSpreadAssignment(property) ? !parts.includes(property) && has(property.expression, name) : property.name?.getText() === name));
  });
  if (isMixed) return true;
  const mayHold = (member: ts.Node): boolean => !(ts.isPropertyAssignment(member) || ts.isPropertyDeclaration(member)) || (member.initializer !== undefined && (mayBeFunction(context, member.initializer) || mayDescribe(checker, member.initializer)));
  const written = around.target;
  const isOtherWrite = ({ target, value }: ReplacingWrite): boolean => (!value || mayBeFunction(context, value)) && !(written && target?.expression.getText() === written.getText());
  const others = (methods.get(name) ?? []).filter((member) => !isOwn(member) && mayHold(member));
  const isElsewhere = others.length > 0 || byName.get(name)?.some(isOtherWrite) === true;
  const uses = taken.get(around.name) ?? [];
  if (isElsewhere && uses.length > 0) return true;
  // `(one, other) => ({ ...one, ...other })`
  const isUnknown = ({ expression }: ts.SpreadAssignment): boolean => (checker.getTypeAtLocation(expression).flags & (ts.TypeFlags.Any | ts.TypeFlags.Unknown | ts.TypeFlags.TypeParameter)) !== 0;
  if (isElsewhere && ts.isObjectLiteralExpression(container) && spreads.some(({ properties }) => properties.length > 1 && properties.some((property) => ts.isSpreadAssignment(property) && isUnknown(property)))) return true;
  if (isElsewhere) {
    const home = homeOf(checker, written ?? (ts.isFunctionDeclaration(around.declaration) || ts.isVariableDeclaration(around.declaration.parent) ? around.declaration : container));
    const isOverride = ({ parent }: ts.Node): boolean => ts.isClassLike(parent) && parent.heritageClauses?.some(({ token }) => token === ts.SyntaxKind.ExtendsKeyword) === true;
    // What a class has instead of the method of another class is found by its type, except for a getter.
    if (mayInclude(parents, home) && others.some((member) => isOverride(member) && (!ts.isClassLike(container) || ts.isAccessor(member)))) return true;
    if (mayInclude(bases, home) || (hasUnknownPrototype && isPassedAsValue(context, home))) return true;
    // The prototype of a class or function has to be written somewhere to get into such a list, so that is one of the bases.
    if ((home === undefined || ts.isObjectLiteralExpression(home)) && mayInclude(lists, home)) return true;
  }
  return uses.some(({ receiver }) => receiver !== undefined && !isThis(checker, receiver) && (checker.getTypeAtLocation(receiver).flags & (ts.TypeFlags.Any | ts.TypeFlags.Unknown) ? true : has(receiver, name) && !isIn(checker, receiver, container)));
};

const isPlaceInList = (checker: ts.TypeChecker, key: ts.Expression): boolean => (checker.getTypeAtLocation(key).flags & ts.TypeFlags.NumberLike) !== 0;

/** The objects in an expression of which another object can get all methods. */
const basesIn = (checker: ts.TypeChecker, node: ts.Node): ts.Expression[] => {
  const isNew = (value: ts.Expression): boolean => ts.isNewExpression(unwrap(value));
  if (ts.isPropertyAssignment(node) && node.name.getText().replace(/["']/g, "") === "__proto__") return [node.initializer];
  if (ts.isBinaryExpression(node) && node.operatorToken.kind === ts.SyntaxKind.EqualsToken) {
    const target = unwrap(node.left);
    const name = isPropertyOrElement(target) ? accessedName(checker, target) : undefined;
    return name === "__proto__" || (name === "prototype" && isNew(node.right)) ? [node.right] : [];
  }
  return givesMethods(checker, node) ? [node as ts.Expression] : [];
};

/** Whether this is something like `Box.prototype`, used as a value and not only to read or write one method. */
const givesMethods = (checker: ts.TypeChecker, node: ts.Node): boolean => {
  if (!ts.isExpression(node) || !isPrototype(checker, node)) return false;
  let value: ts.Expression = node;
  while (ts.isExpression(value.parent) && unwrap(value.parent) === node) value = value.parent;
  const { parent } = value;
  if (isPropertyOrElement(parent) && parent.expression === value) return accessedName(checker, parent) === undefined && assignmentTargets(parent.parent).every((target) => unwrap(target) !== parent);
  if (ts.isCallExpression(parent) && parent.arguments[0] === value && isDefining(parent)) return false;
  return !(ts.isBinaryExpression(parent) && (parent.left === value || /^([!=]==?|in|instanceof)$/.test(parent.operatorToken.getText())));
};

const isPrototype = (checker: ts.TypeChecker, expression: ts.Expression): boolean => {
  const node = unwrap(expression);
  return isPropertyOrElement(node) && accessedName(checker, node) === "prototype";
};

const mayHaveMethods = (checker: ts.TypeChecker, expression: ts.Expression): boolean => (checker.getTypeAtLocation(expression).flags & (ts.TypeFlags.Any | ts.TypeFlags.Unknown | ts.TypeFlags.Object)) !== 0;

/** The methods in an expression such as `Box.prototype`, if it is clear what `Box` is. */
const methodsOfPrototype = (context: Context, node: ts.Expression): readonly (ts.SignatureDeclaration | ts.Expression)[] | undefined => {
  const { checker } = context;
  const home = isPrototype(checker, node) ? homeOf(checker, node) : undefined;
  if (!home || home.getSourceFile().isDeclarationFile) return undefined;
  const members = ts.isClassLike(home) ? home.members.filter((member) => (ts.isMethodDeclaration(member) || ts.isAccessor(member)) && !(ts.getCombinedModifierFlags(member) & ts.ModifierFlags.Static)) : ts.isObjectLiteralExpression(home) ? [home] : [];
  return [...(members as ts.SignatureDeclaration[]), ...(unclearWritesIn(context).onPrototypes.get(home) ?? [])];
};

/** The class of which this expression gives the methods to another object, as in `Object.create(Box.prototype)`. */
export const classGivenBy = (checker: ts.TypeChecker, node: ts.Node): ts.ClassLikeDeclaration | undefined => {
  if (!givesMethods(checker, node)) return undefined;
  const home = homeOf(checker, node);
  return home && ts.isClassLike(home) && !home.getSourceFile().isDeclarationFile ? home : undefined;
};

/** The class, function or object that the methods of an object are written in, if that is clear. */
export const homeOf = (checker: ts.TypeChecker, node: ts.Node, depth = 0): ts.Node | undefined => {
  if (depth > 10) return undefined;
  if (ts.isClassLike(node) || ts.isFunctionLike(node)) return node;
  if (ts.isObjectLiteralExpression(node)) {
    const { parent } = node;
    return ts.isBinaryExpression(parent) && isPrototype(checker, parent.left) ? homeOf(checker, parent.left, depth + 1) : node;
  }
  if (!ts.isExpression(node)) return undefined;
  const value = unwrap(node);
  if (isPrototype(checker, value) || ts.isNewExpression(value)) return homeOf(checker, (value as ts.PropertyAccessExpression | ts.NewExpression).expression, depth + 1);
  if (value !== node) return homeOf(checker, value, depth + 1);
  // The object can also be of a class that extends this one, but that has its own methods, and what it extends is looked up as well.
  if (value.kind === ts.SyntaxKind.ThisKeyword) {
    const type = checker.getTypeAtLocation(value).symbol?.valueDeclaration;
    return type && ts.isClassLike(type) ? type : undefined;
  }
  if (ts.isCallExpression(value) && /^Object\.getPrototypeOf$/.test(value.expression.getText()) && value.arguments[0]) return homeOf(checker, value.arguments[0], depth + 1);
  const symbol = ts.isIdentifier(value) ? symbolOf(checker, value) : undefined;
  const declaration = symbol?.valueDeclaration;
  if (!declaration) return undefined;
  if (ts.isFunctionDeclaration(declaration) || ts.isClassLike(declaration) || declaration.getSourceFile().isDeclarationFile) return declaration;
  if (!ts.isVariableDeclaration(declaration) || !declaration.initializer || !keepsInitialValue(checker, declaration)) return undefined;
  const initial = unwrap(declaration.initializer);
  return isFunctionLiteral(initial) ? initial : homeOf(checker, initial, depth + 1);
};

/** Whether a class or function can get to code that does not mention it by its name. */
const isPassedAsValue = (context: Context, home: ts.Node | undefined): boolean => {
  const declaration = home && (ts.isFunctionExpression(home) || ts.isClassExpression(home)) && ts.isVariableDeclaration(home.parent) ? home.parent : home;
  const name = declaration && ts.getNameOfDeclaration(declaration as ts.Declaration);
  if (!name || !ts.isIdentifier(name)) return true;
  return (unclearWritesIn(context).names.get(name.text) ?? []).some((node) => {
    const { parent } = node;
    if (node === name || ts.isExportSpecifier(parent) || ts.isImportSpecifier(parent)) return ts.isExportSpecifier(parent) && parent.propertyName !== undefined;
    if ((ts.isNewExpression(parent) || ts.isPropertyAccessExpression(parent)) && parent.expression === node) return false;
    if (ts.isBinaryExpression(parent) && (parent.left === node || parent.operatorToken.kind === ts.SyntaxKind.InstanceOfKeyword)) return false;
    // `exports.Box = Box` and `module.exports = { Box: Box }`: whoever takes it from there has to use that name.
    const target = ts.isPropertyAssignment(parent) || ts.isShorthandPropertyAssignment(parent) ? parent.name : ts.isBinaryExpression(parent) && ts.isPropertyAccessExpression(parent.left) ? parent.left.name : undefined;
    if (target === node && !ts.isShorthandPropertyAssignment(parent)) return false;
    const holder = ts.isBinaryExpression(parent) ? parent : parent.parent.parent;
    return !(target && target.getText() === name.text && ts.isBinaryExpression(holder) && isExports(ts.isPropertyAccessExpression(holder.left) && holder === parent ? holder.left.expression : holder.left));
  });
};

const valuesNamed = new WeakMap<ts.Program, Map<string, readonly ts.Expression[] | undefined>>();

/**
 * Every value that an object of this program can have under a name, or
 * undefined if it can get one in a way that does not show: from a prototype, a
 * getter, a copy of another object, or under a name that is computed.
 */
export const valuesUnder = (context: Context, name: string): readonly ts.Expression[] | undefined => {
  const known = valuesNamed.get(context.program) ?? new Map<string, readonly ts.Expression[] | undefined>();
  valuesNamed.set(context.program, known);
  if (!known.has(name)) known.set(name, findValuesUnder(context, name));
  return known.get(name);
};

const findValuesUnder = (context: Context, name: string): readonly ts.Expression[] | undefined => {
  const { checker, program } = context;
  const { baseExpressions, byName, copies, methods, names, spreads, unnamed } = unclearWritesIn(context);
  /** Whether something can have this property, as far as its type tells. */
  const mayHave = (type: ts.Type): boolean => {
    if (type.isUnionOrIntersection()) return type.types.some(mayHave);
    if (type.flags & (ts.TypeFlags.Any | ts.TypeFlags.Unknown | ts.TypeFlags.TypeParameter | ts.TypeFlags.NonPrimitive)) return true;
    return checker.getPropertyOfType(type, name) !== undefined || checker.getIndexInfoOfType(type, ts.IndexKind.String) !== undefined;
  };
  const mayHaveAt = (expression: ts.Expression): boolean => mayHave(checker.getTypeAtLocation(expression));
  const values: ts.Expression[] = [];
  for (const member of methods.get(name) ?? []) {
    if (ts.isPropertyDeclaration(member) ? ts.getCombinedModifierFlags(member) & ts.ModifierFlags.Static : !ts.isPropertyAssignment(member)) return undefined;
    const { initializer } = member as ts.PropertyDeclaration | ts.PropertyAssignment;
    const holder = member.parent.parent;
    // All objects with that prototype share it.
    if (ts.isBinaryExpression(holder) || (ts.isPropertyAssignment(holder) && !ts.isIdentifier(holder.name))) return undefined;
    if (initializer) values.push(initializer);
  }
  for (const { target, value } of byName.get(name) ?? []) {
    if (!target || !value || isPrototype(checker, target.expression) || isFunctionType(checker, checker.getTypeAtLocation(target.expression)) || checker.getTypeAtLocation(target.expression).getConstructSignatures().length > 0) return undefined;
    values.push(value);
  }
  // `constructor(readonly items: string[])`
  if (names.get(name)?.some(({ parent }) => (ts.isParameter(parent) && ts.isParameterPropertyDeclaration(parent, parent.parent)) || (ts.isBindingElement(parent) && ts.isObjectBindingPattern(parent.parent) && parent.parent.elements.some(({ dotDotDotToken }) => dotDotDotToken)))) return undefined;
  const isListed = ({ target, value }: ReplacingWrite): boolean =>
    (value !== undefined && isPrimitive(checker, value)) ||
    (target !== undefined && ((ts.isElementAccessExpression(target) && isPlaceInList(checker, target.argumentExpression)) || !mayHaveAt(target.expression)));
  if (!unnamed.every(isListed)) return undefined;
  if (!copies.every(({ target, sources, names }) => (names ? !names.includes(name) : target !== undefined && sources !== undefined && !sources.some(mayHaveAt) && !mayHaveAt(target)))) return undefined;
  if (baseExpressions.some(mayHaveAt)) return undefined;
  const mayGet = (literal: ts.ObjectLiteralExpression): boolean => {
    const wanted = checker.getContextualType(literal);
    return literal.properties.some((property) => ts.isSpreadAssignment(property) && mayHaveAt(property.expression)) || (wanted !== undefined && mayHave(wanted)) || mayHaveAt(literal);
  };
  if (spreads.some(mayGet) || restsIn(context).some(mayHave) || typesFromElsewhere(program, checker).some(mayHave)) return undefined;
  return values;
};

/** The types of `rest` in `const { name, ...rest } = item`. */
const restsIn = ({ checker, program }: Context): readonly ts.Type[] => typesIn(program, checker).rests;

/** The types of what is created by code that is not in this program, such as `new Image()`. Something that looks the same can get those. */
const typesFromElsewhere = (program: ts.Program, checker: ts.TypeChecker): readonly ts.Type[] => typesIn(program, checker).created;

interface TypesOfProgram {
  rests: readonly ts.Type[];
  created: readonly ts.Type[];
  /** The functions of which something uses `bind`. */
  bound: ReadonlySet<ts.SignatureDeclaration>;
  /** Whether that can be any function: `<F extends Function>(run: F) => run.bind(box)`. */
  bindsAny: boolean;
}

const typesOfPrograms = new WeakMap<ts.Program, TypesOfProgram>();

const typesIn = (program: ts.Program, checker: ts.TypeChecker): TypesOfProgram => {
  const known = typesOfPrograms.get(program);
  if (known) return known;
  const rests = new Set<ts.Type>();
  const created = new Set<ts.Type>();
  const bound = new Set<ts.SignatureDeclaration>();
  let bindsAny = false;
  const visit = (node: ts.Node): void => {
    if (ts.isBindingElement(node) && node.dotDotDotToken && ts.isObjectBindingPattern(node.parent)) rests.add(checker.getTypeAtLocation(node));
    // `run.bind` and `run[key]`
    if (ts.isPropertyAccessExpression(node) ? node.name.text === "bind" : ts.isElementAccessExpression(node) && ["bind", undefined].includes(accessedName(checker, node))) {
      const type = checker.getTypeAtLocation((node as ts.PropertyAccessExpression | ts.ElementAccessExpression).expression);
      bindsAny ||= (type.flags & ts.TypeFlags.TypeParameter) !== 0;
      for (const each of type.isUnionOrIntersection() ? [type, ...type.types] : [type]) {
        for (const { declaration } of each.getCallSignatures()) if (declaration && ts.isFunctionLike(declaration)) bound.add(declaration);
      }
    }
    if (ts.isNewExpression(node) || ts.isCallExpression(node)) {
      const type = checker.getTypeAtLocation(node);
      if (type.symbol?.declarations?.some((declaration) => declaration.getSourceFile().isDeclarationFile)) created.add(type);
    }
    ts.forEachChild(node, visit);
  };
  for (const file of codeFilesOf(program)) visit(file);
  const found = { rests: [...rests], created: [...created], bound, bindsAny };
  typesOfPrograms.set(program, found);
  return found;
};

/** Whether a private field is only used to call it, so that it never gets another function and nothing else gets this one. */
const isOnlyCalled = ({ name, parent }: ts.PropertyDeclaration): boolean => {
  const visit = (node: ts.Node): boolean => {
    if (ts.isPrivateIdentifier(node) && node !== name && node.text === (name as ts.PrivateIdentifier).text) {
      const { parent: access } = node;
      return ts.isPropertyAccessExpression(access) && ts.isCallExpression(access.parent) && access.parent.expression === access;
    }
    return !ts.forEachChild(node, (child) => !visit(child));
  };
  return visit(parent);
};

/** The function in `#reset = () => { ... }`. */
const privateFunction = ({ checker }: Context, name: ts.PrivateIdentifier): ts.SignatureDeclaration | undefined => {
  const field = checker.getSymbolAtLocation(name)?.valueDeclaration;
  if (!field || !ts.isPropertyDeclaration(field) || !field.initializer || !ts.isPrivateIdentifier(field.name) || !isOnlyCalled(field)) return undefined;
  const value = unwrap(field.initializer);
  return isFunctionLiteral(value) ? value : undefined;
};

/** Whether the function in a field of a class is only ever called on the object that it was created for. */
export const isOnlyInItsObject = (context: Context, field: ts.PropertyDeclaration): boolean => {
  const { checker } = context;
  const { bases, byName, copies, hasUnknownPrototype, lists, taken } = unclearWritesIn(context);
  if (!ts.isIdentifier(field.name) && !ts.isPrivateIdentifier(field.name)) return false;
  const name = field.name.text;
  if (ts.getCombinedModifierFlags(field) & ts.ModifierFlags.Static || byName.has(name) || taken.has(name)) return false;
  if (ts.isPrivateIdentifier(field.name)) return isOnlyCalled(field);
  if (hasUnknownPrototype || [...bases, ...lists].some((home) => home === undefined || home === field.parent)) return false;
  const mayHave = (source: ts.Expression): boolean => {
    const type = checker.getTypeAtLocation(source);
    return (type.flags & (ts.TypeFlags.Any | ts.TypeFlags.Unknown | ts.TypeFlags.TypeParameter)) !== 0 || checker.getPropertyOfType(type, name) !== undefined;
  };
  return copies.every(({ sources, names }) => names !== undefined || (sources !== undefined && !sources.some(mayHave)));
};

/** Whether nothing gives a property with this name a getter or setter, or keeps it from being set. */
export const isPlainProperty = (context: Context, name: string): boolean => {
  const { byName, copies, methods, names, unnamed } = unclearWritesIn(context);
  return (
    !["freeze", "defineProperties", "__defineGetter__", "__defineSetter__"].some((each) => names.has(each)) &&
    !methods.get(name)?.some((member) => ts.isAccessor(member)) &&
    !byName.get(name)?.some(({ target }) => target === undefined) &&
    !(copies.some(({ target, names }) => target === undefined && !names) && unnamed.length > 0)
  );
};

/** Whether one of them can be this one. */
const mayInclude = (homes: ReadonlySet<ts.Node | undefined>, home: ts.Node | undefined): boolean => homes.has(home) || homes.has(undefined) || (home === undefined && homes.size > 0);

/** Whether an object is the one that is written there, or made from the class that is. */
const isIn = (checker: ts.TypeChecker, object: ts.Expression, container: ts.Node): boolean => checker.getTypeAtLocation(object).symbol?.valueDeclaration === container;

/** The functions of `Object` and `Reflect` that put something in an object. */
const WRITES_PROPERTIES = /^(assign|create|defineProperty|defineProperties|set|setPrototypeOf)$/;

/** Whether this is a property of `Object` or `Reflect`, or can be. */
const isOfObject = (checker: ts.TypeChecker, node: ts.Expression): boolean => {
  if (!isPropertyOrElement(node)) return false;
  const object = unwrap(node.expression);
  if (ts.isIdentifier(object) && /^(Object|Reflect)$/.test(object.text)) return true;
  const { symbol } = checker.getTypeAtLocation(object);
  return symbol?.name === "ObjectConstructor" || symbol?.name === "Reflect";
};

/** Whether a value can be `util.inherits` of Node.js, also because it is not known what it is. */
const mayBeInherits = (context: Context, value: ts.Expression): boolean => {
  const declared = declarationsOf(context.checker, context.checker.getTypeAtLocation(value), ts.SignatureKind.Call);
  return declared.length === 0 || declared.some((declaration) => !declaration || isInherits(context, declaration));
};

const unclearWritesIn = (context: Context): UnclearWrites => {
  const { program, checker } = context;
  const known = unclearWrites.get(program);
  if (known) return known;
  const byName = new Map<string, ReplacingWrite[]>();
  const members = new Map<string, ts.ObjectLiteralElementLike[]>();
  const copies: Copy[] = [];
  const names = new Map<string, ts.Identifier[]>();
  const unnamed: ReplacingWrite[] = [];
  const add = <T>(map: Map<string, T[]>, name: string, item: T): void => addTo(map, name, item);
  const taken = new Map<string, Taken[]>();
  const methods = new Map<string, (ts.ClassElement | ts.ObjectLiteralElementLike)[]>();
  const spreads: ts.ObjectLiteralExpression[] = [];
  const bases: ts.Expression[] = [];
  const parents: ts.Expression[] = [];
  const lists: ts.Expression[] = [];
  const addTaken = (node: ts.Node): void => {
    bases.push(...basesIn(checker, node));
    if (ts.isCallExpression(node) && node.arguments[0] && /^(Object\.(entries|getOwnPropertyDescriptors?|values)|Reflect\.(get|getOwnPropertyDescriptor))$/.test(node.expression.getText())) lists.push(node.arguments[0]);
    if (ts.isHeritageClause(node) && node.token === ts.SyntaxKind.ExtendsKeyword && ts.isClassLike(node.parent)) parents.push(...node.types.map(({ expression }) => expression));
    if (ts.isObjectLiteralExpression(node) && node.properties.some(ts.isSpreadAssignment)) spreads.push(node);
    if ((ts.isClassElement(node) || ts.isObjectLiteralElementLike(node)) && node.name) {
      const name = ts.isComputedPropertyName(node.name) ? constantName(checker, node.name.expression) : node.name.text;
      if (name !== undefined) add(methods, name, node);
    }
    if (ts.isBindingElement(node) && ts.isObjectBindingPattern(node.parent)) add(taken, (node.propertyName ?? node.name).getText(), {});
    const use = isPropertyOrElement(node) || ts.isIdentifier(node) ? useOf(node) : undefined;
    const name = !use ? undefined : ts.isIdentifier(node) ? node.text : accessedName(checker, node as ts.PropertyAccessExpression);
    if (use && name !== undefined) add(taken, name, use);
    // `for (const key in box) box[key].call(other)`
    if (use && ts.isElementAccessExpression(node) && name === undefined && !(use.receiver && isThis(checker, use.receiver)) && !isPlaceInList(checker, node.argumentExpression)) lists.push(node.expression);
  };
  /** `util.inherits(Child, Parent)`, by which instances of the child get all methods of the parent. */
  const addInherits = (node: ts.Node): void => {
    if (!ts.isIdentifier(node) && !isPropertyOrElement(node)) return;
    const isMentioned = ts.isIdentifier(node) ? node.text === "inherits" && !isNameOfProperty(node) : accessedName(checker, node) === "inherits";
    if (!isMentioned || !mayBeInherits(context, node)) return;
    let callee: ts.Expression = node;
    while (ts.isExpression(callee.parent) && unwrap(callee.parent) === node) callee = callee.parent;
    const call = ts.isCallExpression(callee.parent) && callee.parent.expression === callee && !callee.parent.arguments.some(ts.isSpreadElement) ? callee.parent : undefined;
    // Under another name, it is not known what it gets.
    bases.push(call?.arguments[1] ?? node);
    copies.push({ target: undefined });
  };
  const visit = (node: ts.Node): void => {
    addTaken(node);
    addInherits(node);
    if (ts.isIdentifier(node)) {
      const same = names.get(node.text);
      if (same) same.push(node);
      else names.set(node.text, [node]);
    }
    for (const target of assignmentTargets(node).map(unwrap)) {
      if (!isPropertyOrElement(target) || ts.isDeleteExpression(node)) continue;
      const isPlain = ts.isBinaryExpression(node) && node.operatorToken.kind === ts.SyntaxKind.EqualsToken && unwrap(node.left) === target;
      const name = accessedName(checker, target);
      if (name === "__proto__") copies.push({ target: target.expression, ...(isPlain && { sources: [node.right] }) });
      if (name !== undefined) add(byName, name, { target, ...(isPlain && { value: node.right }) });
      else if (ts.isElementAccessExpression(target)) unnamed.push({ target, ...(isPlain && { value: node.right }) });
    }
    if (ts.isObjectLiteralElementLike(node) && node.name && !ts.isAccessor(node)) {
      const name = ts.isComputedPropertyName(node.name) ? constantName(checker, node.name.expression) : node.name.text;
      if (name !== undefined) add(members, name, node);
    }
    if (isPropertyOrElement(node)) {
      const method = accessedName(checker, node);
      if (method !== undefined && WRITES_PROPERTIES.test(method)) addUse(node, method);
    }
    // `const { assign } = Object`
    if (ts.isBindingElement(node) && ts.isVariableDeclaration(node.parent.parent) && node.parent.parent.initializer && /^(globalThis\.)?(Object|Reflect)$/.test(node.parent.parent.initializer.getText())) {
      const method = (node.propertyName ?? node.name).getText();
      if (node.dotDotDotToken) copies.push({ target: undefined });
      else if (WRITES_PROPERTIES.test(method)) addName(node, method);
    }
    if (ts.isImportSpecifier(node) || ts.isImportClause(node)) imports.push(node);
    ts.forEachChild(node, visit);
  };

  /** What a call of `Object.assign` or one of the others does. */
  const addCall = (method: string, args: readonly ts.Expression[]): void => {
    const base = method === "create" ? args[0] : method === "setPrototypeOf" ? args[1] : undefined;
    if (base && base.kind !== ts.SyntaxKind.NullKeyword && mayHaveMethods(checker, base)) bases.push(ts.isSpreadElement(base) ? base.expression : base);
    if (method === "create" && args.length < 2 && !args.some(ts.isSpreadElement)) return;
    const [first, second] = args.map(unwrap);
    const isCopy = method === "assign" || method === "setPrototypeOf";
    const isSpread = args.some(ts.isSpreadElement);
    const isMany = method === "defineProperties" || method === "create";
    const known = second && isMany && ts.isObjectLiteralExpression(second) ? second.properties.map(({ name }) => (name && ts.isComputedPropertyName(name) ? constantName(checker, name.expression) : name?.text)) : undefined;
    const name = second && (method === "defineProperty" || (method === "set" && args.length > 2)) ? constantName(checker, second) : undefined;
    const names = (known ?? [name]).filter((each) => each !== undefined);
    const isNamed = names.length > 0 && names.length === (known ?? [name]).length;
    // `map.set(key, value)` is something else than `Reflect.set(object, key, value)`.
    if (method !== "set" || args.length > 2) copies.push({ target: method === "create" || isSpread ? undefined : first, ...(isCopy && !isSpread && { sources: args.slice(1) }), ...(isNamed && !isSpread && { names }) });
    for (const described of names) add(byName, described, {});
  };
  const imports: (ts.ImportSpecifier | ts.ImportClause)[] = [];
  /** Variables that can hold such a function, and which one. */
  const otherNames = new Map<ts.Declaration, Set<string>>();
  const waiting: (() => void)[] = [];
  const addName = (declaration: ts.Declaration, method: string): void => {
    const methods = otherNames.get(declaration) ?? new Set<string>();
    if (methods.has(method)) return;
    otherNames.set(declaration, methods.add(method));
    const name = ts.getNameOfDeclaration(declaration);
    if (!name || !ts.isIdentifier(name)) return void copies.push({ target: undefined });
    waiting.push(() => {
      const isIt = (reference: ts.Identifier): boolean => reference !== name && !isNameOfProperty(reference) && symbolOf(checker, reference)?.valueDeclaration === declaration;
      const files = new Map([[name.getSourceFile(), new Set([name.text])]]);
      for (const other of imports) {
        if (!other.name || symbolOf(checker, other.name)?.valueDeclaration !== declaration) continue;
        const file = other.getSourceFile();
        files.set(file, (files.get(file) ?? new Set()).add(other.name.text));
      }
      for (const [file, texts] of files) for (const text of texts) for (const reference of names.get(text) ?? []) if (reference.getSourceFile() === file && isIt(reference)) addUse(reference, method, declaration);
    });
  };
  /** One place where such a function is called, or gets another name. */
  const addUse = (expression: ts.Expression, method: string, variable?: ts.Declaration): void => {
    let node: ts.Node = expression;
    for (;;) {
      const { parent } = node;
      if (ts.isCallExpression(parent) && parent.expression === node) return addCall(method, parent.arguments);
      const isObject = (variable !== undefined || node !== expression || isOfObject(checker, expression)) && !ts.isImportSpecifier(parent) && !ts.isImportClause(parent);
      // `map.set` that is only passed on has nothing to do with this.
      if (!isObject) return;
      if (ts.isPropertyAccessExpression(parent) && parent.expression === node && ts.isCallExpression(parent.parent) && parent.parent.expression === parent) {
        const call = parent.parent;
        const [first, list] = call.arguments;
        if (parent.name.text === "bind" && call.arguments.length < 2 && !(first && ts.isSpreadElement(first))) {
          node = call;
          continue;
        }
        if (parent.name.text === "call" && !(first && ts.isSpreadElement(first))) return addCall(method, call.arguments.slice(1));
        if (parent.name.text === "apply" && list && ts.isArrayLiteralExpression(unwrap(list))) return addCall(method, (unwrap(list) as ts.ArrayLiteralExpression).elements);
        // `extend.apply(this, arguments)` inside of `extend` passes what that got.
        if (parent.name.text === "apply" && list && ts.isIdentifier(list) && list.text === "arguments" && variable && ts.findAncestor(call, ts.isFunctionLike) === variable) return;
        return void copies.push({ target: undefined });
      }
      if (ts.isTypeOfExpression(parent) || ts.isPrefixUnaryExpression(parent) || ts.isExpressionStatement(parent) || ts.isIfStatement(parent) || ts.isTypeQueryNode(parent)) return;
      if (ts.isConditionalExpression(parent) && parent.condition === node) return;
      if (ts.isBinaryExpression(parent)) {
        const operator = parent.operatorToken.kind;
        if (parent.left === node && operator === ts.SyntaxKind.EqualsToken) return;
        if (/^([!=]==?|in|instanceof)$/.test(parent.operatorToken.getText()) || (operator === ts.SyntaxKind.CommaToken && parent.left === node)) return;
        if (operator === ts.SyntaxKind.EqualsToken) {
          const target = unwrap(parent.left);
          const declaration = ts.isIdentifier(target) ? symbolOf(checker, target)?.valueDeclaration : undefined;
          // `Object.assign = Object.assign || function () { ... }`
          if (isPropertyOrElement(target) && isOfObject(checker, target)) return;
          if (!declaration || declaration.getSourceFile() !== parent.getSourceFile()) return void copies.push({ target: undefined });
          addName(declaration, method);
        }
        node = parent;
        continue;
      }
      if (ts.isParenthesizedExpression(parent) || ts.isConditionalExpression(parent) || ts.isAsExpression(parent) || ts.isNonNullExpression(parent) || ts.isSatisfiesExpression(parent)) {
        node = parent;
        continue;
      }
      if (ts.isVariableDeclaration(parent) && parent.initializer === node && ts.isIdentifier(parent.name)) return addName(parent, method);
      if (ts.isExportSpecifier(parent) || ts.isExportAssignment(parent)) return;
      return void copies.push({ target: undefined });
    }
  };
  for (const file of codeFilesOf(program)) visit(file);
  for (const next of waiting) next();
  const onPrototypes = new Map<ts.Node, ts.Expression[]>();
  for (const { target, value } of [...[...byName.values()].flat(), ...unnamed]) {
    const home = target && value && isPrototype(checker, target.expression) ? homeOf(checker, target.expression) : undefined;
    if (home) addTo(onPrototypes, home, value!);
  }
  for (const { target, value } of byName.get("prototype") ?? []) {
    const home = target && value ? homeOf(checker, target) : undefined;
    if (home) addTo(onPrototypes, home, value!);
  }
  const homesOf = (expressions: readonly ts.Expression[]): ReadonlySet<ts.Node | undefined> => {
    const homes = new Set<ts.Node | undefined>();
    const addHome = (home: ts.Node | undefined): void => {
      // Something from the standard library has none of the methods of this code.
      if (homes.has(home) || (home?.getSourceFile().isDeclarationFile && isStandardLibrary(program, home as ts.Declaration))) return;
      homes.add(home);
      const clauses = home && ts.isClassLike(home) ? (home.heritageClauses ?? []) : [];
      for (const { token, types } of clauses) if (token === ts.SyntaxKind.ExtendsKeyword) for (const { expression } of types) addHome(homeOf(checker, expression));
    };
    for (const expression of expressions) addHome(homeOf(checker, expression));
    return homes;
  };
  const isUnknownPrototype = (base: ts.Expression): boolean => isPrototype(checker, base) && homeOf(checker, base) === undefined;
  const found = { byName, members, unnamed, copies, names, taken, methods, spreads, baseExpressions: bases, bases: homesOf(bases.filter((base) => !isUnknownPrototype(base))), hasUnknownPrototype: bases.some(isUnknownPrototype), lists: homesOf(lists), parents: homesOf(parents), onPrototypes };
  unclearWrites.set(program, found);
  return found;
};

/**
 * Whether TypeScript only knows where a property is set, and not which object
 * gets it: `this` can be any object in a function, and `exports.box` is one that
 * has another name too.
 */
const isOfAnyObject = ({ expression }: ts.PropertyAccessExpression | ts.ElementAccessExpression): boolean => {
  const object = unwrap(expression);
  if (object.kind === ts.SyntaxKind.ThisKeyword) {
    const container = ts.findAncestor(object, (node) => (ts.isFunctionLike(node) && !ts.isArrowFunction(node)) || ts.isPropertyDeclaration(node) || ts.isClassStaticBlockDeclaration(node));
    return !container || !ts.isClassLike(container.parent);
  }
  return ts.isPropertyAccessExpression(object) && object.name.text !== "prototype" && !isExports(object);
};

/** Whether this is `this.run`, in a class that has this method, extends the class that has it, or is extended by that. */
const isOfSameClass = (checker: ts.TypeChecker, { expression }: ts.PropertyAccessExpression | ts.ElementAccessExpression, definition: ts.SignatureDeclaration): boolean => {
  const object = unwrap(expression);
  const own = object.kind === ts.SyntaxKind.ThisKeyword ? ts.findAncestor(object, ts.isClassLike) : undefined;
  const other = definition.parent;
  if (!own || !ts.isClassLike(other)) return false;
  const isIn = (one: ts.ClassLikeDeclaration, base: ts.ClassLikeDeclaration, depth = 0): boolean =>
    one === base || (depth < 20 && (checker.getBaseTypes(checker.getTypeAtLocation(one) as ts.InterfaceType) ?? []).some(({ symbol }) => symbol?.valueDeclaration !== undefined && ts.isClassLike(symbol.valueDeclaration) && isIn(symbol.valueDeclaration, base, depth + 1)));
  return isIn(own, other) || isIn(other, own);
};

/** Whether this can be the description of a property in `Object.defineProperties(box, { run: { value: ... } })`. */
const mayDescribe = (checker: ts.TypeChecker, value: ts.Expression): boolean => ["value", "get"].some((key) => checker.getPropertyOfType(checker.getTypeAtLocation(value), key) !== undefined);

/** `this.run = this.run.bind(this)` */
const isBoundToItself = (value: ts.Expression, name: string): boolean => {
  const call = unwrap(value);
  if (!ts.isCallExpression(call) || call.arguments.length !== 1 || call.arguments[0]!.kind !== ts.SyntaxKind.ThisKeyword) return false;
  const bind = unwrap(call.expression);
  const method = ts.isPropertyAccessExpression(bind) && bind.name.text === "bind" ? unwrap(bind.expression) : undefined;
  return method !== undefined && ts.isPropertyAccessExpression(method) && method.name.text === name && method.expression.kind === ts.SyntaxKind.ThisKeyword;
};

/**
 * Whether `this` is an object of another class than the one with this method.
 * An object is of two classes only if one of them extends the other. But a
 * method can also be called on any other object: `box.run.call(other)`.
 */
const isThisOfOtherClass = (context: Context, node: ts.Expression, method: ts.Declaration): boolean => {
  const { checker } = context;
  const around = methodAround(node);
  const own = around?.declaration.parent;
  const other = method.parent;
  if (!around || !own || !ts.isClassLike(own) || !ts.isClassLike(other) || own === other || ts.getCombinedModifierFlags(around.declaration as ts.Declaration) & ts.ModifierFlags.Static) return false;
  const { bases, hasUnknownPrototype, lists, taken } = unclearWritesIn(context);
  if ((taken.get(around.name) ?? []).length > 0 || mayInclude(bases, own) || mayInclude(lists, own) || (hasUnknownPrototype && isPassedAsValue(context, own))) return false;
  const chainOf = (start: ts.ClassLikeDeclaration): readonly ts.Node[] | undefined => {
    const chain: ts.ClassLikeDeclaration[] = [start];
    for (;;) {
      const base = chain.at(-1)!.heritageClauses?.find(({ token }) => token === ts.SyntaxKind.ExtendsKeyword)?.types[0]?.expression;
      if (!base) return chain;
      const next = ts.isIdentifier(base) ? symbolOf(checker, base)?.valueDeclaration : undefined;
      if (!next || !ts.isClassDeclaration(next) || chain.includes(next) || isAssignedVariable(context.contextOf(next.getSourceFile()).checker, next)) return undefined;
      chain.push(next);
    }
  };
  const [ownChain, otherChain] = [chainOf(own), chainOf(other)];
  return ownChain !== undefined && otherChain !== undefined && !ownChain.includes(other) && !otherChain.includes(own) && !mayReplaceThis(context.contextOf(own.getSourceFile()), own);
};

/** Whether an object cannot be the one with this property: the prototype of another class, or an object that is created there. */
const isOtherObject = (context: Context, object: ts.Expression, { valueDeclaration, declarations = [] }: ts.Symbol): boolean => {
  const { checker } = context;
  const node = unwrap(object);
  const declarationAt = (name: ts.Expression): ts.Declaration | undefined => (ts.isIdentifier(name) ? symbolOf(checker, name)?.valueDeclaration : undefined);
  if (!valueDeclaration) return false;
  if (node.kind === ts.SyntaxKind.ThisKeyword) return isThisOfOtherClass(context, node, valueDeclaration);
  if (ts.isPropertyAccessExpression(node) && node.name.text === "prototype") {
    const owner = declarationAt(unwrap(node.expression));
    // A class has the methods of the one that it extends too.
    const isMethod = ts.isClassLike(valueDeclaration.parent) || /^\w+\.prototype\.\w+\s*=/.test(valueDeclaration.getText()) || /^\w+\.prototype\.\w+\s*=/.test(valueDeclaration.parent.getText());
    return owner !== undefined && ts.isClassLike(owner) && isMethod && !checker.getPropertiesOfType(checker.getTypeAtLocation(owner)).some((property) => property.valueDeclaration === valueDeclaration);
  }
  const variable = declarationAt(node);
  if (!variable || !ts.isVariableDeclaration(variable) || !variable.initializer || !keepsInitialValue(checker, variable)) return false;
  // Other objects get what is in their prototype.
  const isPrototype = referencesTo(context, variable).some(({ parent }) => ts.isCallExpression(parent) && /setPrototypeOf$/i.test(parent.expression.getText()));
  const literal = unwrap(variable.initializer);
  if (!ts.isObjectLiteralExpression(literal) || isWithin(valueDeclaration, literal) || isPrototype) return false;
  // `const box = { ...other }`, and `box.run = ...`, which is a declaration in JavaScript.
  const isSetOn = (declaration: ts.Declaration): boolean => {
    const target = ts.isBinaryExpression(declaration) ? unwrap(declaration.left) : declaration;
    return isPropertyOrElement(target) && declarationAt(unwrap(target.expression)) === variable;
  };
  return !literal.properties.some(ts.isSpreadAssignment) && !declarations.some(isSetOn);
};

/**
 * Whether nothing but the code that names it can get an object that is written
 * in place, because every use of its variable is like `api.load`.
 */
const isNeverShared = (context: Context, object: ts.Node): boolean => {
  const { checker } = context;
  let value = object;
  while (ts.isExpression(value.parent) && unwrap(value.parent) === object) value = value.parent;
  const variable = value.parent;
  if (!ts.isVariableDeclaration(variable) || !ts.isIdentifier(variable.name) || !keepsInitialValue(checker, variable)) return false;
  return (unclearWritesIn(context).names.get(variable.name.text) ?? []).every((name) => {
    const { parent } = name;
    if (ts.isImportSpecifier(parent) || ts.isExportSpecifier(parent)) return !parent.propertyName;
    if (parent === variable) return true;
    const access = ts.isPropertyAccessExpression(parent) && parent.name === name ? parent : name;
    if (symbolOf(checker, access)?.valueDeclaration !== variable) return true;
    return ts.isPropertyAccessExpression(access.parent) && access.parent.expression === access && !access.parent.questionDotToken && !isPassedAsThis(context, access.parent);
  });
};

/** `api.load()` runs the method with the object as `this`, which that could give away. */
const isPassedAsThis = (context: Context, access: ts.PropertyAccessExpression): boolean => {
  if (!ts.isCallExpression(access.parent) || access.parent.expression !== access) return false;
  const method = context.checker.getSymbolAtLocation(access.name)?.valueDeclaration;
  const usesThis = (node: ts.Node): boolean => node.kind === ts.SyntaxKind.ThisKeyword || (ts.forEachChild(node, usesThis) ?? false);
  return !method || usesThis(method);
};

/**
 * Whether an object may be the one with this property, for code with types. An
 * object without a type is traced back to the calls that pass it.
 */
const mayBeObjectWith = (context: Context, object: ts.Expression | undefined, property: ts.Symbol, depth = 0): boolean => {
  if (!object || depth > 3) return true;
  if (isOtherObject(context, object, property)) return false;
  const { checker } = context;
  const node = unwrap(object);
  if (ts.isObjectLiteralExpression(node)) return false;
  const type = checker.getTypeAtLocation(object);
  if (hasProperty(checker, type, property)) return true;
  if (!mayHoldAnything(checker, type, property)) return false;
  const parameter = ts.isIdentifier(node) ? symbolOf(checker, node)?.valueDeclaration : undefined;
  if (!parameter || !ts.isParameter(parameter) || parameter.dotDotDotToken || !ts.isFunctionLike(parameter.parent) || isAssignedVariable(checker, parameter)) return true;
  const passed = argumentsAnywhere(context, parameter);
  return !passed || passed.some((argument) => mayBeObjectWith(context, argument, property, depth + 1));
};

const hasProperty = (checker: ts.TypeChecker, type: ts.Type, property: ts.Symbol): boolean =>
  (type.isUnionOrIntersection() ? type.types : [type]).some((part) => {
    const same = checker.getPropertyOfType(part, property.name);
    return same !== undefined && (same === property || same.valueDeclaration === property.valueDeclaration || !same.valueDeclaration || !bodyOf(same.valueDeclaration as ts.SignatureDeclaration));
  });

/** Whether a type tells nothing about the methods of an object. An instance of a class does not fit an index signature. */
const mayHoldAnything = (checker: ts.TypeChecker, type: ts.Type, { valueDeclaration }: ts.Symbol): boolean => {
  if (type.isUnionOrIntersection()) return type.types.some((part) => mayHoldAnything(checker, part, { valueDeclaration } as ts.Symbol));
  if (type.flags & (ts.TypeFlags.Any | ts.TypeFlags.Unknown | ts.TypeFlags.NonPrimitive | ts.TypeFlags.Instantiable)) return true;
  if (!(type.flags & ts.TypeFlags.Object)) return false;
  const index = checker.getIndexInfoOfType(type, ts.IndexKind.String);
  if (index) return !(valueDeclaration && ts.isClassLike(valueDeclaration.parent)) && holdsFunctions(checker, type);
  return checker.getPropertiesOfType(type).length === 0;
};

/** What each call in the project passes for a parameter. Undefined if a function is also used in another way. */
const argumentsAnywhere = (context: Context, parameter: ts.ParameterDeclaration): readonly (ts.Expression | undefined)[] | undefined => {
  const { parent } = parameter;
  const index = parent.parameters.indexOf(parameter);
  const owner = ts.isFunctionDeclaration(parent) || ts.isMethodDeclaration(parent) ? parent : isFunctionLiteral(parent) && ts.isVariableDeclaration(parent.parent) ? parent.parent : undefined;
  const isTyped = !isJavaScript(parent.getSourceFile());
  if (!isTyped && owner && (hasDefaultExport(owner) || isInEscapedModule(context, owner))) return undefined;
  if (!owner?.name || !ts.isIdentifier(owner.name)) {
    // `keys.reduce((all, key) => ..., {})` passes what the call gets.
    const call = parent.parent;
    if (!ts.isCallExpression(call) || !call.arguments.includes(parent as ts.Expression)) return undefined;
    const receiver = receiverOf(call);
    return [...call.arguments.filter((argument) => argument !== parent), ...(receiver ? [receiver] : [])];
  }
  const found: (ts.Expression | undefined)[] = [];
  for (const name of unclearWritesIn(context).names.get(owner.name.text) ?? []) {
    if (name === owner.name || ts.isImportSpecifier(name.parent) || ts.isExportSpecifier(name.parent)) {
      if (name !== owner.name && (name.parent as ts.ImportSpecifier).propertyName) return undefined;
      continue;
    }
    const access: ts.Identifier | ts.PropertyAccessExpression = ts.isPropertyAccessExpression(name.parent) && name.parent.name === name ? name.parent : name;
    const declaration: ts.Declaration | undefined = symbolOf(context.checker, access)?.valueDeclaration;
    // In JavaScript, TypeScript often does not know what `utils.set` is.
    if (!declaration && !isTyped) return undefined;
    if (declaration !== owner) continue;
    const call = access.parent;
    if (!ts.isCallExpression(call) || call.expression !== access || call.arguments.slice(0, index + 1).some(ts.isSpreadElement)) return undefined;
    if (call.arguments[index]) found.push(call.arguments[index]);
  }
  return parameter.initializer ? [...found, parameter.initializer] : found;
};

/** Whether a name stands for what a module exports, and not for a copy of that. */
const isImported = (context: Context, expression: ts.Expression): boolean => {
  const node = unwrap(expression);
  if (!ts.isIdentifier(node)) return false;
  const declarations = context.checker.getSymbolAtLocation(node)?.declarations ?? [];
  return requiredModule(context, node) !== undefined || declarations.some((declaration) => ts.isImportClause(declaration) || ts.isNamespaceImport(declaration));
};

const isSymbol = (checker: ts.TypeChecker, node: ts.Expression): boolean => (checker.getTypeAtLocation(node).flags & ts.TypeFlags.ESSymbolLike) !== 0;

/** The same for `box[key]` with a symbol, for which something else may be written: `other[key] = ...`. */
const isSymbolReplaced = (context: Context, { argumentExpression: key }: ts.ElementAccessExpression, definition: ts.SignatureDeclaration): boolean => {
  const { checker } = context;
  const constantAt = (node: ts.Expression): ts.Declaration | undefined => {
    const declaration = ts.isIdentifier(node) ? symbolOf(checker, node)?.valueDeclaration : undefined;
    return declaration && ts.isVariableDeclaration(declaration) && isOwnSymbolOf(declaration) ? declaration : undefined;
  };
  // `Symbol("name")` gives another symbol each time.
  const isOwnSymbolOf = ({ initializer, parent }: ts.VariableDeclaration): boolean => initializer !== undefined && /^Symbol\(/.test(initializer.getText()) && (parent.flags & ts.NodeFlags.Const) !== 0;
  const own = constantAt(key);
  return unclearWritesIn(context).unnamed.some(({ target, value }) => {
    if (!target || !ts.isElementAccessExpression(target) || (value && (unwrap(value) === definition || !mayBeFunction(context, value)))) return false;
    const { flags } = checker.getTypeAtLocation(target.argumentExpression);
    if (!(flags & (ts.TypeFlags.ESSymbolLike | ts.TypeFlags.Any | ts.TypeFlags.Unknown)) || !isSymbol(checker, key)) return false;
    const other = constantAt(target.argumentExpression);
    return !own || !other || own === other;
  });
};

/** Whether this is all that an ES module exports, of which nothing can be replaced: `utils` in `import * as utils`. */
const isOfModule = (context: Context, expression: ts.Expression): boolean => {
  const node = unwrap(expression);
  if (!ts.isIdentifier(node)) return false;
  const isNamespace = context.checker.getSymbolAtLocation(node)?.declarations?.every(ts.isNamespaceImport) === true;
  const file = requiredModule(context, node) ?? (isNamespace ? symbolOf(context.checker, node)?.declarations?.find(ts.isSourceFile) : undefined);
  return file !== undefined && file.statements.some((statement) => ts.isExportDeclaration(statement) || ts.isExportAssignment(statement) || (ts.canHaveModifiers(statement) && ts.getModifiers(statement)?.some(({ kind }) => kind === ts.SyntaxKind.ExportKeyword)));
};

const replacedExports = new WeakMap<ts.SourceFile, boolean>();

/** The CommonJS module that has this in its own `exports`, and never exports another object instead. */
const moduleExporting = ({ declarations = [] }: ts.Symbol): ts.SourceFile | undefined => {
  const targets = declarations.map((declaration) => (ts.isBinaryExpression(declaration) ? unwrap(declaration.left) : declaration));
  const [file, ...others] = new Set(targets.map((target) => (isPropertyOrElement(target) && isExports(target.expression) ? target.getSourceFile() : undefined)));
  if (!file || others.length > 0) return undefined;
  if (!replacedExports.has(file)) {
    const isReplaced = (node: ts.Node): boolean => assignmentTargets(node).map(unwrap).some((target) => isExports(target)) || (ts.forEachChild(node, isReplaced) ?? false);
    replacedExports.set(file, isReplaced(file));
  }
  return replacedExports.get(file) ? undefined : file;
};

/** `React.createContext()` gives its function what the module exports, as `this`. */
const mayBeThis = (object: ts.Expression): boolean => {
  const run = ts.findAncestor(object, (node) => ts.isSourceFile(node) || (ts.isFunctionLike(node) && !ts.isArrowFunction(node)));
  const usesThis = (node: ts.Node): boolean => node.kind === ts.SyntaxKind.ThisKeyword || (ts.forEachChild(node, usesThis) ?? false);
  return run !== undefined && usesThis(run);
};

interface Exports {
  /** The modules of which some code uses `exports` as an object, other than in `React.createContext`. */
  passedOn: ReadonlySet<ts.SourceFile>;
  /** The modules that export the same object: `module.exports = require("./react.production.js")`. */
  sameAs: ReadonlyMap<ts.SourceFile, readonly ts.SourceFile[]>;
  /** The modules that another one in the program imports. */
  imported: ReadonlySet<ts.SourceFile>;
  /** Whether some code asks for a module of which the name is not clear. */
  isUnclear: boolean;
}

const exportsOfPrograms = new WeakMap<ts.Program, Exports>();

/** Whether any code gets hold of what a CommonJS module exports. If not, nothing outside of that module can change it. */
const isPassedOnIn = (context: Context, module: ts.SourceFile, seen: readonly ts.SourceFile[] = []): boolean => {
  const { passedOn, sameAs, isUnclear } = usesOfModules(context);
  return isUnclear || passedOn.has(module) || seen.includes(module) || (sameAs.get(module) ?? []).some((other) => isPassedOnIn(context, other, [...seen, module]));
};

const isImportedAnywhere = (context: Context, file: ts.SourceFile): boolean => {
  const { imported, isUnclear } = usesOfModules(context);
  return isUnclear || imported.has(file);
};

const usesOfModules = ({ program, checker }: Context): Exports => {
  const known = exportsOfPrograms.get(program);
  if (known) return known;
  const passedOn = new Set<ts.SourceFile>();
  const sameAs = new Map<ts.SourceFile, ts.SourceFile[]>();
  const imported = new Set<ts.SourceFile>();
  let isUnclear = false;
  const fileOf = (specifier: ts.Expression): ts.SourceFile | undefined => {
    const file = checker.getSymbolAtLocation(specifier)?.declarations?.find(ts.isSourceFile);
    if (file) imported.add(file);
    return file;
  };
  /** `React.createContext`, which only reads a property. */
  const isOnlyRead = (node: ts.Node): boolean => {
    let outer = node;
    while (ts.isParenthesizedExpression(outer.parent)) outer = outer.parent;
    const { parent } = outer;
    return (ts.isPropertyAccessExpression(parent) && parent.expression === outer && !isAssignedTo(parent) && !ts.isDeleteExpression(parent.parent)) || ts.isTypeNode(parent) || ts.isQualifiedName(parent) || ts.isTypeOfExpression(parent);
  };
  for (const file of codeFilesOf(program)) {
    const names = identifiersOf(file);
    const isNameOnlyRead = (name: ts.Identifier): boolean => (names.get(name.text) ?? []).every((other) => other === name || isOnlyRead(other) || isNameOfProperty(other));
    const visitImport = (specifier: ts.Expression, isSafe: boolean): void => {
      const target = fileOf(specifier);
      if (target && !isSafe) passedOn.add(target);
    };
    const visit = (node: ts.Node): void => {
      if (ts.isImportDeclaration(node)) {
        const { name, namedBindings } = node.importClause ?? {};
        // `import "./styles"`, or a name that is never used, gives nothing to this file.
        if (!name && (!namedBindings || (ts.isNamespaceImport(namedBindings) && names.get(namedBindings.name.text)?.length === 1))) return;
        const isDefaultNamed = namedBindings !== undefined && ts.isNamedImports(namedBindings) && namedBindings.elements.some((element) => (element.propertyName ?? element.name).text === "default" || (element.propertyName ?? element.name).text === "module.exports");
        visitImport(node.moduleSpecifier, (!name || isNameOnlyRead(name)) && !isDefaultNamed && (!namedBindings || !ts.isNamespaceImport(namedBindings) || isNamespaceOnlyRead(namedBindings.name, isNameOnlyRead, names)));
      } else if (ts.isExportDeclaration(node) && node.moduleSpecifier) {
        visitImport(node.moduleSpecifier, node.exportClause !== undefined && ts.isNamedExports(node.exportClause) && node.exportClause.elements.every((element) => !/^(default|module\.exports)$/.test((element.propertyName ?? element.name).text)));
      } else if (ts.isCallExpression(node) && node.expression.kind === ts.SyntaxKind.ImportKeyword) {
        const [specifier] = node.arguments;
        if (specifier && ts.isStringLiteralLike(specifier)) visitImport(specifier, false);
        else isUnclear = true;
      } else if (ts.isIdentifier(node) && node.text === "require" && !isNameOfProperty(node)) {
        visitRequire(node);
      } else if (ts.isIdentifier(node) && (node.text === "exports" || node.text === "module") && !isNameOfProperty(node)) {
        if (!isPlainUse(node)) passedOn.add(file);
        // `module.children` has the other modules.
        if (node.text === "module" && !isPlainUse(node)) isUnclear = true;
      } else if (ts.isIdentifier(node) && /^(createRequire|mainModule)$/.test(node.text)) {
        isUnclear = true;
      } else if (node.kind === ts.SyntaxKind.ThisKeyword && isTopLevel(node) && !isThisOnlyRead(node)) {
        // Outside of functions, `this` is `exports`.
        passedOn.add(file);
      }
      ts.forEachChild(node, visit);
    };
    const visitRequire = (node: ts.Identifier): void => {
      const call = node.parent;
      if (ts.isTypeOfExpression(call)) return;
      const [specifier] = ts.isCallExpression(call) && call.expression === node ? call.arguments : [];
      if (!specifier || !ts.isStringLiteralLike(specifier)) {
        isUnclear = true;
        return;
      }
      const target = fileOf(specifier);
      if (!target) return;
      const { parent } = call;
      if (isOnlyRead(call) || ts.isExpressionStatement(parent)) return;
      if (ts.isVariableDeclaration(parent) && ts.isIdentifier(parent.name) && isNameOnlyRead(parent.name)) return;
      if (ts.isVariableDeclaration(parent) && ts.isObjectBindingPattern(parent.name) && parent.name.elements.every(({ dotDotDotToken }) => !dotDotDotToken)) return;
      if (ts.isBinaryExpression(parent) && parent.right === call && isModuleExports(unwrap(parent.left)) && ts.isExpressionStatement(parent.parent)) addTo(sameAs, target, file);
      else passedOn.add(target);
    };
    /** `exports.run = ...`, `module.exports = ...` and `Object.defineProperty(exports, "run", ...)`. */
    const isPlainUse = (node: ts.Identifier): boolean => {
      const access = node.text === "module" ? node.parent : node;
      if (node.text === "module" && !(ts.isPropertyAccessExpression(access) && access.expression === node && access.name.text === "exports")) return ts.isTypeOfExpression(node.parent);
      const { parent } = access;
      if (ts.isPropertyAccessExpression(parent) && parent.expression === access) return true;
      if (ts.isTypeOfExpression(parent)) return true;
      if (node.text === "module" && ts.isBinaryExpression(parent) && parent.left === access && ts.isExpressionStatement(parent.parent)) return true;
      return ts.isCallExpression(parent) && parent.arguments[0] === access && parent.expression.getText() === "Object.defineProperty" && parent.arguments[1] !== undefined && ts.isStringLiteralLike(parent.arguments[1]);
    };
    visit(file);
    // `exports.self = function () { return this; }`
    const module = isJavaScript(file) ? checker.getSymbolAtLocation(file) : undefined;
    for (const exported of module ? checker.getExportsOfModule(module) : []) {
      const functions = functionsOfSymbol(checker, exported);
      if (functions.some(givesThis) || (functions.length === 0 && !hasNoFunction(checker, exported))) passedOn.add(file);
    }
  }
  const found = { passedOn, sameAs, imported, isUnclear };
  exportsOfPrograms.set(program, found);
  return found;
};

const isTopLevel = (node: ts.Node): boolean => ts.findAncestor(node, (outer) => (ts.isFunctionLike(outer) && !ts.isArrowFunction(outer)) || ts.isClassLike(outer)) === undefined;

/** `this.run`, and `this && this.run`. */
const isThisOnlyRead = (node: ts.Node): boolean => {
  let outer = node;
  while (ts.isParenthesizedExpression(outer.parent)) outer = outer.parent;
  const { parent } = outer;
  if (ts.isBinaryExpression(parent) && parent.operatorToken.kind === ts.SyntaxKind.AmpersandAmpersandToken && parent.left === outer) return true;
  return ts.isPropertyAccessExpression(parent) && parent.expression === outer;
};

/** Whether a function uses its `this` for anything else than its properties. */
const givesThis = (declaration: ts.SignatureDeclaration): boolean => {
  const visit = (node: ts.Node): boolean => {
    if (node.kind === ts.SyntaxKind.ThisKeyword) return !isThisOnlyRead(node);
    if ((ts.isFunctionLike(node) && !ts.isArrowFunction(node)) || ts.isClassLike(node)) return false;
    return ts.forEachChild(node, visit) ?? false;
  };
  return !ts.isArrowFunction(declaration) && !ts.isConstructorDeclaration(declaration) && (ts.forEachChild(declaration, visit) ?? false);
};

/** Whether an export is something that cannot be called, or a class. */
const hasNoFunction = (checker: ts.TypeChecker, symbol: ts.Symbol): boolean => {
  const type = checker.getTypeOfSymbol(symbol);
  if (type.flags & ts.TypeFlags.Any) return (symbol.declarations ?? []).every((declaration) => {
    const value = initialValue(checker, declaration);
    return value !== undefined && (ts.isLiteralExpression(value) || isEmpty(value));
  });
  return type.getCallSignatures().length === 0;
};

/** With `import * as React`, there is also `React.default`, which is the object itself. */
const isNamespaceOnlyRead = (name: ts.Identifier, isNameOnlyRead: (name: ts.Identifier) => boolean, names: ReadonlyMap<string, readonly ts.Identifier[]>): boolean =>
  isNameOnlyRead(name) && (names.get(name.text) ?? []).every(({ parent }) => !(ts.isPropertyAccessExpression(parent) && /^(default|module)$/.test(parent.name.text)));

/** `run` in `box.run` and in `{ run: 1 }`. */
export const isNameOfProperty = (node: ts.Identifier): boolean =>
  (ts.isPropertyAccessExpression(node.parent) && node.parent.name === node) || (ts.isPropertyAssignment(node.parent) && node.parent.name === node) || (ts.isClassElement(node.parent) && node.parent.name === node) || (ts.isMethodDeclaration(node.parent) && node.parent.name === node);

const identifiersOf = (file: ts.SourceFile): Map<string, ts.Identifier[]> => {
  const found = new Map<string, ts.Identifier[]>();
  const visit = (node: ts.Node): void => {
    if (ts.isIdentifier(node)) {
      const same = found.get(node.text);
      if (same) same.push(node);
      else found.set(node.text, [node]);
    }
    ts.forEachChild(node, visit);
  };
  visit(file);
  return found;
};

/** Whether some call creates this object. Then it is not what a module exports. */
const isCreatedInCall = (context: Context, object: ts.Expression, module: ts.SourceFile): boolean => {
  const file = object.getSourceFile();
  const own = context.contextOf(file);
  for (let call = ts.findAncestor(object, ts.isFunctionLike); call; call = ts.findAncestor(call.parent, ts.isFunctionLike)) {
    if (!callInPlace(call) && ownersOf(own, call, object)?.size === 0) return true;
  }
  return file !== module && ownersOf(own, file, object)?.size === 0;
};

const hasDefaultExport = (node: ts.Declaration): boolean => (ts.getCombinedModifierFlags(node) & ts.ModifierFlags.Default) !== 0;

const escapedModules = new WeakMap<ts.Program, ReadonlySet<ts.Declaration>>();

/** Whether a function is in a module that some code uses as an object, other than in `utils.set`: `each(utils)`, or `utils[name]`. */
const isInEscapedModule = ({ program, checker }: Context, declaration: ts.Declaration): boolean => {
  let found = escapedModules.get(program);
  if (!found) {
    const exported = new Set<ts.Declaration>();
    const isPlain = ({ parent }: ts.Node): boolean => ts.isPropertyAccessExpression(parent) || ts.isNamespaceImport(parent);
    const addExports = (name: ts.Node): void => {
      const symbol = checker.getSymbolAtLocation(name);
      const module = symbol && symbol.flags & ts.SymbolFlags.Alias ? checker.getAliasedSymbol(symbol) : symbol;
      if (!module || !(module.flags & ts.SymbolFlags.Module)) return;
      for (const member of checker.getExportsOfModule(module)) {
        const target = member.flags & ts.SymbolFlags.Alias ? checker.getAliasedSymbol(member) : member;
        if (target.valueDeclaration) exported.add(target.valueDeclaration);
      }
    };
    const { names } = unclearWritesIn({ program, checker } as Context);
    const visit = (node: ts.Node): void => {
      if (ts.isNamespaceImport(node) && (names.get(node.name.text) ?? []).some((name) => name.getSourceFile() === node.getSourceFile() && !isPlain(name))) addExports(node.name);
      if (ts.isNamespaceExport(node)) addExports(node.name);
      // `import("./utils")` and `require("./utils")`
      if (ts.isCallExpression(node) && node.arguments[0] && (node.expression.kind === ts.SyntaxKind.ImportKeyword || (ts.isIdentifier(node.expression) && node.expression.text === "require"))) addExports(node.arguments[0]);
      ts.forEachChild(node, visit);
    };
    for (const file of codeFilesOf(program)) visit(file);
    escapedModules.set(program, (found = exported));
  }
  return found.has(declaration);
};

/**
 * The same as `mayBeObjectWith` for JavaScript, where the types do not tell what
 * an object can be. What a function gets is only known from its calls.
 */
const mayBeObjectInJavaScript = (context: Context, object: ts.Expression | undefined, property: ts.Symbol, depth = 0): boolean => {
  if (!object || depth > 3) return true;
  if (isOtherObject(context, object, property)) return false;
  const node = unwrap(object);
  if (ts.isObjectLiteralExpression(node)) return false;
  const parameter = ts.isIdentifier(node) ? symbolOf(context.checker, node)?.valueDeclaration : undefined;
  if (!parameter || !ts.isParameter(parameter) || !ts.isIdentifier(parameter.name) || parameter.dotDotDotToken || isAssignedVariable(context.checker, parameter) || usesArguments(parameter.parent)) return true;
  const passed = argumentsAnywhere(context, parameter);
  return !passed || passed.some((argument) => mayBeObjectInJavaScript(context, argument, property, depth + 1));
};

/** `Box.create` for a static method of `Box`. So `other.create = Box.create` does not give `Box` another one. */
const isMethodOfClass = ({ checker }: Context, value: ts.Expression, definition: ts.SignatureDeclaration): boolean => {
  const node = unwrap(value);
  const owner = ts.isPropertyAccessExpression(node) ? unwrap(node.expression) : undefined;
  if (!owner || !ts.isIdentifier(owner) || !ts.isClassDeclaration(definition.parent) || symbolOf(checker, node as ts.PropertyAccessExpression)?.valueDeclaration !== definition) return false;
  return symbolOf(checker, owner)?.valueDeclaration === definition.parent && !isAssignedVariable(checker, definition.parent);
};

/** The same if it happens through another name of the object, of which TypeScript often does not know the type. */
const isReplacedElsewhere = (context: Context, expression: ts.Expression, definition: ts.SignatureDeclaration): boolean => {
  const { checker } = context;
  const node = unwrap(expression);
  const symbolAt = (access: ts.PropertyAccessExpression | ts.ElementAccessExpression): ts.Symbol | undefined => {
    if (ts.isPropertyAccessExpression(access)) return checker.getSymbolAtLocation(access.name);
    if (ts.isStringLiteralLike(access.argumentExpression) || ts.isNumericLiteral(access.argumentExpression)) return checker.getSymbolAtLocation(access.argumentExpression);
    const key = accessedName(checker, access);
    return key === undefined ? undefined : checker.getPropertyOfType(checker.getApparentType(checker.getTypeAtLocation(access.expression)), key);
  };
  // `run` in `const { run } = box` is the method, so it has the same name.
  const own = ts.isMethodDeclaration(definition) && ts.isMemberName(definition.name) ? definition.name : undefined;
  const name = isPropertyOrElement(node) ? accessedName(checker, node) : own?.text;
  const property = isPropertyOrElement(node) ? symbolAt(node) : own && checker.getSymbolAtLocation(own);
  if (name === undefined && ts.isElementAccessExpression(node)) return isSymbolReplaced(context, node, definition);
  if (name === undefined || !property) return false;
  if (isPropertyOrElement(node) && isOfModule(context, node.expression)) return false;
  const { byName, members, copies, unnamed } = unclearWritesIn(context);
  const isTyped = !isJavaScript(definition.getSourceFile());
  if (isTyped && ts.isObjectLiteralExpression(definition.parent) && isNeverShared(context, definition.parent)) return false;
  const imported = isPropertyOrElement(node) && isImported(context, node.expression) ? moduleExporting(property) : undefined;
  const mayBeIt = (object: ts.Expression | undefined): boolean => (isTyped ? mayBeObjectWith(context, object, property) : mayBeObjectInJavaScript(context, object, property) && !(imported && object && (isCreatedInCall(context, object, imported) || (!isExports(object) && !mayBeThis(object) && !isPassedOnIn(context, imported)))));
  // The types are only asked for here, because that takes long in a large package.
  const isKeyOfList = ({ target }: ReplacingWrite): boolean =>
    target !== undefined && ts.isElementAccessExpression(target) && (checker.getTypeAtLocation(target.argumentExpression).flags & (ts.TypeFlags.NumberLike | ts.TypeFlags.ESSymbolLike)) !== 0;
  if (unnamed.some((write) => write.value && isCallable(checker, write.value) && !isKeyOfList(write) && mayBeIt(write.target!.expression))) return true;
  const isReplacement = ({ target, value }: ReplacingWrite): boolean => {
    if (value && isMethodOfClass(context, value, definition)) return false;
    if (value && (unwrap(value) === definition || !mayBeFunction(context, value) || isBoundToItself(value, name))) return false;
    if (!target) return true;
    if (!mayBeIt(target.expression)) return false;
    const written = symbolAt(target);
    // The type of an object can have its own copy of the symbol.
    if (written && written !== property && !(property.valueDeclaration && written.valueDeclaration === property.valueDeclaration) && !isOfAnyObject(target) && !isOfSameClass(checker, target, definition)) return false;
    // In JavaScript, `Box.prototype.run = ...` is one more declaration of the method in the class.
    if (ts.isMethodDeclaration(definition) && value) return true;
    return !property.declarations?.some((declaration: ts.Node) => declaration === target || declaration === target.parent || declaration.parent === target.parent);
  };
  if (byName.get(name)?.some(isReplacement)) return true;
  const isOther = (member: ts.ObjectLiteralElementLike): boolean =>
    member !== definition && !isWithin(definition, member) && !property.declarations?.includes(member) && !(ts.isPropertyAssignment(member) && !mayBeFunction(context, member.initializer) && !mayDescribe(checker, member.initializer));
  if (!(members.get(name) ?? []).some(isOther)) return false;
  const mayHave = (source: ts.Expression): boolean => {
    const type = checker.getTypeAtLocation(source);
    return checker.getPropertyOfType(type, name) !== undefined || mayHoldAnything(checker, type, property);
  };
  return (
    copies.some(({ target, sources }) => (!isTyped || !sources || sources.some(mayHave)) && (isTyped ? mayBeIt(target) : true)) ||
    unnamed.some((write) => !isKeyOfList(write) && (!isTyped || mayBeIt(write.target!.expression)))
  );
};

/**
 * Whether a function comes from a call of the function around it, and uses what
 * was passed there. In `box(log).run()`, the method `run` can call `log`.
 */
export const keepsArguments = (context: Context, node: ts.Node, definition: ts.SignatureDeclaration): boolean => {
  for (let outer = ts.findAncestor(definition.parent, ts.isFunctionLike); outer; outer = ts.findAncestor(outer.parent, ts.isFunctionLike)) {
    if (isWithin(node, outer)) return false;
    if (outer.parameters.some((parameter) => [false, true].some((isInside) => calls(context, definition, keyOf(parameter, isInside))))) return true;
  }
  return false;
};

const subclasses = new WeakMap<ts.Program, Map<ts.Node, ts.ClassLikeDeclaration[]>>();

/** The classes in the project that extend a class. For the code of a package, those in the packages it uses. */
const subclassesOf = ({ program, checker }: Context): Map<ts.Node, ts.ClassLikeDeclaration[]> => {
  let known = subclasses.get(program);
  if (!known) {
    known = new Map();
    const visit = (node: ts.Node): void => {
      const base = ts.isClassLike(node) ? node.heritageClauses?.find(({ token }) => token === ts.SyntaxKind.ExtendsKeyword)?.types[0] : undefined;
      const extended = base && ts.isIdentifier(base.expression) ? symbolOf(checker, base.expression)?.valueDeclaration : undefined;
      if (extended) addTo(known!, extended, node as ts.ClassLikeDeclaration);
      ts.forEachChild(node, visit);
    };
    for (const file of ownFiles(program)) visit(file);
    subclasses.set(program, known);
  }
  return known;
};

/** The same method in classes that extend its class, which a variable of that type can hold too. */
const overridesOf = (context: Context, definition: ts.SignatureDeclaration): ts.SignatureDeclaration[] => overridesFrom(context, definition, definition.parent);

/** Only those of the classes that extend its class. */
const inheritedOverrides = (context: Context, { name, parent }: ts.SignatureDeclaration): ts.SignatureDeclaration[] => (name && ts.isClassLike(parent) ? overridesIn(context, parent, name.getText()) : []);

/** The same for a class that inherits the method. */
const overridesFrom = (context: Context, { name }: ts.SignatureDeclaration, parent: ts.Node | undefined): ts.SignatureDeclaration[] =>
  parent && ts.isClassLike(parent) && name ? [...new Set([...overridesIn(context, parent, name.getText()), ...lookalikesOf(context, parent, name.getText()).functions])] : [];

interface Lookalikes {
  functions: readonly ts.SignatureDeclaration[];
  /** Whether one of them has something else there, such as `run: makeRun()`. */
  isUnclear: boolean;
}

const NO_LOOKALIKES: Lookalikes = { functions: [], isUnclear: false };

const lookalikes = new WeakMap<ts.Node, Map<string, Lookalikes>>();

/**
 * The same method in everything else that TypeScript accepts for a class or an
 * object, since it only compares what they have: `{ go() {} }`, or a module with
 * a function `go`, for `class Robot { go() {} }`.
 */
const lookalikesOf = (context: Context, parent: ts.Node, name: string): Lookalikes => {
  const { checker } = context;
  // In JavaScript, nothing says that a value has the type of a class, unless it is made from that class.
  if (!(ts.isClassLike(parent) || ts.isObjectLiteralExpression(parent)) || parent.getSourceFile().isDeclarationFile || isJavaScript(parent.getSourceFile())) return NO_LOOKALIKES;
  const known = lookalikes.get(parent) ?? new Map<string, Lookalikes>();
  lookalikes.set(parent, known);
  const found = known.get(name);
  if (found) return found;
  const wanted = checker.getTypeAtLocation(parent);
  const properties = checker.getPropertiesOfType(wanted);
  // No other class can have its private parts.
  const isClosed = properties.some(({ declarations = [] }) => declarations.some((declaration) => (ts.getCombinedModifierFlags(declaration) & (ts.ModifierFlags.Private | ts.ModifierFlags.Protected)) !== 0 || (ts.isPropertyDeclaration(declaration) || ts.isMethodDeclaration(declaration) ? ts.isPrivateIdentifier(declaration.name) : false)));
  const isGeneric = ts.isClassLike(parent) && parent.typeParameters !== undefined;
  const isAccepted = (type: ts.Type): boolean => (isGeneric ? properties.every((property) => checker.getPropertyOfType(type, property.name)) : checker.isTypeAssignableTo(type, wanted));
  const members = isClosed ? [] : (membersIn(context, name) ?? []).filter(({ owner, value }) => owner !== parent && value !== parent && isAccepted(typeOfOwner(checker, owner)));
  const all = members.map(({ value }) => (value === "unclear" ? [] : ts.isFunctionLike(value) ? [value] : resolveFunctions(checker, value)));
  const result = { functions: [...new Set(all.flat())], isUnclear: all.some((functions) => functions.length === 0) };
  known.set(name, result);
  return result;
};

/** An object, a class, `static` for what a class has itself, or a module. */
type Owner = ts.ObjectLiteralExpression | ts.ClassLikeDeclaration | ts.SourceFile | ts.ModuleDeclaration | { static: ts.ClassLikeDeclaration };

interface Member {
  owner: Owner;
  value: ts.SignatureDeclaration | ts.Expression | "unclear";
}

const typeOfOwner = (checker: ts.TypeChecker, owner: Owner): ts.Type => {
  const node = "static" in owner ? owner.static : owner;
  if (!("static" in owner) && (ts.isObjectLiteralExpression(owner) || ts.isClassLike(owner))) return checker.getTypeAtLocation(owner);
  const symbol = checker.getSymbolAtLocation(("name" in node && node.name) || node);
  return symbol ? checker.getTypeOfSymbolAtLocation(symbol, node) : checker.getTypeAtLocation(node);
};

const allMembers = new WeakMap<ts.Program, Map<string, Member[]>>();

/** Everything with this name that the objects, classes and modules of the project have. */
const membersIn = ({ program, checker }: Context, name: string): readonly Member[] | undefined => {
  let found = allMembers.get(program);
  if (!found) {
    const members = new Map<string, Member[]>();
    const add = (owner: Owner, key: string, value: Member["value"]): void => addTo(members, key, { owner, value });
    const valueOfMember = (member: ts.ClassElement | ts.ObjectLiteralElementLike): Member["value"] => {
      if (ts.isMethodDeclaration(member) && member.body) return member;
      if (ts.isShorthandPropertyAssignment(member)) return member.name;
      return ((ts.isPropertyAssignment(member) || ts.isPropertyDeclaration(member)) && member.initializer) || "unclear";
    };
    const visit = (node: ts.Node): void => {
      if (ts.isObjectLiteralExpression(node)) {
        for (const property of node.properties) if (property.name) add(node, property.name.getText(), valueOfMember(property));
        // What it gets from another object may only fit together with the rest.
        if (node.properties.length > 1 && node.properties.some(ts.isSpreadAssignment)) {
          for (const property of checker.getPropertiesOfType(checker.getTypeAtLocation(node))) {
            const { valueDeclaration } = property;
            if (valueDeclaration && valueDeclaration.parent !== node) add(node, property.name, ts.isObjectLiteralElementLike(valueDeclaration) ? valueOfMember(valueDeclaration) : "unclear");
          }
        }
      }
      if (ts.isClassLike(node)) {
        for (const member of node.members) {
          const isStatic = (ts.getCombinedModifierFlags(member) & ts.ModifierFlags.Static) !== 0;
          if (member.name && !(ts.isMethodDeclaration(member) && !member.body)) add(isStatic ? { static: node } : node, member.name.getText(), valueOfMember(member));
          if (ts.isConstructorDeclaration(member)) for (const parameter of member.parameters) if (ts.isParameterPropertyDeclaration(parameter, member)) add(node, parameter.name.getText(), "unclear");
        }
      }
      if (ts.isSourceFile(node) || ts.isModuleDeclaration(node)) {
        const symbol = ts.isSourceFile(node) ? checker.getSymbolAtLocation(node) : checker.getSymbolAtLocation(node.name);
        for (const exported of symbol ? checker.getExportsOfModule(symbol) : []) {
          const target = exported.flags & ts.SymbolFlags.Alias ? checker.getAliasedSymbol(exported) : exported;
          const declaration = target.valueDeclaration;
          const value = declaration && (ts.isFunctionDeclaration(declaration) && declaration.body ? declaration : ts.isVariableDeclaration(declaration) ? declaration.initializer : undefined);
          if (declaration) add(node, exported.name, value ?? "unclear");
        }
      }
      ts.forEachChild(node, visit);
    };
    for (const file of ownFiles(program)) visit(file);
    allMembers.set(program, (found = members));
  }
  return found.get(name);
};

/** Whether an object can only be the one that is written or created there: `new Box()`, or a variable for that. */
const isExactly = (checker: ts.TypeChecker, object: ts.Expression, parent: ts.Node): boolean => {
  const node = unwrap(object);
  if (node === parent || ts.isNewExpression(node)) return true;
  if (!ts.isIdentifier(node) && !ts.isPropertyAccessExpression(node)) return false;
  const declaration = symbolOf(checker, node)?.valueDeclaration;
  if (declaration && ts.isPropertyAssignment(declaration)) return ts.isPropertyAccessExpression(node) && isExactly(checker, node.expression, declaration.parent) && isExactly(checker, declaration.initializer, parent);
  return declaration !== undefined && ts.isVariableDeclaration(declaration) && !declaration.type && declaration.initializer !== undefined && keepsInitialValue(checker, declaration) && isExactly(checker, declaration.initializer, parent);
};

const classDeclarationOf = ({ checker }: Context, object: ts.Expression): ts.Declaration | undefined => checker.getTypeAtLocation(object).symbol?.valueDeclaration;

/** For a class that does not have the method itself, those of the classes that extend it. */
const overridesIn = (context: Context, subclass: ts.Declaration, name: string): ts.SignatureDeclaration[] =>
  (subclassesOf(context).get(subclass) ?? []).flatMap((other) => {
    const own = other.members.find((member) => (ts.isMethodDeclaration(member) ? member.body : ts.isPropertyDeclaration(member) && member.initializer) && member.name?.getText() === name);
    // `run = () => ...` can be there too, for a method `run() { ... }`.
    const found = !own ? [] : ts.isMethodDeclaration(own) ? [own] : resolveFunctions(context.checker, (own as ts.PropertyDeclaration).initializer!);
    return [...found, ...overridesIn(context, other, name)];
  });

/** Whether a class that extends the one of a method has a function in its place that cannot be found: `run = makeRun()`. */
const hasUnclearOverride = (context: Context, { name, parent }: ts.SignatureDeclaration): boolean => {
  if (!name || !ts.isClassLike(parent)) return false;
  const text = name.getText();
  const isUnclear = (one: ts.ClassLikeDeclaration): boolean =>
    (subclassesOf(context).get(one) ?? []).some(
      (other) =>
        other.members.some((member) => ts.isPropertyDeclaration(member) && member.initializer && member.name.getText() === text && resolveFunctions(context.checker, member.initializer).length === 0) || isUnclear(other),
    );
  return isUnclear(parent);
};

/** The files of the project, without those of packages. If there are only packages, their files. */
export const ownFiles = (program: ts.Program): readonly ts.SourceFile[] => {
  let found = ownFilesOf.get(program);
  if (!found) {
    const files = codeFilesOf(program);
    const own = files.filter((file) => installedAt(file.fileName) === undefined);
    found = own.length > 0 ? own : files;
    ownFilesOf.set(program, found);
  }
  return found;
};

const ownFilesOf = new WeakMap<ts.Program, readonly ts.SourceFile[]>();

interface PropertyWrites {
  /** The values that are assigned to a property of any object, by its name. Undefined if the value is not simply written there. */
  byName: Map<string, (ts.Expression | undefined)[]>;
  /** The same if the name is not known, and for lists. */
  others: ts.Expression[];
  /** All of these, with the object that gets the value. */
  all: { object: ts.Expression; value: ts.Expression | undefined }[];
}

const writesIn = new WeakMap<ts.SourceFile, PropertyWrites>();

const propertyWritesIn = (checker: ts.TypeChecker, file: ts.SourceFile): PropertyWrites => {
  const known = writesIn.get(file);
  if (known) return known;
  const found: PropertyWrites = { byName: new Map(), others: [], all: [] };
  const add = (object: ts.Expression, name: string, value: ts.Expression | undefined): void => {
    addTo(found.byName, name, value);
    found.all.push({ object, value });
  };
  const addOthers = (object: ts.Expression, values: readonly ts.Expression[]): void => {
    found.others.push(...values);
    found.all.push(...values.map((value) => ({ object, value })));
  };
  const visit = (node: ts.Node): void => {
    for (const target of assignmentTargets(node).map(unwrap)) {
      if (!isPropertyOrElement(target) || ts.isDeleteExpression(node)) continue;
      const value = ts.isBinaryExpression(node) && unwrap(node.left) === target ? node.right : undefined;
      const name = ts.isPropertyAccessExpression(target) ? target.name.text : constantName(checker, target.argumentExpression);
      if (name !== undefined) add(target.expression, name, value);
      else if (value) addOthers(target.expression, [value]);
    }
    if (ts.isCallExpression(node) && ts.isPropertyAccessExpression(node.expression)) {
      const method = node.expression.name.text;
      const [first, second] = node.arguments;
      if (/^(push|unshift|splice|fill|set|add)$/.test(method)) addOthers(node.expression.expression, node.arguments);
      if (/^(defineProperty|set)$/.test(method) && first && second && ts.isStringLiteralLike(second)) add(first, second.text, undefined);
      if (method === "assign") {
        for (const source of node.arguments.slice(1).map(unwrap)) {
          if (!ts.isObjectLiteralExpression(source)) continue;
          for (const { name } of source.properties) if (first && name) add(first, name.getText(), undefined);
        }
      }
    }
    ts.forEachChild(node, visit);
  };
  visit(file);
  writesIn.set(file, found);
  return found;
};

/** Whether some code may assign another function to a property with this name. */
const isRewritten = (context: Context, file: ts.SourceFile, name: string): boolean => {
  const { program, checker } = context;
  const files = file.fileName.includes("/node_modules/") ? [file] : ownFiles(program);
  return (
    files.some((other) => propertyWritesIn(checker, other).byName.get(name)?.some((value) => !value || (mayBeFunction(context, value) && !isBoundToItself(value, name)))) ||
    propertyWritesIn(checker, file).others.some((value) => isCallable(checker, value))
  );
};

const untouched = new WeakMap<ts.Declaration, boolean>();

/**
 * Whether a variable holds an object that is written in place, that never gets
 * another function, and that no other code gets hold of. Then it does not matter
 * what is written to other objects.
 */
const isUntouched = (context: Context, expression: ts.Expression): boolean => {
  const { checker } = context;
  const node = unwrap(expression);
  const declaration = ts.isIdentifier(node) ? symbolOf(checker, node)?.valueDeclaration : undefined;
  if (!declaration || declaration.getSourceFile() !== node.getSourceFile()) return false;
  const known = untouched.get(declaration);
  if (known !== undefined) return known;
  untouched.set(declaration, false);
  const value = ts.isVariableDeclaration(declaration) ? initialValue(checker, declaration) : ts.isParameter(declaration) && ts.isIdentifier(declaration.name) && !isAssignedVariable(checker, declaration) && !usesArguments(declaration.parent) ? argumentInPlace(context, declaration) : undefined;
  const object = value && unwrap(value);
  if (!object || !ts.isObjectLiteralExpression(object) || !isWithoutThisInside(object)) return false;
  if (ts.isVariableDeclaration(declaration) && !ts.isIdentifier(declaration.name)) return false;
  const isExported = (ts.getCombinedModifierFlags(declaration) & ts.ModifierFlags.Export) !== 0;
  if (isExported && isImportedAnywhere(context, declaration.getSourceFile())) return false;
  const isPlain = (reference: ts.Identifier): boolean => {
    let outer: ts.Expression = reference;
    while (ts.isExpression(outer.parent) && unwrap(outer.parent) === reference) outer = outer.parent;
    const { parent } = outer;
    if (ts.isParameter(parent)) return parent.name === reference;
    if (ts.isExportSpecifier(parent)) return !isImportedAnywhere(context, reference.getSourceFile());
    // None of its functions uses `this`, so a call does not give the object away.
    if (isPropertyOrElement(parent) && parent.expression === outer && ts.isCallExpression(parent.parent) && parent.parent.expression === parent) return true;
    const written = writtenBy(context, reference);
    return written === "nothing" || (written !== "unknown" && written.every((write) => write.value !== undefined && isPrimitive(checker, write.value)));
  };
  const result = referencesTo(context, declaration).every(isPlain);
  untouched.set(declaration, result);
  return result;
};

/** Whether everything in an object is a value or a function that is written there, without `this`. */
const isWithoutThisInside = (object: ts.ObjectLiteralExpression): boolean => {
  const usesThis = (node: ts.Node): boolean => node.kind === ts.SyntaxKind.ThisKeyword || node.kind === ts.SyntaxKind.SuperKeyword || (ts.forEachChild(node, usesThis) ?? false);
  return object.properties.every((property) => {
    if (!property.name || ts.isComputedPropertyName(property.name) || property.name.getText() === "__proto__") return false;
    if (ts.isMethodDeclaration(property)) return !usesThis(property);
    const value = ts.isPropertyAssignment(property) ? unwrap(property.initializer) : undefined;
    return value !== undefined && (ts.isLiteralExpression(value) || (isFunctionLiteral(value) && (ts.isArrowFunction(value) || !usesThis(value))));
  });
};

/** Whether functions can be added to the object or list in a variable after it was created. */
const getsFunctions = (context: Context, declaration: ts.Declaration): boolean => {
  const state = stateOf(context);
  const known = state.getsFunctions.get(declaration);
  if (known === "asked") state.cuts++;
  if (known !== undefined) return known !== false;
  // If the answer depends on itself, assume that they can be.
  state.getsFunctions.set(declaration, "asked");
  const result = findAddedFunctions(context, declaration);
  state.getsFunctions.set(declaration, result);
  return result;
};

const findAddedFunctions = (context: Context, declaration: ts.Declaration): boolean => {
  const { checker } = context;
  const mayHold = (value: ts.Expression): boolean => isCallable(checker, value) || holdsFunctions(checker, checker.getTypeAtLocation(value));
  let isShared = false;
  const holdsData = ts.isVariableDeclaration(declaration) && declaration.initializer !== undefined && isDataOrResult(evaluate(context, declaration.initializer));
  for (const reference of referencesTo(context, declaration)) {
    // `const first = text.trim(); first.charAt(0) + first.slice(1)`
    if (holdsData && isOnlyAsked(reference)) continue;
    const added = holdsData ? addedBy(reference) : undefined;
    const written = added ?? writtenBy(context, reference);
    if (written === "nothing") continue;
    if (written === "unknown" && holdsData) return true;
    if (written === "unknown") isShared = true;
    else if (written.some(({ value }) => !value || mayHold(value))) return true;
  }
  if (!isShared) return false;
  // Then it can have another name, so look at everything that the file writes.
  const { byName, others } = propertyWritesIn(checker, declaration.getSourceFile());
  return [...byName.values()].flat().some((value) => !value || isCallable(checker, value)) || others.some((value) => isCallable(checker, value));
};

const replaced = new WeakMap<ts.Declaration, Map<string, boolean>>();
let isTracing = false;

/**
 * Whether code that gets the object of `box.run` gives it another `run`, as in
 * `fill(box, "run", run)`. What is assigned to `box.run` itself is not meant.
 */
const isReplacedByOthers = (context: Context, node: ts.PropertyAccessExpression | ts.ElementAccessExpression, isStandard = false): boolean => {
  const { checker, program } = context;
  const object = unwrap(node.expression);
  const name = ts.isIdentifier(object) ? accessedName(checker, node) : undefined;
  const variable = name !== undefined ? symbolOf(checker, object as ts.Identifier)?.valueDeclaration : undefined;
  if (name === undefined || !variable || variable.getSourceFile().isDeclarationFile) return false;
  if (!ts.isVariableDeclaration(variable) && !ts.isParameter(variable) && !ts.isFunctionDeclaration(variable) && !ts.isClassDeclaration(variable)) return false;
  const type = checker.getTypeAtLocation(object);
  // For those, `standardValue` asks.
  if (!isStandard && type.symbol?.declarations?.some((declaration) => isStandardLibrary(program, declaration))) return false;
  if (isStandard && !mayBeReplaced(context, name)) return false;
  const known = replaced.get(variable) ?? new Map<string, boolean>();
  replaced.set(variable, known);
  const key = isStandard ? `standard ${name}` : name;
  const answer = known.get(key);
  if (answer !== undefined) return answer;
  // Who gets the object depends on which functions are called. If one of those is
  // replaced as well, its own call tells that, so do not go on forever here.
  if (isTracing) {
    stateOf(context).cuts++;
    return false;
  }
  isTracing = true;
  try {
    const found = putsFunctionIn(context.contextOf(variable.getSourceFile()), variable, name, new Set(), isStandard);
    known.set(key, found);
    return found;
  } finally {
    isTracing = false;
  }
};

/** Whether anything in the program puts a function under this name in an object, or under a name that is not known. */
const mayBeReplaced = (context: Context, name: string): boolean => {
  const { byName, members, copies, unnamed } = unclearWritesIn(context);
  const isFunction = ({ value }: ReplacingWrite): boolean => !value || mayBeFunction(context, value);
  return byName.get(name)?.some(isFunction) === true || (members.has(name) && copies.length > 0) || unnamed.some((write) => isFunction(write) && mayBeKey(context.checker, (write.target as ts.ElementAccessExpression).argumentExpression, name));
};

/** Among the nodes that were seen, it says that this is about a method of the standard library. */
const STANDARD: ts.Node = ts.factory.createToken(ts.SyntaxKind.EndOfFileToken);

/** Whether a function gets put under a name in the object of a variable, by something that gets the object from there. */
const putsFunctionIn = (context: Context, variable: ts.Declaration, name: string, seen = new Set<ts.Node>(), isStandard = false): boolean => {
  if (seen.has(variable) || seen.size > 50) return false;
  // What is assigned to a method of the standard library is not looked at elsewhere.
  if (isStandard) seen.add(STANDARD);
  const isFirst = !seen.has(STANDARD) && (seen.size === 0 || (ts.isParameter(variable) && callInPlace(variable.parent) !== undefined));
  seen.add(variable);
  return referencesTo(context, variable).some((reference) => putsFunctionAt(context, reference, name, isFirst, seen));
};

/** `names[code]` in `for (const code in names)`, if there are only texts and numbers in there. */
const isCopiedData = (context: Context, value: ts.Expression): boolean => {
  const { checker } = context;
  const node = unwrap(value);
  if (!ts.isElementAccessExpression(node) || !ts.isIdentifier(unwrap(node.expression))) return false;
  const key = ts.isIdentifier(node.argumentExpression) ? symbolOf(checker, node.argumentExpression)?.valueDeclaration : undefined;
  const isOwnKey = key !== undefined && ts.isVariableDeclaration(key) && ts.isForInStatement(key.parent.parent) && !isAssignedVariable(checker, key);
  const variable = symbolOf(checker, unwrap(node.expression) as ts.Identifier)?.valueDeclaration;
  if (!isOwnKey || !variable || !ts.isVariableDeclaration(variable) || !variable.initializer || !keepsInitialValue(checker, variable)) return false;
  const object = unwrap(variable.initializer);
  return ts.isObjectLiteralExpression(object) && !getsFunctions(context, variable) && object.properties.every((property) => ts.isPropertyAssignment(property) && !mayBeFunction(context, property.initializer));
};

/** Whether a computed name such as `key` in `box[key]` can be this one. */
const mayBeKey = (checker: ts.TypeChecker, key: ts.Expression, name: string): boolean => {
  const known = constantName(checker, key);
  if (known !== undefined) return known === name;
  return !(checker.getTypeAtLocation(key).flags & (ts.TypeFlags.NumberLike | ts.TypeFlags.ESSymbolLike));
};

/** Whether copying all properties of an object can bring a function with this name. */
const mayBringFunction = (context: Context, source: ts.Expression, name: string): boolean => {
  const { checker } = context;
  const node = unwrap(source);
  if (ts.isSpreadElement(source)) return true;
  if (ts.isObjectLiteralExpression(node)) {
    return node.properties.some((property) => {
      if (ts.isSpreadAssignment(property)) return mayBringFunction(context, property.expression, name);
      if (ts.isComputedPropertyName(property.name) ? !mayBeKey(checker, property.name.expression, name) : property.name.text !== name) return false;
      return ts.isPropertyAssignment(property) ? mayBeFunction(context, property.initializer) && !isBoundToItself(property.initializer, name) : true;
    });
  }
  const type = checker.getTypeAtLocation(node);
  const isUnclear = (type.flags & (ts.TypeFlags.Any | ts.TypeFlags.Unknown | ts.TypeFlags.Instantiable | ts.TypeFlags.NonPrimitive)) !== 0 || checker.getIndexInfosOfType(type).length > 0;
  // `Partial<T>` has no properties yet.
  return isUnclear || checker.getPropertyOfType(type, name) !== undefined || (!isPrimitive(checker, node) && checker.getPropertiesOfType(type).length === 0);
};

/** For `(name = "") => name.trim()` in JavaScript, only the default tells that it is a text. It can be anything. */
export const isGuessed = ({ checker }: Context, expression: ts.Expression): boolean => {
  const node = unwrap(expression);
  if (!ts.isIdentifier(node) || !isJavaScript(node.getSourceFile())) return false;
  const variable = symbolOf(checker, node)?.valueDeclaration;
  if (!variable || !(ts.isParameter(variable) || ts.isBindingElement(variable)) || !variable.initializer) return false;
  return !ts.isParameter(variable) || !ts.getJSDocType(variable);
};

/** Whether anything in the code has a function with this name of its own. */
const hasOwnNamed = (context: Context, name: string): boolean => {
  const { byName, methods } = unclearWritesIn(context);
  return byName.has(name) || methods.has(name);
};

/** Whether a value is put in place as it is. `size += other.size` always gives a text or a number. */
const isPutAsItIs = (value: ts.Expression): boolean => {
  const { parent } = outermost(value);
  return !ts.isBinaryExpression(parent) || /^(\|\||&&|\?\?)?=$/.test(parent.operatorToken.getText());
};

const isObjectPut = (context: Context, value: ts.Expression): boolean =>
  isPutAsItIs(value) && (!isPrimitive(context.checker, value) || isGuessed(context, value));

/** Whether `box.run ||= run` puts an object there. */
const isPutIfEmpty = (context: Context, target: ts.Expression): boolean => {
  const { parent } = outermost(target);
  return ts.isBinaryExpression(parent) && /^(\|\||&&|\?\?)=$/.test(parent.operatorToken.getText()) && isObjectPut(context, parent.right);
};

/**
 * What else something can be that looks like a text or a number. In JavaScript,
 * the type of `box.items` in `const box = { items: null }` only comes from its
 * first value, and nothing checks what is put there later. With a method, it is
 * only about objects that can have another function with that name.
 */
const heldInstead = (context: Context, expression: ts.Expression, method?: string): readonly ts.Expression[] | "unknown" => {
  const { checker } = context;
  const node = unwrap(expression);
  if (!isJavaScript(node.getSourceFile()) || !(isPrimitive(checker, node) || startsEmpty(checker, node))) return [];
  const isObject = (value: ts.Expression): boolean => isObjectPut(context, value);
  if (ts.isIdentifier(node)) {
    const variable = symbolOf(checker, node)?.valueDeclaration;
    if (!variable || !(ts.isVariableDeclaration(variable) || ts.isParameter(variable) || ts.isBindingElement(variable))) return [];
    // `const first = sizes[0]`
    const first = method === undefined && variable.initializer ? unwrap(variable.initializer) : undefined;
    if (first && (isPropertyOrElement(first) || ts.isCallExpression(first)) && heldInstead(context, first) === "unknown") return "unknown";
    const assigned = assignmentsIn(context, variable.getSourceFile()).get(variable);
    if (!assigned) return [];
    return referencesTo(context, variable).some(isPatternTarget) ? "unknown" : assigned.filter((value) => value !== undefined).filter(isObject);
  }
  if (!isPropertyOrElement(node)) return method === undefined && isTakenFromExposed(context, node) ? "unknown" : [];
  const name = accessedName(checker, node);
  if (name !== undefined && !/^\d+$/.test(name)) {
    const property = checker.getPropertyOfType(typeOf(context, node.expression), name);
    const { byName, methods } = unclearWritesIn(context);
    const isSame = (object: ts.Expression): boolean => checker.getPropertyOfType(typeOf(context, object), name) === property;
    const writes = byName.get(name) ?? [];
    const own = writes.filter(({ target }) => target && isSame(target.expression));
    if (own.some(({ target, value }) => !value && (isPatternTarget(target!) || isPutIfEmpty(context, target!)))) return "unknown";
    // In `trim() { this.name.trim(); }`, `this` can also be an object of a subclass, or anything that something else passes.
    if (method === undefined || hasOwnNamed(context, method)) {
      const isOther = (value: ts.Expression | undefined): boolean => value === undefined || isObject(value);
      if (writes.some((write) => !own.includes(write) && isOther(write.value)) || isPutUnclearly(context, name, isObject)) return "unknown";
      const isOtherMember = (member: ts.ClassElement | ts.ObjectLiteralElementLike): boolean => {
        if (ts.isSetAccessor(member) || property?.declarations?.includes(member)) return false;
        if (ts.isGetAccessor(member)) return returnedBy(member).some(isObject);
        return !(ts.isPropertyDeclaration(member) || ts.isPropertyAssignment(member)) || (member.initializer !== undefined && isObject(member.initializer));
      };
      if (methods.get(name)?.some(isOtherMember)) return "unknown";
    }
    return own.flatMap(({ value }) => (value && isObject(value) ? [value] : []));
  }
  const list = unwrap(node.expression);
  if (holdsOthers(context, list) || (method === undefined && isExposed(context, list))) return "unknown";
  if (ts.isCallExpression(list)) return [];
  const variable = ts.isIdentifier(list) ? symbolOf(checker, list)?.valueDeclaration : undefined;
  if (!variable) return [];
  return referencesTo(context, variable).flatMap((reference) => {
    const written = writtenBy(context, reference);
    return typeof written === "string" ? [] : written.flatMap(({ value }) => (value && isObject(value) ? [value] : []));
  });
};

const isOtherThanData = (context: Context, value: ts.Expression): boolean =>
  ts.isSpreadElement(value) || (!isPrimitive(context.checker, value) && !isDataType(context.checker, context.checker.getTypeAtLocation(value))) || isGuessed(context, value);

/** Whether a call takes a value from a list or map that can hold something else than its type says: `sizes.pop()`. */
const isTakenFromExposed = (context: Context, node: ts.Expression): boolean => {
  const called = ts.isCallExpression(node) ? unwrap(node.expression) : undefined;
  if (!called || !ts.isCallExpression(node) || !ts.isPropertyAccessExpression(called)) return false;
  // The type of the result only comes from the first value.
  if (/^reduce(Right)?$/.test(called.name.text)) {
    const callback = node.arguments[0] && unwrap(node.arguments[0]);
    return isExposed(context, called.expression) || (callback !== undefined && (!isFunctionLiteral(callback) || returnedBy(callback).some((value) => isOtherThanData(context, value))));
  }
  return /^(at|find|findLast|get|pop|shift)$/.test(called.name.text) && isExposed(context, called.expression);
};

/**
 * Whether code can put anything in a list or map without a trace, because it does
 * more with it than reading what is inside: `put(list, 0, run)`.
 */
const isExposed = (context: Context, collection: ts.Expression, depth = 0): boolean => {
  if (depth > 10) return true;
  const node = unwrap(collection);
  const next = (value: ts.Expression): boolean => isExposed(context, value, depth + 1);
  if (ts.isCallExpression(node)) {
    const called = unwrap(node.expression);
    if (!ts.isPropertyAccessExpression(called)) return false;
    return (/^(add|set)$/.test(called.name.text) && node.arguments.some((value) => isOtherThanData(context, value))) || next(called.expression);
  }
  if (ts.isArrayLiteralExpression(node)) return node.elements.some((element) => (ts.isSpreadElement(element) ? next(element.expression) : isOtherThanData(context, element)));
  if (isPropertyOrElement(node)) return next(node.expression);
  const variable = ts.isIdentifier(node) ? symbolOf(context.checker, node)?.valueDeclaration : undefined;
  if (!variable) return false;
  const assigned = assignmentsIn(context, variable.getSourceFile()).get(variable) ?? [];
  if (ts.isVariableDeclaration(variable) && variable.initializer && next(variable.initializer)) return true;
  return assigned.some((value) => !value || next(value)) || referencesTo(context, variable).some((reference) => exposes(context, reference));
};

const READS =
  /^(at|concat|entries|every|filter|find|findIndex|findLast|findLastIndex|flat|flatMap|forEach|get|has|includes|indexOf|join|keys|lastIndexOf|map|pop|reduce|reduceRight|reverse|shift|slice|some|sort|toReversed|toSorted|toString|values)$/;

/** Whether the code around a name does more with the list or map than reading it or putting data in it. */
const exposes = (context: Context, reference: ts.Expression): boolean => {
  const { parent } = outermost(reference);
  if (ts.isPropertyAccessExpression(parent)) {
    const name = parent.name.text;
    if (/^(length|size)$/.test(name)) return false;
    const call = outermost(parent).parent;
    if (!ts.isCallExpression(call) || unwrap(call.expression) !== parent) return true;
    if (/^(add|clear|copyWithin|delete|fill|push|set|splice|unshift)$/.test(name)) return call.arguments.some((value) => isOtherThanData(context, value));
    return !READS.test(name);
  }
  if (ts.isElementAccessExpression(parent) && unwrap(parent.expression) === reference) {
    let place: ts.Expression = parent;
    for (let next = outermost(place).parent; isPropertyOrElement(next) && unwrap(next.expression) === place; next = outermost(place).parent) place = next;
    if (isPatternTarget(place)) return true;
    const write = outermost(place).parent;
    return ts.isBinaryExpression(write) && unwrap(write.left) === place && isAssignmentOperator(write.operatorToken.kind) && isPutAsItIs(write.right) && isOtherThanData(context, write.right);
  }
  // Also `list = [1]`, of which the value counts.
  if (ts.isBinaryExpression(parent)) return unwrap(parent.right) === reference && (isAssignmentOperator(parent.operatorToken.kind) || /^(\|\||&&|\?\?)$/.test(parent.operatorToken.getText()));
  if (ts.isVariableDeclaration(parent)) return parent.name !== reference;
  const isRead = [ts.isElementAccessExpression, ts.isForOfStatement, ts.isForInStatement, ts.isSpreadElement, ts.isPrefixUnaryExpression, ts.isTypeOfExpression, ts.isExpressionStatement, ts.isIfStatement];
  return !isRead.some((is) => is(parent));
};

/**
 * Whether something else is put in a list than its type says. The type of
 * `[1].concat(others)` does not tell what is in `others`.
 */
const holdsOthers = (context: Context, list: ts.Expression, depth = 0): boolean => {
  const { checker } = context;
  if (depth > 10) return true;
  const node = unwrap(list);
  const isOther = (value: ts.Expression): boolean => isOtherThanData(context, value);
  if (ts.isCallExpression(node)) {
    const method = unwrap(node.expression);
    if (!ts.isPropertyAccessExpression(method)) return false;
    return (/^(concat|fill|toSpliced|with)$/.test(method.name.text) && node.arguments.some(isOther)) || holdsOthers(context, method.expression, depth + 1);
  }
  const variable = ts.isIdentifier(node) ? symbolOf(checker, node)?.valueDeclaration : undefined;
  if (!variable) return false;
  const isAdded = (reference: ts.Expression): boolean => {
    const method = outermost(reference).parent;
    if (!ts.isPropertyAccessExpression(method) || !/^(fill|push|splice|unshift)$/.test(method.name.text)) return false;
    const call = outermost(method).parent;
    return ts.isCallExpression(call) && unwrap(call.expression) === method && call.arguments.some(isOther);
  };
  const initializer = ts.isVariableDeclaration(variable) || ts.isParameter(variable) || ts.isBindingElement(variable) ? variable.initializer : undefined;
  return (initializer !== undefined && holdsOthers(context, initializer, depth + 1)) || referencesTo(context, variable).some(isAdded);
};

/** Whether an object can get under a name without that name being written there: `Object.assign(box, { name: other })` and `box[key] = other`. */
const isPutUnclearly = (context: Context, name: string, isObject: (value: ts.Expression) => boolean): boolean => {
  const { members, copies, unnamed } = unclearWritesIn(context);
  if (unnamed.some(({ target, value }) => mayBeKey(context.checker, (target as ts.ElementAccessExpression).argumentExpression, name) && (!value || isObject(value)))) return true;
  return copies.length > 0 && (members.get(name) ?? []).some((member) => !ts.isPropertyAssignment(member) || isObject(member.initializer));
};

export const mayHoldObject = (context: Context, expression: ts.Expression): boolean => heldInstead(context, expression).length > 0;

/**
 * A function of the standard library. For a method, that is what the type of the
 * object says, but the object can have another one: because the program replaces
 * it, because of a class that extends `Map`, or because TypeScript accepts any
 * object with a `get` for `Pick<Map<string, number>, "get">`.
 */
const standardValue = (context: Context, expression: ts.Expression, declared: ts.SignatureDeclaration, depth = 0): Value => {
  const value = valueOf(declared);
  const node = unwrap(expression);
  const symbol = ts.isElementAccessExpression(node) && /^Symbol\.\w+$/.test(node.argumentExpression.getText()) ? `[${node.argumentExpression.getText()}]` : undefined;
  const name = isPropertyOrElement(node) ? (symbol ?? accessedName(context.checker, node)) : undefined;
  const declaration = ts.isIdentifier(node) || ts.isPropertyAccessExpression(node) ? symbolOf(context.checker, node)?.valueDeclaration : undefined;
  // `sizes.Box` for `import * as sizes` is a variable too.
  const variable = declaration && (ts.isIdentifier(node) || ts.isVariableDeclaration(declaration)) ? declaration : undefined;
  if (variable && !variable.getSourceFile().isDeclarationFile) {
    // `const bind = require("./bind")` and `import bind from "./bind"`
    const file = ts.isIdentifier(node) ? requiredModule(context, node) : undefined;
    const exported = file ? onlyValueIn(file) : ts.isExportAssignment(variable) ? variable.expression : undefined;
    if (exported && depth <= 10) return standardValue(context.contextOf(exported.getSourceFile()), exported, declared, depth + 1);
    // `const { floor } = Math`
    const from = ts.isBindingElement(variable) && ts.isObjectBindingPattern(variable.parent) && !variable.dotDotDotToken && !variable.initializer && ts.isVariableDeclaration(variable.parent.parent) ? variable.parent.parent.initializer : undefined;
    const holder = from && checkedSymbol(context, from);
    if (holder && (holder.name === "globalThis" || isOfLibrary(context, holder))) return value;
    // `const Box = boxes[0]` is what is in there.
    if (ts.isClassDeclaration(variable)) {
      const base = variable.heritageClauses?.find(({ token }) => token === ts.SyntaxKind.ExtendsKeyword)?.types[0]?.expression;
      return base && depth <= 10 ? standardValue(context.contextOf(variable.getSourceFile()), base, declared, depth + 1) : UNRESOLVED;
    }
    if (!ts.isVariableDeclaration(variable) || !variable.initializer || depth > 10) return UNRESOLVED;
    if (!keepsInitialValue(context.checker, variable) && !isOnlyReplacedByUnusedFunctions(context.contextOf(variable.getSourceFile()), variable)) return UNRESOLVED;
    return standardValue(context.contextOf(variable.getSourceFile()), variable.initializer, declared, depth + 1);
  }
  // `new Box()` runs the constructor of `Map` for `class Box extends Map {}`.
  if (node.kind === ts.SyntaxKind.SuperKeyword || ts.isClassExpression(node)) {
    const base = ts.findAncestor(node, ts.isClassLike)?.heritageClauses?.find(({ token }) => token === ts.SyntaxKind.ExtendsKeyword)?.types[0]?.expression;
    return base ? standardValue(context, base, declared, depth + 1) : UNRESOLVED;
  }
  const branches = branchesOf(context, node) ?? resultsOf(context, node);
  if (branches) return merge(...branches.filter((branch) => mayBeFunction(context, branch)).map((branch) => standardValue(context, branch, declarationOf(context.checker.getSignaturesOfType(typeOf(context, branch), ts.isConstructSignatureDeclaration(declared) ? ts.SignatureKind.Construct : ts.SignatureKind.Call)[0]) ?? declared, depth + 1)));
  if (name === undefined || /^\d+$/.test(name)) {
    // `Math[name]()`, but not `list[0]()`, which can be anything with the same type.
    const holder = ts.isElementAccessExpression(node) ? checkedSymbol(context, node.expression) : undefined;
    return ts.isIdentifier(node) || (holder && isOfLibrary(context, holder)) ? value : UNRESOLVED;
  }
  const object = unwrap((node as ts.PropertyAccessExpression).expression);
  // Changing `Math` or `Array.prototype` is an effect of its own.
  if (isShared(context, object) || isNewObject(context.checker, object, name)) return value;
  const type = context.checker.getNonNullableType(typeOf(context, object));
  const held = heldInstead(context, object, name);
  const isKnown = (other: ts.Expression): boolean => (isGuessed(context, other) ? !hasOwnNamed(context, name) : isPrimitive(context.checker, other) || isData(context, other));
  if (isOutdated(context, object) && hasOwnNamed(context, name)) return UNRESOLVED;
  if (held === "unknown" || ![object, ...held].every((other) => (other === object && !isGuessed(context, other)) || isKnown(other))) return UNRESOLVED;
  if (type.flags & (ts.TypeFlags.StringLike | ts.TypeFlags.NumberLike | ts.TypeFlags.BigIntLike | ts.TypeFlags.BooleanLike | ts.TypeFlags.ESSymbolLike | ts.TypeFlags.Any | ts.TypeFlags.Unknown)) return value;
  const others = standInsFor(context, type, name);
  if (others === "unclear" || isReplacedByOthers(context, node as ts.PropertyAccessExpression, true)) return UNRESOLVED;
  if (others.length === 0 || isMadeInPlace(context.checker, object, name)) return value;
  return merge(value, ...others.map(valueOf));
};

/** Whether only functions that nothing in the program calls assign to a variable, as in `export const setType = (type) => { Type = type; }`. */
const isOnlyReplacedByUnusedFunctions = (context: Context, variable: ts.VariableDeclaration): boolean => {
  const values = assignmentsIn(context, variable.getSourceFile()).get(variable) ?? [];
  return values.every((value) => {
    const maker = value && ts.findAncestor(value, ts.isFunctionLike);
    if (!maker?.name || !ts.isFunctionDeclaration(maker)) return false;
    return (unclearWritesIn(context).names.get(maker.name.text) ?? []).every((name) => name === maker.name || (ts.isExportSpecifier(name.parent) && !name.parent.propertyName) || (!isNameOfProperty(name) && symbolOf(context.checker, name)?.valueDeclaration !== maker));
  });
};

/** What a call can give, if that can be read. */
const resultsOf = (context: Context, node: ts.Expression): ts.Expression[] | undefined => {
  if (!ts.isCallExpression(node)) return undefined;
  const { targets, captured } = calleeOf(context, node);
  const isRead = targets.length > 0 && captured.length === 0 && targets.every((target) => target.kind === "function" && bodyOf(target.declaration) !== undefined && !isDeferred(target.declaration));
  const results = isRead ? targets.flatMap((target) => returnedBy((target as Extract<Target, { kind: "function" }>).declaration)) : [];
  return results.length > 0 ? results : undefined;
};

/** The same, with the arguments of this call for what the function returns of those. */
const resultsGivenBy = (context: Context, call: ts.CallExpression): ts.Expression[] | undefined => {
  if (isIndirect(call) || call.arguments.some(ts.isSpreadElement)) return undefined;
  const given = resultsOf(context, call)?.map((result) => {
    const node = unwrap(result);
    const parameter = ts.isIdentifier(node) ? symbolOf(context.checker, node)?.valueDeclaration : undefined;
    if (!parameter || !ts.isParameter(parameter)) return result;
    const isPlain = parameter.name.kind === ts.SyntaxKind.Identifier && !parameter.dotDotDotToken && !parameter.initializer && !isAssignedVariable(context.checker, parameter) && !usesArguments(parameter.parent) && returnedBy(parameter.parent).includes(result);
    return isPlain ? call.arguments[parameter.parent.parameters.indexOf(parameter)] : undefined;
  });
  return given?.every((result) => result !== undefined) ? (given as ts.Expression[]) : undefined;
};

/** Whether this is something like `Math`, `Map` or `Array.prototype`, which all code shares. */
const isShared = ({ program, checker }: Context, object: ts.Expression): boolean => {
  const node = ts.isPropertyAccessExpression(object) && object.name.text === "prototype" ? unwrap(object.expression) : object;
  const declaration = ts.isIdentifier(node) ? symbolOf(checker, node)?.valueDeclaration : undefined;
  return declaration !== undefined && isStandardLibrary(program, declaration);
};

const checkedSymbol = ({ checker }: Context, expression: ts.Expression): ts.Symbol | undefined => {
  const type = checker.getTypeAtLocation(expression);
  return checker.isArrayLikeType(type) ? undefined : type.symbol;
};

const isOfLibrary = ({ program }: Context, { declarations }: ts.Symbol): boolean => declarations?.some((declaration) => isStandardLibrary(program, declaration)) === true;

/** Whether an expression makes an object that has no methods but those of the language: `[]`, `{}` or `new Map()`. */
const isNewObject = (checker: ts.TypeChecker, node: ts.Expression, name: string): boolean => {
  if (ts.isNewExpression(node)) return ts.isIdentifier(node.expression) && !classOf(checker, node.expression) && !isReassignable(checker, node.expression) && symbolOf(checker, node.expression)?.valueDeclaration?.getSourceFile().isDeclarationFile === true;
  if (ts.isObjectLiteralExpression(node)) return !node.properties.some((property) => ts.isSpreadAssignment(property) || ts.isComputedPropertyName(property.name) || ["__proto__", name].includes(property.name.text));
  return ts.isArrayLiteralExpression(node) || isFunctionLiteral(node) || node.kind === ts.SyntaxKind.RegularExpressionLiteral;
};

/** Whether an object is certainly one that the language makes: `[]`, `new Map()`, or a variable for that. */
const isMadeInPlace = (checker: ts.TypeChecker, object: ts.Expression, name: string): boolean => {
  const node = unwrap(object);
  if (isNewObject(checker, node, name)) return true;
  const variable = ts.isIdentifier(node) ? symbolOf(checker, node)?.valueDeclaration : undefined;
  return variable !== undefined && ts.isVariableDeclaration(variable) && variable.initializer !== undefined && keepsInitialValue(checker, variable) && !ts.isIdentifier(unwrap(variable.initializer)) && isMadeInPlace(checker, variable.initializer, name);
};

const standIns = new WeakMap<ts.Type, Map<string, readonly ts.SignatureDeclaration[] | "unclear">>();

/** The methods with this name of everything in the program that TypeScript accepts for a type of the standard library. */
const standInsFor = (context: Context, type: ts.Type, name: string): readonly ts.SignatureDeclaration[] | "unclear" => {
  const known = standIns.get(type) ?? new Map<string, readonly ts.SignatureDeclaration[] | "unclear">();
  standIns.set(type, known);
  let found = known.get(name);
  if (found === undefined) known.set(name, (found = findStandIns(context, type, name)));
  return found;
};

const findStandIns = (context: Context, type: ts.Type, name: string): readonly ts.SignatureDeclaration[] | "unclear" => {
  const { checker } = context;
  const { byName, unnamed, copies } = unclearWritesIn(context);
  const isAccepted = (other: ts.Type): boolean => !(other.flags & (ts.TypeFlags.Any | ts.TypeFlags.Unknown | ts.TypeFlags.Never)) && checker.isTypeAssignableTo(other, type);
  const isIt = (object: ts.Expression): boolean => {
    const node = unwrap(object);
    return !ts.isObjectLiteralExpression(node) && isAccepted(checker.getTypeAtLocation(node));
  };
  const isPut = ({ target, value }: ReplacingWrite): boolean => target !== undefined && (!value || (mayBeFunction(context, value) && !isBoundToItself(value, name))) && isIt(target.expression) && !(value && isCopiedData(context, value));
  if (byName.get(name)?.some(isPut)) return "unclear";
  const isSame = ({ target }: ReplacingWrite): boolean => name.startsWith("[") && target !== undefined && ts.isElementAccessExpression(target) && `[${target.argumentExpression.getText()}]` === name;
  if (unnamed.some((write) => isSame(write) && isPut(write))) return "unclear";
  // `list[index] = run` and `copy[key] = original[key]` are common, and `isReplacedByOthers` looks at those.
  const isListOrFunction = checker.isArrayLikeType(type) || checker.getSignaturesOfType(type, ts.SignatureKind.Call).length > 0;
  if (!isListOrFunction && unnamed.some((write) => mayBeKey(checker, (write.target as ts.ElementAccessExpression).argumentExpression, name) && isPut(write))) return "unclear";
  const mayBring = ({ sources, names }: Copy): boolean => (sources ? sources.some((source) => mayBringFunction(context, source, name)) : names ? names.includes(name) : !isListOrFunction);
  if (copies.some((copy) => copy.target && mayBring(copy) && isIt(copy.target))) return "unclear";
  const members = (membersIn(context, name) ?? []).filter(({ owner }) => isAccepted(typeOfOwner(checker, owner)));
  /** `Math.floor` in `{ floor: Math.floor }` */
  const isStandard = ({ value }: Member): boolean => {
    if (value === "unclear" || ts.isFunctionLike(value)) return false;
    // `{ appear: Boolean }`
    if (ts.isIdentifier(value)) return isShared(context, value);
    if (!ts.isPropertyAccessExpression(value)) return false;
    const holder = checkedSymbol(context, value.expression);
    return holder !== undefined && isOfLibrary(context, holder) && !isReplacedByOthers(context, value, true);
  };
  const functions = members.filter((member) => !isStandard(member)).map(({ value }) => (value === "unclear" ? [] : ts.isFunctionLike(value) ? [value] : resolveFunctions(checker, value)));
  if (functions.some((found) => found.length === 0)) return "unclear";
  // A class can extend `Map` with a method that does not fit.
  const base = type.symbol?.valueDeclaration;
  return [...new Set([...functions.flat(), ...(base ? overridesIn(context, base, name) : [])])];
};

/** The same for one place where the object is used. */
const putsFunctionAt = (context: Context, place: ts.Expression, name: string, isFirst: boolean, seen: Set<ts.Node>): boolean => {
  const { checker } = context;
  const mayBeName = (key: ts.Expression): boolean => mayBeKey(checker, key, name);
  const mayPut = (value: ts.Expression): boolean => mayBeFunction(context, value) && !isBoundToItself(value, name) && !isCopiedData(context, value);
  const mayHave = (source: ts.Expression): boolean => mayBringFunction(context, source, name);
  const mayDescribe = (descriptions: ts.Expression | undefined): boolean => {
    const node = descriptions && unwrap(descriptions);
    if (!node || !ts.isObjectLiteralExpression(node)) return true;
    return node.properties.some(({ name: key }) => !key || (ts.isComputedPropertyName(key) ? mayBeName(key.expression) : key.text === name));
  };
  /** The same for `this` in a function that is called with the object. */
  const isPuttingInThis = (declaration: ts.SignatureDeclaration): boolean => {
    if (seen.has(declaration) || ts.isArrowFunction(declaration)) return false;
    seen.add(declaration);
    const own = context.contextOf(declaration.getSourceFile());
    const visit = (node: ts.Node): boolean =>
      node.kind === ts.SyntaxKind.ThisKeyword
        ? putsFunctionAt(own, node as ts.Expression, name, false, seen)
        : !(ts.isFunctionLike(node) && !ts.isArrowFunction(node)) && !ts.isClassLike(node) && (ts.forEachChild(node, visit) ?? false);
    return ts.forEachChild(declaration, visit) ?? false;
  };
  const isPutting = (reference: ts.Expression): boolean => {
    let node: ts.Expression = reference;
    while (ts.isExpression(node.parent) && unwrap(node.parent) === reference) node = node.parent;
    const { parent } = node;
    if (isPropertyOrElement(parent) && parent.expression === node) {
      const { parent: user } = parent;
      if (isCalled(parent)) return resolveFunctions(checker, parent).some((method) => bodyOf(method) !== undefined && isPuttingInThis(method));
      if (!assignmentTargets(user).some((target) => unwrap(target) === parent) || ts.isDeleteExpression(user)) return false;
      const isNamed = ts.isPropertyAccessExpression(parent) || constantName(checker, parent.argumentExpression) !== undefined;
      // For the variable itself, and for `(function (box) { box.run = ... })(box)`, the value is known.
      if (isFirst && isNamed) return false;
      const isIt = ts.isPropertyAccessExpression(parent) ? parent.name.text === name : mayBeName(parent.argumentExpression);
      return isIt && (!ts.isBinaryExpression(user) || mayPut(user.right));
    }
    if (ts.isVariableDeclaration(parent)) return parent.initializer === node && ts.isIdentifier(parent.name) && putsFunctionIn(context, parent, name, seen);
    if (ts.isBinaryExpression(parent)) {
      const other = parent.right === node && ts.isIdentifier(unwrap(parent.left)) ? symbolOf(checker, unwrap(parent.left) as ts.Identifier)?.valueDeclaration : undefined;
      return other !== undefined && other.getSourceFile() === parent.getSourceFile() && assignmentTargets(parent).length > 0 && putsFunctionIn(context, other, name, seen);
    }
    // `const all = { box }`, and then `all.box`
    const literal = (ts.isPropertyAssignment(parent) && parent.initializer === node) || ts.isShorthandPropertyAssignment(parent) ? parent.parent : undefined;
    const holder = literal && ts.isObjectLiteralExpression(literal) && ts.isVariableDeclaration(literal.parent) && ts.isIdentifier(literal.parent.name) ? literal.parent : undefined;
    if (holder && !seen.has(holder)) {
      seen.add(holder);
      const key = (parent as ts.PropertyAssignment).name.getText();
      return referencesTo(context, holder).some((other) => isPropertyOrElement(other.parent) && other.parent.expression === other && [undefined, key].includes(accessedName(checker, other.parent)) && putsFunctionAt(context, other.parent, name, false, seen));
    }
    if (!ts.isCallExpression(parent) && !ts.isNewExpression(parent)) return false;
    const args = argumentsOf(parent);
    const index = args.indexOf(node);
    if (index < 0) return false;
    return calleeOf(context, parent).targets.some((target) => {
      if (target.kind !== "function") return false;
      const { declaration } = target;
      if (bodyOf(declaration)) {
        const own = context.contextOf(declaration.getSourceFile());
        const parameters = target.isBound ? [...declaration.parameters] : parametersFor(declaration, parent, index);
        if (isIndirect(parent) && index === 0 && isPuttingInThis(declaration)) return true;
        return parameters.some((parameter) => ts.isIdentifier(parameter.name) && !parameter.dotDotDotToken && putsFunctionIn(own, parameter, name, seen));
      }
      const method = /^(?:ObjectConstructor|Reflect)\.(\w+)$/.exec(nameOf(checker, declaration))?.[1];
      if (method === undefined || !WRITES_PROPERTIES.test(method) || method === "create") return false;
      const [target0, ...others] = isIndirect(parent) ? args.slice(1) : args;
      if (target0 !== node || (isIndirect(parent) && !/\.call$/.test(parent.expression.getText()))) return isIndirect(parent);
      if (method === "assign") return others.some(mayHave);
      // What an object has itself goes before what is in its prototype.
      if (method === "setPrototypeOf") return others.some(mayHave);
      if (method === "defineProperties") return mayDescribe(others[0]);
      return !others[0] || ts.isSpreadElement(others[0]) || (mayBeName(others[0]) && !(method === "set" && others[1] && !mayPut(others[1])));
    });
  };
  return isPutting(place);
};

const added = new WeakMap<ts.Declaration, boolean>();

/** Whether a function puts another function in what it gets for a parameter, also through another variable or by passing it on. */
const addsFunctionsTo = (context: Context, declaration: ts.Declaration): boolean => {
  const known = added.get(declaration);
  if (known !== undefined) return known;
  added.set(declaration, false);
  const { checker } = context;
  const isAdding = (reference: ts.Identifier): boolean => {
    let node: ts.Expression = reference;
    while (ts.isExpression(node.parent) && unwrap(node.parent) === reference) node = node.parent;
    const { parent } = node;
    if (isPropertyOrElement(parent) && parent.expression === node) {
      return ts.isBinaryExpression(parent.parent) && parent.parent.left === parent && assignmentTargets(parent.parent).length > 0 && isCallable(checker, parent.parent.right);
    }
    if (ts.isVariableDeclaration(parent)) return parent.initializer === node && ts.isIdentifier(parent.name) && addsFunctionsTo(context, parent);
    if (ts.isBinaryExpression(parent)) {
      const other = parent.right === node && ts.isIdentifier(parent.left) ? symbolOf(checker, parent.left)?.valueDeclaration : undefined;
      return other !== undefined && assignmentTargets(parent).length > 0 && addsFunctionsTo(context, other);
    }
    if (!ts.isCallExpression(parent) || isIndirect(parent) || !parent.arguments.includes(node)) return false;
    const callee = directCallee(context, parent);
    if (!callee || !bodyOf(callee)) return false;
    const own = context.contextOf(callee.getSourceFile());
    return parametersFor(callee, parent, parent.arguments.indexOf(node)).some((parameter) => ts.isIdentifier(parameter.name) && !parameter.dotDotDotToken && addsFunctionsTo(own, parameter));
  };
  const result = referencesTo(context, declaration).some(isAdding);
  added.set(declaration, result);
  return result;
};

const isDataOrResult = ({ targets, captured }: Value): boolean => targets.length > 0 && captured.length === 0 && targets.every((target) => target.kind === "data" || (target.kind === "parameter" && target.isFromResult));

/** What `parts.push(value)` adds. */
const addedBy = (reference: ts.Identifier): { value?: ts.Expression }[] | undefined => {
  const { parent } = reference;
  const call = parent.parent;
  if (!ts.isPropertyAccessExpression(parent) || parent.expression !== reference || !ts.isCallExpression(call) || call.expression !== parent || !CHANGES_LIST.test(parent.name.text)) return undefined;
  return ts.isExpressionStatement(call.parent) && !call.arguments.some(ts.isSpreadElement) ? call.arguments.map((value) => ({ value })) : [{}];
};

/** Whether a method of texts and lists is called on this that does not add anything to it. */
const isOnlyAsked = (reference: ts.Identifier): boolean => {
  const { parent } = reference;
  // `text + "!"`, `${text}` and `names[text]` only use the text of it.
  if (ts.isBinaryExpression(parent) && parent.operatorToken.kind === ts.SyntaxKind.PlusToken) return true;
  if (ts.isTemplateSpan(parent) || ts.isComputedPropertyName(parent)) return true;
  if (ts.isElementAccessExpression(parent) && parent.argumentExpression === reference) return true;
  return ts.isPropertyAccessExpression(parent) && parent.expression === reference && ts.isCallExpression(parent.parent) && parent.parent.expression === parent && isDataMethod(parent.name.text) && !CHANGES_LIST.test(parent.name.text);
};

/** The operands of an expression that evaluates to one of them. */
const branchesOf = (context: Context, node: ts.Expression): ts.Expression[] | undefined => {
  if (ts.isConditionalExpression(node)) return [node.whenTrue, node.whenFalse];
  if (!ts.isBinaryExpression(node)) return undefined;
  const operator = node.operatorToken.kind;
  // Bundlers write `(0, f)(x)`.
  if (operator === ts.SyntaxKind.CommaToken) return [node.right];
  // If the left side is the value, it is false or empty.
  if (operator === ts.SyntaxKind.AmpersandAmpersandToken) return [node.right];
  const isChoice = [ts.SyntaxKind.BarBarToken, ts.SyntaxKind.QuestionQuestionToken].includes(operator);
  if (!isChoice) return undefined;
  return isAlwaysThere(context, node.left) ? [node.left] : [node.left, node.right];
};

/** Whether this is a function that all versions of JavaScript that are in use have, such as `Object.assign` in `Object.assign || copy`. */
const isAlwaysThere = (context: Context, expression: ts.Expression): boolean => {
  const node = unwrap(expression);
  if (ts.isBinaryExpression(node) && node.operatorToken.kind === ts.SyntaxKind.BarBarToken) return isAlwaysThere(context, node.left);
  if (!ts.isPropertyAccessExpression(node) || !ts.isIdentifier(node.expression)) return false;
  const { checker } = context;
  const declarations = symbolOf(checker, node)?.declarations ?? [];
  const isOld = (declaration: ts.Declaration): boolean => /\/lib\.es(5|2015(\.\w+)*)\.d\.ts$/.test(declaration.getSourceFile().fileName);
  // Of a variable of this program, there is no telling whether it has them.
  const isGlobal = checker.getSymbolAtLocation(node.expression)?.declarations?.every((declaration) => declaration.getSourceFile().isDeclarationFile) === true;
  return isGlobal && declarations.length > 0 && declarations.every((declaration) => ts.isMethodSignature(declaration) && !declaration.questionToken && isOld(declaration));
};

const evaluateVariable = (context: Context, node: ts.Identifier, env?: Environment): Value => {
  const declaration = symbolOf(context.checker, node)?.valueDeclaration;
  if (!declaration) return UNRESOLVED;
  const given = valueOfVariable(context, node, declaration, env);
  const value = ts.isParameter(declaration) ? merge(given, ...valuesPutIn(context, declaration, env)) : given;
  // `(random = Math.random) => random()`: a call can leave it out.
  return ts.isParameter(declaration) && declaration.initializer ? merge(value, evaluate(context, declaration.initializer, env)) : value;
};

/** The functions that are assigned to a parameter: `callback = log`. */
const valuesPutIn = (context: Context, parameter: ts.ParameterDeclaration, env?: Environment): Value[] =>
  (assignmentsIn(context, parameter.getSourceFile()).get(parameter) ?? []).flatMap((value) => (value && isCallable(context.checker, value) ? [evaluate(context, value, env)] : []));

const valueOfVariable = (context: Context, node: ts.Identifier, declaration: ts.Declaration, env?: Environment): Value => {
  const { checker } = context;
  if (ts.isParameter(declaration)) {
    const bound = env?.get(declaration);
    if (bound) return bound.value;
    const always = argumentInPlace(context, declaration);
    if (always) return evaluate(context, always, env);
    const list = listOfCallback(context, declaration);
    if (list) {
      const elements = functionsInside(context, list, env);
      const targets = elements.map((target) => (target.kind === "parameter" ? { ...target, isElement: true } : target));
      return targets.length > 0 ? { targets, captured: [] } : UNRESOLVED;
    }
    // What a standard function passes to a callback can be anything, as in `promise.then((f) => f())`.
    if (isGivenByLibrary(context, declaration)) return UNRESOLVED;
    // JavaScript does not tell what is a function.
    const canBeCalled = isCallable(checker, node) || isGeneric(checker, node) || (isJavaScript(node.getSourceFile()) && mayBeFunction(context, node));
    return canBeCalled ? { targets: [{ kind: "parameter", declaration, isInside: false }], captured: [] } : UNRESOLVED;
  }
  if (ts.isVariableDeclaration(declaration)) {
    if (isLoopVariable(declaration)) return inside(context, node, env);
    const value = laterValue(context, declaration) ?? (keepsFunction(checker, declaration) ? declaration.initializer : undefined);
    return value ? evaluate(context, value, env) : UNRESOLVED;
  }
  if (ts.isBindingElement(declaration) && !isChanged(context, declaration)) {
    const value = inside(context, node, env);
    return declaration.initializer ? merge(value, evaluate(context, declaration.initializer, env)) : value;
  }
  if (ts.isExportAssignment(declaration)) return evaluate(context, declaration.expression, env);
  return UNRESOLVED;
};

/**
 * What a function is that replaces itself when it is first called, and then calls
 * the new one: `let f = function (a) { f = Object.is || ...; return f(a); }`. It
 * never does anything else than the new one, if that does not depend on the call.
 */
export const laterValue = (context: Context, declaration: ts.VariableDeclaration | ts.FunctionDeclaration): ts.Expression | undefined => {
  const { checker } = context;
  if (ts.isFunctionDeclaration(declaration)) return replacedBy(context, declaration, declaration);
  const initializer = declaration.initializer && unwrap(declaration.initializer);
  // `(this && this.__assign) || function () { ... }`
  const [literal, ...alternatives] = initializer ? (branchesOf(context, initializer) ?? [initializer]).filter((branch) => !isUnsetExport(context, branch)).map(unwrap) : [];
  if (alternatives.length > 0 || !literal || !ts.isFunctionExpression(literal) || !ts.isIdentifier(declaration.name)) return undefined;
  return replacedBy(context, declaration, literal);
};

/** What a function gives to its own variable, if it does nothing else than that and calling it. */
const replacedBy = (context: Context, declaration: ts.VariableDeclaration | ts.FunctionDeclaration, literal: ts.FunctionExpression | ts.FunctionDeclaration): ts.Expression | undefined => {
  const { checker } = context;
  const { parameters, asteriskToken, body } = literal;
  if (!body || asteriskToken || ts.getCombinedModifierFlags(literal) & ts.ModifierFlags.Async || !parameters.every(({ name, initializer, dotDotDotToken }) => ts.isIdentifier(name) && !initializer && !dotDotDotToken)) return undefined;
  const steps = body.statements.flatMap((statement): readonly (ts.Expression | undefined)[] => {
    if (ts.isExpressionStatement(statement)) return [unwrap(statement.expression)];
    const returned = ts.isReturnStatement(statement) && statement === body.statements.at(-1) ? statement.expression && unwrap(statement.expression) : undefined;
    // `return f = ..., f(a)`
    return returned && ts.isBinaryExpression(returned) && returned.operatorToken.kind === ts.SyntaxKind.CommaToken ? [unwrap(returned.left), unwrap(returned.right)] : [undefined, returned].slice(returned ? 1 : 0);
  });
  const [assignment, call, ...others] = steps;
  if (!assignment || !call || others.length > 0 || !ts.isReturnStatement(body.statements.at(-1)!)) return undefined;
  const isItself = (node: ts.Node): boolean => ts.isIdentifier(node) && symbolOf(checker, node)?.valueDeclaration === declaration;
  if (!ts.isBinaryExpression(assignment) || assignment.operatorToken.kind !== ts.SyntaxKind.EqualsToken || !isItself(assignment.left)) return undefined;
  if (!ts.isCallExpression(call)) return undefined;
  const passesAll = isItself(call.expression) && call.arguments.length === parameters.length && call.arguments.every((argument, index) => ts.isIdentifier(argument) && argument.text === parameters[index]!.name.getText());
  // `return f.apply(this, arguments)`
  const isApplied = ts.isPropertyAccessExpression(call.expression) && isItself(call.expression.expression) && call.expression.name.text === "apply" && /^(this|null),arguments$/.test(call.arguments.map((argument) => argument.getText()).join());
  if (!passesAll && !isApplied) return undefined;
  const isAssignedElsewhere = referencesTo(context, declaration).some((reference) => reference !== assignment.left && assignmentTargets(reference.parent).some((target) => unwrap(target) === reference));
  // The new function may use its own parameters, but nothing of this call.
  const isFixed = (node: ts.Node): boolean => {
    if (ts.isFunctionLike(node)) return !usesOutside(checker, node, literal);
    if (ts.isIdentifier(node) && !(ts.isPropertyAssignment(node.parent) && node.parent.name === node)) return !isWithin(symbolOf(checker, node)?.valueDeclaration ?? node.getSourceFile(), literal);
    const isPlainBind = ts.isCallExpression(node) && ts.isPropertyAccessExpression(node.expression) && node.expression.name.text === "bind" && node.arguments.length === 0;
    if ((ts.isCallExpression(node) && !isPlainBind) || ts.isNewExpression(node) || node.kind === ts.SyntaxKind.ThisKeyword) return false;
    return !ts.forEachChild(node, (child) => !isFixed(child));
  };
  return !isAssignedElsewhere && isFixed(assignment.right) ? assignment.right : undefined;
};

/** Whether a function uses the variables of another one around it, or its `this`. */
const usesOutside = (checker: ts.TypeChecker, inner: ts.Node, outer: ts.Node): boolean => {
  const visit = (node: ts.Node): boolean => {
    if (ts.isIdentifier(node) && node.text === "arguments") return ts.isArrowFunction(inner);
    if (node.kind === ts.SyntaxKind.ThisKeyword) return ts.isArrowFunction(inner);
    const declaration = ts.isIdentifier(node) ? symbolOf(checker, node)?.valueDeclaration : undefined;
    if (declaration && isWithin(declaration, outer) && !isWithin(declaration, inner)) return true;
    return ts.forEachChild(node, visit) ?? false;
  };
  return visit(inner);
};

/** What a parameter always is, because its function is only called where it is written: `(function (Base) { ... })(Box)`. */
const argumentInPlace = (context: Context, parameter: ts.ParameterDeclaration): ts.Expression | undefined => {
  const { parent } = parameter;
  const call = callInPlace(parent);
  if (!call || parameter.initializer || parameter.dotDotDotToken || !ts.isIdentifier(parameter.name) || isChanged(context, parameter)) return undefined;
  // A function with a name can call itself.
  if (ts.isFunctionExpression(parent) && parent.name) return undefined;
  const index = parent.parameters.indexOf(parameter);
  return call.arguments.slice(0, index + 1).some(ts.isSpreadElement) ? undefined : call.arguments[index];
};

/** The function in `reset = () => { ... }` in a class, if the objects of that class cannot have another one there. */
const functionInField = (context: Context, holder: ts.ClassLikeDeclaration, name: string): ts.SignatureDeclaration | undefined => {
  const { byName, methods } = unclearWritesIn(context);
  const members = holder.members.filter((member) => member.name && (ts.isIdentifier(member.name) || ts.isPrivateIdentifier(member.name)) && member.name.text === name);
  const [field, ...others] = members;
  if (!field || others.length > 0 || !ts.isPropertyDeclaration(field) || ts.getCombinedModifierFlags(field) & ts.ModifierFlags.Static) return undefined;
  const value = field.initializer && unwrap(field.initializer);
  if (!value || !isFunctionLiteral(value) || byName.has(name)) return undefined;
  const isInOtherClass = methods.get(name)?.some((member) => member !== field && ts.isClassLike(member.parent) && member.parent.heritageClauses?.some(({ token }) => token === ts.SyntaxKind.ExtendsKeyword));
  return isInOtherClass ? undefined : value;
};

/** The function that `this.name` is in `{ name: function () { ... }, run: function () { this.name(); } }`. */
const ownFunction = (context: Context, node: ts.PropertyAccessExpression | ts.ElementAccessExpression, name: string): ts.SignatureDeclaration | undefined => {
  if (!isJavaScript(node.getSourceFile()) || !isThis(context.checker, node.expression)) return undefined;
  const around = methodAround(node)?.declaration;
  const container = around && (isFunctionLiteral(around) ? around.parent.parent : around.parent);
  const holder = ts.findAncestor(node, (outer) => ts.isClassLike(outer) || (ts.isFunctionLike(outer) && !ts.isArrowFunction(outer) && !ts.isClassLike(outer.parent)));
  if (holder && ts.isClassLike(holder)) return functionInField(context, holder, name);
  const property = container && ts.isObjectLiteralExpression(container) ? propertyOf(context.checker, container, name) : undefined;
  const value = property && unwrap(property);
  // The type has to say the same, because that is used to find what replaces it.
  const symbol = context.checker.getSymbolAtLocation(ts.isPropertyAccessExpression(node) ? node.name : node.argumentExpression);
  return value && isFunctionLiteral(value) && symbol?.valueDeclaration === property.parent ? value : undefined;
};

/**
 * What `this.run` can be in `this.run = this.run.bind(this)`, in a function with
 * `Box.prototype.run = function () { ... }`: any function that the program has
 * under that name, if all of those are written in place.
 */
const methodsBoundHere = (context: Context, node: ts.Expression, name: string): readonly ts.SignatureDeclaration[] | undefined => {
  const { checker } = context;
  const assignment = ts.findAncestor(node, ts.isBinaryExpression);
  if (!assignment || assignment.operatorToken.kind !== ts.SyntaxKind.EqualsToken || !isBoundToItself(assignment.right, name)) return undefined;
  const run = ts.findAncestor(node, (outer) => ts.isFunctionLike(outer) && !ts.isArrowFunction(outer));
  const { byName, copies, methods, unnamed } = unclearWritesIn(context);
  const found = new Set<ts.SignatureDeclaration>();
  let isOnPrototype = false;
  /** Whether this is a function that is written in place, or none at all. */
  const add = (value: ts.Expression | undefined): boolean => {
    const written = value && unwrap(value);
    if (written && isFunctionLiteral(written)) found.add(written);
    return written !== undefined && (isFunctionLiteral(written) || isBoundToItself(written, name) || isPrimitive(checker, written));
  };
  for (const { target, value } of byName.get(name) ?? []) {
    if (!target || !add(value)) return undefined;
    const holder = unwrap(target.expression);
    const owner = isPrototype(checker, holder) && isPropertyOrElement(holder) ? unwrap(holder.expression) : undefined;
    if (owner && ts.isIdentifier(owner) && value && isFunctionLiteral(unwrap(value)) && symbolOf(checker, owner)?.valueDeclaration === run) isOnPrototype = true;
  }
  if (!isOnPrototype) return undefined;
  for (const member of methods.get(name) ?? []) {
    if (ts.isMethodDeclaration(member) && bodyOf(member)) found.add(member);
    else if (!((ts.isPropertyAssignment(member) || ts.isPropertyDeclaration(member)) && add(member.initializer))) return undefined;
  }
  // `Object.assign(box, other)` and `box[key] = other[key]` give the functions of `other` the name that they had.
  const keepsName = ({ target, value }: ReplacingWrite): boolean => {
    const key = target && ts.isElementAccessExpression(target) ? unwrap(target.argumentExpression) : undefined;
    const from = value && unwrap(value);
    return key !== undefined && ts.isIdentifier(key) && from !== undefined && ts.isElementAccessExpression(from) && ts.isIdentifier(unwrap(from.argumentExpression)) && symbolOf(checker, key) === symbolOf(checker, unwrap(from.argumentExpression) as ts.Identifier);
  };
  const isOther = (write: ReplacingWrite): boolean => !keepsName(write) && (!write.value || mayBeFunction(context, write.value)) && (!write.target || mayBeKey(checker, (write.target as ts.ElementAccessExpression).argumentExpression, name));
  if (unnamed.some(isOther) || copies.some(({ sources, names }) => (names ? names.includes(name) : !sources))) return undefined;
  return [...found];
};

const evaluateProperty = (
  context: Context,
  node: ts.PropertyAccessExpression | ts.ElementAccessExpression,
  env?: Environment,
): Value => {
  const { checker } = context;
  const passed = parametersInArguments(context, node);
  if (passed) return merge(...passed.map((parameter) => evaluate(context, parameter.name as ts.Identifier, env)));
  const name = accessedName(context.checker, node);
  if (name === undefined) {
    const own = ts.isPropertyAccessExpression(node) && ts.isPrivateIdentifier(node.name) ? privateFunction(context, node.name) : undefined;
    if (own) return valueOf(own);
    const symbol = ts.isElementAccessExpression(node) && /^Symbol\.\w+$/.test(node.argumentExpression.getText()) ? `[${node.argumentExpression.getText()}]` : undefined;
    const value = inside(context, node.expression, env);
    return symbol === undefined ? value : { ...value, targets: value.targets.map((target) => (target.kind === "parameter" ? { ...target, name: symbol } : target)) };
  }
  const exported = exportsOf(context, node.expression, name);
  if (exported) return exported;
  const fixed = fixedObject(context, node.expression, env);
  if (fixed) {
    const property = propertyOf(fixed.context.checker, fixed.object, name);
    return property ? evaluate(fixed.context, property, fixed.env) : UNRESOLVED;
  }
  const given = passedMember(context, node.expression, name, env);
  if (given) return evaluate(given.context, given.value);
  const object = objectLiteralOf(context, node.expression);
  const property = object && propertyOf(context.checker, object, name);
  if (property && isRewritten(context, node.getSourceFile(), name) && !isUntouched(context, node.expression)) return UNRESOLVED;
  if (property) return evaluate(context, property, env);
  // `((box) => box.run())({ run: () => 1 })`
  const parameter = ts.isIdentifier(node.expression) ? symbolOf(context.checker, node.expression)?.valueDeclaration : undefined;
  const always = parameter && ts.isParameter(parameter) && isUntouched(context, node.expression) ? argumentInPlace(context, parameter) : undefined;
  const own = always && propertyOf(context.checker, unwrap(always) as ts.ObjectLiteralExpression, name);
  if (own) return evaluate(context, own, env);
  const method = ownFunction(context, node, name);
  if (method) return definedValue(context, node, method, env);
  const methods = methodsBoundHere(context, node, name);
  if (methods) return merge(...methods.map(valueOf));
  const [bound] = name === "bind" && ts.isPropertyAccessExpression(unwrap(node.expression)) ? (methodsBoundHere(context, unwrap(node.expression), (unwrap(node.expression) as ts.PropertyAccessExpression).name.text) ?? []) : [];
  const bind = bound && checker.getPropertyOfType(checker.getTypeAtLocation(bound), name)?.valueDeclaration;
  if (bind && ts.isMethodSignature(bind) && isStandardLibrary(context.program, bind)) return valueOf(bind);
  const field = fieldOf(context, node.expression, name);
  if (field) return evaluate(context.contextOf(field.getSourceFile()), field);
  const made = methodMadeBy(context, node.expression, name) ?? memberOfNamespace(context, node.expression, name) ?? memberOfResult(context, node.expression, name, env);
  if (made) return made;
  // Another property than this one may well do something, so do not blame this one.
  const receiver = unwrap(node.expression);
  const holding = (ts.isPropertyAccessExpression(receiver) && setOnThisBefore(context, receiver)) || receiver;
  const functions = functionsInside(context, holding, env);
  if (functions.length === 0 && isDataMethod(name) && isData(context, holding, env)) return { targets: [{ kind: "data" }], captured: [] };
  const started = methodOfHeld(context, node.expression, name);
  if (started) return started;
  const isPassed = functions.length > 0 && functions.every(({ kind }) => kind === "parameter");
  const holder = ts.isIdentifier(holding) ? symbolOf(context.checker, holding)?.valueDeclaration : undefined;
  return isPassed ? { targets: functions.map((target): Target => (target.kind === "parameter" ? { ...target, name: target.isNew && CHANGES_LIST.test(name) ? `${name} of a new list` : name, isDirect: target.declaration === holder && !isChanged(context, target.declaration) } : target)), captured: [] } : UNRESOLVED;
};

/**
 * The parameters that `arguments[index]` can be. A function that a call passes
 * for no parameter counts as not known there, so that is not looked at here.
 */
const parametersInArguments = (context: Context, node: ts.Expression): readonly ts.ParameterDeclaration[] | undefined => {
  if (!isArgumentsElement(node)) return undefined;
  const isOwn = (part: ts.Node): part is ts.SignatureDeclaration => ts.isFunctionLike(part) && !ts.isArrowFunction(part);
  const run = ts.findAncestor(node, isOwn);
  if (!run || !bodyOf(run) || run.parameters.length === 0) return undefined;
  const isPlain = ({ name, dotDotDotToken }: ts.ParameterDeclaration): boolean => ts.isIdentifier(name) && name.text !== "arguments" && !dotDotDotToken;
  if (!run.parameters.every((parameter) => isPlain(parameter) && !isChanged(context, parameter))) return undefined;
  /** Whether nothing changes the list or takes it somewhere else. */
  const isOnlyRead = (part: ts.Node): boolean => {
    if (part !== run && isOwn(part)) return true;
    if (ts.isIdentifier(part) && part.text === "arguments" && !(ts.isPropertyAccessExpression(part.parent) && part.parent.name === part)) {
      const { parent } = part;
      if (ts.isPropertyAccessExpression(parent)) return parent.name.text === "length" && !isAssignedTo(parent);
      return ts.isElementAccessExpression(parent) && parent.expression === part && !isAssignedTo(parent);
    }
    return !ts.forEachChild(part, (child) => !isOnlyRead(child));
  };
  return isOnlyRead(run) ? run.parameters : undefined;
};

/** `box.items.set` for `const box = { items: null }`, where only `new Map()` is put later. */
const methodOfHeld = (context: Context, object: ts.Expression, name: string): Value | undefined => {
  const { checker } = context;
  if (!startsEmpty(checker, unwrap(object)) || isGuessed(context, object) || mayBeReplaced(context, name)) return undefined;
  const held = heldInstead(context, object);
  if (held === "unknown" || held.length === 0) return undefined;
  const methods = held.map(unwrap).map((value) => {
    const method = isNewObject(checker, value, name) ? checker.getPropertyOfType(checker.getTypeAtLocation(value), name)?.valueDeclaration : undefined;
    // What `forEach` passes on is looked up by the type of the list, and there is none.
    const takesFunction = method && ts.isMethodSignature(method) && method.parameters.some((parameter) => isFunctionType(checker, checker.getTypeAtLocation(parameter)));
    return method && ts.isMethodSignature(method) && !takesFunction && isStandardLibrary(context.program, method) ? method : undefined;
  });
  return methods.every((method) => method !== undefined) ? merge(...methods.map(valueOf)) : undefined;
};

/**
 * The object that a CommonJS module exports, or that a parameter stands for in
 * this call, if that only holds what is written there.
 */
const fixedObject = (context: Context, expression: ts.Expression, env?: Environment): { object: ts.ObjectLiteralExpression; context: Context; env?: Environment } | undefined => {
  const node = unwrap(expression);
  const declaration = ts.isIdentifier(node) ? symbolOf(context.checker, node)?.valueDeclaration : undefined;
  // `exports.Eq.equals`, or `strings.Eq.equals` with `const strings = require("./strings")`.
  const exported = isPropertyOrElement(node) ? exportedObject(context, node) : undefined;
  if (exported) return { object: unwrap(exported.value) as ts.ObjectLiteralExpression, context: exported.context };
  if (!declaration || !ts.isParameter(declaration)) return undefined;
  const argument = env?.get(declaration)?.argument;
  if (!argument || !referencesTo(context, declaration).every((reference) => isOnlyRead(context, reference))) return undefined;
  const passed = unwrap(argument.expression);
  if (ts.isObjectLiteralExpression(passed)) return { object: passed, context: argument.context, ...(argument.env && { env: argument.env }) };
  return fixedObject(argument.context, passed, argument.env);
};

/** `Applicative.of` for `M.of`, if this call passes `const Applicative = { of }` for the parameter `M` and nothing ever puts another function there. */
const passedMember = (context: Context, expression: ts.Expression, name: string, env?: Environment): { value: ts.Expression; context: Context } | undefined => {
  const node = unwrap(expression);
  const declaration = ts.isIdentifier(node) ? symbolOf(context.checker, node)?.valueDeclaration : undefined;
  const argument = declaration && ts.isParameter(declaration) ? env?.get(declaration)?.argument : undefined;
  if (!argument || isChanged(context, declaration!)) return undefined;
  const passed = unwrap(argument.expression);
  // `strings.Eq` with `import * as strings` is a variable too.
  if (!ts.isIdentifier(passed) && !ts.isPropertyAccessExpression(passed)) return undefined;
  const from = passedMember(argument.context, passed, name, argument.env);
  if (from) return from;
  const variable = symbolOf(argument.context.checker, passed)?.valueDeclaration;
  if (!variable || !ts.isVariableDeclaration(variable) || !ts.isIdentifier(variable.name)) return undefined;
  const own = context.contextOf(variable.getSourceFile());
  const object = objectLiteralOf(own, variable.name);
  const value = object && propertyOf(own.checker, object, name);
  return value && !isPutAnywhere(context, name) ? { value, context: own } : undefined;
};

/** `counter.add` for `const counter = createCounter(1)`, where that function returns `{ add: () => ... }`. */
const memberOfResult = (context: Context, expression: ts.Expression, name: string, env?: Environment): Value | undefined => {
  const node = unwrap(expression);
  const variable = ts.isIdentifier(node) ? symbolOf(context.checker, node)?.valueDeclaration : undefined;
  if (variable && !(ts.isVariableDeclaration(variable) && ts.isIdentifier(variable.name) && variable.initializer && !isLoopVariable(variable) && keepsInitialValue(context.checker, variable))) return undefined;
  const call = variable ? unwrap((variable as ts.VariableDeclaration).initializer!) : node;
  if (!ts.isCallExpression(call) || isIndirect(call) || isPutAnywhere(context, name)) return undefined;
  const own = context.contextOf(call.getSourceFile());
  const value = evaluateResult(own, call, own === context ? env : undefined, name);
  return value.targets.length > 0 && value.targets.every(({ kind }) => kind === "function") ? value : undefined;
};

const putAnywhere = new WeakMap<ts.Program, Map<string, boolean>>();

/** Whether anything in the program may put a function under this name in an object that can have it, after that object was made. */
const isPutAnywhere = (context: Context, name: string): boolean => {
  const { checker, program } = context;
  const known = putAnywhere.get(program) ?? new Map<string, boolean>();
  putAnywhere.set(program, known);
  let isPut = known.get(name);
  if (isPut === undefined) {
    const { byName, copies, unnamed } = unclearWritesIn(context);
    const isFunction = ({ value }: ReplacingWrite): boolean => !value || mayBeFunction(context, value);
    const { Any, Unknown, TypeParameter, NonPrimitive } = ts.TypeFlags;
    const mayHave = (type: ts.Type): boolean =>
      type.isUnionOrIntersection()
        ? type.types.some(mayHave)
        : (type.flags & (Any | Unknown | TypeParameter | NonPrimitive)) !== 0 || checker.getPropertyOfType(type, name) !== undefined || checker.getIndexInfoOfType(type, ts.IndexKind.String) !== undefined;
    const mayHaveAt = (expression: ts.Expression): boolean => mayHave(checker.getTypeAtLocation(expression));
    isPut =
      byName.get(name)?.some(isFunction) === true ||
      unnamed.some((write) => isFunction(write) && (!write.target || (mayBeKey(checker, (write.target as ts.ElementAccessExpression).argumentExpression, name) && mayHaveAt(write.target.expression)))) ||
      copies.some(({ target, sources, names }) => (names ? names.includes(name) : !target || (mayHaveAt(target) && (!sources || sources.some((source) => mayBringFunction(context, source, name))))));
    known.set(name, isPut);
  }
  return isPut;
};

/**
 * The object that a function without parameters creates, also if that is what a
 * module exports: `module.exports = createTypes()`. Only for objects of which the
 * functions cannot change them, and if nothing sets the property with this name.
 */
const objectMadeBy = (context: Context, expression: ts.Expression, name: string): { object: ts.ObjectLiteralExpression; context: Context } | undefined => {
  const file = expression.getSourceFile();
  if (!isJavaScript(file)) return undefined;
  const made = objectFrom(context, expression, name, []);
  return made && !isRewritten(context, file, name) && !isRewritten(made.context, made.object.getSourceFile(), name) ? made : undefined;
};

type Members = ReadonlyMap<string, readonly ts.Expression[]>;

const namespaces = new WeakMap<ts.VariableDeclaration, Members | undefined>();

/**
 * What a namespace of TypeScript has under this name. That is compiled to
 * `var util; (function (util) { util.parse = ... })(util || (util = {}));`
 */
const memberOfNamespace = (context: Context, object: ts.Expression, name: string): Value | undefined => {
  const node = unwrap(object);
  if (!isJavaScript(node.getSourceFile()) || !ts.isIdentifier(node)) return undefined;
  const found = symbolOf(context.checker, node)?.valueDeclaration;
  const own = found && context.contextOf(found.getSourceFile());
  const variable = own && found && ts.isParameter(found) ? namespaceOf(own, found) : found;
  if (!own || !variable || !ts.isVariableDeclaration(variable)) return undefined;
  if (!namespaces.has(variable)) namespaces.set(variable, membersOf(own, variable));
  const [value, ...others] = namespaces.get(variable)?.get(name) ?? [];
  return value && others.length === 0 ? evaluate(own, value) : undefined;
};

/** The variable that a parameter stands for in such a function. */
const namespaceOf = ({ checker }: Context, parameter: ts.ParameterDeclaration): ts.Declaration | undefined => {
  const argument = callInPlace(parameter.parent)?.arguments[parameter.parent.parameters.indexOf(parameter)];
  const node = argument && unwrap(argument);
  const variable = node && ts.isBinaryExpression(node) && node.operatorToken.kind === ts.SyntaxKind.BarBarToken ? unwrap(node.left) : node;
  return variable && ts.isIdentifier(variable) ? symbolOf(checker, variable)?.valueDeclaration : undefined;
};

const isEmptyObject = (node: ts.Expression): boolean => ts.isObjectLiteralExpression(unwrap(node)) && (unwrap(node) as ts.ObjectLiteralExpression).properties.length === 0;

/** Whether a variable gets what is passed, as in `var Level = ((Level) => { ...; return Level; })(Level || {})`. */
const givesArgument = ({ checker }: Context, variable: ts.VariableDeclaration): boolean => {
  const call = variable.initializer && unwrap(variable.initializer);
  if (!call || !ts.isCallExpression(call) || call.arguments.length !== 1) return false;
  const body = unwrap(call.expression);
  const argument = unwrap(call.arguments[0]!);
  if (!isFunctionLiteral(body) || callInPlace(body) !== call || body.parameters.length !== 1 || isDeferred(body)) return false;
  if (!ts.isBinaryExpression(argument) || argument.operatorToken.kind !== ts.SyntaxKind.BarBarToken || !isEmptyObject(argument.right)) return false;
  const isIt = (node: ts.Expression, declaration: ts.Declaration): boolean => ts.isIdentifier(unwrap(node)) && symbolOf(checker, unwrap(node) as ts.Identifier)?.valueDeclaration === declaration;
  const returned = returnedBy(body);
  return isIt(argument.left, variable) && returned.length === 1 && isIt(returned[0]!, body.parameters[0]!);
};

/** Everything that is put in a namespace, or undefined if something else is done with its object. */
const membersOf = (context: Context, variable: ts.VariableDeclaration): Members | undefined => {
  if (!ts.isIdentifier(variable.name) || (variable.initializer && !isEmptyObject(variable.initializer) && !givesArgument(context, variable))) return undefined;
  const found = new Map<string, ts.Expression[]>();
  const usesThis = (node: ts.Node): boolean => node.kind === ts.SyntaxKind.ThisKeyword || (ts.forEachChild(node, usesThis) ?? false);

  // A method can change the object with `this`.
  const isWithoutThis = (value: ts.Expression): boolean => {
    const node = unwrap(value);
    const branches = branchesOf(context, node);
    if (branches) return branches.every(isWithoutThis);
    if (isFunctionLiteral(node) || ts.isLiteralExpression(node) || isPrimitive(context.checker, node)) return !usesThis(node);
    const declaration = ts.isIdentifier(node) ? symbolOf(context.checker, node)?.valueDeclaration : undefined;
    return declaration !== undefined && ts.isFunctionDeclaration(declaration) && !usesThis(declaration) && !isChanged(context, declaration);
  };

  /** Whether this only reads or sets a property with a fixed name. */
  const addProperty = (reference: ts.Identifier): boolean => {
    const access = reference.parent;
    if (!ts.isPropertyAccessExpression(access) || access.expression !== reference) return false;
    const { parent } = access;
    if (ts.isBinaryExpression(parent) && parent.left === access && parent.operatorToken.kind === ts.SyntaxKind.EqualsToken) {
      if (!isWithoutThis(parent.right)) return false;
      addTo(found, access.name.text, parent.right);
      return true;
    }
    return !isAssignedTo(access);
  };

  /** The same for `Level[Level["Low"] = 0] = "Low"`, which is how an enum is compiled. */
  const addMember = (reference: ts.Identifier): boolean => {
    const access = reference.parent;
    if (!ts.isElementAccessExpression(access) || access.expression !== reference) return false;
    const { parent } = access;
    if (!ts.isBinaryExpression(parent) || parent.left !== access || parent.operatorToken.kind !== ts.SyntaxKind.EqualsToken || !ts.isLiteralExpression(parent.right)) return false;
    const key = unwrap(access.argumentExpression);
    if (ts.isStringLiteralLike(key)) addTo(found, key.text, parent.right);
    // A number is not the name of anything that is asked for here.
    else return ts.isBinaryExpression(key) && ts.isNumericLiteral(key.right) && key.operatorToken.kind === ts.SyntaxKind.EqualsToken;
    return true;
  };

  /** The function in `(function (util) { ... })(util || (util = {}))`, for a use of the variable after it. */
  const bodyFor = (reference: ts.Identifier): ts.ParameterDeclaration | undefined => {
    let node: ts.Expression = reference;
    for (;;) {
      const { parent } = node;
      const isFirst = ts.isBinaryExpression(parent) && parent.left === node && parent.operatorToken.kind === ts.SyntaxKind.EqualsToken && isEmptyObject(parent.right);
      const isPart = isFirst || ts.isParenthesizedExpression(parent) || (ts.isBinaryExpression(parent) && parent.operatorToken.kind === ts.SyntaxKind.BarBarToken);
      if (!isPart) break;
      node = parent as ts.Expression;
    }
    const call = node.parent;
    if (!ts.isCallExpression(call) || call.arguments.some(ts.isSpreadElement)) return undefined;
    const body = unwrap(call.expression);
    if (!isFunctionLiteral(body) || callInPlace(body) !== call || usesArguments(body) || usesThis(body)) return undefined;
    const parameter = body.parameters[call.arguments.indexOf(node)];
    return parameter && !parameter.dotDotDotToken && !parameter.initializer && ts.isIdentifier(parameter.name) ? parameter : undefined;
  };

  for (const reference of referencesTo(context, variable)) {
    if (reference.parent === variable || ts.isExportSpecifier(reference.parent)) continue;
    if (addProperty(reference)) continue;
    const parameter = bodyFor(reference);
    if (!parameter || !referencesTo(context, parameter).every((inner) => inner.parent === parameter || ts.isReturnStatement(inner.parent) || addProperty(inner) || addMember(inner))) return undefined;
    if (returnedBy(parameter.parent).length > 0 && variable.initializer !== undefined && unwrap(variable.initializer) !== callInPlace(parameter.parent)) return undefined;
  }
  // `util || (util = {})` has two uses of the variable.
  return new Map([...found].map(([name, values]) => [name, [...new Set(values)]]));
};

/** The function that such an object has under this name. */
const methodMadeBy = (context: Context, object: ts.Expression, name: string): Value | undefined => {
  const made = objectMadeBy(context, object, name);
  const method = made && propertyOf(made.context.checker, made.object, name);
  return method && evaluate(made.context, method);
};

const objectFrom = (context: Context, expression: ts.Expression, name: string, seen: readonly ts.Node[]): { object: ts.ObjectLiteralExpression; context: Context } | undefined => {
  const { checker } = context;
  const node = unwrap(expression);
  if (seen.includes(node) || seen.length > 10) return undefined;
  const from = (part: ts.Expression | undefined, own = context): ReturnType<typeof objectFrom> => part && objectFrom(own, part, name, [...seen, node]);

  if (ts.isObjectLiteralExpression(node)) return isMadeByFunction(checker, node) ? { object: node, context } : undefined;
  if (ts.isCallExpression(node)) {
    const file = ts.isIdentifier(node.expression) && node.expression.text === "require" ? requiredModule(context, node) : undefined;
    if (file) return from(onlyExport(file), context.contextOf(file));
    const callee = node.arguments.length === 0 && !isIndirect(node) ? directCallee(context, node) : undefined;
    if (!callee || !bodyOf(callee) || callee.parameters.length > 0 || isDeferred(callee) || ts.isConstructorDeclaration(callee) || usesArguments(callee)) return undefined;
    const [returned, ...others] = returnedBy(callee);
    return others.length === 0 ? from(returned, context.contextOf(callee.getSourceFile())) : undefined;
  }
  if (ts.isPropertyAccessExpression(node)) return from(onlyAssigned(context, node));
  if (!ts.isIdentifier(node)) return undefined;
  const required = requiredModule(context, node);
  if (required) return from(onlyExport(required), context.contextOf(required));
  const symbol = symbolOf(checker, node);
  const exported = symbol?.declarations?.length === 1 ? symbol.declarations[0]! : undefined;
  // `import types from "./types"`
  if (exported && ts.isExportAssignment(exported)) return from(exported.expression, context.contextOf(exported.getSourceFile()));
  // The same for a CommonJS module, of which TypeScript finds `module.exports = types`.
  if (exported && ts.isBinaryExpression(exported) && isModuleExports(unwrap(exported.left))) return from(onlyExport(exported.getSourceFile()), context.contextOf(exported.getSourceFile()));
  const declaration = symbol?.valueDeclaration;
  // `export default mod.exports`
  if (declaration && ts.isPropertyAccessExpression(declaration)) return from(declaration, context.contextOf(declaration.getSourceFile()));
  if (!declaration || !ts.isVariableDeclaration(declaration) || !declaration.initializer || !keepsInitialValue(checker, declaration)) return undefined;
  const own = context.contextOf(declaration.getSourceFile());
  // Changing what another module made is a side effect.
  return referencesTo(own, declaration).every((reference) => isKeptAsIs(reference, name)) ? from(declaration.initializer, own) : undefined;
};

/** Whether an object is written in a function, and that function and its own functions do not use `this`. */
const isMadeByFunction = (checker: ts.TypeChecker, object: ts.ObjectLiteralExpression): boolean => {
  const outer = ts.findAncestor(object, ts.isFunctionLike);
  if (!outer || ts.findAncestor(outer.parent, ts.isFunctionLike)) return false;
  const usesThis = (node: ts.Node): boolean => node.kind === ts.SyntaxKind.ThisKeyword || (ts.forEachChild(node, usesThis) ?? false);
  if (usesThis(outer)) return false;
  return object.properties.every((property) => {
    if (ts.isMethodDeclaration(property)) return !ts.isComputedPropertyName(property.name);
    const value = ts.isPropertyAssignment(property) && !ts.isComputedPropertyName(property.name) ? unwrap(property.initializer) : ts.isShorthandPropertyAssignment(property) ? property.name : undefined;
    if (!value) return false;
    if (isFunctionLiteral(value) || ts.isLiteralExpression(value)) return true;
    const declaration = ts.isIdentifier(value) ? (ts.isShorthandPropertyAssignment(property) ? checker.getShorthandAssignmentValueSymbol(property) : symbolOf(checker, value))?.valueDeclaration : undefined;
    return declaration !== undefined && (isWithin(declaration, outer) || (ts.isFunctionDeclaration(declaration) && declaration.getSourceFile() === object.getSourceFile() && !usesThis(declaration)));
  });
};

/** Whether a use of a variable leaves the property with this name of its object as it is, and gives the object to nothing but a caller. */
const isKeptAsIs = (reference: ts.Identifier, name: string): boolean => {
  const { parent } = reference;
  if (ts.isVariableDeclaration(parent)) return parent.name === reference;
  if (ts.isReturnStatement(parent) || ts.isExportAssignment(parent) || ts.isExportSpecifier(parent)) return true;
  if (ts.isPropertyAccessExpression(parent) && parent.expression === reference) return parent.name.text !== name || !isAssignedTo(parent);
  // `types.PropTypes = types`, and `module.exports = types`.
  const target = ts.isBinaryExpression(parent) && parent.operatorToken.kind === ts.SyntaxKind.EqualsToken && parent.right === reference ? unwrap(parent.left) : undefined;
  return target !== undefined && ts.isPropertyAccessExpression(target) && (isModuleExports(target) || (ts.isIdentifier(target.expression) && target.expression.text === reference.text));
};

const onlyExports = new WeakMap<ts.SourceFile, { value: ts.Expression | undefined }>();

/** The value of `module.exports`, if that is set once. */
const onlyExport = (file: ts.SourceFile): ts.Expression | undefined => {
  let found = onlyExports.get(file);
  if (!found) {
    const values: (ts.Expression | undefined)[] = [];
    const visit = (node: ts.Node): void => {
      for (const target of assignmentTargets(node).map(unwrap)) if (isExports(target)) values.push(ts.isBinaryExpression(node) && unwrap(node.left) === target ? node.right : undefined);
      ts.forEachChild(node, visit);
    };
    visit(file);
    found = { value: values.length === 1 ? values[0] : undefined };
    onlyExports.set(file, found);
  }
  return found.value;
};

/** The value of `mod.exports` in what bundlers write: `var mod = { exports: {} }; mod.exports = create();` */
const onlyAssigned = (context: Context, node: ts.PropertyAccessExpression): ts.Expression | undefined => {
  const variable = unwrap(node.expression);
  const declaration = ts.isIdentifier(variable) ? symbolOf(context.checker, variable)?.valueDeclaration : undefined;
  if (!declaration || !ts.isVariableDeclaration(declaration) || !declaration.initializer || !keepsInitialValue(context.checker, declaration)) return undefined;
  const initial = unwrap(declaration.initializer);
  const isEmpty = ts.isObjectLiteralExpression(initial) && initial.properties.every((property) => ts.isPropertyAssignment(property) && ts.isObjectLiteralExpression(unwrap(property.initializer)) && (unwrap(property.initializer) as ts.ObjectLiteralExpression).properties.length === 0);
  if (!isEmpty) return undefined;
  const values: (ts.Expression | undefined)[] = [];
  for (const reference of referencesTo(context, declaration)) {
    const { parent } = reference;
    if (parent === declaration) continue;
    if (!ts.isPropertyAccessExpression(parent) || parent.expression !== reference || parent.name.text !== node.name.text) return undefined;
    if (ts.isBinaryExpression(parent.parent) && parent.parent.left === parent && parent.parent.operatorToken.kind === ts.SyntaxKind.EqualsToken) values.push(parent.parent.right);
    else if (isAssignedTo(parent) || !(ts.isExportAssignment(parent.parent) || ts.isPropertyAccessExpression(parent.parent) || ts.isVariableDeclaration(parent.parent))) return undefined;
  }
  return values.length === 1 ? values[0] : undefined;
};

/** The object that an expression always refers to, if nothing in its file changes it. */
export const objectLiteralOf = (context: Context, expression: ts.Expression): ts.ObjectLiteralExpression | undefined => {
  const node = unwrap(expression);
  if (ts.isObjectLiteralExpression(node)) return node;
  const declaration = ts.isIdentifier(node) || ts.isPropertyAccessExpression(node) ? symbolOf(context.checker, node)?.valueDeclaration : undefined;
  // Not `api.box` with `import * as api`, which is a variable of that module.
  if (ts.isPropertyAccessExpression(node) && !(declaration && ts.isVariableDeclaration(declaration))) {
    const object = objectLiteralOf(context, node.expression);
    const property = object && propertyOf(context.checker, object, node.name.text);
    return property && objectLiteralOf(context, property);
  }
  if (!declaration || !ts.isVariableDeclaration(declaration) || isChanged(context, declaration)) return undefined;
  const value = initialValue(context.checker, declaration);
  // A variable cannot be needed for its own value, except in code that is being edited.
  return value && !isWithin(node, value) ? objectLiteralOf(context, value) : undefined;
};

/** The CommonJS module of which an expression holds the exports. */
const requiredModule = (context: Context, expression: ts.Expression): ts.SourceFile | undefined => {
  const { checker } = context;
  const node = unwrap(expression);
  if (!isJavaScript(node.getSourceFile())) return undefined;
  if (ts.isCallExpression(node)) {
    const [argument] = node.arguments;
    if (!argument) return undefined;
    if (ts.isIdentifier(node.expression) && node.expression.text === "require") {
      return ts.isStringLiteral(argument) ? checker.getSymbolAtLocation(argument)?.declarations?.find(ts.isSourceFile) : undefined;
    }
    // `__importStar(require("./date"))`
    const module = node.arguments.length === 1 ? requiredModule(context, argument) : undefined;
    const callee = module && isMarkedModule(module) ? directCallee(context, node) : undefined;
    return callee && returnsMarkedModule(callee) ? module : undefined;
  }
  if (!ts.isIdentifier(node)) return undefined;
  if (node.text === "exports" && !checker.getSymbolAtLocation(node)?.declarations?.some((declaration) => !ts.isSourceFile(declaration) && !ts.isBinaryExpression(declaration) && !ts.isPropertyAccessExpression(declaration))) return node.getSourceFile();
  const declaration = checker.getSymbolAtLocation(node)?.declarations?.find(ts.isVariableDeclaration);
  return declaration?.initializer && ts.isIdentifier(declaration.name) && keepsInitialValue(checker, declaration) ? requiredModule(context, declaration.initializer) : undefined;
};

/** Whether a CommonJS module was made from an ES module. */
const isMarkedModule = (file: ts.SourceFile): boolean =>
  file.statements.some((statement) => /^(Object\.defineProperty\(exports, ["']__esModule["'], \{ value: (true|!0) \}\)|exports\.__esModule = (true|!0));?$/.test(statement.getText()));

/** Whether a function gives back what it gets if that is such a module: `if (mod && mod.__esModule) return mod`. */
const returnsMarkedModule = (declaration: ts.SignatureDeclaration): boolean => {
  const [parameter] = declaration.parameters;
  const body = "body" in declaration ? (declaration.body as ts.Node | undefined) : undefined;
  const [first] = body && ts.isBlock(body) ? body.statements : [];
  if (!first || !parameter || !ts.isIdentifier(parameter.name)) return false;
  const { text } = parameter.name;
  const isGiven = (node: ts.Node | undefined): boolean => node?.getText() === text;
  const isMarked = (node: ts.Expression): boolean => {
    const condition = unwrap(node);
    if (ts.isBinaryExpression(condition)) return condition.operatorToken.kind === ts.SyntaxKind.AmpersandAmpersandToken && isMarked(condition.left) && isMarked(condition.right);
    return isGiven(condition) || condition.getText() === `${text}.__esModule`;
  };
  if (ts.isIfStatement(first)) {
    const result = ts.isBlock(first.thenStatement) ? first.thenStatement.statements[0] : first.thenStatement;
    return isMarked(first.expression) && result !== undefined && ts.isReturnStatement(result) && isGiven(result.expression);
  }
  const returned = ts.isReturnStatement(first) && first.expression ? unwrap(first.expression) : undefined;
  return returned !== undefined && ts.isConditionalExpression(returned) && isMarked(returned.condition) && isGiven(unwrap(returned.whenTrue));
};

/** What `require("./create")` gives if that module does `module.exports = function () { ... }`. */
const moduleValueOf = (context: Context, call: ts.CallExpression): Value | undefined => {
  const file = ts.isIdentifier(call.expression) && call.expression.text === "require" ? requiredModule(context, call) : undefined;
  const value = file && onlyValueIn(file);
  return value && evaluate(context.contextOf(file), value);
};

const moduleValues = new WeakMap<ts.SourceFile, readonly ts.Expression[]>();

/** Everything that a CommonJS module sets `module.exports` to. */
const valuesOfModule = (file: ts.SourceFile): readonly ts.Expression[] => {
  const known = moduleValues.get(file);
  if (known) return known;
  const values = new Set<ts.Expression>();
  const visit = (node: ts.Node): void => {
    for (const target of assignmentTargets(node).map(unwrap)) {
      if (!isModuleExports(target) && !(ts.isIdentifier(target) && target.text === "exports")) continue;
      let value = ts.isBinaryExpression(node) && node.operatorToken.kind === ts.SyntaxKind.EqualsToken ? unwrap(node.right) : target;
      // `exports = module.exports = run`
      while (ts.isBinaryExpression(value) && value.operatorToken.kind === ts.SyntaxKind.EqualsToken) value = unwrap(value.right);
      values.add(value);
    }
    ts.forEachChild(node, visit);
  };
  visit(file);
  const found = [...values];
  moduleValues.set(file, found);
  return found;
};

/** What a CommonJS module sets `module.exports` to, if it does that once. */
const onlyValueIn = (file: ts.SourceFile): ts.Expression | undefined => {
  const values = valuesOfModule(file);
  return values.length === 1 ? values[0] : undefined;
};

/**
 * What a function from another CommonJS module is, if TypeScript only tells about
 * one of its values: `run` after `var run = require("./run"); run = other;`, or
 * from a module that sets `module.exports` twice.
 */
const replacedImport = (context: Context, node: ts.Expression, env?: Environment): Value | undefined => {
  const { checker } = context;
  if (!isJavaScript(node.getSourceFile())) return undefined;
  const object = isPropertyOrElement(node) ? unwrap(node.expression) : node;
  if (!ts.isIdentifier(object) && !ts.isCallExpression(object)) return undefined;
  const symbol = ts.isIdentifier(object) ? checker.getSymbolAtLocation(object) : undefined;
  if (ts.isIdentifier(object) && !(symbol && symbol.flags & ts.SymbolFlags.Alias)) return undefined;
  const variable = symbol?.declarations?.find((declaration): declaration is ts.VariableDeclaration | ts.BindingElement => ts.isVariableDeclaration(declaration) || ts.isBindingElement(declaration));
  if (variable && isAssignedVariable(checker, variable)) return UNRESOLVED;
  const file = requiredModule(context, object) ?? (symbol ? symbolOf(checker, object as ts.Identifier)?.valueDeclaration?.getSourceFile() : undefined);
  const values = file && isJavaScript(file) ? valuesOfModule(file).filter((value) => mayBeFunction(context, value) || isPropertyOrElement(node)) : [];
  if (values.length < 2) return undefined;
  if (object === node) return merge(...values.map((value) => evaluate(context.contextOf(file!), value, env)));
  const name = accessedName(checker, node as ts.PropertyAccessExpression);
  return values.filter((value) => name === undefined || checker.getPropertyOfType(checker.getTypeAtLocation(value), name)).length > 1 ? UNRESOLVED : undefined;
};

const exportedValues = new WeakMap<ts.SourceFile, Map<string, ts.Expression[]>>();

/** What a CommonJS module sets each of its exports to. Before that, TypeScript sets all of them to `void 0`. */
export const exportedBy = (file: ts.SourceFile): Map<string, ts.Expression[]> => {
  const known = exportedValues.get(file);
  if (known) return known;
  const found = new Map<string, ts.Expression[]>();
  const visit = (node: ts.Node): void => {
    for (const target of assignmentTargets(node).map(unwrap)) {
      if (!ts.isPropertyAccessExpression(target) || target.expression.getText() !== "exports") continue;
      let value: ts.Expression | undefined = ts.isBinaryExpression(node) && node.operatorToken.kind === ts.SyntaxKind.EqualsToken ? node.right : undefined;
      while (value && ts.isBinaryExpression(value) && value.operatorToken.kind === ts.SyntaxKind.EqualsToken) value = value.right;
      if (value && ts.isVoidExpression(value)) continue;
      // Without a clear value, the target itself stands for something unknown.
      addTo(found, target.name.text, value ?? target);
    }
    ts.forEachChild(node, visit);
  };
  visit(file);
  exportedValues.set(file, found);
  return found;
};

/** The value of `exports.parse`, or of `dates.parse` with `const dates = require("./dates")`. */
const exportsOf = (context: Context, expression: ts.Expression, name: string): Value | undefined => {
  const file = requiredModule(context, expression);
  if (!file || sharesExports(file)) return undefined;
  const values = exportedBy(file).get(name);
  return values && merge(...values.map((value) => evaluate(context.contextOf(file), value)));
};

/**
 * What a CommonJS module exports under a name, if that is an object that only
 * holds what is written there. Changing it in another module is a side effect.
 */
const exportedObject = (context: Context, node: ts.PropertyAccessExpression | ts.ElementAccessExpression): { value: ts.Expression; context: Context } | undefined => {
  const name = accessedName(context.checker, node);
  const file = name === undefined ? undefined : requiredModule(context, node.expression);
  if (!file || sharesExports(file) || addsFunctions(context.contextOf(file), file)) return undefined;
  const [value, ...others] = exportedBy(file).get(name!) ?? [];
  if (!(usesOfExports(file).get(name!) ?? []).every((use) => isOnlyRead(context.contextOf(file), use))) return undefined;
  return value && others.length === 0 && ts.isObjectLiteralExpression(unwrap(value)) ? { value, context: context.contextOf(file) } : undefined;
};

const read = new WeakMap<ts.Expression, boolean>();

/** Whether using an object in this way cannot change it: `object.run`, or passing it to a function that does not. */
const isOnlyRead = (context: Context, use: ts.Expression): boolean => {
  const known = read.get(use);
  if (known !== undefined) return known;
  // If this depends on itself, assume the worst.
  read.set(use, false);
  let node = use;
  while (ts.isExpression(node.parent) && unwrap(node.parent) === use) node = node.parent;
  const { parent } = node;
  const isRead = ((): boolean => {
    if (isPropertyOrElement(parent) && parent.expression === node) {
      let access: ts.Expression = parent;
      while (ts.isExpression(access.parent) && unwrap(access.parent) === parent) access = access.parent;
      // `object.run()` gets the object as `this`.
      if (!ts.isCallExpression(access.parent) || access.parent.expression !== access) return !isAssignedTo(access);
      return calleeOf(context, access.parent).targets.every((target) => target.kind === "parameter" || (target.kind === "function" && bodyOf(target.declaration) !== undefined && !changes(context.contextOf(target.declaration.getSourceFile()), target.declaration, target.declaration)));
    }
    if (ts.isParameter(parent) || ts.isPropertyAssignment(parent)) return parent.name === node;
    if (ts.isBinaryExpression(parent)) return parent.right === node && parent.operatorToken.kind === ts.SyntaxKind.InKeyword;
    if (ts.isTypeOfExpression(parent)) return true;
    if (!ts.isCallExpression(parent) || isIndirect(parent) || parent.arguments.some(ts.isSpreadElement)) return false;
    const index = parent.arguments.indexOf(node);
    return calleeOf(context, parent).targets.every((target) => {
      if (target.kind !== "function" || !bodyOf(target.declaration)) return false;
      const own = context.contextOf(target.declaration.getSourceFile());
      const parameters = parametersFor(target.declaration, parent, index);
      return parameters.length > 0 && parameters.every((parameter) => !parameter.dotDotDotToken && ts.isIdentifier(parameter.name) && referencesTo(own, parameter).every((reference) => isOnlyRead(own, reference)));
    });
  })();
  read.set(use, isRead);
  return isRead;
};

const isAssignedTo = (node: ts.Expression): boolean => ts.findAncestor(node, (ancestor) => assignmentTargets(ancestor).some((target) => isWithin(node, target))) !== undefined;

const exportUses = new WeakMap<ts.SourceFile, Map<string, ts.Expression[]>>();

/** Where a CommonJS module uses its own exports, except for assigning to them. */
const usesOfExports = (file: ts.SourceFile): Map<string, ts.Expression[]> => {
  let found = exportUses.get(file);
  if (!found) {
    found = new Map();
    const visit = (node: ts.Node): void => {
      if (ts.isPropertyAccessExpression(node) && node.expression.getText() === "exports" && !(ts.isBinaryExpression(node.parent) && node.parent.left === node)) {
        addTo(found!, node.name.text, node);
      }
      ts.forEachChild(node, visit);
    };
    visit(file);
    exportUses.set(file, found);
  }
  return found;
};

/** Whether a CommonJS module may put functions in an object, other than the one with its exports. */
const addsFunctions = (context: Context, file: ts.SourceFile): boolean =>
  propertyWritesIn(context.checker, file).all.some(
    ({ object, value }) => (!value || isCallable(context.checker, value)) && object.getText() !== "exports" && !isOnlyNewObject(context, object),
  ) || mayCopyInto(context, file, (object) => isOnlyNewObject(context, object));

/**
 * Whether this is a parameter of a function in the same file that only ever gets
 * `{}` for it, like the functions that TypeScript adds to build the object for
 * `import * as dates`.
 */
const isOnlyNewObject = (context: Context, object: ts.Expression): boolean => {
  const { checker } = context;
  const declarationOf = (node: ts.Expression): ts.Declaration | undefined => (ts.isIdentifier(node) ? symbolOf(checker, node)?.valueDeclaration : undefined);
  const parameter = declarationOf(unwrap(object));
  if (!parameter || !ts.isParameter(parameter) || !isFunctionLiteral(parameter.parent)) return false;
  // `var __createBinding = (this && this.__createBinding) || (Object.create ? (function (o) { ... }) : (function (o) { ... }))`
  let value: ts.Node = parameter.parent;
  while (ts.isParenthesizedExpression(value.parent) || ts.isConditionalExpression(value.parent) || (ts.isBinaryExpression(value.parent) && value.parent.operatorToken.kind === ts.SyntaxKind.BarBarToken)) value = value.parent;
  const variable = value.parent;
  if (!ts.isVariableDeclaration(variable) || variable.initializer !== value || !keepsInitialValue(checker, variable)) return false;
  const index = parameter.parent.parameters.indexOf(parameter);
  return referencesTo(context, variable).every((reference) => {
    const { parent } = reference;
    if (parent === variable) return true;
    const passed = ts.isCallExpression(parent) && parent.expression === reference ? parent.arguments[index] : undefined;
    const given = passed && declarationOf(unwrap(passed));
    const first = given && ts.isVariableDeclaration(given) && keepsInitialValue(checker, given) ? given.initializer : undefined;
    return first !== undefined && ts.isObjectLiteralExpression(unwrap(first)) && !parent.getChildren().some(ts.isSpreadElement);
  });
};

/** For `box.run`, where `box` is always the same `new Box()`, what the class sets `run` to. */
const fieldOf = (context: Context, expression: ts.Expression, name: string): ts.Expression | undefined => {
  const { checker } = context;
  const node = unwrap(expression);
  const variable = ts.isIdentifier(node) ? symbolOf(checker, node)?.valueDeclaration : undefined;
  if (!variable || !ts.isVariableDeclaration(variable) || !keepsInitialValue(checker, variable)) return undefined;
  const created = variable.initializer && unwrap(variable.initializer);
  if (!created || !ts.isNewExpression(created)) return undefined;
  const declaration = classOf(checker, created.expression);
  // Inside a function, it could use what was passed to that.
  if (!declaration || declaration.getSourceFile().isDeclarationFile || ts.findAncestor(declaration, ts.isFunctionLike)) return undefined;
  const field = declaration.members.find((member) => member.name && ts.isIdentifier(member.name) && member.name.text === name);
  if (!field || !ts.isPropertyDeclaration(field) || !field.initializer || ts.getCombinedModifierFlags(field) & ts.ModifierFlags.Static) return undefined;
  // `new Box()` can give another object than one of this class.
  if (declaration.members.some((member) => ts.isConstructorDeclaration(member) && returnedBy(member).length > 0)) return undefined;
  const files = new Set([node.getSourceFile(), variable.getSourceFile(), declaration.getSourceFile()]);
  // Only its own file is searched for the code of a package.
  if (files.size > 1 && [...files].some((file) => installedAt(file.fileName) !== undefined)) return undefined;
  const isSet = [...files].some((file) => isRewritten(context, file, name) || mayCopyInto(context, file));
  return isSet ? undefined : field.initializer;
};

/** The class that a name stands for, also in `const Box = class { ... }`. */
export const classOf = (checker: ts.TypeChecker, expression: ts.Expression): ts.ClassLikeDeclaration | undefined => {
  const node = unwrap(expression);
  if (ts.isClassExpression(node)) return node;
  const declaration = ts.isIdentifier(node) ? symbolOf(checker, node)?.valueDeclaration : undefined;
  if (declaration && ts.isClassDeclaration(declaration) && isAssignedVariable(checker, declaration)) return undefined;
  if (!declaration || ts.isClassLike(declaration)) return declaration as ts.ClassLikeDeclaration | undefined;
  if (!ts.isVariableDeclaration(declaration) || !declaration.initializer || !keepsInitialValue(checker, declaration)) return undefined;
  const value = unwrap(declaration.initializer);
  return ts.isClassExpression(value) ? value : undefined;
};

const copies = new WeakMap<ts.SourceFile, boolean>();

/** Whether code sets properties of which the names are not in the code, as in `Object.assign(box, options)`. */
const mayCopyInto = ({ program }: Context, file: ts.SourceFile, isKnown?: (object: ts.Expression) => boolean): boolean => {
  const isCopy = (node: ts.Node): boolean => {
    if (ts.isCallExpression(node) && ts.isPropertyAccessExpression(node.expression)) {
      const [target, ...others] = node.arguments;
      const method = node.expression.name.text;
      const isNew = target !== undefined && (ts.isObjectLiteralExpression(unwrap(target)) || ts.isNewExpression(unwrap(target)) || isKnown?.(target) === true);
      if (method === "assign" && !isNew && others.some((source) => !ts.isObjectLiteralExpression(unwrap(source)))) return true;
      if (method === "defineProperties" && !isNew) return true;
      if (method === "defineProperty" && !isNew && !(others[0] && ts.isStringLiteralLike(others[0]))) return true;
    }
    return ts.forEachChild(node, isCopy) ?? false;
  };
  if (isKnown) return isCopy(file);
  const files = installedAt(file.fileName) !== undefined ? [file] : ownFiles(program);
  return files.some((other) => {
    if (!copies.has(other)) copies.set(other, isCopy(other));
    return copies.get(other);
  });
};

const propertyOf = (checker: ts.TypeChecker, object: ts.ObjectLiteralExpression, name: string): ts.Expression | undefined => {
  const nameOfProperty = ({ name }: ts.ObjectLiteralElementLike): string | undefined => name && (ts.isComputedPropertyName(name) ? constantName(checker, name.expression) : name.text);
  // A later property or spread replaces this one.
  const last = object.properties.findLast((property) => [undefined, name].includes(nameOfProperty(property)));
  if (!last || nameOfProperty(last) === undefined) return undefined;
  if (ts.isShorthandPropertyAssignment(last)) return last.name;
  return ts.isPropertyAssignment(last) ? last.initializer : undefined;
};

const inside = (context: Context, expression: ts.Expression, env?: Environment): Value => {
  const node = unwrap(expression);
  const isLiteral = ts.isObjectLiteralExpression(node) || ts.isArrayLiteralExpression(node);
  const targets = isLiteral ? functionsInside(context, node, env) : functionsBehind(context, node, env);
  return targets.length > 0 ? { targets, captured: [] } : UNRESOLVED;
};

/** Callbacks of these only choose from what was there. */
const CHOOSES = /\.(every|filter|find\w*|groupBy|some|sort|toSorted)$/;

/** For a standard function that returns what is in the object it is called on, or in its arguments: those. */
const passedOnBy = (context: Context, call: ts.CallExpression, declaration: ts.SignatureDeclaration): ts.Expression[] | undefined => {
  const builtin = builtinIn(context, call, declaration);
  if (!builtin || builtin.described || isIndirect(call)) return undefined;
  const { shares = [], returns } = builtin;
  const isPassed = shares.length > 0 || returns === "inside" || returns === "this" || typeof returns === "number";
  const callbacks = call.arguments.filter((argument) => isCallbackAt(builtin, call, argument));
  if (!isPassed || (callbacks.length > 0 && !CHOOSES.test(builtin.name))) return undefined;
  const method = unwrap(call.expression);
  return [...(isPropertyOrElement(method) ? [method.expression] : []), ...call.arguments.filter((argument) => !callbacks.includes(argument))];
};

/** Every function in an object or list, also deeper inside. */
export const functionsInside = (context: Context, expression: ts.Expression, env?: Environment): readonly Target[] => {
  const state = stateOf(context);
  const answers = answersFor(state.inside, state.insideFor, env);
  const known = answers.get(expression);
  if (known) return known;
  if (state.active.size === 0 && state.activeInside.size === 0) state.steps = 0;
  if (state.activeInside.has(expression) || state.steps++ > MAX_STEPS || isOutOfTime()) {
    state.cuts++;
    return UNRESOLVED.targets;
  }
  const { cuts } = state;
  state.activeInside.add(expression);
  try {
    const found = findFunctionsInside(context, expression, env);
    if (state.cuts === cuts) answers.set(expression, found);
    return found;
  } finally {
    state.activeInside.delete(expression);
  }
};

const findFunctionsInside = (context: Context, expression: ts.Expression, env?: Environment): readonly Target[] => {
  const { checker } = context;
  const node = unwrap(expression);
  const element = (value: ts.Expression): readonly Target[] => functionsOfPart(context, value, env);

  if (ts.isObjectLiteralExpression(node)) {
    return node.properties.flatMap((property) => {
      if (ts.isSpreadAssignment(property)) return functionsInside(context, property.expression, env);
      if (ts.isPropertyAssignment(property)) return element(property.initializer);
      if (ts.isShorthandPropertyAssignment(property)) return element(property.name);
      return ts.isAccessor(property) ? UNRESOLVED.targets : valueOf(property).targets;
    });
  }
  if (ts.isArrayLiteralExpression(node)) {
    return node.elements.flatMap((value) => (ts.isSpreadElement(value) ? functionsInside(context, value.expression, env) : element(value)));
  }
  if (ts.isSpreadElement(node)) return functionsInside(context, node.expression, env);
  const methods = givesMethods(checker, node) ? methodsOfPrototype(context, node) : undefined;
  if (methods) return methods.flatMap((method) => (ts.isFunctionLike(method) ? valueOf(method).targets : element(method)));
  const type = checker.getTypeAtLocation(node);
  // The type of `options` in `(options = {}) => ...` only tells about the default.
  if (!holdsFunctions(checker, type) && !(isGuessed(context, node) && !isPrimitive(checker, node))) return [];
  if (type.flags & ts.TypeFlags.Any && isPlainFunction(context, node, env)) return [];
  return functionsBehind(context, node, env);
};

/** What a part of an object or list can be, if that is a function, and what is inside of it. */
const functionsOfPart = (context: Context, value: ts.Expression, env?: Environment): readonly Target[] => {
  const { checker } = context;
  if (isCallable(checker, value)) return all(evaluate(context, value, env));
  if (isPrimitive(checker, value) && isHiddenCallback(context, value)) return UNRESOLVED.targets;
  const inside = functionsInside(context, value, env);
  if (isPrimitive(checker, value) || isData(context, value, env)) return inside;
  // It can be a function itself, of which nothing is inside: the type may not tell, as `any` and `{ length: number }`.
  const isUnknown = (checker.getTypeAtLocation(value).flags & (ts.TypeFlags.Any | ts.TypeFlags.Unknown | ts.TypeFlags.TypeParameter)) !== 0;
  return unique([...inside, ...all(evaluate(context, value, env)).filter(({ kind }) => isUnknown || kind === "function")]);
};

/** Stands for the name of a getter or setter in an object that describes a property. */
const DESCRIBED = "@descriptor";

export type AccessorKind = "get" | "set" | "get or set";

/**
 * The getters and setters in an object that describes properties: `f` in
 * `{ get: f }` and in `{ size: { get: f } }`. Its other functions do not run.
 */
export const accessorsInside = (context: Context, expression: ts.Expression, meant: AccessorKind = "get or set", seen: readonly ts.Node[] = []): readonly Target[] => {
  const node = unwrap(expression);
  if (isPrimitive(context.checker, node)) return [];
  const inside = (value: ts.Expression): readonly Target[] => accessorsInside(context, value, meant, seen);
  if (ts.isObjectLiteralExpression(node)) {
    return node.properties.flatMap((property): readonly Target[] => {
      if (ts.isSpreadAssignment(property)) return inside(property.expression);
      const name = hiddenNameOf(context.checker, property.name);
      const isAccessor = name === undefined || name === "get" || name === "set";
      if (isAccessor && name !== undefined && !meant.includes(name)) return [];
      if (ts.isAccessor(property)) return isAccessor ? UNRESOLVED.targets : [];
      if (ts.isMethodDeclaration(property)) return isAccessor ? valueOf(property).targets : [];
      const value = ts.isPropertyAssignment(property) ? property.initializer : property.name;
      if (isAccessor) return all(evaluate(context, value));
      return DATA_IN_DESCRIPTOR.test(name) && !ts.isObjectLiteralExpression(unwrap(value)) ? [] : inside(value);
    });
  }
  if (ts.isArrayLiteralExpression(node)) return node.elements.flatMap((element) => inside(ts.isSpreadElement(element) ? element.expression : element));
  const branches = branchesOf(context, node);
  if (branches) return branches.flatMap(inside);
  const values = ts.isIdentifier(node) ? descriptorsIn(context, node) : undefined;
  if (values === "unknown") return UNRESOLVED.targets;
  if (values && seen.length < 5) {
    return values.flatMap(({ name, value }) =>
      name === undefined
        ? accessorsInside(context, value, meant, [...seen, node])
        : /^[gs]et$/.test(name)
          ? meant.includes(name) ? all(evaluate(context, value)) : []
          : DATA_IN_DESCRIPTOR.test(name) && !ts.isObjectLiteralExpression(unwrap(value)) ? [] : accessorsInside(context, value, meant, [...seen, node]),
    );
  }
  const literal = objectLiteralOf(context, node);
  if (literal) return inside(literal);
  const made = ts.isCallExpression(node) && seen.length < 5 ? accessorsMadeBy(context, node, meant, seen) : undefined;
  if (made) return made;
  if (isPrimitive(context.checker, node) || copiesDescriptor(context, node)) return [];
  const methods = methodsInside(context, node, new Set(["get", "set"])).map(({ target }) => target);
  const found = functionsInside(context, node).map((target): Target => (target.kind === "parameter" && target.isInside ? { ...target, name: DESCRIBED } : target));
  return [...methods, ...found];
};

/**
 * What a variable stands for, and what it gets later, by name:
 * `var item = items[i]; item.writable = true;`. Undefined if it is not such a
 * variable, and `"unknown"` if other code could give it a getter or setter.
 */
const descriptorsIn = (context: Context, variable: ts.Identifier): readonly { name?: string; value: ts.Expression }[] | "unknown" | undefined => {
  const declaration = symbolOf(context.checker, variable)?.valueDeclaration;
  if (!declaration || !ts.isVariableDeclaration(declaration) || !declaration.initializer) return undefined;
  const values = valuesOf(context, variable, declaration);
  if (!values) return "unknown";
  const found: { name?: string; value: ts.Expression }[] = values.map((value) => ({ value }));
  for (const reference of referencesTo(context, declaration)) {
    if (reference.parent === declaration || reference === variable) continue;
    const written = writtenBy(context, reference);
    if (written === "nothing") continue;
    if (written === "unknown") return "unknown";
    for (const { name, value, isNewFunction } of written) {
      if (name !== undefined && DATA_IN_DESCRIPTOR.test(name) && !(value && ts.isObjectLiteralExpression(unwrap(value)))) continue;
      if (name === undefined || !value || isNewFunction) return "unknown";
      found.push({ name, value });
    }
  }
  return found;
};

/** The same for `describe(f)`, if `describe` is `(get) => ({ get })`. */
const accessorsMadeBy = (context: Context, call: ts.CallExpression, meant: AccessorKind, seen: readonly ts.Node[]): readonly Target[] | undefined => {
  const declaration = directCallee(context, call);
  if (!declaration || !bodyOf(declaration) || isDeferred(declaration) || seen.includes(declaration)) return undefined;
  const calledContext = context.contextOf(declaration.getSourceFile());
  const made = returnedBy(declaration).flatMap((value) => accessorsInside(calledContext, value, meant, [...seen, declaration]));
  if (!made.some(({ kind }) => kind === "parameter")) return made;
  const passed = call.arguments.flatMap((argument) => [...(mayBePassedFunction(context, argument) ? functionsOf(context, argument) : []), ...functionsInside(context, argument)]);
  return [...made.filter(({ kind }) => kind !== "parameter"), ...passed];
};

const DATA_IN_DESCRIPTOR = /^(value|writable|enumerable|configurable|key)$/;

/** `Object.getOwnPropertyDescriptor(object, key)`: the getters in it are those of an object that was looked at where it was created. */
const copiesDescriptor = (context: Context, node: ts.Expression): boolean => {
  const [target, ...others] = ts.isCallExpression(node) ? calleeOf(context, node).targets : [];
  return target?.kind === "function" && others.length === 0 && !bodyOf(target.declaration) && /^(ObjectConstructor|Reflect)\.getOwnPropertyDescriptors?$/.test(nameOf(context.checker, target.declaration));
};

/**
 * Which methods of texts, numbers and lists give such a value again: either
 * `"always"`, or only if that is what they get. What they do is in the catalog.
 */
const DATA_METHODS: ReadonlyMap<string, "always" | "if passed data" | "if callbacks give data"> = new Map([
  ...["at", "charAt", "charCodeAt", "codePointAt", "endsWith", "every", "filter", "find", "findIndex", "findLast", "findLastIndex", "includes", "indexOf", "join", "lastIndexOf", "localeCompare", "match", "normalize", "pop", "repeat", "replace", "replaceAll", "reverse", "search", "shift", "slice", "some", "sort", "split", "startsWith", "substr", "substring", "toExponential", "toFixed", "toLowerCase", "toPrecision", "toReversed", "toSorted", "toString", "toUpperCase", "trim", "trimEnd", "trimLeft", "trimRight", "trimStart"].map((name) => [name, "always"] as const),
  ...["concat", "fill", "padEnd", "padStart", "push", "splice", "toSpliced", "unshift", "with"].map((name) => [name, "if passed data"] as const),
  ...["flatMap", "map", "reduce", "reduceRight"].map((name) => [name, "if callbacks give data"] as const),
]);

/** Of these, the ones that give a new list, or the list itself. */
export const GIVES_NEW = /^(concat|filter|flatMap|map|match|slice|split|toReversed|toSorted|toSpliced|with)$/;
export const GIVES_ITSELF = /^(fill|reverse|sort)$/;
/** The ones that change the list. */
export const CHANGES_LIST = /^(fill|pop|push|reverse|shift|sort|splice|unshift)$/;

/** The list that such a method changes. */
export const listChangedBy = (call: Call): ts.Expression | undefined => {
  const method = ts.isCallExpression(call) ? unwrap(call.expression) : undefined;
  return method && ts.isPropertyAccessExpression(method) && CHANGES_LIST.test(method.name.text) ? method.expression : undefined;
};

const isDataMethod = (name: string): boolean => DATA_METHODS.has(name) || name === "forEach";

/** Whether a method that is called on a text, number or list of those gives such a value too. */
const givesData = (context: Context, call: ts.CallExpression, env: Environment | undefined, needs: Set<ts.ParameterDeclaration>): boolean => {
  const method = unwrap(call.expression);
  const kind = ts.isPropertyAccessExpression(method) ? DATA_METHODS.get(method.name.text) : undefined;
  if (kind === undefined) return false;
  if (kind === "always") return true;
  const isPassedData = (argument: ts.Expression): boolean => isData(context, argument, env, needs);
  if (kind === "if passed data") return call.arguments.every(isPassedData);
  const [first, ...others] = call.arguments;
  const callback = first && unwrap(first);
  return callback !== undefined && isFunctionLiteral(callback) && !isDeferred(callback) && returnedBy(callback).every(isPassedData) && others.every(isPassedData);
};

/**
 * Whether a value is a text, a number or the like, or a list of only those. Then
 * all of its methods are built in. If that is up to what is passed for some
 * parameters, those are added to `needs`.
 */
const isData = (context: Context, expression: ts.Expression, env?: Environment, needs?: Set<ts.ParameterDeclaration>, seen: readonly ts.Node[] = []): boolean => {
  const { checker } = context;
  const node = ts.isSpreadElement(expression) ? unwrap(expression.expression) : unwrap(expression);
  if (seen.includes(node) || seen.length > 20) return false;
  const inside = (part: ts.Expression): boolean => isData(context, part, env, needs, [...seen, node]);
  if (givesMethods(checker, node) && methodsOfPrototype(context, node)?.length) return false;
  const type = checker.getTypeAtLocation(node);
  if ((!(type.flags & ts.TypeFlags.Any) && isDataType(checker, type)) || (startsEmpty(checker, node) && !isGuessed(context, node))) {
    const held = heldInstead(context, node);
    return held !== "unknown" && held.every((value) => isGuessed(context, value) || inside(value));
  }
  if (ts.isArrayLiteralExpression(node)) return node.elements.every(inside);
  if (!(type.flags & ts.TypeFlags.Any)) return false;
  const branches = branchesOf(context, node);
  if (branches) return branches.every(inside);
  // `+` gives a text or a number, whatever it gets.
  if (ts.isBinaryExpression(node)) return node.operatorToken.kind === ts.SyntaxKind.PlusToken;
  if (ts.isCallExpression(node)) {
    const { targets, captured } = evaluate(context, node, env);
    if (targets.length === 0 || captured.length > 0) return false;
    return targets.every((target) => {
      if (target.kind === "data") return true;
      if (!needs || target.kind !== "parameter" || !target.isFromResult) return false;
      needs.add(target.declaration);
      return true;
    });
  }
  const set = ts.isPropertyAccessExpression(node) ? setOnThisBefore(context, node) : undefined;
  if (set) return inside(set);
  if (isPropertyOrElement(node)) return (ts.isElementAccessExpression(node) ? isPrimitive(checker, node.argumentExpression) && !ts.isStringLiteralLike(node.argumentExpression) : node.name.text === "length") && inside(node.expression);
  const declaration = ts.isIdentifier(node) ? symbolOf(checker, node)?.valueDeclaration : undefined;
  if (!declaration || !("name" in declaration) || !ts.isIdentifier(declaration.name as ts.Node)) return false;
  if (ts.isParameter(declaration)) {
    if (declaration.dotDotDotToken || declaration.initializer || isChanged(context, declaration)) return false;
    if (isReplaceCallback(context, declaration.parent)) return true;
    const argument = env?.get(declaration)?.argument;
    if (argument) return isData(argument.context, argument.expression, argument.env, needs, [...seen, node]);
    if (env?.has(declaration)) return false;
    const list = listOfCallback(context, declaration) ?? untypedSourceOf(context, declaration);
    if (list) return inside(list);
    // Of a callback, it is not known what it gets.
    if (!needs || isFunctionLiteral(declaration.parent) && isRunInPlace(declaration.parent)) return false;
    needs.add(declaration);
    return true;
  }
  if (!ts.isVariableDeclaration(declaration) || isLoopVariable(declaration) || !keepsInitialValue(checker, declaration) || getsFunctions(context, declaration)) return false;
  return declaration.initializer !== undefined && inside(declaration.initializer);
};

/** The value in `this.name = name; this.isLong = this.name.startsWith("long");`, if nothing runs in between. */
const setOnThisBefore = (context: Context, node: ts.PropertyAccessExpression): ts.Expression | undefined => {
  if (node.expression.kind !== ts.SyntaxKind.ThisKeyword || !ts.isIdentifier(node.name)) return undefined;
  const statement = ts.findAncestor(node, ts.isStatement);
  const block = statement?.parent;
  if (!block || !ts.isBlock(block) || !ts.isFunctionLike(block.parent) || ts.isArrowFunction(block.parent) || ts.findAncestor(node, ts.isFunctionLike) !== block.parent) return undefined;
  const isPlainTarget = (target: ts.Expression): target is ts.PropertyAccessExpression =>
    ts.isPropertyAccessExpression(target) && target.expression.kind === ts.SyntaxKind.ThisKeyword && ts.isIdentifier(target.name) && isPlainProperty(context, target.name.text);
  const isAssignment = (part: ts.Node): part is ts.AssignmentExpression<ts.EqualsToken> => ts.isBinaryExpression(part) && part.operatorToken.kind === ts.SyntaxKind.EqualsToken;
  /** Whether nothing of this statement runs before that point. The target of an assignment is only written after. */
  const isFirst = (part: ts.Node): boolean => {
    if (part === node) return true;
    if (part.end > node.pos) {
      const before = ts.isBinaryExpression(part) && isAssignment(part) ? [part.right] : children(part).filter(({ pos }) => pos < node.end);
      return (!isAssignment(part) || isPlainTarget(unwrap(part.left)) || ts.isIdentifier(unwrap(part.left))) && before.every(isFirst);
    }
    return ts.isToken(part) || ts.isIdentifier(part) || ts.isLiteralExpression(part);
  };
  if (!isFirst(statement)) return undefined;
  for (const before of block.statements.slice(0, block.statements.indexOf(statement)).reverse()) {
    const last = ts.isExpressionStatement(before) ? commaParts(before.expression) : [];
    if (last.length === 0) return undefined;
    for (const part of last.reverse()) {
      if (!isAssignment(part) || !isPlainTarget(unwrap(part.left))) return undefined;
      const value = unwrap(part.right);
      if ((unwrap(part.left) as ts.PropertyAccessExpression).name.text === node.name.text) return value;
      if (!(ts.isIdentifier(value) || ts.isLiteralExpression(value) || ts.isToken(value) || isFunctionLiteral(value))) return undefined;
    }
  }
  return undefined;
};

const children = (node: ts.Node): ts.Node[] => {
  const found: ts.Node[] = [];
  ts.forEachChild(node, (child) => void found.push(child));
  return found;
};

/** The parts of `a, b, c`. */
const commaParts = (expression: ts.Expression): ts.Expression[] => {
  const node = unwrap(expression);
  return ts.isBinaryExpression(node) && node.operatorToken.kind === ts.SyntaxKind.CommaToken ? [...commaParts(node.left), ...commaParts(node.right)] : [node];
};

/** `(match, group) => ...` in `text.replace(pattern, (match, group) => ...)` only gets texts, and the place where they are. */
const isReplaceCallback = ({ program, checker }: Context, callback: ts.SignatureDeclaration): boolean => {
  if (!isFunctionLiteral(callback)) return false;
  let argument: ts.Node = callback;
  while (ts.isParenthesizedExpression(argument.parent)) argument = argument.parent;
  const call = argument.parent;
  if (!ts.isCallExpression(call) || call.arguments[1] !== argument) return false;
  return declarationsCalled(checker, call).every((declared) => declared !== undefined && isStandardLibrary(program, declared) && /^String\.replace(All)?$/.test(nameOf(checker, declared)));
};

/** `around` are the lists that it is in, since a type can contain itself: `type Data = string | Data[]`. */
const isDataType = (checker: ts.TypeChecker, type: ts.Type, around: readonly ts.Type[] = []): boolean => {
  if (type.isUnion()) return type.types.every((part) => isDataType(checker, part, around));
  if (type.flags & (ts.TypeFlags.StringLike | ts.TypeFlags.NumberLike | ts.TypeFlags.BigIntLike | ts.TypeFlags.BooleanLike | ts.TypeFlags.Undefined | ts.TypeFlags.Null)) return true;
  if (around.includes(type)) return true;
  // Some types never end, as in `type Lists<T> = T | Lists<T[]>[]`.
  if (!(checker.isArrayType(type) || checker.isTupleType(type)) || around.length > 8) return false;
  return checker.getTypeArguments(type as ts.TypeReference).every((part) => isDataType(checker, part, [...around, type]));
};

/** A method of an object that is passed, and that object, unless it is only inside of what is passed. */
interface PassedMethod {
  target: Target;
  object?: ts.Expression;
}

/** The names of the methods that are called of something. It is `"any"` if that is not clear. */
export type Names = ReadonlySet<string> | "any";

/** Stands for a name that is called on something inside of the argument, and not only on the argument itself. */
const inPart = (name: string): string => (name === DESCRIBED || name.endsWith(IN_PART) ? name : `${name}${IN_PART}`);
const IN_PART = " of a part";

/**
 * What a function or class can have under this name, without TypeScript seeing it
 * at that function: `Object.assign(parse, { strict })`, or `f.strict = strict`
 * where `f` is a parameter. What is inside `parse.modes = { strict }` counts too.
 */
const functionsAddedTo = (context: Context, owner: ts.Declaration, name: string, isAbsent: boolean): readonly Target[] => {
  const { checker } = context;
  const { byName, members, copies, unnamed } = unclearWritesIn(context);
  const mayBeOwner = (expression: ts.Expression | undefined, depth = 0): boolean => {
    if (!expression || depth > 3) return true;
    const node = unwrap(expression);
    if (ts.isArrayLiteralExpression(node) || ts.isNewExpression(node) || isExports(node)) return false;
    if (isFunctionLiteral(node) || ts.isClassExpression(node) || ts.isObjectLiteralExpression(node)) return (node as ts.Node) === owner;
    if (ts.isPropertyAccessExpression(node) && node.name.text === "prototype") return false;
    // `keep({})`, with a function that returns what it gets
    const given = ts.isCallExpression(node) ? resultsGivenBy(context, node) : undefined;
    if (given) return given.some((result) => mayBeOwner(result, depth + 1));
    const declaration = ts.isIdentifier(node) ? symbolOf(checker, node)?.valueDeclaration : undefined;
    if (!declaration || declaration === owner) return true;
    if (ts.isFunctionDeclaration(declaration) || ts.isClassDeclaration(declaration)) return isAssignedVariable(checker, declaration);
    if (ts.isVariableDeclaration(declaration)) return !declaration.initializer || !keepsInitialValue(checker, declaration) || mayBeOwner(declaration.initializer, depth + 1);
    if (!ts.isParameter(declaration) || !ts.isIdentifier(declaration.name) || declaration.dotDotDotToken || isAssignedVariable(checker, declaration) || usesArguments(declaration.parent)) return true;
    const passed = argumentsAnywhere(context, declaration);
    return !passed || passed.some((argument) => mayBeOwner(argument, depth + 1));
  };
  const isSeen = ({ target }: ReplacingWrite): boolean => {
    const object = target && unwrap(target.expression);
    const declaration = object && ts.isIdentifier(object) ? symbolOf(checker, object)?.valueDeclaration : undefined;
    return declaration !== undefined && (declaration === owner || (ts.isVariableDeclaration(declaration) && declaration.initializer !== undefined && (unwrap(declaration.initializer) as ts.Node) === owner));
  };
  const written = (byName.get(name) ?? []).filter((write) => (isAbsent || !isSeen(write)) && (!write.value || mayBeFunction(context, write.value)) && mayBeOwner(write.target?.expression));
  const added: Target[] = written.flatMap(({ value }) => (value ? all(evaluate(context, value)) : UNRESOLVED.targets));
  // `(parse as Modes).modes = { strict: () => ... }`
  for (const member of isAbsent ? (members.get(name) ?? []) : []) {
    const { parent } = member;
    const write = ts.isObjectLiteralExpression(parent) && ts.isBinaryExpression(parent.parent) && parent.parent.right === parent ? unwrap(parent.parent.left) : undefined;
    if (write && isPropertyOrElement(write) && mayBeOwner(write.expression)) added.push(...functionsInside(context, parent as ts.ObjectLiteralExpression));
  }
  if (name in Function.prototype) return added;
  const mayHave = (source: ts.Expression): boolean => checker.getPropertyOfType(checker.getTypeAtLocation(source), name) !== undefined;
  const isCopied = members.has(name) && copies.some(({ target, sources, names }) => (sources ? sources.some(mayHave) : !names || names.includes(name)) && mayBeOwner(target));
  const isUnnamed = unnamed.some(({ target, value }) => (!value || isCallable(checker, value)) && mayBeOwner(target?.expression));
  return isCopied || isUnnamed ? [...added, ...UNRESOLVED.targets] : added;
};

/** What else a method of a class can be, because something is assigned to it: `box.run = run`. */
const replacementsOf = (context: Context, definition: ts.MethodDeclaration, method: ts.Symbol): readonly Target[] => {
  const { checker } = context;
  const { name } = method;
  const isTyped = !isJavaScript(definition.getSourceFile());
  const mayBeIt = (object: ts.Expression): boolean => (isTyped ? mayBeObjectWith(context, object, method) : mayBeObjectInJavaScript(context, object, method));
  return (unclearWritesIn(context).byName.get(name) ?? []).flatMap(({ target, value }) => {
    if (value && (unwrap(value) === (definition as ts.Node) || !mayBeFunction(context, value) || isBoundToItself(value, name))) return [];
    if (target && !mayBeIt(target.expression)) return [];
    return value ? all(evaluate(context, value)) : UNRESOLVED.targets;
  });
};

/** Of these, all methods are known: they do nothing else than change the object itself. */
const DATA_TYPES = /^(Array|Boolean|Date|Map|Number|Promise|ReadonlyArray|ReadonlyMap|ReadonlySet|RegExp|Set|String|WeakMap|WeakSet|(Big)?(Ui|I)nt\d+(Clamped)?Array|Float\d+Array|ArrayBuffer|DataView)$/;

/**
 * The methods with these names that an object has through its class or type, also
 * deeper inside. Functions in object literals and properties are in `functionsInside`.
 * A function without types that gets the object can call any of them.
 */
export const methodsInside = (context: Context, expression: ts.Expression, meant: Names): PassedMethod[] => {
  const { checker, program } = context;
  const names = meant !== "any" && meant.has(DESCRIBED) ? new Set([...meant, "get", "set"]) : meant;
  const found: PassedMethod[] = [];
  const add = (method: ts.Symbol, object: ts.Expression | undefined): void => {
    const of = object && { object };
    for (const declaration of method.declarations ?? []) {
      if (ts.isMethodDeclaration(declaration) && ts.isObjectLiteralExpression(declaration.parent)) continue;
      if (ts.isMethodDeclaration(declaration) && declaration.body) {
        for (const each of [declaration, ...overridesOf(context, declaration)]) found.push({ target: { kind: "function", declaration: each, isCreated: false }, ...of });
        found.push(...replacementsOf(context, declaration, method).map((target): PassedMethod => ({ target })));
        continue;
      }
      const isSignature = ts.isMethodSignature(declaration) || ts.isMethodDeclaration(declaration) || ts.isFunctionDeclaration(declaration);
      const builtin = isSignature ? builtinOf(context, declaration) : undefined;
      if (builtin?.effects.length === 0 && !builtin.mutates?.length) continue;
      // `body.apply(this, args)` calls `body`, which is counted as that.
      if (builtin && /Function\.(apply|call)$/.test(builtin.name)) continue;
      // What is written in a property is in `functionsInside`, unless it was added to a function: `parse.strict = () => ...`.
      if (!isSignature && !ts.isExpression(declaration)) continue;
      const functions = isSignature ? [] : functionsOfSymbol(checker, method);
      if (builtin) found.push({ target: { kind: "function", declaration: declaration as ts.SignatureDeclaration, isCreated: false }, ...of });
      else if (functions.length > 0) found.push(...functions.map((each): PassedMethod => ({ target: { kind: "function", declaration: each, isCreated: false }, ...of })));
      else found.push({ target: { kind: "unresolved" } });
    }
  };
  const isMeantIn = (name: string, isPart: boolean): boolean => meant === "any" || !isPart || meant.has(DESCRIBED) || meant.has(inPart(name));
  const visitType = (type: ts.Type, object: ts.Expression | undefined, seen: readonly ts.Type[], isPart: boolean): void => {
    if (type.isUnionOrIntersection()) return type.types.forEach((part) => visitType(part, object, seen, isPart));
    if (!(type.flags & ts.TypeFlags.Object) || seen.includes(type) || seen.length > 5) return;
    const { symbol } = type;
    // `Record<string, Guard>` is written in the standard library too, but has only what is passed to it.
    const isStandard = symbol?.name !== ts.InternalSymbolName.Type && symbol?.declarations?.some((declaration) => declaration.getSourceFile().isDeclarationFile && isStandardLibrary(program, declaration)) === true;
    const isMethod = (property: ts.Symbol): boolean => (property.flags & ts.SymbolFlags.Method) !== 0;
    if (names !== "any") {
      for (const name of names) {
        // Not the name of a property.
        if (name === DESCRIBED || name.endsWith(IN_PART)) continue;
        const symbols = name.startsWith("[") ? checker.getPropertiesOfType(type).filter(({ declarations }) => declarations?.some((declaration) => ts.getNameOfDeclaration(declaration)?.getText() === name)) : [];
        for (const method of [type.getProperty(name), ...symbols]) if (method) add(method, object);
        const owner = type.symbol?.valueDeclaration;
        // A function is no description of a property, unless it visibly has a `get`.
        const isAbsent = type.getProperty(name) === undefined;
        const isMeant = owner && (isFunctionType(checker, type) || (ts.isClassLike(owner) && type.getConstructSignatures().length > 0) || (isAbsent && ts.isObjectLiteralExpression(owner)));
        if (isMeant && meant !== "any" && (meant.has(name) || (meant.has(DESCRIBED) && ts.isObjectLiteralExpression(owner))) && isMeantIn(name, isPart) && !owner.getSourceFile().isDeclarationFile) found.push(...functionsAddedTo(context, owner, name, isAbsent).map((target): PassedMethod => ({ target })));
      }
    } else if (!isStandard) for (const property of checker.getPropertiesOfType(type).filter(isMethod)) add(property, object);
    else if (!DATA_TYPES.test(symbol!.name)) found.push({ target: { kind: "unresolved" } });
    const next = [...seen, type];
    for (const part of contentsOfType(checker, type)) visitType(part, undefined, next, true);
    if (isFunctionType(checker, type) && symbol && !symbol.valueDeclaration?.getSourceFile().isDeclarationFile) {
      for (const property of checker.getPropertiesOfType(type)) {
        // `parse.modes = { strict: () => ... }`
        const values = property.declarations?.flatMap(({ parent }) => (ts.isBinaryExpression(parent) && isPropertyOrElement(unwrap(parent.left)) ? [unwrap(parent.right)] : ts.isPropertyAccessExpression(parent) && ts.isBinaryExpression(parent.parent) && parent.parent.left === parent ? [unwrap(parent.parent.right)] : [])) ?? [];
        for (const value of values) if (!isFunctionLiteral(value) && !isCallable(checker, value) && !isPrimitive(checker, value) && property.name !== "prototype") found.push(...functionsInside(context, value).map((target): PassedMethod => ({ target })));
      }
    }
    if (isStandard || isFunctionType(checker, type)) return;
    for (const property of checker.getPropertiesOfType(type)) if (!isMethod(property)) visitType(checker.getTypeOfSymbol(property), undefined, next, true);
    for (const info of checker.getIndexInfosOfType(type)) visitType(info.type, undefined, next, true);
  };
  const visit = (expression: ts.Expression, isPart: boolean): void => {
    const node = unwrap(expression);
    if (ts.isArrayLiteralExpression(node)) node.elements.forEach((element) => visit(ts.isSpreadElement(element) ? element.expression : element, true));
    else if (ts.isObjectLiteralExpression(node)) {
      for (const property of node.properties) {
        if (ts.isPropertyAssignment(property)) visit(property.initializer, true);
        else if (ts.isShorthandPropertyAssignment(property)) visit(property.name, true);
        else if (ts.isSpreadAssignment(property)) visit(property.expression, isPart);
      }
    } else visitType(checker.getTypeAtLocation(node), node, [], isPart);
  };
  visit(ts.isSpreadElement(expression) ? expression.expression : expression, ts.isSpreadElement(expression));
  return found;
};

/** Whether an argument is a text or list of those, or was passed in itself, so that whoever did that has to make sure of it. */
const mayHoldOnlyData = (context: Context, argument: ts.Expression, methods: readonly PassedMethod[], env?: Environment): boolean =>
  // `bind` of a function gives that function again.
  (!mayBeFunction(context, argument) || isData(context, argument, env) || evaluate(context, argument, env).targets.every(({ kind }) => kind === "parameter" || kind === "data")) &&
  functionsInside(context, argument, env).every(({ kind }) => kind === "parameter" || kind === "data") &&
  methods.every(({ target }) => target.kind === "function" && !bodyOf(target.declaration));

/** Whether this is a `Map` or something like that, of which it is not known what is in it. */
const isUnreadCollection = (checker: ts.TypeChecker, argument: ts.Expression): boolean => {
  const type = checker.getTypeAtLocation(argument);
  return ["Map", "Set", "WeakMap", "WeakSet"].includes(type.symbol?.name) && !contentsOfType(checker, type).every((part) => isDataType(checker, part));
};

/** Whether an expression without a type is a function, and not an object that has functions. */
const isPlainFunction = (context: Context, node: ts.Expression, env?: Environment): boolean => {
  if (!ts.isIdentifier(node) && !isPropertyOrElement(node) && !ts.isCallExpression(node)) return false;
  const { targets } = evaluate(context, node, env);
  return targets.length > 0 && targets.every((target) => target.kind === "function" && bodyOf(target.declaration) !== undefined && !hasFunctions(context.contextOf(target.declaration.getSourceFile()), target.declaration));
};

/** Whether it is clear that a value is not a function, also for a variable without a type. */
const isNoFunction = (context: Context, node: ts.Expression): boolean => {
  if (!mayBeFunction(context, node)) return true;
  const variable = ts.isIdentifier(node) ? symbolOf(context.checker, node)?.valueDeclaration : undefined;
  const values = variable && ts.isVariableDeclaration(variable) ? valuesOf(context, node as ts.Identifier, variable) : undefined;
  return values !== undefined && values.every((value) => !mayBeFunction(context, value));
};

const extended = new WeakMap<ts.SignatureDeclaration, boolean>();

/** Whether a function has properties that can be functions, as in `parse.strict = () => ...`. */
const hasFunctions = (context: Context, declaration: ts.SignatureDeclaration): boolean => {
  let isExtended = extended.get(declaration);
  if (isExtended === undefined) {
    extended.set(declaration, true);
    const file = declaration.getSourceFile();
    isExtended = propertyWritesIn(context.checker, file).all.some(({ object, value }) => {
      if (value && !mayBeFunction(context, value)) return false;
      const node = unwrap(object);
      if (isNoFunction(context, node)) return false;
      if (!ts.isIdentifier(node) && !ts.isPropertyAccessExpression(node)) return true;
      return !isExports(node) && !isOnlyNewObject(context, node) && functionsOf(context, node).some((target) => target.kind !== "function" || target.declaration === declaration);
    });
    extended.set(declaration, isExtended);
  }
  return isExtended;
};

/** The functions inside what is passed for a parameter, without those of its default. */
const insideOfParameter = (context: Context, node: ts.Identifier, declaration: ts.ParameterDeclaration, env?: Environment): readonly Target[] => {
  const bound = env?.get(declaration);
  // The function may add others to it itself.
  if (bound) return addsFunctionsTo(context, declaration) ? [...bound.inside, ...UNRESOLVED.targets] : bound.inside;
  const always = argumentInPlace(context, declaration);
  if (always) return getsFunctions(context, declaration) && !isUntouched(context, node) && !isFixedList(context, declaration) ? UNRESOLVED.targets : functionsInside(context, always, env);
  const list = listOfCallback(context, declaration);
  if (list) return functionsInside(context, list, env);
  const source = untypedSourceOf(context, declaration);
  if (source) return functionsInside(context, source, env).map((target): Target => (target.kind === "parameter" ? { kind: "parameter", declaration: target.declaration, isInside: true, isFromResult: true } : { kind: "unresolved" }));
  return [{ kind: "parameter", declaration, isInside: true }, ...(addsFunctionsTo(context, declaration) ? UNRESOLVED.targets : [])];
};

/** The same for an expression that can also be one of those functions itself, such as `list[0]`. */
const functionsBehind = (context: Context, node: ts.Expression, env?: Environment): readonly Target[] => {
  const { checker, program } = context;
  const given = givenFor(context, node, env);
  if (given?.some(isOrigin)) {
    const type = checker.getTypeAtLocation(node);
    const root = rootOf(node);
    const holder = ts.isIdentifier(root) ? symbolOf(checker, root)?.valueDeclaration : undefined;
    if (holder && getsFunctions(context, holder)) return UNRESOLVED.targets;
    return given.flatMap((item) => insideGiven(item, type, checker, UNRESOLVED.targets));
  }
  const branches = branchesOf(context, node);
  if (branches) return branches.flatMap((branch) => functionsInside(context, branch, env));
  if (isPropertyOrElement(node)) {
    const exported = exportedObject(context, node);
    return exported ? functionsInside(exported.context, exported.value) : functionsInside(context, node.expression, env);
  }
  if (ts.isCallExpression(node)) {
    const callee = directCallee(context, node);
    const parts = callee && !bodyOf(callee) ? passedOnBy(context, node, callee) : undefined;
    if (!parts) {
      const { targets, captured } = evaluate(context, node, env);
      const value = { targets, captured };
      if (isDataOrResult(value)) return targets.filter(({ kind }) => kind !== "data");
      return functionsInResult(context, node, env) ?? UNRESOLVED.targets;
    }
    return parts.flatMap((part) => functionsOfPart(context, part, env));
  }
  if (!ts.isIdentifier(node)) return UNRESOLVED.targets;

  const variable = symbolOf(checker, node)?.valueDeclaration;
  if (!variable || (!ts.isVariableDeclaration(variable) && isChanged(context, variable))) return UNRESOLVED.targets;
  // `[parse]` in `const [parse] = parsers` or `({ parse }) => ...`.
  const declaration = ts.isBindingElement(variable) ? ts.walkUpBindingElementsAndPatterns(variable) : variable;
  if (ts.isParameter(declaration)) {
    const byDefault = declaration.initializer ? functionsInside(context, declaration.initializer, env) : [];
    return byDefault.length > 0 ? unique([...insideOfParameter(context, node, declaration, env), ...byDefault]) : insideOfParameter(context, node, declaration, env);
  }
  if (!ts.isVariableDeclaration(declaration)) return UNRESOLVED.targets;
  if (isLoopVariable(declaration)) return functionsInside(context, declaration.parent.parent.expression, env);
  const { initializer } = declaration;
  if (!initializer || !keepsInitialValue(checker, declaration) || (getsFunctions(context, declaration) && !isUntouched(context, node) && !isFixedList(context, declaration))) return UNRESOLVED.targets;

  const state = stateOf(context);
  const { active } = state;
  if (active.has(initializer)) {
    state.cuts++;
    return UNRESOLVED.targets;
  }
  active.add(initializer);
  try {
    return functionsInside(context, initializer, env);
  } finally {
    active.delete(initializer);
  }
};

/**
 * What is inside of what a function returns, if it can be read, and if that is
 * only what was passed to it: `add` in `const add = (to, from) => { ...; return to; }`.
 */
const functionsInResult = (context: Context, call: ts.CallExpression, env?: Environment): readonly Target[] | undefined => {
  const { targets, captured } = evaluateCallee(context, call, env);
  if (targets.length === 0 || captured.length > 0 || isIndirect(call) || call.arguments.some(ts.isSpreadElement)) return undefined;
  const state = stateOf(context);
  const { active } = state;
  if (active.has(call)) {
    state.cuts++;
    return undefined;
  }
  active.add(call);
  try {
    const found = targets.flatMap((target): readonly Target[] => {
      if (target.kind !== "function" || target.isBound || !bodyOf(target.declaration) || ts.isConstructorDeclaration(target.declaration) || isDeferred(target.declaration)) return UNRESOLVED.targets;
      const { declaration } = target;
      const calledContext = context.contextOf(declaration.getSourceFile());
      const passed = call.arguments.map((argument): Binding => ({
        value: mayBePassedFunction(context, argument, env) ? evaluate(context, argument, env) : NOTHING,
        inside: functionsInside(context, argument, env),
        argument: { expression: argument, context, ...(env && { env }) },
      }));
      const inner = new Map(target.env);
      // What it adds to an argument is not known here.
      if (declaration.parameters.some((parameter) => changes(calledContext, declaration, parameter) && passed.some(({ inside }) => inside.length > 0))) return UNRESOLVED.targets;
      declaration.parameters.forEach((parameter, index) => inner.set(parameter, bindingFor(calledContext, parameter, index, passed, -1)));
      return returnedBy(declaration).flatMap((value) => {
        const own = mayBePassedFunction(calledContext, value, inner) ? evaluate(calledContext, value, inner) : NOTHING;
        // A function that comes from there can use what is around it.
        if (own.targets.some((target) => target.kind === "function")) return UNRESOLVED.targets;
        return functionsInside(calledContext, value, inner);
      });
    });
    return found.every((target) => target.kind === "parameter" || target.kind === "data") ? unique(found.filter(({ kind }) => kind !== "data")) : undefined;
  } finally {
    active.delete(call);
  }
};

const isLoopVariable = (
  declaration: ts.VariableDeclaration,
): declaration is ts.VariableDeclaration & { parent: { parent: ts.ForOfStatement } } => ts.isForOfStatement(declaration.parent.parent);

/** Whether the callback that has this parameter is called by a standard function. The ones of `new Promise` are harmless. */
const isGivenByLibrary = ({ program, checker }: Context, parameter: ts.ParameterDeclaration): boolean => {
  const callback = parameter.parent;
  if (!isFunctionLiteral(callback) || !isRunInPlace(callback)) return false;
  const call = ts.findAncestor(callback.parent, (node) => ts.isCallExpression(node) || ts.isNewExpression(node));
  if (!call || !ts.isCallExpression(call) || unwrap(call.expression) === callback) return false;
  return declarationsCalled(checker, call).every((declared) => declared !== undefined && isStandardLibrary(program, declared));
};

/** For `item` in `list.map((item) => ...)`, this is `list`. */
export const listOfCallback = ({ program, checker }: Context, parameter: ts.ParameterDeclaration): ts.Expression | undefined => {
  const callback = parameter.parent;
  if (!isFunctionLiteral(callback)) return undefined;
  let argument: ts.Node = callback;
  while (ts.isParenthesizedExpression(argument.parent)) argument = argument.parent;
  const call = argument.parent;
  if (!ts.isCallExpression(call) || call.arguments[0] !== argument || !ts.isPropertyAccessExpression(call.expression)) return undefined;
  // `reduce` passes the result so far first.
  const index = callback.parameters.indexOf(parameter);
  const names = index === 0 ? /^(Readonly)?Array\.(every|filter|find|findIndex|findLast|findLastIndex|flatMap|forEach|map|some)$/ : index === 1 ? /^(Readonly)?Array\.reduce(Right)?$/ : undefined;
  const isElement = names && declarationsCalled(checker, call).every((declared) => declared !== undefined && isStandardLibrary(program, declared) && names.test(nameOf(checker, declared)));
  return isElement ? call.expression.expression : undefined;
};

/**
 * The same if `list` has no type, and `text` for `(match) => ...` in
 * `text.replace(pattern, (match) => ...)`. Only for a text or a list of those,
 * the callback gets nothing else than what is in there.
 */
const untypedSourceOf = ({ checker }: Context, parameter: ts.ParameterDeclaration): ts.Expression | undefined => {
  const callback = parameter.parent;
  if (!isFunctionLiteral(callback) || parameter.dotDotDotToken) return undefined;
  let argument: ts.Node = callback;
  while (ts.isParenthesizedExpression(argument.parent)) argument = argument.parent;
  const call = argument.parent;
  if (!ts.isCallExpression(call) || !ts.isPropertyAccessExpression(call.expression)) return undefined;
  if (!(checker.getTypeAtLocation(call.expression).flags & ts.TypeFlags.Any)) return undefined;
  const name = call.expression.name.text;
  const isMeant =
    call.arguments[0] === argument
      ? /^(sort|toSorted)$/.test(name) || (callback.parameters[0] === parameter && /^(every|filter|find|findIndex|findLast|findLastIndex|flatMap|forEach|map|some)$/.test(name))
      : call.arguments[1] === argument && /^replace(All)?$/.test(name);
  // `reduce` passes the result so far first.
  const isReduced = call.arguments[0] === argument && callback.parameters[1] === parameter && /^reduce(Right)?$/.test(name);
  return isMeant || isReduced ? call.expression.expression : undefined;
};

/** What a call returns, if that is a function. */
const evaluateResult = (context: Context, call: ts.CallExpression, env?: Environment, member?: string): Value => {
  const { program, checker } = context;
  const callee = evaluateCallee(context, call, env);
  const args = argumentsOf(call);
  const passed = args.map(
    (argument): Binding => ({
      value: mayBePassedFunction(context, argument, env) ? evaluate(context, argument, env) : NOTHING,
      inside: functionsInside(context, argument, env),
      ...(!ts.isSpreadElement(argument) && !isIndirect(call) && { argument: { expression: argument, context, ...(env && { env }) } }),
    }),
  );
  const keepsAll = passed.flatMap(({ value, inside }, index) => [
    ...(mayBeCallback(checker, args[index]!) ? all(value) : []),
    ...(isObjectOfFunctions(checker, args[index]!) ? inside : []),
  ]);

  const results = callee.targets.map((target): Value => {
    if (member !== undefined && (target.kind !== "function" || !bodyOf(target.declaration))) return UNRESOLVED;
    const needs = new Set<ts.ParameterDeclaration>();
    // Data has no other methods than those, except for symbols, so then this is never reached.
    const isOtherMethod = target.kind === "parameter" && target.isInside && target.name !== undefined && !DATA_METHODS.has(target.name) && !/^(constructor|__\w+|prototype)$/.test(target.name);
    if ((target.kind === "data" || (target.kind === "parameter" && target.isInside)) && (isOtherMethod || givesData(context, call, env, needs))) {
      const needed = [...needs].map((declaration): Target => ({ kind: "parameter", declaration, isInside: true, isFromResult: true }));
      if (target.kind === "data") return { targets: [target, ...needed], captured: [] };
      const { initializer } = target.declaration;
      if (initializer && !isData(context.contextOf(initializer.getSourceFile()), initializer)) return UNRESOLVED;
      const { name, isNew, ...rest } = target;
      return { targets: [{ ...rest, isFromResult: true, isNew: GIVES_NEW.test(name ?? "") || (isNew === true && GIVES_ITSELF.test(name ?? "")) }, ...needed], captured: [] };
    }
    if (target.kind !== "function") return UNRESOLVED;
    const { declaration } = target;
    if (!bodyOf(declaration)) {
      const described = effectsIn(declaration);
      if (described) {
        const returns = resultOf(described);
        return returns === undefined ? UNRESOLVED : merge(valueOfGiven({ context, call, entry: described, env, given: returns }, UNRESOLVED), { targets: [], captured: callee.captured });
      }
      const method = unwrap(call.expression);
      const isBind = /Function\.bind$/.test(nameOf(checker, declaration)) && ts.isPropertyAccessExpression(method);
      if (isBind) {
        const bound = evaluate(context, method.expression, env);
        // `Object.assign.bind()` is the same function.
        if (args.length === 0 && bound.targets.every((target) => target.kind === "function" && !bodyOf(target.declaration) && isStandardLibrary(program, target.declaration))) return bound;
        const targets = bound.targets.map((target): Target => (target.kind === "function" ? { ...target, isBound: true } : target));
        const methods = targets.flatMap((target) => (target.kind === "function" && bodyOf(target.declaration) ? args.slice(1).flatMap((argument) => methodsCalled(context, argument, target.declaration, target.declaration.parameters)) : []));
        return merge({ ...bound, targets }, { targets: [], captured: [...keepsAll, ...methods.map(({ target }) => target)] });
      }
      return passedOnBy(context, call, declaration) ? inside(context, call, env) : UNRESOLVED;
    }
    const isPlain =
      !ts.isConstructorDeclaration(declaration) &&
      !("asteriskToken" in declaration && declaration.asteriskToken) &&
      !(ts.getCombinedModifierFlags(declaration) & ts.ModifierFlags.Async);
    if (!isPlain) return UNRESOLVED;
    return valueReturnedBy(context.contextOf(declaration.getSourceFile()), target, passed, isIndirect(call) ? 0 : call.arguments.findIndex(ts.isSpreadElement), member);
  });

  return merge(...results);
};

const valueReturnedBy = (
  context: Context,
  { declaration, isCreated, env: outer }: Extract<Target, { kind: "function" }>,
  passed: readonly Binding[],
  spread: number,
  member?: string,
): Value => {
  const env = new Map(outer);
  declaration.parameters.forEach((parameter, index) => {
    env.set(parameter, bindingFor(context, parameter, index, passed, spread));
  });

  const isOutermost = ts.findAncestor(declaration.parent, ts.isFunctionLike) === undefined;
  const valueOfMember = (expression: ts.Expression, name: string): Value => {
    const object = objectLiteralOf(context, expression);
    const value = object && propertyOf(context.checker, object, name);
    return value && isFunctionLiteral(unwrap(value)) ? evaluate(context, value, env) : UNRESOLVED;
  };
  const returned = merge(...returnedBy(declaration).map((expression): Value => (member !== undefined ? valueOfMember(expression, member) : isData(context, expression, env) ? DATA : evaluate(context, expression, env))));
  // Without a value to return, there is nothing to call.
  if (returned.targets.length === 0) return UNRESOLVED;

  const kept: Target[] = [];
  const withKept = (target: Target): Target => {
    const isInside = target.kind === "function" && isWithin(target.declaration.parent, declaration);
    if (!isInside) return target;
    for (const [parameter, { value, inside, argument }] of env) {
      if (calls(context, target.declaration, keyOf(parameter, false))) kept.push(...all(value));
      if (calls(context, target.declaration, keyOf(parameter, true))) {
        kept.push(...inside);
        const methods = argument ? methodsInside(argument.context, argument.expression, namesCalled(context, target.declaration, parameter)) : [];
        kept.push(...methods.map(({ target }) => target));
        if (calls(context, target.declaration, resultKeyOf(parameter)) && !(argument && mayHoldOnlyData(argument.context, argument.expression, methods, argument.env))) kept.push({ kind: "unresolved" });
      }
      if (passesOn(context, target.declaration, parameter, false)) kept.push(...all(value).filter(isKnown));
      if (passesOn(context, target.declaration, parameter, true)) kept.push(...inside.filter(isKnown));
    }
    return { ...target, isCreated: target.isCreated || isCreated || isOutermost || !usesOthers(context, target.declaration, env), env };
  };
  const targets = returned.targets.map(withKept);
  const captured = returned.captured.map(withKept);
  return { targets, captured: unique([...captured, ...kept]) };
};

const isKnown = ({ kind }: Target): boolean => kind !== "unresolved";

/** Whether a function looks inside an argument of a function around it of which this is not known. */
const usesOthers = (context: Context, declaration: ts.SignatureDeclaration, env: Environment): boolean => {
  for (let outer = ts.findAncestor(declaration.parent, ts.isFunctionLike); outer; outer = ts.findAncestor(outer.parent, ts.isFunctionLike)) {
    if (outer.parameters.some((parameter) => !env.has(parameter) && calls(context, declaration, keyOf(parameter, true)))) return true;
  }
  return false;
};

const bindingFor = (
  context: Context,
  parameter: ts.ParameterDeclaration,
  index: number,
  passed: readonly Binding[],
  spread: number,
): Binding => {
  const isSpread = spread >= 0 && index >= spread;
  if (isSpread || parameter.dotDotDotToken) {
    const rest = passed.slice(isSpread ? spread : index);
    const inside = unique(rest.flatMap(({ value, inside }) => [...all(value), ...inside]));
    return { value: isSpread ? { targets: inside, captured: [] } : NOTHING, inside };
  }
  if (isChanged(context, parameter)) return { value: UNRESOLVED, inside: UNRESOLVED.targets };
  const binding = passed[index] ?? { value: NOTHING, inside: [] };
  if (!parameter.initializer) return binding;
  return {
    // The default can be used instead of the argument.
    value: mayBePassedFunction(context, parameter.initializer)
      ? merge(binding.value, evaluate(context, parameter.initializer))
      : binding.value,
    inside: [...binding.inside, ...functionsInside(context, parameter.initializer)],
  };
};

/** Whether this is `Function("return this")`, which only gives the global object when it is called. */
export const isGlobalGetter = (expression: ts.Expression): boolean => {
  const node = unwrap(expression);
  if (!ts.isCallExpression(node) && !ts.isNewExpression(node)) return false;
  const [code, ...others] = argumentsOf(node);
  return node.expression.getText() === "Function" && others.length === 0 && code !== undefined && ts.isStringLiteralLike(code) && /^\s*return this;?\s*$/.test(code.text);
};

const evaluateCallee = (context: Context, call: Call, env?: Environment): Value => {
  const { checker, program } = context;
  if (ts.isNewExpression(call)) {
    const written = writtenValue(context, call.expression);
    if (written) return written;
    if (replacedImport(context, unwrap(call.expression))) return UNRESOLVED;
    if (isReassignable(checker, call.expression)) {
      const node = unwrap(call.expression);
      const declaration = ts.isIdentifier(node) ? symbolOf(checker, node)?.valueDeclaration : undefined;
      const always = declaration && ts.isParameter(declaration) ? argumentInPlace(context, declaration) : undefined;
      return always ? evaluate(context, always, env) : UNRESOLVED;
    }
    // The type of `flag ? Box : Object` may only tell about one of them.
    const branches = branchesOf(context, unwrap(call.expression));
    if (branches && branches.length > 1) {
      const all = branches.map((branch) => declarationOf(checker.getSignaturesOfType(typeOf(context, branch), ts.SignatureKind.Construct)[0]));
      if (!all.every((declared) => declared && isStandardLibrary(program, declared))) return UNRESOLVED;
    }
    // `var Box = (function () { function Box() { ... } return Box; })()`
    if (isJavaScript(call.getSourceFile()) && !classOf(checker, call.expression)) {
      const value = evaluate(context, call.expression, env);
      // `Date()` is another function than `new Date()`, so this is only for functions that can be read.
      if (value.targets.every((target) => target.kind === "function" && bodyOf(target.declaration) !== undefined)) return value;
    }
    return declaredValues(context, call.expression, declarationsCalled(checker, call));
  }
  const expression = ts.isTaggedTemplateExpression(call) ? call.tag : call.expression;
  // `super()`, for a class of a library.
  const base = expression.kind === ts.SyntaxKind.SuperKeyword ? extendedBy(ts.findAncestor(call, ts.isClassLike)) : undefined;
  if (base && (writtenValue(context, base) || classOf(checker, base)?.getSourceFile().isDeclarationFile !== false)) return constructorOf(context, base);
  if (isGlobalGetter(expression)) return { targets: [{ kind: "pure" }], captured: [] };
  const value = evaluate(context, expression, env);
  const [target] = value.targets;
  // `f.call(object, x)` runs `f`.
  const method = unwrap(expression);
  // Without a type, it may be a function or an object that has such a method.
  if (ts.isPropertyAccessExpression(method) && /^(call|apply)$/.test(method.name.text) && checker.getTypeAtLocation(method.expression).flags & (ts.TypeFlags.Any | ts.TypeFlags.Unknown)) {
    if (isReplacedByOthers(context, method, true)) return UNRESOLVED;
    const own = evaluate(context, method.expression, env);
    return own.targets.every(({ kind }) => kind !== "unresolved") && target?.kind === "unresolved" ? own : merge(own, value);
  }
  if (target?.kind === "function" && ts.isPropertyAccessExpression(method) && /^(call|apply)$/.test(method.name.text)) {
    const isOfFunction = isStandardLibrary(program, target.declaration) && /Function\.(call|apply)$/.test(nameOf(checker, target.declaration));
    if (isOfFunction) return evaluate(context, method.expression, env);
  }
  // `Reflect.apply(f, object, list)` runs `f`.
  const [applied, ...given] = argumentsOf(call);
  if (target?.kind === "function" && value.targets.length === 1 && applied && ![applied, ...given].some(ts.isSpreadElement) && !bodyOf(target.declaration) && isStandardLibrary(program, target.declaration) && nameOf(checker, target.declaration) === "Reflect.apply") {
    // It does not show which arguments those are, so nothing in them may be a function.
    if (given.some((argument) => functionsInside(context, argument, env).length > 0 || mayBePassedFunction(context, argument, env))) return value;
    const { targets, captured } = evaluate(context, applied, env);
    if (targets.every(({ kind }) => kind === "function" || kind === "parameter")) return { targets: targets.map((each) => (each.kind === "function" ? { ...each, isBound: true } : each)), captured };
  }
  if (target?.kind !== "unresolved" || value.targets.length > 1 || isReassignable(checker, expression) || isOfAnyKey(context, method) || (isPropertyOrElement(method) && (isReplacedByOthers(context, method) || isOfOtherThis(context, method))) || replacedImport(context, method)) return value;
  // Covers calls through types, and picks the right overload.
  return declaredValues(context, expression, declarationsCalled(checker, call));
};

/**
 * Stands for a parameter that is called, for the functions in the object or list
 * that it is, or for changing that object.
 */
interface Key {
  isInside: boolean;
}

interface Keys {
  itself: Key;
  inside: Key;
  fromResult: Key;
  changed: Key;
  /**
   * For being passed to a function that was passed in too. That can call it, if
   * it is a function. So this only matters for what is known to be one.
   */
  passedOn: Key;
  insidePassedOn: Key;
}

const keys = new WeakMap<Source, Keys>();

/** For methods of what a method of the parameter gave. */
export const resultKeyOf = (parameter: ts.ParameterDeclaration): Key => keysFor(parameter).fromResult;

const keysFor = (parameter: Source): Keys => {
  let found = keys.get(parameter);
  if (!found) {
    found = { itself: { isInside: false }, inside: { isInside: true }, fromResult: { isInside: true }, changed: { isInside: false }, passedOn: { isInside: false }, insidePassedOn: { isInside: false } };
    keys.set(parameter, found);
  }
  return found;
};

export const keyOf = (parameter: ts.ParameterDeclaration, isInside: boolean): Key => {
  const { itself, inside } = keysFor(parameter);
  return isInside ? inside : itself;
};

/** Whether a function passes this parameter, or what is inside of it, on to a function that was passed in. */
export const passesOn = (context: Context, declaration: ts.SignatureDeclaration, parameter: ts.ParameterDeclaration, isInside: boolean): boolean =>
  calls(context, declaration, keysFor(parameter)[isInside ? "insidePassedOn" : "passedOn"]);

/** Whether a function changes the object that is passed for this parameter, or as `this`. */
export const changes = (context: Context, declaration: ts.SignatureDeclaration, parameter: Source): boolean =>
  calls(context, declaration, keysFor(parameter).changed);

/** Whether a function changes an argument, or can call a function that is inside of one. A caller that only knows the name of the function reports neither. */
export const usesWhatItGets = (context: Context, declaration: ts.SignatureDeclaration): boolean =>
  bodyOf(declaration) !== undefined &&
  (usesArguments(declaration) || declaration.parameters.some((parameter) => changes(context, declaration, parameter) || calls(context, declaration, keyOf(parameter, true))));

/** What a function does with what was passed to it, or to a function around it. */
interface Uses {
  called: ReadonlySet<Key>;
  /** Of what is inside something that was passed, the names of the methods that it calls. */
  names: ReadonlyMap<Key, Names>;
  /** Functions that it calls or passes along, and that can use the same parameters. */
  functions: ReadonlySet<ts.SignatureDeclaration>;
  /** What it passes on to other functions. */
  passedOn: { keys: readonly Key[]; to: ts.SignatureDeclaration; as: Key; isMeant?: () => boolean }[];
  /** Every place that changes an object, or can. */
  changes: Change[];
}

/** A place in a function where an object is changed, or where another function gets it. */
export type Change =
  /** With `by`, only if that function changes what it gets for that parameter or `this`. */
  | { kind: "object"; object: ts.Expression; by?: { declaration: ts.SignatureDeclaration; source: Source } }
  /** A function that something else calls, so that it is not clear what it gets. */
  | { kind: "callback"; declaration: ts.SignatureDeclaration; site: ts.Node; isOnNewObject?: boolean }
  /** The fields of the class run too. */
  | { kind: "instance"; site: ts.NewExpression };

/** Includes what the callbacks that are written in the function do, but not what the functions do that it calls. */
export const changesMadeIn = (context: Context, declaration: ts.SignatureDeclaration): readonly Change[] => usesOf(context, declaration).changes;

/**
 * Whether a function calls something that was passed to it, or to a function
 * around it. It can do so through other functions. Without a key, this is about
 * anything that was inside an object or list, for which the function that
 * passes it has to look inside.
 */
export const calls = (context: Context, declaration: ts.SignatureDeclaration, key: Key | "inside"): boolean => {
  interface Step {
    declaration: ts.SignatureDeclaration;
    key: Key | "inside";
    from?: Step;
  }
  const known = stateOf(context).calls;
  const resultsOf = (declaration: ts.SignatureDeclaration): Map<Key | "inside", boolean> => {
    const results = known.get(declaration) ?? new Map<Key | "inside", boolean>();
    known.set(declaration, results);
    return results;
  };
  const result = resultsOf(declaration).get(key);
  if (result !== undefined) return result;

  // Not a recursive function, because functions can pass a callback on many times.
  const steps: Step[] = [{ declaration, key }];
  const seen = new Map<ts.SignatureDeclaration, Set<Key | "inside">>();
  for (const step of steps) {
    const { declaration, key } = step;
    const seenKeys = seen.get(declaration) ?? new Set();
    seen.set(declaration, seenKeys);
    if (seenKeys.has(key)) continue;
    seenKeys.add(key);
    const result = resultsOf(declaration).get(key);
    if (result === false) continue;
    const { called, functions, passedOn } = usesOf(context.contextOf(declaration.getSourceFile()), declaration);
    const isMeant = (other: Key): boolean => (key === "inside" ? other.isInside : other === key);
    if (result || [...called].some(isMeant)) {
      for (let found: Step | undefined = step; found; found = found.from) resultsOf(found.declaration).set(found.key, true);
      return true;
    }
    for (const other of functions) steps.push({ declaration: other, key, from: step });
    for (const { keys, to, as, isMeant: applies } of passedOn) if (keys.some(isMeant) && (!applies || applies())) steps.push({ declaration: to, key: as, from: step });
  }
  for (const [declaration, keys] of seen) for (const key of keys) resultsOf(declaration).set(key, false);
  return false;
};

export const callsInside = (context: Context, declaration: ts.SignatureDeclaration): boolean => calls(context, declaration, "inside");

/** The names of the methods that a function calls of what is inside this parameter, also through other functions. */
export const namesCalled = (context: Context, declaration: ts.SignatureDeclaration, parameter: ts.ParameterDeclaration): Names => {
  const all = new Set<string>();
  const steps: { declaration: ts.SignatureDeclaration; key: Key }[] = [{ declaration, key: keyOf(parameter, true) }];
  const seen = new Map<ts.SignatureDeclaration, Set<Key>>();
  for (const { declaration, key } of steps) {
    const seenKeys = seen.get(declaration) ?? new Set();
    seen.set(declaration, seenKeys);
    if (seenKeys.has(key)) continue;
    seenKeys.add(key);
    const { called, names, functions, passedOn } = usesOf(context.contextOf(declaration.getSourceFile()), declaration);
    if (called.has(key)) {
      const found = names.get(key) ?? "any";
      if (found === "any") return "any";
      // What another function gets can be a part of the argument.
      for (const name of found) all.add(name).add(declaration === steps[0]!.declaration && key === steps[0]!.key ? name : inPart(name));
    }
    for (const other of functions) steps.push({ declaration: other, key });
    for (const { keys, to, as, isMeant } of passedOn) if (keys.includes(key) && (!isMeant || isMeant())) steps.push({ declaration: to, key: as });
  }
  return all;
};

const usesOf = (context: Context, declaration: ts.SignatureDeclaration): Uses => {
  const { checker } = context;
  const known = stateOf(context).uses;
  const result = known.get(declaration);
  if (result) return result;
  const called = new Set<Key>();
  const functions = new Set<ts.SignatureDeclaration>();
  const passedOn: Uses["passedOn"] = [];
  const names = new Map<Key, Set<string> | "any">();
  const changes: Change[] = [];
  const uses: Uses = { called, names, functions, passedOn, changes };
  if (!bodyOf(declaration)) return uses;

  // If finding out what is called here depends on the answer, assume that it calls everything.
  const parameters: Source[] = [];
  for (let node: ts.Node | undefined = declaration; node; node = ts.findAncestor(node.parent, ts.isFunctionLike)) {
    parameters.push(node as ts.SignatureDeclaration, ...(node as ts.SignatureDeclaration).parameters);
  }
  known.set(declaration, { ...uses, names: new Map(), called: new Set(parameters.flatMap((parameter) => Object.values(keysFor(parameter)))) });

  const outermost = outermostFunction(declaration);

  const keysOf = (targets: readonly Target[]): Key[] =>
    targets.flatMap((target) => (target.kind !== "parameter" ? [] : target.isFromResult ? [keyOf(target.declaration, true), resultKeyOf(target.declaration)] : [keyOf(target.declaration, target.isInside)]));
  const resultKeysOf = (targets: readonly Target[]): Key[] => targets.flatMap((target) => (target.kind === "parameter" ? [resultKeyOf(target.declaration)] : []));
  const passedOnKeysOf = (targets: readonly Target[]): Key[] =>
    targets.flatMap((target) => (target.kind === "parameter" ? [keysFor(target.declaration)[target.isInside ? "insidePassedOn" : "passedOn"]] : []));
  /**
   * The same for an argument. If it is not known which function it is, it can be
   * one that was passed in under another name, as in `let result = value`.
   */
  const passedOnKeysFrom = (argument: ts.Expression, targets: readonly Target[]): Key[] => {
    if (!targets.some(({ kind }) => kind === "unresolved")) return passedOnKeysOf(targets);
    const expression = ts.isSpreadElement(argument) ? argument.expression : argument;
    const owners = [...(ownersOf(context, declaration, expression) ?? parameters)];
    return [...passedOnKeysOf(targets), ...owners.flatMap((owner) => [keysFor(owner).passedOn, keysFor(owner).insidePassedOn])];
  };
  const addCalled = (targets: readonly Target[]): void => {
    for (const key of keysOf(targets)) called.add(key);
    for (const target of targets) {
      if (target.kind === "parameter" && target.isInside) {
        const key = keyOf(target.declaration, true);
        const known = names.get(key) ?? new Set<string>();
        names.set(key, target.name === undefined || known === "any" ? "any" : known.add(target.name));
        // `box.run()` does not call `box.run.run`.
        if (target.name !== undefined && known !== "any" && !target.isDirect) known.add(inPart(target.name));
      }
      if (target.kind === "function" && target.declaration !== outermost && isWithin(target.declaration, outermost)) functions.add(target.declaration);
    }
  };

  const changedKeys = (object: ts.Expression): Key[] =>
    [...(ownersOf(context, declaration, object) ?? [])].map((parameter) => keysFor(parameter).changed);
  const addChanged = (object: ts.Expression): void => {
    changes.push({ kind: "object", object });
    for (const key of changedKeys(object)) called.add(key);
  };

  const addPassed = (object: ts.Expression, by: ts.SignatureDeclaration, source: Source): void => {
    changes.push({ kind: "object", object, by: { declaration: by, source } });
    passedOn.push({ keys: changedKeys(object), to: by, as: keysFor(source).changed });
  };
  const addCallbacks = (targets: readonly Target[], site: ts.Node, isOnNewObject = false): void => {
    for (const target of targets) if (target.kind === "function") changes.push({ kind: "callback", declaration: target.declaration, site, isOnNewObject });
  };

  const visitCall = (call: Call): void => {
    const callee = calleeOf(context, call);
    if (ts.isNewExpression(call)) changes.push({ kind: "instance", site: call });
    addCallbacks([...callee.captured, ...(isIndirect(call) ? callee.targets : callee.targets.filter((target) => target.kind === "function" && target.isBound))], call);
    for (const target of callee.targets) {
      const changed = target.kind === "data" ? listChangedBy(call) : undefined;
      if (changed) addChanged(changed);
      const builtin = target.kind === "function" ? builtinIn(context, call, target.declaration) : undefined;
      for (const object of objectsAt(call, builtin?.mutates ?? [], builtin?.rest)) if (object && !isStatelessRegExp(checker, object)) addChanged(object);
    }
    addCalled(all(callee));
    let found: Receivers | undefined;
    const receivers = (): Receivers => {
      if (found) return found;
      // If this depends on itself, assume the worst.
      found = "harmful";
      return (found = receiversIn(context, call, callee));
    };
    const isCalledByReceivers = (): boolean => receivers() === "harmful" || receivers() === "certain";
    const receiver = objectOfCall(call);
    for (const target of callee.targets) {
      if (receiver && target.kind === "function" && bodyOf(target.declaration)) {
        addPassed(receiver, target.declaration, target.declaration);
      }
    }
    for (const { data, targets, by } of givenToCallbacks(context, call, callee)) {
      if (by === "callback") addCalled(targets);
      for (const key of passedOnKeysFrom(data, targets)) called.add(key);
    }
    argumentsOf(call).forEach((argument, index) => {
      const values = mayBePassedFunction(context, argument) ? functionsOf(context, argument) : [];
      const inside = functionsInside(context, argument);
      addCallbacks([...values, ...inside], argument);
      for (const target of callee.targets) {
        if (target.kind !== "function" || !bodyOf(target.declaration)) {
          // A function that was passed in too can do anything with it, also if this code does not know that it is a function.
          if (target.kind === "parameter") for (const key of passedOnKeysFrom(argument, [...values, ...inside])) called.add(key);
          if (isAssumedCalled(context, call, target, argument)) addCalled(values);
          if (target.kind !== "function") continue;
          if (isCalledInside(context, call, target.declaration, argument)) addCalled(inside);
          const described = effectsIn(target.declaration);
          if (!described) continue;
          // The callers of this function cannot see what else is passed here.
          const areAllPassedIn = !isCalledByReceivers();
          if (!areAllPassedIn && isPassedAt(call, described, argument, described.passesOn)) addCalled(values);
          if (!areAllPassedIn && isPassedAt(call, described, argument, described.passesOnInside)) addCalled(inside);
          if (isPassedAt(call, described, argument, described.passesOn)) for (const key of passedOnKeysFrom(argument, values)) called.add(key);
          if (isPassedAt(call, described, argument, described.passesOnInside)) for (const key of passedOnKeysFrom(argument, inside)) called.add(key);
          continue;
        }
        const to = target.declaration;
        if (isOnlyInArguments(target, call, index)) {
          if (isCalledByReceivers()) addCalled([...values, ...inside]);
          for (const key of [...passedOnKeysFrom(argument, values), ...passedOnKeysFrom(argument, inside)]) called.add(key);
        }
        for (const parameter of parametersFor(to, call, index)) {
          const isRest = parameter.dotDotDotToken !== undefined;
          const isSpread = ts.isSpreadElement(argument) || isIndirect(call);
          passedOn.push({ keys: keysOf(isSpread ? [...inside, ...values] : values), to, as: keyOf(parameter, isRest) });
          passedOn.push({ keys: keysOf(inside), to, as: keyOf(parameter, true) });
          passedOn.push({ keys: resultKeysOf([...inside, ...values]), to, as: resultKeyOf(parameter) });
          const { passedOn: itself, insidePassedOn } = keysFor(parameter);
          const all = isSpread ? [...inside, ...values] : values;
          const isMeant = (): boolean => receivers() !== "harmless";
          passedOn.push({ keys: passedOnKeysFrom(argument, all), to, as: isRest ? insidePassedOn : itself, isMeant });
          passedOn.push({ keys: passedOnKeysFrom(argument, inside), to, as: insidePassedOn, isMeant });
          // Then the callers of this function cannot see what calls it.
          passedOn.push({ keys: keysOf(all), to, as: isRest ? insidePassedOn : itself, isMeant: isCalledByReceivers });
          passedOn.push({ keys: keysOf(inside), to, as: insidePassedOn, isMeant: isCalledByReceivers });
          addPassed(argument, to, parameter);
        }
      }
      // It is simpler, and safe, to assume that other functions which are passed do run.
      if (!isOnlyKept(call, callee, index)) for (const value of values) if (value.kind === "function") addCalled([value]);
    });
  };
  const kept = new Set<ts.Node>();
  /**
   * Whether the function that is called does not run an argument, but can only
   * keep it. If it returns a function that runs it, evaluating the call finds that.
   */
  const isOnlyKept = (call: Call, { targets, captured }: Value, index: number): boolean => {
    const argument = argumentsOf(call)[index]!;
    if (kept.has(unwrap(argument))) return true;
    if (captured.length > 0 || targets.length === 0 || isIndirect(call) || argumentsOf(call).some(ts.isSpreadElement)) return false;
    const isKept = targets.every(({ kind, ...target }) => {
      const { declaration: to, isBound } = target as Partial<Extract<Target, { kind: "function" }>>;
      if (kind !== "function" || !to || isBound || !bodyOf(to) || to === declaration) return false;
      return parametersFor(to, call, index).every((parameter) => {
        if (parameter.dotDotDotToken || !ts.isIdentifier(parameter.name)) return false;
        return ![false, true].some((isInside) => calls(context, to, keyOf(parameter, isInside)) || passesOn(context, to, parameter, isInside));
      });
    });
    if (isKept) kept.add(unwrap(argument));
    return isKept;
  };
  /** In JavaScript, `arguments` can stand for any parameter. */
  const addArguments = (node: ts.Identifier): void => {
    const { parent } = node;
    if (ts.isPropertyAccessExpression(parent) && parent.name.text === "length") return;
    const isElement = ts.isElementAccessExpression(parent) && parent.expression === node;
    const isOnlyPassed = isElement && isOnlyPassedOn(context, parent);
    for (const parameter of declaration.parameters.slice(isElement ? lowestIndex(checker, parent.argumentExpression) : 0)) {
      const { itself, inside, passedOn, insidePassedOn } = keysFor(parameter);
      called.add(passedOn).add(insidePassedOn);
      if (!isOnlyPassed) {
        called.add(itself).add(inside);
        names.set(inside, "any");
      }
    }
  };
  const visit = (node: ts.Node): void => {
    if (ts.isFunctionLike(node) && node !== declaration && (!isRunInPlace(node) || kept.has(node))) return decoratorsOf(node).forEach(visit);
    if (ts.isCallExpression(node) || ts.isNewExpression(node) || ts.isTaggedTemplateExpression(node)) visitCall(node);
    if (ts.isDecorator(node)) addCalled(functionsOf(context, node.expression));
    for (const hidden of hiddenFunctionsIn(context, node)) {
      const targets = all(hiddenValue(context, hidden));
      addCalled(targets);
      addCallbacks(targets, node, true);
    }
    for (const { declaration: to, object } of implicitCallsIn(context, node)) {
      if (!to) continue;
      addCalled(valueOf(to).targets);
      if (object) addPassed(object, to, to);
      // A setter also gets a value.
      addCallbacks(valueOf(to).targets, node, object !== undefined);
    }
    for (const target of assignmentTargets(node).map(unwrap)) if (isPropertyOrElement(target)) addChanged(target.expression);
    for (const iterator of iteratorsUsedIn(context, node)) addChanged(iterator);
    if (ts.isIdentifier(node) && node.text === "arguments") addArguments(node);
    ts.forEachChild(node, visit);
  };
  // Then it stays at the assumption above too.
  if (isOutOfTime()) return known.get(declaration)!;
  try {
    visit(declaration);
    known.set(declaration, uses);
  } catch {
    // It stays at the assumption above.
  }
  return known.get(declaration)!;
};

/** The lowest number that an index can be, as far as that is clear: 1 in `for (let i = 1; i < length; i++)`. */
const lowestIndex = (checker: ts.TypeChecker, index: ts.Expression): number => {
  const node = unwrap(index);
  if (ts.isNumericLiteral(node)) return Number(node.text);
  const variable = ts.isIdentifier(node) ? symbolOf(checker, node)?.valueDeclaration : undefined;
  if (!variable || !ts.isVariableDeclaration(variable) || !variable.initializer || !ts.isNumericLiteral(variable.initializer)) return 0;
  let isOnlyRaised = true;
  const visit = (node: ts.Node): void => {
    for (const target of assignmentTargets(node).map(unwrap)) {
      if (!ts.isIdentifier(target) || symbolOf(checker, target)?.valueDeclaration !== variable) continue;
      isOnlyRaised &&= (ts.isPostfixUnaryExpression(node) || ts.isPrefixUnaryExpression(node)) && node.operator === ts.SyntaxKind.PlusPlusToken;
    }
    ts.forEachChild(node, visit);
  };
  visit(ts.findAncestor(variable, ts.isFunctionLike) ?? variable.getSourceFile());
  return isOnlyRaised ? Number(variable.initializer.text) : 0;
};

/** `list[index] = arguments[index]`, for a list that the same function creates. */
const isPutInOwnList = ({ checker }: Context, value: ts.Expression): boolean => {
  const { parent } = value;
  if (!ts.isBinaryExpression(parent) || parent.right !== value || parent.operatorToken.kind !== ts.SyntaxKind.EqualsToken || !ts.isExpressionStatement(parent.parent)) return false;
  const place = unwrap(parent.left);
  const list = ts.isElementAccessExpression(place) && ts.isIdentifier(place.expression) ? symbolOf(checker, place.expression)?.valueDeclaration : undefined;
  if (!list || !ts.isVariableDeclaration(list) || !list.initializer || ts.findAncestor(list, ts.isFunctionLike) !== ts.findAncestor(value, ts.isFunctionLike)) return false;
  const created = unwrap(list.initializer);
  return ts.isArrayLiteralExpression(created) || ((ts.isCallExpression(created) || ts.isNewExpression(created)) && ts.isIdentifier(created.expression) && created.expression.text === "Array");
};

/** Whether a value is kept in a variable that is only returned, or passed to functions that were passed in too. */
const isOnlyPassedOn = (context: Context, value: ts.Expression): boolean => {
  const { parent } = value;
  // What calls the function or the list gets something unknown, and that is an error by itself.
  if (ts.isPropertyAssignment(parent) && ts.isReturnStatement(parent.parent.parent)) return true;
  if (ts.isReturnStatement(parent) || isPutInOwnList(context, value)) return true;
  if (!ts.isVariableDeclaration(parent) || parent.initializer !== value || !ts.isIdentifier(parent.name)) return false;
  return referencesTo(context, parent).every((reference) => {
    const { parent: user } = reference;
    if (user === parent || ts.isReturnStatement(user)) return true;
    if (ts.isBinaryExpression(user) && user.operatorToken.kind === ts.SyntaxKind.EqualsToken && user.left === reference) return ts.isExpressionStatement(user.parent);
    return ts.isCallExpression(user) && user.arguments.includes(reference) && isArgumentsElement(user.expression);
  });
};

const isArgumentsElement = (node: ts.Expression): boolean => ts.isElementAccessExpression(node) && ts.isIdentifier(node.expression) && node.expression.text === "arguments";

const outermostFunction = (declaration: ts.SignatureDeclaration): ts.SignatureDeclaration => {
  const outer = ts.findAncestor(declaration.parent, ts.isFunctionLike);
  return outer ? outermostFunction(outer) : declaration;
};

/** Whether a function is an argument of a call, or called where it is written. It counts as a part of the function around it. */
export const isRunInPlace = (node: ts.Node): boolean => {
  if (!isFunctionLiteral(node)) return false;
  let expression: ts.Node = node;
  while (ts.isExpression(expression.parent) && unwrap(expression.parent) === node) expression = expression.parent;
  const { parent } = expression;
  return (ts.isCallExpression(parent) || ts.isNewExpression(parent)) && (parent.expression === expression || argumentsOf(parent).includes(expression as ts.Expression));
};

/** Whether its type tells that there are functions inside. For `unknown`, that would only be a guess. */
const isObjectOfFunctions = (checker: ts.TypeChecker, expression: ts.Expression): boolean =>
  holdsFunctions(checker, checker.getTypeAtLocation(expression), false);

/**
 * Whether a value of this type can have functions inside, such as an object of
 * callbacks. Methods do not count, except in an object literal.
 */
export const holdsFunctions = (checker: ts.TypeChecker, type: ts.Type, ifUnknown = true, seen: readonly ts.Type[] = []): boolean => {
  if (type.flags & (ts.TypeFlags.Any | ts.TypeFlags.Unknown | ts.TypeFlags.TypeParameter) || tellsNothing(checker, type)) return ifUnknown;
  if (type.isUnionOrIntersection()) return type.types.some((part) => holdsFunctions(checker, part, ifUnknown, seen));
  if (!(type.flags & (ts.TypeFlags.Object | ts.TypeFlags.Instantiable)) || seen.includes(type)) return false;
  // Assume the worst of types that keep growing.
  if (seen.length > 5) return ifUnknown;
  const isHeld = (part: ts.Type): boolean =>
    isFunctionType(checker, part) || holdsFunctions(checker, part, ifUnknown, [...seen, type]);
  if (checker.isArrayType(type) || checker.isTupleType(type)) return checker.getTypeArguments(type as ts.TypeReference).some(isHeld);
  if (isFunctionType(checker, type)) return false;
  const isMethod = (declaration: ts.Declaration): boolean => (ts.isMethodDeclaration(declaration) && !ts.isObjectLiteralExpression(declaration.parent)) || ts.isMethodSignature(declaration);
  return (
    checker.getIndexInfosOfType(type).some((info) => isHeld(info.type)) ||
    checker.getPropertiesOfType(type).some((property) => !property.declarations?.every(isMethod) && isHeld(checker.getTypeOfSymbol(property)))
  );
};

/** Whether it is `object`, `{}` or `Object`, which fit any object. */
const tellsNothing = (checker: ts.TypeChecker, type: ts.Type): boolean => {
  if (type.flags & ts.TypeFlags.NonPrimitive) return true;
  if (!(type.flags & ts.TypeFlags.Object)) return false;
  const name = type.getSymbol()?.name;
  if (name === "Object") return true;
  // Not that of the literal `{}`, which is named `__object`.
  const isWritten = name === ts.InternalSymbolName.Type;
  return isWritten && type.getProperties().length + checker.getIndexInfosOfType(type).length + type.getConstructSignatures().length === 0 && !isFunctionType(checker, type);
};

interface Changes {
  /** Changed in another function than the one that declares them. */
  later: Set<ts.Node>;
  all: Set<ts.Node>;
}

const changesIn = new WeakMap<ts.SourceFile, Changes>();

/**
 * Variables in a file that some function changes, or whose object it changes.
 * Changes next to the declaration do not count: those are part of setting it up.
 */
export const changedLater = (context: Context, file: ts.SourceFile): Set<ts.Node> => changesOf(context, file).later;

/** The variables of other files that the code of this one changes. */
export const changedElsewhere = (context: Context, file: ts.SourceFile): Set<ts.Node> => {
  const changed = findChanges(context, file, (root) => ts.isIdentifier(root) && !isOfFile(root)).all;
  return new Set([...changed].filter((declaration) => declaration.getSourceFile() !== file));
};

/** Whether a variable or its object is changed anywhere in its file after it was declared. */
export const isChanged = (context: Context, declaration: ts.Declaration): boolean =>
  changesOf(context, declaration.getSourceFile()).all.has(declaration);

/** The variable that a name stands for. For `settings` with `import * as settings`, that is the one after it. */
const variableOf = (checker: ts.TypeChecker, name: ts.Identifier): ts.Declaration | undefined => {
  const declaration = symbolOf(checker, name)?.valueDeclaration;
  const { parent } = name;
  if (!declaration || !ts.isSourceFile(declaration) || !ts.isPropertyAccessExpression(parent) || parent.expression !== name) return declaration;
  return symbolOf(checker, parent)?.valueDeclaration;
};

const changesOf = (context: Context, file: ts.SourceFile): Changes => {
  let changed = changesIn.get(file);
  if (!changed) changesIn.set(file, (changed = findChanges(context, file)));
  return changed;
};

/** With `isMeant`, only for variables with such names. */
const findChanges = ({ checker }: Context, file: ts.SourceFile, isMeant: (name: ts.Expression) => boolean = () => true): Changes => {
  const changed: Changes = { later: new Set(), all: new Set() };
  const visit = (node: ts.Node): void => {
    // Either can be the one that is changed. This does not need types yet.
    const mayChange = ts.isCallExpression(node) && isMutatorName(node) && [node.expression, ...node.arguments.slice(0, 1)].some((part) => isMeant(rootOf(part)));
    const mutated = mayChange ? changedObject(checker, node) : undefined;
    const targets = [...assignmentTargets(node), ...(mutated ? [mutated] : [])].filter((target) => isMeant(rootOf(target)));
    // What a method of the project changes can be found out better than by its name.
    const method = mutated && targets.length > 0 && mayChange && ts.isPropertyAccessExpression(node.expression) ? checker.getSymbolAtLocation(node.expression.name)?.valueDeclaration : undefined;
    const isOwnMethod = method !== undefined && !method.getSourceFile().isDeclarationFile;
    for (const target of targets) {
      const root = rootOf(target);
      const declaration = ts.isIdentifier(root) ? variableOf(checker, root) : undefined;
      if (!declaration) continue;
      changed.all.add(declaration);
      const isLater = ts.findAncestor(node, ts.isFunctionLike) !== ts.findAncestor(declaration, ts.isFunctionLike);
      if (isLater && !(isOwnMethod && target === mutated)) changed.later.add(declaration);
    }
    ts.forEachChild(node, visit);
  };
  visit(file);
  return changed;
};

/** What a person wrote in the settings goes before the code of a function. */
const writtenValue = (context: Context, expression: ts.Expression): Value | undefined => {
  const entry = context.findWritten(expression);
  if (!entry) return undefined;
  const node = unwrap(expression);
  const file = expression.getSourceFile();
  if (ts.isPropertyAccessExpression(node) && isRewritten(context, file, node.name.text)) return UNRESOLVED;

  const value = valueOf(declarationFor(entry, file));
  const method = ts.isPropertyAccessExpression(node) ? symbolOf(context.checker, node)?.valueDeclaration : undefined;
  const overrides = method && ts.isMethodDeclaration(method) ? overridesFrom(context, method, classDeclarationOf(context, (node as ts.PropertyAccessExpression).expression)) : [];
  return merge(value, ...overrides.map(valueOf));
};

/** Replaces a declaration without source by the JavaScript of the package. */
const fromLibrary = (context: Context, expression: ts.Expression): Value => {
  const found = context.findInLibrary(expression);
  if (!found) return UNRESOLVED;
  const definitions = functionsOfSymbol(found.context.checker, found.symbol);
  if (definitions.length > 0) return merge(...definitions.map(valueOf));
  // What the package exports can be the result of a call: `export const parse = array(parseItem)`.
  // It can also be there more than once, such as for development and for production.
  const values = (found.symbol.declarations ?? []).flatMap((declaration) => initialValue(found.context.checker, declaration) ?? []);
  return values.length > 0 ? merge(...values.map((value) => evaluate(found.context, value))) : UNRESOLVED;
};

/**
 * The functions that a type belongs to. For `flag ? Box : Object`, TypeScript only
 * tells about the one that it happens to have first. `resolved` is the overload that a call uses.
 */
const declarationsOf = (checker: ts.TypeChecker, type: ts.Type, kind: ts.SignatureKind, resolved?: ts.Signature): (ts.SignatureDeclaration | undefined)[] => {
  const whole = type.flags & ts.TypeFlags.Instantiable ? checker.getBaseConstraintOfType(type) ?? type : type;
  if (!whole.isUnion()) {
    // `class Q extends (flag ? Box : Object) {}`, which runs the constructor of either one.
    const made = kind === ts.SignatureKind.Construct ? whole.symbol?.valueDeclaration : undefined;
    const base = made && ts.isClassLike(made) && !made.members.some(ts.isConstructorDeclaration) ? extendedBy(made) : undefined;
    const inherited = base ? declarationsOf(checker, checker.getTypeAtLocation(base), kind) : [];
    return inherited.length > 1 ? inherited : [declarationOf(resolved ?? checker.getSignaturesOfType(type, kind)[0])];
  }
  const found = new Map<unknown, ts.SignatureDeclaration | undefined>();
  for (const part of whole.types) {
    if (part.flags & (ts.TypeFlags.Undefined | ts.TypeFlags.Null)) continue;
    const signatures = checker.getSignaturesOfType(part, kind);
    if (signatures.length === 0) return [undefined];
    const own = signatures.filter(({ declaration }) => declaration !== undefined && declaration === resolved?.declaration);
    for (const signature of own.length > 0 ? own : signatures) {
      const declared = declarationOf(signature);
      // `map` of a list and of one that is read-only is the same function.
      const key = declared?.getSourceFile().isDeclarationFile && !ts.isConstructSignatureDeclaration(declared) ? nameOf(checker, declared).replace(/^Readonly/, "") : declared;
      if (!found.has(key)) found.set(key, declared);
    }
  }
  return found.size > 0 ? [...found.values()] : [declarationOf(resolved)];
};

/** The functions that a call can run, according to the types. */
export const declarationsCalled = (checker: ts.TypeChecker, call: Call): (ts.SignatureDeclaration | undefined)[] =>
  declarationsOf(checker, checker.getTypeAtLocation(ts.isTaggedTemplateExpression(call) ? call.tag : call.expression), ts.isNewExpression(call) ? ts.SignatureKind.Construct : ts.SignatureKind.Call, checker.getResolvedSignature(call));

/** The function that a type belongs to, unless other functions can have that type too. */
const declarationOf = (signature: ts.Signature | undefined): ts.SignatureDeclaration | undefined => {
  const declaration = signature?.declaration;
  if (!declaration || ts.isJSDocSignature(declaration)) return undefined;
  // The type of a variable tells what it can hold, not which function it holds.
  return ts.isFunctionTypeNode(declaration) || isFunctionLiteral(declaration) ? undefined : declaration;
};

/** Whether it is a variable that can hold another function than it started with. */
const isReassignable = (checker: ts.TypeChecker, expression: ts.Expression): boolean => {
  const node = unwrap(expression);
  const declaration = ts.isIdentifier(node) ? symbolOf(checker, node)?.valueDeclaration : undefined;
  if (!declaration) return false;
  return (
    ts.isParameter(declaration) ||
    // Libraries declare globals with `var`: `declare var String: StringConstructor`.
    (ts.isVariableDeclaration(declaration) && !declaration.getSourceFile().isDeclarationFile && !keepsInitialValue(checker, declaration)) ||
    (ts.isClassDeclaration(declaration) && isAssignedVariable(checker, declaration))
  );
};

/** Includes `any` where a callback is expected, which is common in JavaScript. */
export const mayBeCallback = (checker: ts.TypeChecker, argument: ts.Expression): boolean => {
  if (isCallable(checker, argument)) return true;
  if (!(checker.getTypeAtLocation(argument).flags & ts.TypeFlags.Any)) return false;
  const expected = checker.getContextualType(argument);
  if (expected && isFunctionType(checker, expected)) return true;
  // `any` fits the first overload, but another one can take a callback.
  const { parent } = argument;
  if (!ts.isCallExpression(parent)) return false;
  const index = parent.arguments.indexOf(argument);
  return checker.getSignaturesOfType(checker.getTypeAtLocation(parent.expression), ts.SignatureKind.Call).some((signature) => {
    const parameter = signature.parameters[index];
    return parameter !== undefined && isFunctionType(checker, checker.getTypeOfSymbolAtLocation(parameter, argument));
  });
};

/**
 * Whether this is a list that is written in place, also through a constant. For
 * these, there is no need for the type. It takes TypeScript long to find for a
 * large list, and an icon package has thousands.
 */
const isList = (checker: ts.TypeChecker, expression: ts.Expression): boolean => {
  const node = unwrap(expression);
  if (ts.isArrayLiteralExpression(node)) return true;
  const variable = ts.isIdentifier(node) ? symbolOf(checker, node)?.valueDeclaration : undefined;
  return variable !== undefined && ts.isVariableDeclaration(variable) && !variable.type && variable.initializer !== undefined && ts.isArrayLiteralExpression(unwrap(variable.initializer)) && (ts.getCombinedNodeFlags(variable) & ts.NodeFlags.Const) !== 0;
};

/** Includes `any` and type parameters, for which it is not known. */
export const mayBeFunction = (context: Context, expression: ts.Expression): boolean => {
  const { checker } = context;
  if (isList(checker, expression)) return false;
  const isUnknown = (checker.getTypeAtLocation(expression).flags & (ts.TypeFlags.Any | ts.TypeFlags.Unknown)) !== 0;
  return isUnknown || isCallable(checker, expression) || isGeneric(checker, expression);
};

/**
 * The same for something that is passed on. Code that gets it can call it as `any`,
 * also if the type here does not tell that it is a function.
 */
const mayBePassedFunction = (context: Context, expression: ts.Expression, env?: Environment): boolean =>
  mayBeFunction(context, expression) || (!isList(context.checker, expression) && hidesFunction(context, expression, env)) || isHiddenCallback(context, expression);

/**
 * Whether something in JavaScript can be a function, although its type is `unknown` or
 * that of a text or number, because nothing checks what is put there.
 */
const isHiddenCallback = (context: Context, expression: ts.Expression): boolean =>
  isJavaScript(unwrap(expression).getSourceFile()) &&
  ((context.checker.getTypeAtLocation(expression).flags & ts.TypeFlags.Unknown) !== 0 || (isPrimitive(context.checker, expression) && mayHoldObject(context, expression)));

/** Whether it is known to be a function, although its type does not tell: `{ length: number }`. */
const hidesFunction = (context: Context, expression: ts.Expression, env?: Environment): boolean => {
  const node = unwrap(expression);
  if (ts.isObjectLiteralExpression(node) || ts.isArrayLiteralExpression(node) || ts.isNewExpression(node)) return false;
  const objects = ts.TypeFlags.Object | ts.TypeFlags.NonPrimitive | ts.TypeFlags.UnionOrIntersection;
  if (!(context.checker.getTypeAtLocation(expression).flags & objects) || isPrimitive(context.checker, expression)) return false;
  return all(evaluate(context, expression, env)).some(({ kind }) => kind === "function");
};

/** Whether its type is a type parameter that a function fits. */
const isGeneric = (checker: ts.TypeChecker, expression: ts.Expression): boolean => {
  const type = checker.getTypeAtLocation(expression);
  if (!(type.flags & ts.TypeFlags.Instantiable)) return false;
  const constraint = checker.getBaseConstraintOfType(type);
  return !constraint || (constraint.flags & (ts.TypeFlags.Any | ts.TypeFlags.Unknown | ts.TypeFlags.NonPrimitive)) !== 0 || (constraint.flags & ts.TypeFlags.Object) !== 0 && checker.getPropertiesOfType(constraint).length === 0;
};

export const isCallable = (checker: ts.TypeChecker, expression: ts.Expression): boolean => !isList(checker, expression) && isFunctionType(checker, checker.getTypeAtLocation(expression));

/** Whether a value of this type is a function, or can be one. The type `Function` has no signature. */
export const isFunctionType = (checker: ts.TypeChecker, type: ts.Type): boolean => {
  const known = functionTypes.get(type);
  if (known !== undefined) return known;
  const isFunction = findIsFunctionType(checker, type);
  functionTypes.set(type, isFunction);
  return isFunction;
};

const functionTypes = new WeakMap<ts.Type, boolean>();

const findIsFunctionType = (checker: ts.TypeChecker, type: ts.Type): boolean => {
  if (type.isUnion()) return type.types.some((part) => isFunctionType(checker, part));
  if (checker.getSignaturesOfType(type, ts.SignatureKind.Call).length > 0) return true;
  return type.symbol?.name === "Function" && type.symbol.declarations?.some((declaration) => /\/lib\.[^/]*\.d\.ts$/.test(declaration.getSourceFile().fileName)) === true;
};

/** Finds the functions with a body that an expression evaluates to. */
const resolveFunctions = (checker: ts.TypeChecker, expression: ts.Expression, seen: readonly ts.Symbol[] = []): ts.SignatureDeclaration[] => {
  const node = unwrap(expression);
  if (isFunctionLiteral(node)) return [node];
  if (!ts.isIdentifier(node) && !ts.isPropertyAccessExpression(node)) return [];
  const symbol = symbolOf(checker, node);
  return symbol ? functionsOfSymbol(checker, symbol, seen) : [];
};

/** The functions that a name can stand for. There are none if one of them is not known. */
export const functionsOfSymbol = (checker: ts.TypeChecker, symbol: ts.Symbol, seen: readonly ts.Symbol[] = []): ts.SignatureDeclaration[] => {
  // Variables can be defined in terms of each other while code is being edited.
  if (seen.includes(symbol)) return [];
  const found = new Set<ts.SignatureDeclaration>();
  // In JavaScript, `exports.f = ...` can be there more than once, such as for development and for production.
  for (const declaration of symbol.declarations ?? []) {
    // A getter gives a function, but is not that function.
    if (ts.isAccessor(declaration)) return [];
    if (ts.isFunctionLike(declaration) && bodyOf(declaration)) {
      found.add(declaration);
      continue;
    }
    if (ts.isClassLike(declaration)) return declaration.members.filter(ts.isConstructorDeclaration).filter(bodyOf);
    const value = initialValue(checker, declaration);
    // `this.run = this.run.bind(this)` gives the method that is there already.
    if (value && isBoundToItself(value, symbol.name) && symbol.declarations!.length > 1) continue;
    const definitions = value ? resolveFunctions(checker, value, [...seen, symbol]) : [];
    if (value && definitions.length === 0) return [];
    for (const definition of definitions) found.add(definition);
  }
  return [...found];
};

export const functionOfSymbol = (checker: ts.TypeChecker, symbol: ts.Symbol): ts.SignatureDeclaration | undefined => {
  const found = functionsOfSymbol(checker, symbol);
  return found.length === 1 ? found[0] : undefined;
};

/** The value that a declaration gives to a name, if the name cannot get another. */
export const initialValue = (checker: ts.TypeChecker, declaration: ts.Declaration): ts.Expression | undefined => {
  if (ts.isVariableDeclaration(declaration)) {
    // `function f() { ... } var f = ...`
    const isFunctionToo = declaration.initializer && checker.getSymbolAtLocation(declaration.name)?.declarations?.some(ts.isFunctionDeclaration);
    return declaration.initializer && (isFunctionToo || keepsInitialValue(checker, declaration)) ? unwrap(declaration.initializer) : undefined;
  }
  if (ts.isExportAssignment(declaration)) return unwrap(declaration.expression);
  if (ts.isSourceFile(declaration)) return undefined;
  // `module.exports = { f }` in JavaScript.
  if (ts.isPropertyAssignment(declaration) || ts.isShorthandPropertyAssignment(declaration)) {
    const exported = declaration.parent.parent;
    if (!ts.isBinaryExpression(exported) || exported.right !== declaration.parent || !isExports(exported.left)) return undefined;
    return ts.isPropertyAssignment(declaration) ? unwrap(declaration.initializer) : declaration.name;
  }
  // `exports.f = ...` and `module.exports = ...` in JavaScript.
  const assignment = ts.isBinaryExpression(declaration) ? declaration : declaration.parent;
  const isAssignment = ts.isBinaryExpression(assignment) && assignment.operatorToken.kind === ts.SyntaxKind.EqualsToken;
  return isAssignment && isJavaScript(declaration.getSourceFile()) ? unwrap(assignment.right) : undefined;
};

export const nameOf = (checker: ts.TypeChecker, declaration: ts.SignatureDeclaration): string => {
  const symbol = checker.getSymbolAtLocation(declaration.name ?? declaration);
  // Node.js declares its globals in `declare global`, browsers do not.
  if (symbol) return checker.getFullyQualifiedName(symbol).replace(/^global\./, "");
  // Constructors and call signatures have no name; use the type they belong to.
  const { parent } = declaration;
  // `declare var URL: { new (url: string): URL }`
  const isVariable = ts.isTypeLiteralNode(parent) && ts.isVariableDeclaration(parent.parent);
  if (!isVariable && !ts.isInterfaceDeclaration(parent) && !ts.isClassDeclaration(parent)) return "";
  const variable = isVariable ? checker.getSymbolAtLocation((parent.parent as ts.VariableDeclaration).name) : undefined;
  const name = isVariable ? (variable ? checker.getFullyQualifiedName(variable).replace(/^global\./, "") : "") : ((parent as ts.InterfaceDeclaration).name?.text ?? "");
  return ts.isConstructSignatureDeclaration(declaration) || ts.isConstructorDeclaration(declaration)
    ? `new ${name}`
    : name;
};
