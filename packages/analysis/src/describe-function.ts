/** Works out what a function does, in the form of an entry in an effect file. That is for a function that a person wrote a part of the entry for. */
import { createAnalyzer, type Effect } from "@pure-program/core";
import ts from "@pure-program/typescript";
import { builtinOf, effectsIn } from "./builtins.js";
import type { Place } from "./catalog.js";
import { calleeOf, calls, changes, evaluate, functionsInside, isCallable, keyOf, mayBeFunction, passesOn, resultKeyOf, type Target } from "./callees.js";
import type { Context } from "./context.js";
import { argumentAt, escapes, givenAt, insideAt, mutates as changing, parameterAt, toEntry, unite, type DeclaredEffect, type FunctionEffects, type FunctionValue, type ObjectEffects, type ParameterEffects, type Positions, type ValueEffects } from "./effects.js";
import { escapingFrom } from "./escapes.js";
import { isPrimitive, ownersOf } from "./ownership.js";
import { isAsync, argumentsOf, bodyOf, isIndirect, isWithin, returnedBy, type Call, addTo } from "./syntax.js";
import { isGenerator, mayReturnPromise } from "./errors.js";
import { canThrow } from "./throws.js";
import { createHost } from "./typescript-host.js";

const isUnknown = { effects: ["unknown"] } as const satisfies FunctionEffects;

export const createDescriber = (context: Context) => {
  const { host, idOf, reachedFrom } = createHost(context);
  const analyzer = createAnalyzer(host);
  const known = new Map<ts.SignatureDeclaration, FunctionEffects>();
  const entries = new WeakMap<FunctionEffects, FunctionEffects>();
  /** What was found about what they pass to their parameters. */
  const given = new Map<ts.ParameterDeclaration, Positions<ValueEffects>>();
  /** The functions of which the result is being described now. */
  const active = new Set<ts.SignatureDeclaration>();
  const contextFor = (node: ts.Node): Context => context.contextOf(node.getSourceFile());

  const effectsOf = (unit: ts.SignatureDeclaration): readonly Effect[] => {
    // The caller answers for what it passes: it may be changed or called, which is written down apart from this.
    const effects = new Set(analyzer.effectsOf(idOf(unit, { isCreated: true, isCalled: true, mayChange: true })));
    // An effect file cannot tell that a function is only known for texts and lists of those.
    const context = contextFor(unit);
    if (unit.parameters.some((parameter) => calls(context, unit, resultKeyOf(parameter)))) effects.add("unknown");
    if (effects.has("throws") && losesErrors(context, unit)) effects.add("unknown");
    return [...effects].sort();
  };

  /** Whether an error can come later than the call, and not through a promise that it returns. An effect file cannot tell that, and `try` around the call would seem to be enough. */
  const losesErrors = (context: Context, unit: ts.SignatureDeclaration): boolean =>
    isGenerator(unit) || analyzer.effectsOf(idOf(unit, { isCreated: true, isCalled: true, mayChange: true, isThrowCaught: true, isPromiseCaught: isAsync(unit) || mayReturnPromise(context.checker, unit) })).includes("throws");

  /**
   * Tells errors that are thrown right away apart from a promise that is rejected.
   * If both can happen, or none, `throws` in the list says so.
   */
  const withPromise = (unit: ts.SignatureDeclaration, entry: FunctionEffects): FunctionEffects => {
    const context = contextFor(unit);
    const { returns, ...others } = entry;
    const { promise: _, ...own }: ObjectEffects = typeof returns === "object" ? returns : returns === "new" ? { new: true } : {};
    const value = typeof returns !== "object" || returns.promise === undefined ? returns : Object.keys(own).length > 0 ? own : undefined;
    const plain: FunctionEffects = { ...others, ...(value !== undefined && { returns: value }) };
    if (!entry.effects.includes("throws") || entry.effects.includes("unknown") || isGenerator(unit) || !(isAsync(unit) || mayReturnPromise(context.checker, unit))) return plain;
    const can = (handled: { isThrowCaught?: boolean; isPromiseCaught?: boolean }): boolean => analyzer.effectsOf(idOf(unit, { isCreated: true, isCalled: true, mayChange: true, ...handled })).includes("throws");
    const [throws, rejects] = [can({ isPromiseCaught: true }), can({ isThrowCaught: true })];
    if (throws === rejects) return plain;
    return { ...plain, effects: throws ? entry.effects : entry.effects.filter((effect) => effect !== "throws"), returns: { ...own, promise: { effects: rejects ? ["throws"] : [] } } };
  };

  /** What a function does with its parameters. */
  const placesOf = (declaration: ts.SignatureDeclaration, names: readonly DeclaredEffect[]): FunctionEffects => {
    const context = contextFor(declaration);
    const at = (isMeant: (parameter: ts.ParameterDeclaration) => boolean): Place[] => declaration.parameters.flatMap((parameter, index) => (isMeant(parameter) ? [index] : []));
    const mutates: Place[] = [...at((parameter) => changes(context, declaration, parameter)), ...(changes(context, declaration, declaration) ? ["this" as const] : [])];
    const isInsideCalled = (parameter: ts.ParameterDeclaration): boolean => calls(context, declaration, keyOf(parameter, true));
    const called = at((parameter) => calls(context, declaration, keyOf(parameter, false)) || (parameter.dotDotDotToken !== undefined && isInsideCalled(parameter)));
    const calledInside = at(isInsideCalled);
    const isPassedOn = (parameter: ts.ParameterDeclaration, isInside: boolean): boolean => passesOn(context, declaration, parameter, isInside);
    const passedOn = at((parameter) => isPassedOn(parameter, false) || (parameter.dotDotDotToken !== undefined && isPassedOn(parameter, true)));
    const insidePassedOn = at((parameter) => isPassedOn(parameter, true));
    const rest = declaration.parameters.findIndex(({ dotDotDotToken }) => dotDotDotToken);
    return {
      effects: unite(names, mutates.map((place) => changing(argumentAt(place))), escapingFrom(context, declaration, reachedFrom(idOf(declaration, { isCreated: true, isCalled: true, mayChange: true })), names.filter((name) => typeof name === "string")).map((place) => escapes(argumentAt(place)))),
      params: paramsOf(called, calledInside, declaration.parameters.length, (place) => givenBy(declaration, declaration.parameters[place]!, passedOn.length + insidePassedOn.length > 0)),
      ...(passedOn.length > 0 && { passesOn: passedOn }),
      ...(insidePassedOn.length > 0 && { passesOnInside: insidePassedOn }),
      ...(rest >= 0 && { rest }),
    };
  };

  const isPlain = (declaration: ts.SignatureDeclaration): boolean =>
    !ts.isConstructorDeclaration(declaration) &&
    !("asteriskToken" in declaration && declaration.asteriskToken) &&
    !(ts.getCombinedModifierFlags(declaration) & ts.ModifierFlags.Async);

  /** What a function passes to one of its parameters when it calls that. Only functions matter. */
  const givenBy = (declaration: ts.SignatureDeclaration, parameter: ts.ParameterDeclaration, isAnyPassedOn: boolean): Positions<ValueEffects> => {
    const known = given.get(parameter);
    if (known) return known;
    // A function can pass itself to its callback, or a function that gets the same callback.
    given.set(parameter, { "*": isUnknownValue });
    const found = findGivenBy(declaration, parameter, isAnyPassedOn);
    given.set(parameter, found);
    return found;
  };

  const findGivenBy = (declaration: ts.SignatureDeclaration, parameter: ts.ParameterDeclaration, isAnyPassedOn: boolean): Positions<ValueEffects> => {
    const context = contextFor(declaration);
    const { checker } = context;
    const isMeant = (expression: ts.Expression): boolean => mayBeFunction(context, expression) && evaluate(context, expression).targets.some((target) => target.kind === "parameter" && target.declaration === parameter && !target.isInside);
    const found = new Map<string, ValueEffects[]>();
    const add = (place: string, ...values: ValueEffects[]): void => addTo(found, place, ...values);

    const visitCall = (call: Call): void => {
      const { targets } = calleeOf(context, call);
      const args = argumentsOf(call);
      if (targets.some((target) => target.kind === "parameter" && target.declaration === parameter && !target.isInside)) {
        // What comes from the caller is written down apart from this.
        const isFromCaller = (argument: ts.Expression): boolean => {
          const expression = ts.isSpreadElement(argument) ? argument.expression : argument;
          const inside = functionsInside(context, expression);
          return inside.length > 0 && inside.every(({ kind }) => kind === "parameter");
        };
        const spread = args.findIndex(ts.isSpreadElement);
        const isClear = isIndirect(call) ? args.slice(1).every(isFromCaller) : spread < 0 || args.slice(spread).every(isFromCaller);
        if (!isClear && isAnyPassedOn) add("*", isUnknownValue);
        if (isIndirect(call)) return;
        args.slice(0, spread < 0 ? undefined : spread).forEach((argument, index) => {
          if (!mayBeFunction(context, argument)) return;
          const passed = evaluate(context, argument);
          const all = [...passed.targets, ...passed.captured];
          const isUnclear = all.some(({ kind }) => kind === "unresolved");
          if (isUnclear && !isCallable(checker, argument)) {
            if (isAnyPassedOn) add(`${index}`, isUnknownValue);
          } else if (all.some(({ kind }) => kind !== "parameter" && kind !== "data")) add(`${index}`, ...all.map((target) => resultFor(declaration, target) ?? isUnknownValue));
        });
        return;
      }
      args.forEach((argument, index) => {
        if (ts.isSpreadElement(argument) || !isMeant(argument)) return;
        for (const target of targets) {
          if (target.kind !== "function") continue;
          const next = bodyOf(target.declaration) && !target.isBound && !isIndirect(call) ? target.declaration.parameters[index] : undefined;
          const entry = effectsIn(target.declaration);
          const passed = next ? givenBy(target.declaration, next, isAnyPassedOn) : ((entry && parameterAt(entry, index)?.params) ?? {});
          // The places in it are those of the other function.
          for (const [place, value] of Object.entries(passed) as [string, ValueEffects][]) add(place, dependsOnCall(value) ? isUnknownValue : value);
        }
      });
    };
    const visit = (node: ts.Node): void => {
      if (ts.isCallExpression(node) || ts.isNewExpression(node) || ts.isTaggedTemplateExpression(node)) visitCall(node);
      ts.forEachChild(node, visit);
    };
    const body = bodyOf(declaration);
    if (body) visit(body);
    return Object.fromEntries([...found].sort(([a], [b]) => (a < b ? -1 : 1)).map(([place, values]) => [place, mergeValues([...values, ...(place === "*" ? [] : (found.get("*") ?? []))]) ?? isUnknownValue]));
  };

  const ownerOfResult = (declaration: ts.SignatureDeclaration): "new" | "primitive" | Place | undefined => {
    if (!isPlain(declaration)) return undefined;
    const context = contextFor(declaration);
    const objects = returnedBy(declaration).filter((value) => !isPrimitive(context.checker, value));
    if (objects.length === 0) return "primitive";
    const owners = objects.map((value) => ownersOf(context, declaration, value));
    if (owners.includes(undefined)) return undefined;
    const [first, ...others] = new Set(owners.flatMap((sources) => [...sources!]));
    if (!first) return "new";
    if (others.length > 0) return undefined;
    if (first === declaration) return "this";
    const index = declaration.parameters.indexOf(first as ts.ParameterDeclaration);
    return index >= 0 ? index : undefined;
  };

  const returnsOf = (declaration: ts.SignatureDeclaration, result = resultOf(declaration)): Pick<FunctionEffects, "returns"> => {
    const returns = valueFrom(ownerOfResult(declaration), result);
    return returns === undefined ? {} : { returns };
  };

  /** For a function that returns functions, what those do. Undefined if that is not known. */
  const resultOf = (declaration: ts.SignatureDeclaration): FunctionValue | undefined => {
    // A function can return itself, or another one that returns it.
    if (!isPlain(declaration) || active.has(declaration)) return undefined;
    active.add(declaration);
    try {
      return findResult(declaration);
    } finally {
      active.delete(declaration);
    }
  };

  const findResult = (declaration: ts.SignatureDeclaration): FunctionValue | undefined => {
    const context = contextFor(declaration);
    const values = returnedBy(declaration).map((expression) => evaluate(context, expression));
    const results: FunctionValue[] = [];
    for (const target of values.flatMap(({ targets, captured }) => [...targets, ...captured])) {
      const result = resultFor(declaration, target);
      if (!result) return undefined;
      results.push(result);
    }
    return results.length > 0 ? merge(results) : undefined;
  };

  const resultFor = (outer: ts.SignatureDeclaration, target: Target): FunctionValue | undefined => {
    if (target.kind === "pure" || target.kind === "data") return { effects: [] };
    if (target.kind === "parameter") {
      const index = outer.parameters.indexOf(target.declaration);
      return index >= 0 && !target.isElement && !target.isFromResult ? { effects: [], [target.isInside ? "keepsInside" : "keeps"]: [index] } : undefined;
    }
    if (target.kind !== "function" || target.isBound) return undefined;
    const { declaration } = target;
    if (!bodyOf(declaration)) return described(declaration);
    const isInside = isWithin(declaration, outer);
    // It could hold something else that was passed to the function around it.
    if (!isInside && ts.findAncestor(declaration.parent, ts.isFunctionLike) && !target.isCreated) return undefined;
    const keptAt = (isInsideKept: boolean): Place[] =>
      outer.parameters.flatMap((parameter, index) => {
        const key = keyOf(parameter, isInsideKept || parameter.dotDotDotToken !== undefined);
        const isKept = (inner: ts.SignatureDeclaration): boolean =>
          calls(contextFor(declaration), inner, key) || passesOn(contextFor(declaration), inner, parameter, isInsideKept || parameter.dotDotDotToken !== undefined);
        return isInside && functionsIn(declaration).some(isKept) ? [index] : [];
      });
    const [keeps, keepsInside] = [keptAt(false), keptAt(true)];
    const inner = resultOf(declaration);
    return {
      ...placesOf(declaration, analyzer.effectsOf(idOf(declaration, { isCreated: true, isCalled: true, mayChange: true }))),
      ...returnsOf(declaration, returnedBy(declaration).every((value) => ts.isFunctionLike(value)) ? inner : undefined),
      ...(keeps.length > 0 && { keeps }),
      ...(keepsInside.length > 0 && { keepsInside }),
    };
  };

  /** For a function without source, such as one of JavaScript itself. */
  const described = (declaration: ts.SignatureDeclaration): FunctionEffects => {
    const known = effectsIn(declaration);
    if (known) return known;
    const builtin = builtinOf(context, declaration);
    if (!builtin || builtin.implicit) return isUnknown;
    const { effects, mutates = [], stores = [], calls = [], later = [], rest, returns } = builtin;
    return {
      effects: unite(effects, canThrow(context, builtin) ? ["throws"] : [], mutates.map((place) => changing(argumentAt(place))), (mutates.length > 0 ? stores : []).map((place) => escapes(argumentAt(place)))),
      params: paramsOf([...calls, ...later]),
      ...(rest !== undefined && { rest }),
      ...(returns !== undefined && returns !== "inside" && returns !== "callback" && { returns: valueFrom(returns)! }),
    };
  };

  const describeFunction = (declaration: ts.SignatureDeclaration): FunctionEffects => {
    let found = known.get(declaration);
    if (!found) {
      // Functions can return each other.
      known.set(declaration, isUnknown);
      found = bodyOf(declaration)
        ? withPromise(declaration, { ...placesOf(declaration, effectsOf(declaration)), ...returnsOf(declaration) })
        : described(declaration);
      known.set(declaration, found);
    }
    return found;
  };

  /** What a function does that a person wrote about. Undefined if its code cannot be read. */
  const describeValue = (targets: readonly Target[]): FunctionEffects | undefined => {
    const parts = targets.flatMap((target) => (target.kind === "function" && !target.isBound && !target.env && bodyOf(target.declaration) ? [describeFunction(target.declaration)] : []));
    const [first] = parts;
    if (!first || parts.length < targets.length) return undefined;
    const known = parts.length === 1 ? entries.get(first) : undefined;
    const entry = known ?? toEntry(merge(parts));
    // For the same function, it is the same object.
    if (parts.length === 1) entries.set(first, entry);
    return entry;
  };

  return { describeValue };
};

const functionsIn = (declaration: ts.SignatureDeclaration): ts.SignatureDeclaration[] => {
  const found: ts.SignatureDeclaration[] = [];
  const visit = (node: ts.Node): void => {
    if (ts.isFunctionLike(node) && bodyOf(node)) found.push(node);
    ts.forEachChild(node, visit);
  };
  visit(declaration);
  return found;
};

const LATER = { runs: "later" } as const;
const isUnknownValue: FunctionValue = { effects: ["unknown"] };

const dependsOnCall = (value: ValueEffects): boolean => typeof value === "object" && (value.param !== undefined || value.keeps !== undefined || value.keepsInside !== undefined);

/** What a function returns, from whose object that is and what calling it does. */
const valueFrom = (owner: "new" | "primitive" | Place | undefined, result?: FunctionValue): ValueEffects | undefined => {
  if (owner === "primitive" || owner === undefined) return owner ?? result;
  if (owner === "new") return result ? { new: true, ...result } : owner;
  const { effects = ["unknown"], keeps = [], ...others }: Partial<FunctionValue> = result ?? {};
  const isItself = effects.length === 0 && keeps.length === 1 && keeps[0] === owner && Object.keys(others).length === 0;
  return { param: owner, ...(!isItself && { ...result, effects }) };
};

/** For a function that calls what it gets at these places, and nothing else. `count` is the number of parameters. */
const paramsOf = (called: readonly Place[], calledInside: readonly Place[] = [], count = Infinity, givenAt?: (place: number) => Positions<ValueEffects>): Positions<ParameterEffects> => {
  const places = [...new Set([...called, ...calledInside])].filter((place) => place !== "this").sort((a, b) => a - b);
  const params = places.map((place): [number, ParameterEffects] => {
    const given = called.includes(place) ? (givenAt?.(place) ?? {}) : {};
    return [place, { runs: called.includes(place) ? "now" : "later", ...(Object.keys(given).length > 0 && { params: given }), ...(calledInside.includes(place) && { inside: INSIDE }) }];
  });
  return { ...Object.fromEntries(params), ...((places.length === 0 || places.length < count) && { "*": LATER }) };
};

const INSIDE = { "*": { runs: "now" } } as const;

const placesIn = (all: readonly (Positions<unknown> | undefined)[]): string[] => [...new Set(all.flatMap((positions = {}) => Object.keys(positions)))];

const mergeParams = (all: readonly FunctionEffects[]): Positions<ParameterEffects> => {
  const params = placesIn(all.map(({ params }) => params)).filter((key) => key !== "*").map(Number).map((place): [number, ParameterEffects] => {
    const found = all.map((entry) => parameterAt(entry, place));
    const isLater = found.every((parameter) => parameter?.runs === "later");
    // One that says nothing about what it passes can pass anything.
    const given = placesIn(found.map((parameter) => parameter?.params)).flatMap((key): [string, ValueEffects][] => {
      const values = found.map((parameter) => parameter && (key === "*" ? parameter.params?.["*"] : givenAt(parameter, Number(key))));
      return [[key, (values.every((value) => value !== undefined) ? mergeValues(values) : undefined) ?? isUnknownValue]];
    });
    const isInsideRun = found.some((parameter) => insideAt(parameter?.inside, undefined)?.runs === "now");
    return [place, { runs: isLater ? "later" : "now", ...(given.length > 0 && { params: Object.fromEntries(given) }), ...(isInsideRun && { inside: INSIDE }) }];
  });
  return { ...Object.fromEntries(params), ...(all.every(({ params = {} }) => "*" in params) && { "*": LATER }) };
};

/** A value that can be any of these. Undefined if that does not say anything. */
const mergeValues = (values: readonly ValueEffects[]): ValueEffects | undefined => {
  const [first, ...others] = values;
  if (first === undefined || others.every((value) => JSON.stringify(value) === JSON.stringify(first))) return first;
  // Whether the promise can be rejected is worked out for the caller as a whole, or else both can happen.
  const [plain, promises] = [values.map(withoutPromise), values.flatMap((value) => (typeof value === "object" && value.promise ? [value.promise] : []))];
  if (promises.length > 0) {
    const merged = plain.every((value) => value !== undefined) ? mergeValues(plain) : undefined;
    const effects = promises.length < values.length || promises.some(({ effects }) => effects.length > 0) ? (["throws"] as const) : [];
    return { ...(merged === "new" ? { new: true } : typeof merged === "object" ? merged : {}), promise: { effects } };
  }
  if (values.some((value) => typeof value !== "object")) return undefined;
  const functions = (values as readonly ObjectEffects[]).map((value): FunctionValue => ({ ...value, ...(value.effects ? { effects: value.effects } : value.param !== undefined ? { effects: [], keeps: [value.param] } : isUnknownValue) }));
  const { new: _, param: __, inside: ___, ...entry } = merge(functions);
  const isSame = functions.every(({ param }) => param === functions[0]!.param);
  return { ...(functions[0]!.param !== undefined && isSame && { param: functions[0]!.param }), ...(functions.every((value) => value.new) && { new: true }), ...entry };
};

const withoutPromise = (value: ValueEffects): ValueEffects | undefined => {
  if (typeof value !== "object" || !value.promise) return value;
  const { promise: _, ...others } = value;
  return Object.keys(others).length > 0 ? others : undefined;
};

/** What a function does that can be any of these. */
const merge = (all: readonly FunctionValue[]): FunctionValue => {
  const [first, ...others] = all;
  if (!first || others.length === 0) return first ?? isUnknownValue;
  const places = (key: "passesOn" | "passesOnInside" | "keeps" | "keepsInside") => {
    const found = [...new Set(all.flatMap((effects) => effects[key] ?? []))].sort();
    return found.length > 0 && { [key]: found };
  };
  const rests = new Set(all.flatMap(({ rest }) => rest ?? []));
  const values = all.map(({ returns }) => returns);
  const returns = values.every((value) => value !== undefined) ? mergeValues(values) : undefined;
  const [rest] = rests;
  return {
    effects: unite(...all.map(({ effects }) => effects), rests.size > 1 ? ["unknown"] : []),
    ...(all.every(({ params }) => params) && { params: mergeParams(all) }),
    ...places("passesOn"),
    ...places("passesOnInside"),
    ...(rest !== undefined && { rest }),
    ...(returns !== undefined && { returns }),
    ...places("keeps"),
    ...places("keepsInside"),
  };
};
