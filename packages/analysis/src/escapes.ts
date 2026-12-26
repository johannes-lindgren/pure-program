/**
 * Finds out which of the objects that a function gets are kept after the call: by
 * a variable outside, by a field of `this`, or by another argument. If it is not
 * clear where an object goes, it counts as kept.
 *
 * Returning an object is not keeping it. Neither is passing it to a function of the
 * caller, or using it in a function that runs later, such as the callback of a
 * timer: what that does is a part of the effects already.
 */
import { isAction, type Effect } from "@pure-program/core";
import ts from "@pure-program/typescript";
import { builtinIn, builtinOf, isAt, objectsAt } from "./builtins.js";
import type { Builtin, Place } from "./catalog.js";
import { calleeOf, evaluate, isRunInPlace, listChangedBy, mayBeFunction, passedAt } from "./callees.js";
import type { Context } from "./context.js";
import { argumentAt, keepsOutside, mutates as changing } from "./effects.js";
import { isDeferred, isPrimitive, objectOfCall, ownersOf, type Source } from "./ownership.js";
import { argumentsOf, assignmentTargets, bodyOf, isIndirect, isPropertyOrElement, isWithin, returnedBy, rootOf, symbolOf, unwrap, type Call } from "./syntax.js";
import { isThisOf, parameterAround } from "./tags.js";
import { isOutOfTime } from "./time-limit.js";

/** Where an object is kept: in another argument, in `this`, for which the function stands, or anywhere else. */
type Goal = Source | "outside";

interface Flow {
  /** For each argument that is kept, where that is, and what in the code keeps it. */
  kept: ReadonlyMap<Source, ReadonlyMap<Goal, ReadonlySet<ts.Node>>>;
  /** The arguments that can be in what it returns. */
  returned: ReadonlySet<Source>;
}

const NOTHING: Flow = { kept: new Map(), returned: new Set() };

const flows = new WeakMap<ts.SignatureDeclaration, Flow>();

/** Functions can call each other. So this starts with nothing, and looks again until nothing new is found. */
const flowOf = (context: Context, declaration: ts.SignatureDeclaration): Flow => {
  const known = flows.get(declaration);
  if (known) return known;
  const found = new Map<ts.SignatureDeclaration, Flow>();
  let isSame: boolean;
  do {
    isSame = true;
    const seen = new Set<ts.SignatureDeclaration>();
    const visit = (context: Context, declaration: ts.SignatureDeclaration): Flow => {
      const known = flows.get(declaration);
      if (known) return known;
      const before = found.get(declaration) ?? NOTHING;
      if (seen.has(declaration)) return before;
      seen.add(declaration);
      const flow = findFlow(context.contextOf(declaration.getSourceFile()), declaration, visit);
      if (sizeOf(flow) !== sizeOf(before)) isSame = false;
      found.set(declaration, flow);
      return flow;
    };
    visit(context, declaration);
  } while (!isSame && !isOutOfTime());
  // Without enough time, the function is unknown, which includes this.
  if (!isOutOfTime()) for (const [function_, flow] of found) flows.set(function_, flow);
  return found.get(declaration)!;
};

/** It only ever grows. */
const sizeOf = ({ kept, returned }: Flow): number => [...kept.values()].reduce((sum, goals) => sum + goals.size, returned.size);

type Visit = (context: Context, declaration: ts.SignatureDeclaration) => Flow;

const findFlow = (context: Context, declaration: ts.SignatureDeclaration, visit: Visit): Flow => {
  const body = bodyOf(declaration);
  if (!body) return NOTHING;
  const { checker } = context;
  const kept = new Map<Source, Map<Goal, Set<ts.Node>>>();
  const returned = new Set<Source>();
  /** The arguments that can be in each variable, and in `this`, for which the function stands. */
  const holders = new Map<ts.Node, Set<Source>>();
  let isSame = true;
  /** The answers so far, which count until a variable holds something new. Without these, `f(g(h(x)))` would take forever. */
  let held = new Map<ts.Node, ReadonlySet<Source>>();

  const add = (variable: ts.Node, sources: Iterable<Source>): void => {
    const known = holders.get(variable) ?? new Set();
    holders.set(variable, known);
    for (const source of sources) {
      if (known.has(source)) continue;
      known.add(source);
      isSame = false;
      held = new Map();
    }
  };
  const addAll = (name: ts.Node, sources: ReadonlySet<Source>): void => {
    if (sources.size === 0) return;
    if (ts.isIdentifier(name)) add(name.parent, sources);
    else if (ts.isObjectBindingPattern(name) || ts.isArrayBindingPattern(name)) for (const element of name.elements) if (ts.isBindingElement(element)) addAll(element.name, sources);
  };
  const keep = (sources: ReadonlySet<Source>, goal: Goal, site: ts.Node): void => {
    for (const source of sources) {
      // An object that holds itself is not kept by anything else.
      if (source === goal) continue;
      const goals = kept.get(source) ?? new Map<Goal, Set<ts.Node>>();
      kept.set(source, goals);
      goals.set(goal, (goals.get(goal) ?? new Set()).add(site));
    }
  };

  const variablesIn = (expression: ts.Node): ts.Node[] => {
    const found: ts.Node[] = [];
    const look = (node: ts.Node): void => {
      if (node.kind === ts.SyntaxKind.ThisKeyword && isThisOf(node, declaration)) found.push(declaration);
      if (ts.isIdentifier(node)) {
        const variable = variableOf(context, node);
        if (variable && isWithin(variable, declaration)) found.push(variable);
      }
      ts.forEachChild(node, look);
    };
    look(expression);
    return found;
  };

  /** The arguments that a value can be, or can lead to. */
  const heldBy = (expression: ts.Expression): ReadonlySet<Source> => {
    const node = unwrap(expression);
    const known = held.get(node);
    if (known) return known;
    const found = findHeldBy(node);
    held.set(node, found);
    return found;
  };

  const findHeldBy = (node: ts.Expression): ReadonlySet<Source> => {
    if (isPrimitive(checker, node)) return NONE;
    if (ts.isIdentifier(node)) {
      if (node.text === "arguments" && !declaration.parameters.some(({ name }) => name.getText() === "arguments")) return new Set(declaration.parameters);
      const variable = variableOf(context, node);
      return (variable && holders.get(variable)) ?? NONE;
    }
    if (node.kind === ts.SyntaxKind.ThisKeyword || node.kind === ts.SyntaxKind.SuperKeyword) return isThisOf(node, declaration) ? holders.get(declaration)! : NONE;
    if (isPropertyOrElement(node)) return heldBy(node.expression);
    if (ts.isConditionalExpression(node)) return union([heldBy(node.whenTrue), heldBy(node.whenFalse)]);
    if (ts.isBinaryExpression(node)) {
      const { kind } = node.operatorToken;
      if (kind === ts.SyntaxKind.CommaToken || kind === ts.SyntaxKind.EqualsToken) return heldBy(node.right);
      // The others give a text or a number.
      return givesOperand(kind) ? union([heldBy(node.left), heldBy(node.right)]) : NONE;
    }
    if (ts.isCallExpression(node) || ts.isNewExpression(node) || ts.isTaggedTemplateExpression(node)) return heldByResult(node);
    if (ts.isFunctionLike(node) || ts.isClassLike(node)) return heldInside(node);
    return union(partsOf(node).map(heldBy));
  };

  /** What a function or a class can use, although it was not passed to it. */
  const heldInside = (node: ts.Node): ReadonlySet<Source> => union([...new Set(variablesIn(node))].filter((variable) => !isWithin(variable, node)).map((variable) => holders.get(variable) ?? NONE));

  const passedTo = (call: Call): ReadonlySet<Source> => {
    const receiver = objectOfCall(call);
    return union([...(receiver ? [receiver] : []), ...argumentsOf(call)].map(heldBy));
  };

  /** What goes in at one place of a call. If that is not clear, it is everything. */
  const passedFor = (call: Call, called: ts.SignatureDeclaration, source: Source, isBound = false): { held: ReadonlySet<Source>; objects: readonly ts.Expression[] | undefined } => {
    const receiver = objectOfCall(call);
    const objects = isBound ? undefined : source === called ? (receiver ? [receiver] : undefined) : passedAt(call, called.parameters.indexOf(source as ts.ParameterDeclaration));
    return { held: objects ? union(objects.map(heldBy)) : union([passedTo(call), heldBy(calleeIn(call))]), objects };
  };

  const heldByResult = (call: Call): ReadonlySet<Source> => {
    const callee = calleeIn(call);
    const all = union([passedTo(call), isPropertyOrElement(unwrap(callee)) ? NONE : heldBy(callee)]);
    if (all.size === 0) return all;
    return union(
      calleeOf(context, call).targets.map((target) => {
        if (target.kind !== "function") return all;
        const { declaration: called, isBound } = target;
        if (!bodyOf(called)) {
          const builtin = builtinIn(context, call, called);
          if (builtin?.returns === "primitive") return NONE;
          // A new list with nothing but numbers does not hold what it was made from.
          return builtin && !builtin.described && builtin.returns === "new" && (hasOnlyPrimitives(checker, call) || !(builtin.shares || builtin.stores || builtin.calls)) ? NONE : all;
        }
        if (ts.isNewExpression(call) || isDeferred(called) || isWithin(called, declaration)) return all;
        return union([...visit(context, called).returned].map((source) => passedFor(call, called, source, isBound).held));
      }),
    );
  };

  /** Puts something in an object. */
  const store = (sources: ReadonlySet<Source>, object: ts.Expression | undefined, site: ts.Node): void => {
    if (sources.size === 0) return;
    if (!object) return keep(sources, "outside", site);
    // What holds that object, or is another name for it, leads to this too.
    for (const variable of linkedTo(variablesIn(object))) add(variable, sources);
    const node = unwrap(object);
    // In a constructor, this is a part of the object that it makes.
    if (node.kind === ts.SyntaxKind.SuperKeyword || (node.kind === ts.SyntaxKind.ThisKeyword && isThisOf(node, declaration))) return keep(sources, declaration, site);
    const owners = ownersOf(context, declaration, object);
    if (!owners) {
      const root = rootOf(object);
      const isInThis = root.kind === ts.SyntaxKind.ThisKeyword && isThisOf(root, declaration);
      return keep(sources, isInThis ? declaration : (parameterAround(context, declaration, object) ?? "outside"), site);
    }
    for (const owner of owners) keep(sources, owner === declaration || owner.parent === declaration ? owner : "outside", site);
  };

  const assign = (target: ts.Expression, sources: ReadonlySet<Source>, site: ts.Node): void => {
    const place = unwrap(target);
    if (isPropertyOrElement(place)) return store(sources, place.expression, site);
    const variable = ts.isIdentifier(place) ? variableOf(context, place) : undefined;
    if (variable && isWithin(variable, declaration)) add(variable, sources);
    else keep(sources, "outside", site);
  };

  const visitCall = (call: Call): void => {
    const all = passedTo(call);
    const { targets } = calleeOf(context, call);
    for (const target of targets) {
      const list = target.kind === "data" ? listChangedBy(call) : undefined;
      if (list) store(union(argumentsOf(call).map(heldBy)), list, call);
      if (target.kind !== "function") continue;
      const { declaration: called, isBound } = target;
      const builtin = bodyOf(called) ? undefined : builtinIn(context, call, called);
      if (builtin) keepWithBuiltin(call, builtin, isBound);
      if (!bodyOf(called)) continue;
      if (isWithin(called, declaration)) {
        // Its code is a part of this function.
        for (const parameter of called.parameters) addAll(parameter.name, passedFor(call, called, parameter, isBound).held);
        continue;
      }
      if (all.size === 0 && !isBound) continue;
      for (const [source, goals] of visit(context, called).kept) {
        const { held } = passedFor(call, called, source, isBound);
        for (const goal of goals.keys()) {
          if (goal === "outside" || isBound) keep(held, "outside", call);
          // The object that `new` makes holds what it got.
          else if (goal === called && ts.isNewExpression(call)) continue;
          else if (goal === called && ts.isCallExpression(call) && call.expression.kind === ts.SyntaxKind.SuperKeyword) store(held, call.expression, call);
          else for (const object of passedFor(call, called, goal).objects ?? [undefined]) store(held, object, call);
        }
      }
    }
    if (all.size > 0) for (const argument of argumentsOf(call)) keepWithCallback(argument, all);
  };

  const keepWithBuiltin = (call: Call, builtin: Builtin, isBound = false): void => {
    const { stores = [], escapes = [], mutates = [], rest } = builtin;
    if (stores.length + escapes.length === 0) return;
    const isClear = !isBound && !isIndirect(call) && !argumentsOf(call).some(ts.isSpreadElement);
    const held = isClear ? union([...stores.length > 0 ? argumentsOf(call).filter((_, index) => isAt(builtin, index, stores)) : [], ...objectsAt(call, escapes, rest).flatMap((object) => object ?? [])].map(heldBy)) : union([passedTo(call), heldBy(calleeIn(call))]);
    if (held.size === 0) return;
    if (escapes.length > 0 && keepsOutside(builtin.described ?? { effects: [...builtin.effects, ...mutates.map((place) => changing(argumentAt(place)))] })) keep(held, "outside", call);
    for (const object of isBound ? [undefined] : objectsAt(call, mutates, rest)) store(held, object, call);
  };

  /** For `items.forEach(remember)`: it is not known what the callback gets, so that can be everything that is passed along with it. */
  const keepWithCallback = (argument: ts.Expression, all: ReadonlySet<Source>): void => {
    const expression = ts.isSpreadElement(argument) ? argument.expression : argument;
    if (!mayBeFunction(context, expression)) return;
    const { targets, captured } = evaluate(context, expression);
    for (const target of [...targets, ...captured]) {
      if (target.kind !== "function") continue;
      const { declaration: called } = target;
      if (isWithin(called, declaration)) for (const parameter of called.parameters) addAll(parameter.name, all);
      else if (bodyOf(called) ? visit(context, called).kept.size > 0 : isKeeping(context, called)) keep(all, "outside", argument);
    }
  };

  const visitNode = (node: ts.Node): void => {
    if (ts.isVariableDeclaration(node) && node.initializer) addAll(node.name, heldBy(node.initializer));
    if (ts.isParameter(node) && node.initializer) addAll(node.name, heldBy(node.initializer));
    if (ts.isBindingElement(node) && node.initializer) addAll(node.name, heldBy(node.initializer));
    if (ts.isForOfStatement(node)) {
      const held = heldBy(node.expression);
      if (ts.isVariableDeclarationList(node.initializer)) for (const { name } of node.initializer.declarations) addAll(name, held);
    }
    // An error is thrown to whoever catches it, which can be this function.
    if (ts.isCatchClause(node) && node.variableDeclaration) addAll(node.variableDeclaration.name, union(thrown.map(heldBy)));
    if ((ts.isFunctionDeclaration(node) || ts.isClassDeclaration(node)) && node !== declaration) add(node, heldInside(node));
    if (ts.isCallExpression(node) || ts.isNewExpression(node) || ts.isTaggedTemplateExpression(node)) visitCall(node);
    const targets = assignmentTargets(node);
    if (targets.length > 0) {
      const value = ts.isBinaryExpression(node) ? (node.operatorToken.kind === ts.SyntaxKind.EqualsToken || givesOperand(node.operatorToken.kind) ? node.right : undefined) : ts.isForOfStatement(node) ? node.expression : undefined;
      const held = value ? heldBy(value) : NONE;
      for (const target of targets) assign(target, held, node);
    }
  };

  // Not everything matters, and this goes through it more than once.
  const nodes: ts.Node[] = [];
  const thrown: ts.Expression[] = [];
  const collect = (node: ts.Node): void => {
    if (ts.isTypeNode(node)) return;
    if (ts.isThrowStatement(node)) thrown.push(node.expression);
    nodes.push(node);
    ts.forEachChild(node, collect);
  };
  for (const parameter of declaration.parameters) collect(parameter);
  collect(body);

  const links = linksIn(context, declaration);
  const linkedTo = (variables: readonly ts.Node[]): ReadonlySet<ts.Node> => new Set([...variables.filter((variable) => variable === declaration), ...connected(links(), variables.filter((variable) => variable !== declaration))]);

  add(declaration, [declaration]);
  for (const parameter of declaration.parameters) addAll(parameter.name, new Set([parameter]));
  do {
    isSame = true;
    for (const node of nodes) visitNode(node);
  } while (!isSame && !isOutOfTime());
  for (const expression of returnedBy(declaration)) for (const source of heldBy(expression)) returned.add(source);
  // A constructor returns `this`, and what it puts there is a part of that.
  if (ts.isConstructorDeclaration(declaration)) {
    for (const [source, goals] of kept) if (goals.delete(declaration) && goals.size === 0) kept.delete(source);
    kept.delete(declaration);
  }
  return { kept, returned };
};

const NONE: ReadonlySet<Source> = new Set();

/** Whether the result of an operator can be one of the objects next to it, as with `??` and `??=`. */
const givesOperand = (kind: ts.SyntaxKind): boolean =>
  [ts.SyntaxKind.BarBarToken, ts.SyntaxKind.AmpersandAmpersandToken, ts.SyntaxKind.QuestionQuestionToken, ts.SyntaxKind.BarBarEqualsToken, ts.SyntaxKind.AmpersandAmpersandEqualsToken, ts.SyntaxKind.QuestionQuestionEqualsToken].includes(kind);

const union = (sets: readonly ReadonlySet<Source>[]): ReadonlySet<Source> => {
  const [first, ...others] = sets.filter(({ size }) => size > 0);
  return others.length === 0 ? (first ?? NONE) : new Set([...first!, ...others.flatMap((set) => [...set])]);
};

const calleeIn = (call: Call): ts.Expression => (ts.isTaggedTemplateExpression(call) ? call.tag : call.expression);

const variableOf = ({ checker }: Context, node: ts.Identifier): ts.Declaration | undefined => {
  const symbol = ts.isShorthandPropertyAssignment(node.parent) && node.parent.name === node ? checker.getShorthandAssignmentValueSymbol(node.parent) : symbolOf(checker, node);
  return symbol?.valueDeclaration;
};

/** The expressions right inside of a value, such as those in a list. */
const partsOf = (node: ts.Node): ts.Expression[] => {
  const found: ts.Expression[] = [];
  ts.forEachChild(node, (child) => {
    if (ts.isShorthandPropertyAssignment(child)) found.push(child.name);
    else if (ts.isPropertyAssignment(child)) found.push(child.initializer);
    else if (ts.isSpreadAssignment(child)) found.push(child.expression);
    // A method, which can use everything around it.
    else if (ts.isFunctionLike(child)) found.push(child as unknown as ts.Expression);
    else if (ts.isExpression(child)) found.push(child);
    else found.push(...partsOf(child));
  });
  return found;
};

const hasOnlyPrimitives = (checker: ts.TypeChecker, list: ts.Expression): boolean => {
  const type = checker.getTypeAtLocation(list);
  if (!checker.isArrayType(type) && !checker.isTupleType(type)) return false;
  const { Any, Unknown, Never, Object: IsObject, NonPrimitive, Instantiable } = ts.TypeFlags;
  const mayBeObject = (type: ts.Type): boolean => (type.isUnionOrIntersection() ? type.types.some(mayBeObject) : (type.flags & (Any | Unknown | Never | IsObject | NonPrimitive | Instantiable)) !== 0);
  return !checker.getTypeArguments(type as ts.TypeReference).some(mayBeObject);
};

/** Whether a function without code, such as `push`, keeps something that it gets. */
const isKeeping = (context: Context, declaration: ts.SignatureDeclaration): boolean => {
  const { stores = [], escapes = [] } = builtinOf(context, declaration) ?? {};
  return stores.length + escapes.length > 0;
};

/**
 * What of a function's arguments is kept after the call, with what in the code
 * keeps it. Only the functions that it can run count, and without an effect on
 * anything outside, it can only be kept by the arguments.
 */
export const keptBy = (context: Context, declaration: ts.SignatureDeclaration, reached: readonly ts.Node[], effects: readonly Effect[]): ReadonlyMap<Source, ts.Node> => {
  const hasOutside = effects.some(isAction);
  const run = new Set(reached);
  const isRun = (site: ts.Node): boolean => {
    const around = ts.findAncestor(site, ts.isFunctionLike);
    return around === undefined || around === declaration || run.has(around) || isRunInPlace(around);
  };
  const found = new Map<Source, ts.Node>();
  for (const [source, goals] of flowOf(context, declaration).kept) {
    const site = [...goals].filter(([goal]) => goal !== "outside" || hasOutside).flatMap(([, sites]) => [...sites]).find(isRun);
    if (site) found.set(source, site);
  }
  return found;
};

/** The same as places, for an effect file. */
export const escapingFrom = (context: Context, declaration: ts.SignatureDeclaration, reached: readonly ts.Node[], effects: readonly Effect[]): Place[] =>
  [...keptBy(context, declaration, reached, effects).keys()].map((source) => (source === declaration ? "this" : declaration.parameters.indexOf(source as ts.ParameterDeclaration)));

interface Leaks {
  /** The variables that can lead to an object that is kept by something outside. */
  variables: ReadonlySet<ts.Node>;
  site: ts.Node;
}

const leaks = new WeakMap<ts.SignatureDeclaration, readonly Leaks[]>();

/**
 * Whether something outside may keep an object by the time that a function
 * changes it. Then others notice the change, although the function created the
 * object. This is about functions of which only an entry tells that they keep
 * what they get. All others have a side effect in any case.
 */
export const hasEscapedBefore = (context: Context, declaration: ts.SignatureDeclaration, object: ts.Expression): boolean => {
  const all = leaks.get(declaration) ?? findLeaks(context, declaration);
  leaks.set(declaration, all);
  if (all.length === 0) return false;
  const variables = mentionedIn(context, declaration, object);
  return all.some((leak) => variables.some((variable) => leak.variables.has(variable)) && !isBefore(object, leak.site, declaration, leak.variables));
};

/** The variables of a function that something uses, other than for what is in them that cannot be changed. */
const mentionedIn = (context: Context, declaration: ts.SignatureDeclaration, whole: ts.Node): ts.Node[] => {
  const found: ts.Node[] = [];
  const look = (node: ts.Node): void => {
    if (ts.isTypeNode(node)) return;
    if (node !== whole && ts.isExpression(node) && isPropertyOrElement(node) && isPrimitive(context.checker, node)) return;
    if (ts.isIdentifier(node)) {
      const variable = variableOf(context, node);
      if (variable && isWithin(variable, declaration) && !isPrimitive(context.checker, node)) found.push(variable);
    }
    ts.forEachChild(node, look);
  };
  look(whole);
  return found;
};

/** The variables that can lead to the same object, because of one place in the code: `const same = item`, or `list.push(item)`. */
const linksIn = (context: Context, declaration: ts.SignatureDeclaration): (() => readonly ts.Node[][]) => {
  let found: ts.Node[][] | undefined;
  return () => {
    if (found) return found;
    const links: ts.Node[][] = [];
    const look = (node: ts.Node): void => {
      if (ts.isTypeNode(node)) return;
      if (ts.isForOfStatement(node)) links.push([...mentionedIn(context, declaration, node.initializer), ...mentionedIn(context, declaration, node.expression)]);
      else if (ts.isVariableDeclaration(node) || ts.isCallExpression(node) || ts.isNewExpression(node) || assignmentTargets(node).length > 0) links.push(mentionedIn(context, declaration, node));
      ts.forEachChild(node, look);
    };
    look(declaration);
    return (found = links.filter((link) => link.length > 1));
  };
};

const groups = new WeakMap<readonly ts.Node[][], ReadonlyMap<ts.Node, ReadonlySet<ts.Node>>>();

/** For each variable, all that are linked to it, also through others. */
const groupsOf = (links: readonly ts.Node[][]): ReadonlyMap<ts.Node, ReadonlySet<ts.Node>> => {
  const known = groups.get(links);
  if (known) return known;
  const found = new Map<ts.Node, Set<ts.Node>>();
  for (const link of links) {
    const [largest, ...others] = [...new Set(link.map((variable) => found.get(variable) ?? new Set([variable])))].sort((one, other) => other.size - one.size);
    for (const variable of [...link, ...others.flatMap((group) => [...group])]) found.set(variable, largest!.add(variable));
  }
  groups.set(links, found);
  return found;
};

const connected = (links: readonly ts.Node[][], from: readonly ts.Node[]): ReadonlySet<ts.Node> => {
  const all = groupsOf(links);
  const [first, ...others] = new Set(from.map((variable) => all.get(variable) ?? new Set([variable])));
  return others.length === 0 ? (first ?? new Set()) : new Set([...first!, ...others.flatMap((group) => [...group])]);
};

/** Whether code only runs before other code does. */
const isBefore = (node: ts.Node, other: ts.Node, declaration: ts.SignatureDeclaration, variables: ReadonlySet<ts.Node>): boolean => {
  if (node.end > other.getStart()) return false;
  for (let around: ts.Node | undefined = node.parent; around && around !== declaration; around = around.parent) {
    // It can run at any time.
    if (ts.isFunctionLike(around)) return false;
    // In the next round, it comes after it, unless each round has an object of its own.
    if (ts.isIterationStatement(around, false) && isWithin(other, around) && ![...variables].every((variable) => isWithin(variable, around))) return false;
  }
  return true;
};

/** Not if this is in a function that is only returned, such as `next` in `const next = () => { ... }; next.count = 0; return next;`. */
const isMaybeRun = (context: Context, declaration: ts.SignatureDeclaration, inner: ts.SignatureDeclaration): boolean => {
  if (inner === declaration || !isWithin(inner, declaration)) return true;
  const variable = ts.isFunctionDeclaration(inner) ? inner : ts.isVariableDeclaration(inner.parent) ? inner.parent : undefined;
  if (!variable) return true;
  const isUsed = (part: ts.Node): boolean => {
    if (part === inner) return false;
    if (!ts.isIdentifier(part) || part.parent === variable || variableOf(context, part) !== variable) return ts.forEachChild(part, isUsed) ?? false;
    const { parent } = part;
    const isTarget = ts.isPropertyAccessExpression(parent) && parent.expression === part && ts.isBinaryExpression(parent.parent) && parent.parent.left === parent && parent.parent.operatorToken.kind === ts.SyntaxKind.EqualsToken;
    return !isTarget && !ts.isReturnStatement(parent);
  };
  return isUsed(declaration);
};

/**
 * Whether a function only makes functions and puts them in objects of its own, as
 * in `const get = () => { ... }; get.raw = raw; return get;`. Then none of them
 * runs before it is done.
 */
const callsNothing = (context: Context, declaration: ts.SignatureDeclaration): boolean => {
  const isOwn = (object: ts.Expression): boolean => {
    const variable = ts.isIdentifier(object) ? variableOf(context, object) : undefined;
    const value = variable && ts.isVariableDeclaration(variable) && isWithin(variable, declaration) ? variable.initializer : undefined;
    return value !== undefined && ts.isFunctionLike(unwrap(value));
  };
  const isQuiet = (node: ts.Node): boolean => {
    if (ts.isTypeNode(node)) return true;
    if (ts.isAccessor(node) || ts.isClassLike(node)) return false;
    if (ts.isFunctionLike(node)) return node.name === undefined || !ts.isComputedPropertyName(node.name);
    if (ts.isBinaryExpression(node)) {
      const { left, operatorToken } = node;
      const isPut = operatorToken.kind === ts.SyntaxKind.EqualsToken && (ts.isIdentifier(left) || (ts.isPropertyAccessExpression(left) && isOwn(left.expression)));
      if (!isPut && !givesOperand(operatorToken.kind) && !/^[!=]==$/.test(operatorToken.getText())) return false;
      return [node.left, node.right].every(isQuiet);
    }
    const isKnown =
      ts.isBlock(node) || ts.isVariableStatement(node) || ts.isVariableDeclarationList(node) || ts.isVariableDeclaration(node) || ts.isExpressionStatement(node) || ts.isReturnStatement(node) || ts.isIfStatement(node) ||
      ts.isIdentifier(node) || ts.isLiteralExpression(node) || ts.isPropertyAccessExpression(node) || ts.isObjectLiteralExpression(node) || ts.isPropertyAssignment(node) || ts.isShorthandPropertyAssignment(node) ||
      ts.isParenthesizedExpression(node) || ts.isConditionalExpression(node) || ts.isObjectBindingPattern(node) || ts.isBindingElement(node) || ts.isParameter(node) || ts.isToken(node);
    return isKnown && (ts.forEachChild(node, (child) => !isQuiet(child)) ?? false) === false;
  };
  return !ts.isConstructorDeclaration(declaration) && [...declaration.parameters, bodyOf(declaration)!].every(isQuiet);
};

const findLeaks = (context: Context, declaration: ts.SignatureDeclaration): readonly Leaks[] => {
  const body = bodyOf(declaration);
  const isDoneBefore = body !== undefined && callsNothing(context, declaration);
  const found: { objects: readonly ts.Expression[]; site: ts.Node }[] = [];
  const run = new Map<ts.SignatureDeclaration, boolean>();
  const mayRun = (site: ts.Node): boolean => {
    const inner = ts.findAncestor(site, ts.isFunctionLike)!;
    if (!run.has(inner)) run.set(inner, isMaybeRun(context, declaration, inner));
    return run.get(inner)!;
  };
  const look = (node: ts.Node): void => {
    if (ts.isTypeNode(node) || (isDoneBefore && ts.isFunctionLike(node))) return;
    if (ts.isCallExpression(node) || ts.isNewExpression(node) || ts.isTaggedTemplateExpression(node)) {
      const objects = leakedBy(context, declaration, node);
      if (objects.length > 0 && mayRun(node)) found.push({ objects, site: node });
    }
    ts.forEachChild(node, look);
  };
  if (body) look(body);
  if (found.length === 0) return [];
  const links = linksIn(context, declaration)();
  return found.map(({ objects, site }) => ({ site, variables: connected(links, objects.flatMap((object) => mentionedIn(context, declaration, object))) }));
};

const keepsAnyOutside = (context: Context, declaration: ts.SignatureDeclaration): boolean => {
  if (bodyOf(declaration)) return [...flowOf(context, declaration).kept.values()].some((goals) => goals.has("outside"));
  const builtin = builtinOf(context, declaration);
  return builtin?.escapes !== undefined && (!builtin.described || keepsOutside(builtin.described));
};

/** What a call passes to a function that keeps it outside. */
const leakedBy = (context: Context, declaration: ts.SignatureDeclaration, call: Call): readonly ts.Expression[] => {
  const receiver = objectOfCall(call);
  const all = [...argumentsOf(call), ...(receiver ? [receiver] : [])];
  if (all.every((argument) => isPrimitive(context.checker, argument))) return [];
  // `list.forEach(save)`. What a function that is written here does is looked at as well.
  const isPassedOn = argumentsOf(call).some((argument) => {
    const expression = ts.isSpreadElement(argument) ? argument.expression : argument;
    return mayBeFunction(context, expression) && evaluate(context, expression).targets.some((target) => target.kind === "function" && !isWithin(target.declaration, declaration) && keepsAnyOutside(context, target.declaration));
  });
  if (isPassedOn) return all;
  return calleeOf(context, call).targets.flatMap((target): readonly ts.Expression[] => {
    if (target.kind !== "function") return [];
    const { declaration: called, isBound } = target;
    if (!bodyOf(called)) {
      const builtin = builtinIn(context, call, called);
      if (!builtin?.escapes || (builtin.described && !keepsOutside(builtin.described))) return [];
      const objects = isBound ? [undefined] : objectsAt(call, builtin.escapes, builtin.rest);
      return objects.includes(undefined) ? all : (objects as ts.Expression[]);
    }
    return [...flowOf(context, called).kept].flatMap(([source, goals]) => {
      if (!goals.has("outside")) return [];
      const objects = isBound ? undefined : source === called ? receiver && [receiver] : passedAt(call, called.parameters.indexOf(source as ts.ParameterDeclaration));
      return objects ?? all;
    });
  });
};
