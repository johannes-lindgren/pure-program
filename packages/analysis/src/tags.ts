/**
 * Tags in comments, such as `@pure`, that ask to check a function. A tag never
 * makes the checker believe something: on a function, the function is checked,
 * and on a parameter, what is passed for it.
 */
import ts from "@pure-program/typescript";
import { ownTextsOf } from "./program-files.js";
import { calleeOf, calls, changes, changesMadeIn, classOf, isChanged, isClass, isFunctionType, isRunInPlace, keyOf, listChangedBy, listOfCallback } from "./callees.js";
import { covers, parseList, resolveList, TAGS, type Requirement, type Tag, type WrittenList } from "./effect-list.js";
import { builtinIn, effectsIn, isCallbackAt } from "./builtins.js";
import type { Builtin } from "./catalog.js";
import type { Context } from "./context.js";
import { isCertainlyPromise } from "./errors.js";
import { isPrimitive, ownersOf, type Run, type Source, isDeferred } from "./ownership.js";
import { argumentsOf, assignmentTargets, bodyOf, isFunctionLiteral, isIndirect, isPropertyOrElement, isWithin, keepsInitialValue, returnedBy, rootOf, symbolOf, unwrap, type Call } from "./syntax.js";

/** A tag in a comment that starts with two asterisks. */
export interface Tagged extends Requirement {
  /** Where the comment starts. */
  comment: number;
  /** What the comment stands before. */
  before: ts.Node;
  /** The function to check. Undefined for the tag of a parameter, which is checked where the function is called. */
  checked?: ts.Expression | ts.FunctionDeclaration | ts.MethodDeclaration | ts.AccessorDeclaration | ts.ConstructorDeclaration;
}

/** An argument that must be a function with this tag. */
export interface RequiredTag extends Requirement {
  /** It must be a promise that is never rejected, instead of a function. */
  isPromise?: boolean;
  /** After `...list`, it is not clear what the argument is. */
  isClear: boolean;
  argument: ts.Expression;
}

/**
 * Tags stand at the start of a line, and there can be more on one line:
 * `@noThrow @noMutation`. After `@effects`, the rest of the line is its list,
 * which goes on after a line that ends with a comma.
 */
const readTags = (comment: string): { name: string; text?: string }[] => {
  const found: { name: string; text?: string }[] = [];
  let isListOpen = false;
  for (const line of comment.split("\n").map((line) => line.replace(/^[\s*]+/, "").trimEnd())) {
    if (isListOpen && !line.startsWith("@")) {
      const list = found.at(-1)!;
      list.text = `${list.text} ${line}`.trim();
      isListOpen = line.endsWith(",");
      continue;
    }
    isListOpen = false;
    let rest = line;
    for (let tag = /^@([\w-]+)(?:\s+|$)|^@([\w-]+)(?![\w/-])/.exec(rest); tag; tag = /^@([\w-]+)(?:\s+|$)|^@([\w-]+)(?![\w/-])/.exec(rest)) {
      const name = (tag[1] ?? tag[2])!;
      rest = rest.slice(tag[0].length);
      if (name === "effects") {
        found.push({ name, text: rest });
        isListOpen = rest.endsWith(",");
        break;
      }
      found.push({ name });
      if (tag[1] === undefined) break;
    }
  }
  return found;
};

export const tagNamesIn = (comment: string): string[] => readTags(comment).map(({ name }) => name);

const isTag = (name: string): name is Tag => (TAGS as readonly string[]).includes(name);

/** This reads the text, because the parser of TypeScript can be set to skip these comments. */
const tagsBefore = (node: ts.Node): WrittenTag[] => {
  const { text } = node.getSourceFile();
  const start = node.getFullStart();
  if (!text.slice(start, node.getStart()).includes("@")) return [];
  // A comment on the same line as what goes before only belongs to this if this follows on that line.
  const trailing = (ts.getTrailingCommentRanges(text, start) ?? []).filter(({ end }) => !text.slice(end, node.getStart()).includes("\n"));
  const all = new Map([...trailing, ...(ts.getLeadingCommentRanges(text, start) ?? [])].map((range) => [range.pos, range]));
  return [...all.values()].flatMap(({ pos, end }) => {
    const comment = text.slice(pos, end);
    if (!comment.startsWith("/**")) return [];
    const tags = readTags(comment.slice(3, -2)).flatMap(({ name, text }): WrittenTag[] => (isTag(name) ? [{ tag: name, comment: pos, ...(text !== undefined && { list: parseList(text) }) }] : []));
    const lists = tags.filter(({ list }) => list);
    for (const other of lists.slice(1)) lists[0]!.list = { ...lists[0]!.list!, mistake: lists[0]!.list!.mistake ?? other.list!.mistake ?? "Put all effects after one `@effects`, with commas in between." };
    return tags.filter((tag) => !tag.list || tag === lists[0]);
  });
};

interface WrittenTag {
  tag: Tag;
  comment: number;
  list?: WrittenList;
}

const resolved = ({ tag, comment, list }: WrittenTag, parameters: () => readonly ts.ParameterDeclaration[]): Requirement & { comment: number } => ({
  tag,
  comment,
  ...(list && { list: resolveList(list, parameters().map(({ name }) => (ts.isIdentifier(name) ? name.text : undefined))) }),
});

/** The parameters of a function or of what a callback gets, for the names in a list. */
const parametersFor = (checker: ts.TypeChecker, node: ts.Node): readonly ts.ParameterDeclaration[] => {
  if (ts.isFunctionLike(node)) return node.parameters.filter((parameter) => !isThis(parameter));
  return [...new Map(parametersOf(checker, checker.getNonNullableType(passedTo(checker, node))).map(([parameter, index]) => [index, parameter])).values()];
};

/** The function that a tag before this node is about. */
const functionAt = (checker: ts.TypeChecker, node: ts.Node): Tagged["checked"] => {
  if (ts.isFunctionDeclaration(node) || ts.isMethodDeclaration(node) || ts.isAccessor(node) || ts.isConstructorDeclaration(node)) {
    if (node.body) return node;
    // The first of several overloads.
    const others = node.name ? checker.getSymbolAtLocation(node.name)?.declarations : node.parent && ts.isClassLike(node.parent) ? node.parent.members.filter(ts.isConstructorDeclaration) : undefined;
    return others?.find((other): other is typeof node => other.kind === node.kind && bodyOf(other as ts.SignatureDeclaration) !== undefined);
  }
  const value = valueAt(node);
  return value && isFunctionType(checker, checker.getTypeAtLocation(value)) ? value : undefined;
};

const valueAt = (node: ts.Node): ts.Expression | undefined => {
  if (isFunctionLiteral(node)) return node;
  if (ts.isVariableStatement(node)) return node.declarationList.declarations.length === 1 ? node.declarationList.declarations[0]!.initializer : undefined;
  if (ts.isPropertyAssignment(node) || ts.isPropertyDeclaration(node)) return node.initializer;
  if (ts.isShorthandPropertyAssignment(node)) return node.name;
  if (ts.isExportAssignment(node)) return node.expression;
  // `exports.f = () => 1`
  const assignment = ts.isExpressionStatement(node) ? node.expression : undefined;
  return assignment && ts.isBinaryExpression(assignment) && assignment.operatorToken.kind === ts.SyntaxKind.EqualsToken ? assignment.right : undefined;
};

/** The tags in a file that are at a place where they mean something. */
export const taggedIn = (program: ts.Program, file: ts.SourceFile): Tagged[] => {
  if (!hasTags(file)) return [];
  const checker = program.getTypeChecker();
  const found: Tagged[] = [];
  const seen = new Set<number>();
  const visit = (node: ts.Node): void => {
    const isFunction = ts.isParameter(node) && mayTakeFunction(checker, node);
    const isCallback = isFunction || (ts.isParameter(node) && takesPromise(checker, node));
    const tags = isCallback || ts.isStatement(node) || ts.isClassElement(node) || ts.isObjectLiteralElement(node) || isFunctionLiteral(node) ? tagsBefore(node).filter(({ comment, tag }) => !seen.has(comment) && (!isCallback || isFunction || isAboutPromise(tag))) : [];
    const checked = tags.length > 0 && !isCallback ? functionAt(checker, node) : undefined;
    if (isCallback || checked) {
      for (const tag of tags) found.push({ ...resolved(tag, () => parametersFor(checker, checked ?? node)), before: node, ...(checked && { checked }) });
      for (const { comment } of tags) seen.add(comment);
    }
    ts.forEachChild(node, visit);
  };
  visit(file);
  return found;
};

const mayTakeFunction = (checker: ts.TypeChecker, parameter: ts.ParameterDeclaration): boolean => {
  const passed = passedTo(checker, parameter);
  return (passed.flags & ts.TypeFlags.Any) !== 0 || isFunctionType(checker, checker.getApparentType(passed));
};

/** A tag on it asks for a promise that is never rejected. */
const takesPromise = (checker: ts.TypeChecker, parameter: ts.ParameterDeclaration): boolean => isCertainlyPromise(checker, passedTo(checker, parameter));

/** The other tags say nothing about whether a promise can be rejected. */
const isAboutPromise = (tag: Tag): boolean => tag !== "noMutation" && tag !== "noEffect";

/** The type of a value. For `...fs: Run[]`, it is that of each of them. */
const passedTo = (checker: ts.TypeChecker, node: ts.Node): ts.Type => {
  const type = checker.getTypeAtLocation(node);
  return ts.isParameter(node) && node.dotDotDotToken ? (checker.getIndexTypeOfType(type, ts.IndexKind.Number) ?? type) : type;
};

const files = new WeakMap<ts.SourceFile, boolean>();

const TAG = new RegExp(`@(${TAGS.join("|")})\\b`);

const hasTags = (file: ts.SourceFile): boolean => {
  let isFound = files.get(file);
  if (isFound === undefined) {
    isFound = TAG.test(file.text);
    files.set(file, isFound);
  }
  return isFound;
};

const programs = new WeakMap<ts.Program, boolean>();

/** Without any, there is no need to look for the function of each call. */
const usesTags = (program: ts.Program): boolean => {
  let isFound = programs.get(program);
  if (isFound === undefined) {
    isFound = false;
    for (const text of ownTextsOf(program)) if ((isFound = TAG.test(text))) break;
    programs.set(program, isFound);
  }
  return isFound;
};

const parameterTags = (checker: ts.TypeChecker, parameter: ts.ParameterDeclaration): readonly Requirement[] =>
  hasTags(parameter.getSourceFile()) ? tagsBefore(parameter).map((tag) => withoutComment(resolved(tag, () => parametersFor(checker, parameter)))) : [];

const withoutComment = ({ tag, list }: Requirement): Requirement => ({ tag, ...(list && { list }) });

/** The tags on a parameter, if each caller has to show them about what it passes. The rule does not look at the calls inside of a package. */
export const tagsOf = (context: Context, parameter: ts.ParameterDeclaration): readonly Requirement[] => {
  const file = parameter.getSourceFile();
  if (!hasTags(file)) return [];
  const isOwn = context.program.getSourceFile(file.fileName) === file && !file.fileName.includes("/node_modules/");
  return isOwn && !isChanged(context, parameter) ? parameterTags(context.contextOf(file).checker, parameter) : [];
};

/** Whether what is passed for a parameter does what a tag asks for. With `isCalled`, that is the tag of a function that calls it. */
export const isTagged = (context: Context, parameter: ts.ParameterDeclaration, required: Requirement, isCalled = false): boolean => covers(tagsOf(context, parameter), required, isCalled);

export const tagsRequiredBy = ({ program, checker }: Context, call: Call): RequiredTag[] => {
  if (!usesTags(program)) return [];
  const parameters = checker.getResolvedSignature(call)?.getDeclaration()?.parameters.filter((parameter) => !isThis(parameter)) ?? [];
  const args = argumentsOf(call);
  const spread = args.findIndex(ts.isSpreadElement);
  const offset = ts.isTaggedTemplateExpression(call) ? 1 : 0;
  return parameters.flatMap((parameter, index) => {
    const tags = parameterTags(checker, parameter);
    if (tags.length === 0) return [];
    const position = index - offset;
    const isAfterSpread = spread >= 0 && spread <= position;
    const isPromiseTaken = takesPromise(checker, parameter);
    const passed = isAfterSpread ? [args[spread]!] : parameter.dotDotDotToken ? args.slice(position) : args.slice(position, position + 1);
    return passed.flatMap((argument) =>
      tags.flatMap((required): RequiredTag[] => {
        const isClear = !ts.isSpreadElement(argument);
        const isPromise = isClear && isPromiseTaken && !isFunctionType(checker, checker.getTypeAtLocation(argument));
        if (isPromise) return covers([required], NO_THROW) && !takenBefore(tags, required) ? [{ ...required, argument, isClear, isPromise }] : [];
        // `undefined` for a callback that can be left out.
        return isClear && !(checker.getTypeAtLocation(argument).flags & ts.TypeFlags.Any) && !isFunctionType(checker, checker.getTypeAtLocation(argument)) && !isClass(checker, argument) ? [] : [{ ...required, argument, isClear }];
      }),
    );
  });
};

const NO_THROW: Requirement = { tag: "noThrow" };

/** More than one tag can ask for the same about a promise. */
const takenBefore = (tags: readonly Requirement[], required: Requirement): boolean => tags.slice(0, tags.indexOf(required)).some((other) => covers([other], NO_THROW));

const isThis = ({ name }: ts.ParameterDeclaration): boolean => ts.isIdentifier(name) && name.text === "this";

export const tagsLostAt = ({ program, checker }: Context, expression: ts.Expression): Requirement[] => {
  if (!usesTags(program) || !isFunctionType(checker, checker.getTypeAtLocation(expression))) return [];
  const tagged = parametersOf(checker, checker.getTypeAtLocation(expression)).filter(([parameter]) => parameterTags(checker, parameter).length > 0);
  if (tagged.length === 0) return [];
  // `f.call(null, x)` does not call the declaration of `f`.
  const { parent } = expression;
  if (ts.isPropertyAccessExpression(parent) && parent.expression === expression && /^(call|apply|bind)$/.test(parent.name.text)) return tagged.flatMap(([parameter]) => parameterTags(checker, parameter));
  const type = checker.getContextualType(expression);
  const expected = type && parametersOf(checker, checker.getNonNullableType(type));
  if (!expected || !isFunctionType(checker, checker.getNonNullableType(type))) return [];
  return tagged.flatMap(([parameter, index]) => {
    const others = expected.filter(([, position]) => position === index).map(([other]) => parameterTags(checker, other));
    // Without that parameter, nothing is passed for it.
    return others.length === 0 ? [] : parameterTags(checker, parameter).filter((required) => !others.every((tags) => covers(tags, required)));
  });
};

const parametersOf = (checker: ts.TypeChecker, type: ts.Type): [ts.ParameterDeclaration, number][] => {
  const types = type.isUnion() ? type.types : [type];
  return types
    .flatMap((type) => checker.getSignaturesOfType(type, ts.SignatureKind.Call))
    .flatMap((signature) => ((signature.getDeclaration() as ts.SignatureDeclaration | undefined)?.parameters.filter((parameter) => !isThis(parameter)) ?? []).map((parameter, index): [ts.ParameterDeclaration, number] => [parameter, index]));
};

/**
 * A function that was passed to a function around this one, and that this one
 * calls. No caller of this function reports what that does. This is not about
 * `node` if it is `arrayOf(isText)`: outside of `arrayOf`, what was passed is known.
 */
export const outerCallbackIn = (context: Context, declaration: ts.SignatureDeclaration, required: Requirement, node: ts.Node): ts.ParameterDeclaration | undefined => {
  if (!bodyOf(declaration)) return undefined;
  const own = context.contextOf(declaration.getSourceFile());
  for (let outer = outerOf(declaration); outer; outer = outerOf(outer)) {
    if (!isWithin(node, outer)) continue;
    const found = outer.parameters.find((parameter) => !isTagged(context, parameter, required, true) && calls(own, declaration, keyOf(parameter, false)));
    if (found) return found;
  }
  return undefined;
};

const outerOf = (node: ts.Node): ts.SignatureDeclaration | undefined => ts.findAncestor(node.parent, ts.isFunctionLike);

/** A function that is passed to this one, that this one calls, and that may do more according to its own tag. */
export const callbackBeyond = (context: Context, declaration: ts.SignatureDeclaration, required: Requirement): ts.ParameterDeclaration | undefined => {
  if (!bodyOf(declaration)) return undefined;
  const own = context.contextOf(declaration.getSourceFile());
  return declaration.parameters.find((parameter) => {
    const tags = tagsOf(context, parameter).filter(({ list }) => list);
    return tags.length > 0 && !isTagged(context, parameter, required, true) && (calls(own, declaration, keyOf(parameter, false)) || calls(own, declaration, keyOf(parameter, true)));
  });
};

/** Whether a function gets anything that can be changed. */
export const takesObjects = ({ checker }: Context, declaration: ts.SignatureDeclaration): boolean =>
  // The declaration of one that is described has no parameters.
  effectsIn(declaration) !== undefined ||
  declaration.parameters.some((parameter) => !isThis(parameter) && !(ts.isIdentifier(parameter.name) && isPrimitive(checker, parameter.name)));

/**
 * Finds a place where a function changes an object that was passed to it, itself
 * or through the functions that it calls. If it changes an object of which the
 * origin is not clear, that counts too, but is not certain. It may change what
 * is `allowed`, and what is inside of that.
 */
export const changeOfArgument = (context: Context, declaration: ts.SignatureDeclaration, reached: () => readonly ts.Node[], allowed: readonly ts.ParameterDeclaration[] = [], mayChangeThis = false): { site: ts.Node; isCertain: boolean } | undefined => {
  if (!takesObjects(context, declaration)) return undefined;
  const all = new Set<ts.Node>([declaration, ...reached()]);
  let unclear: ts.Node | undefined;
  for (const unit of all) {
    if (!ts.isFunctionLike(unit) || !bodyOf(unit)) continue;
    const own = context.contextOf(unit.getSourceFile());
    for (const change of changesMadeIn(own, unit)) {
      if (change.kind === "object") {
        const { object, by } = change;
        if (by && !changes(own.contextOf(by.declaration.getSourceFile()), by.declaration, by.source)) continue;
        if (mayChangeThis && unit === declaration && isInsideThis(own, declaration, object)) continue;
        const result = originOf(own, declaration, unit, object, allowed);
        if (result === "argument") return { site: object, isCertain: true };
        if (result === "unclear") unclear ??= object;
      } else if (change.kind === "callback") {
        // What one that is written in place changes is among the changes here.
        if (isRunInPlace(change.declaration) || !bodyOf(change.declaration)) continue;
        const other = own.contextOf(change.declaration.getSourceFile());
        const sources: Source[] = [...change.declaration.parameters, ...(change.isOnNewObject ? [] : [change.declaration])];
        if (sources.some((source) => changes(other, change.declaration, source))) unclear ??= change.site;
      } else if (doFieldsRunCode(own, change.site.expression)) unclear ??= change.site;
    }
  }
  return unclear && { site: unclear, isCertain: false };
};

/** Where an object comes from that `unit` changes while `declaration` runs. */
const originOf = (context: Context, declaration: ts.SignatureDeclaration, unit: ts.SignatureDeclaration, object: ts.Expression, allowed: readonly ts.ParameterDeclaration[]): "argument" | "elsewhere" | "unclear" => {
  const { checker } = context;
  const owners = ownersOf(context, unit, object);
  if (!owners) {
    if (isPrimitive(checker, object) || isMadeElsewhere(context, object)) return "elsewhere";
    const parameter = isWithin(unit, declaration) ? parameterAround(context, declaration, object) : undefined;
    if (!parameter) return "unclear";
    // If the function puts something else in an argument, that is not a part of it.
    return !allowed.includes(parameter) ? "argument" : keepsPart(context, declaration, object) ? "elsewhere" : "unclear";
  }
  let isUnclear = false;
  for (const source of owners) {
    const owner = ts.isParameter(source) ? (source.parent as ts.SignatureDeclaration) : (source as ts.SignatureDeclaration);
    // `this` is not an argument.
    if (owner === declaration && source !== declaration) {
      if (allowed.includes(source as ts.ParameterDeclaration)) continue;
      return "argument";
    }
    // The callers of `unit` are looked at too. What a function around `declaration` got is not an argument of this call.
    if (owner !== unit && !isWithin(declaration, owner)) isUnclear = true;
  }
  return isUnclear ? "unclear" : "elsewhere";
};

/** The parameter that this is something inside of: `item.tags`, or `item` in `for (const item of items)`. */
export const parameterAround = (context: Context, declaration: ts.SignatureDeclaration, object: ts.Expression): ts.ParameterDeclaration | undefined => {
  const { checker } = context;
  const seen = new Set<ts.Node>();
  let next: ts.Expression | undefined = object;
  while (next) {
    const root: ts.Expression = rootOf(next);
    const variable: ts.Declaration | undefined = ts.isIdentifier(root) ? symbolOf(checker, root)?.valueDeclaration : undefined;
    if (!variable || seen.has(variable)) return undefined;
    seen.add(variable);
    const definition = ts.findAncestor(variable, (node) => (ts.isParameter(node) || ts.isVariableDeclaration(node) ? true : ts.isBindingElement(node) || ts.isBindingName(node) ? hasDefault(node) && "quit" : "quit"));
    if (!definition) return undefined;
    if (ts.isParameter(definition)) {
      if (definition.initializer) return undefined;
      if (definition.parent === declaration) return definition;
      next = listOfCallback(context, definition);
    } else if (ts.isVariableDeclaration(definition)) {
      if (!(ts.getCombinedNodeFlags(definition) & ts.NodeFlags.Const)) return undefined;
      const loop = definition.parent.parent;
      next = ts.isForOfStatement(loop) ? loop.expression : definition.initializer;
    }
  }
  return undefined;
};

const hasDefault = (node: ts.Node): boolean => ts.isBindingElement(node) && node.initializer !== undefined;

const keeping = new WeakMap<ts.SignatureDeclaration, boolean>();

/**
 * Whether what is inside the arguments of a function was there when it was
 * called. Not if the function may put another object in there, as in
 * `item.tags = shared; item.tags.push("b")`, or replaces an argument.
 */
const keepsArguments = (context: Context, declaration: ts.SignatureDeclaration): boolean => {
  let result = keeping.get(declaration);
  if (result === undefined) keeping.set(declaration, (result = !mayReplacePart(context, declaration)));
  return result;
};

/** The same for one part. `this.items` stays the same list if something is added to it, or if `this.name` is replaced. */
const keepsPart = (context: Context, declaration: ts.SignatureDeclaration, object: ts.Expression): boolean => {
  const names = namesOfPart(object);
  return keepsArguments(context, declaration) || (names !== undefined && !mayReplacePart(context, declaration, names));
};

/** `["tags", "all"]` for `item.tags.all`, where `item` is a parameter or `this`. */
const namesOfPart = (object: ts.Expression): string[] | undefined => {
  const node = unwrap(object);
  if (ts.isIdentifier(node) || node.kind === ts.SyntaxKind.ThisKeyword) return [];
  const names = ts.isPropertyAccessExpression(node) ? namesOfPart(node.expression) : undefined;
  return names && [...names, (node as ts.PropertyAccessExpression).name.text];
};

const mayReplacePart = (context: Context, declaration: ts.SignatureDeclaration, names?: readonly string[]): boolean => {
  const { checker } = context;
  /** Such as `item.tags.push(tag)`, which leaves everything alone that has a name. */
  const isAddedToList = (call: Call, { mutates }: Builtin): boolean => names !== undefined && !isIndirect(call) && mutates!.every((place) => place === "this");
  const isParameter = (name: ts.Identifier): boolean => {
    const variable = symbolOf(checker, name)?.valueDeclaration;
    return variable !== undefined && ts.findAncestor(variable, ts.isParameter) !== undefined;
  };
  const mayStore = (call: Call): boolean =>
    calleeOf(context, call).targets.some((target) => {
      if (target.kind === "data") return listChangedBy(call) !== undefined && argumentsOf(call).some((argument) => !isPrimitive(checker, argument));
      if (target.kind !== "function") return false;
      const { declaration: called } = target;
      const own = context.contextOf(called.getSourceFile());
      if (bodyOf(called)) return [called, ...called.parameters].some((source) => changes(own, called, source));
      const builtin = builtinIn(context, call, called);
      return builtin?.mutates !== undefined && !isAddedToList(call, builtin) && argumentsOf(call).some((argument) => !isPrimitive(checker, argument) && !isCallbackAt(builtin, call, argument));
    });
  const visit = (node: ts.Node): boolean => {
    const isStored = assignmentTargets(node).some((target) => {
      const place = unwrap(target);
      if (ts.isIdentifier(place)) return isParameter(place);
      if (ts.isDeleteExpression(node)) return false;
      if (names && ts.isPropertyAccessExpression(place) && !names.includes(place.name.text)) return false;
      // `sum += item` always puts a text or a number there.
      if (ts.isBinaryExpression(node) && !/^(\|\||&&|\?\?)?=$/.test(node.operatorToken.getText())) return false;
      return !isPrimitive(checker, place) || (ts.isBinaryExpression(node) && !isPrimitive(checker, node.right));
    });
    if (isStored) return true;
    if ((ts.isCallExpression(node) || ts.isNewExpression(node) || ts.isTaggedTemplateExpression(node)) && mayStore(node)) return true;
    return ts.forEachChild(node, visit) ?? false;
  };
  return visit(declaration);
};

/** Whether a function can only give what is passed to it, with nothing else put inside of that. */
export const givesBackArgument = (context: Context, declaration: ts.SignatureDeclaration): boolean =>
  !isDeferred(declaration) &&
  returnedBy(declaration).every((value) => {
    const node = unwrap(value);
    const parameter = ts.isIdentifier(node) ? symbolOf(context.checker, node)?.valueDeclaration : undefined;
    return parameter !== undefined && ts.isParameter(parameter) && parameter.parent === declaration && !parameter.initializer;
  }) &&
  keepsArguments(context, declaration);

/** Every name that lists, objects, maps, sets, functions, texts and the like get from the language. */
const INHERITED: ReadonlySet<string> = new Set(
  [Object, Array, Function, Map, Set, String, Number, Boolean, BigInt, Symbol, RegExp].flatMap(({ prototype }) => Object.getOwnPropertyNames(prototype)).concat("prototype", "__proto__"),
);

const inheriting = new WeakMap<ts.SignatureDeclaration, boolean>();

/**
 * Whether a function may use something that every object inherits, other than
 * to call it: `list.constructor` and `list.push` are not inside of a new list,
 * and neither is `list[key]`, unless the key is a number.
 */
export const mayUseInherited = ({ checker }: Context, declaration: ts.SignatureDeclaration): boolean => {
  const known = inheriting.get(declaration);
  if (known !== undefined) return known;
  const isInherited = (name: ts.PropertyName | ts.BindingName): boolean =>
    ts.isIdentifier(name) || ts.isStringLiteralLike(name) ? INHERITED.has(name.text) : !ts.isNumericLiteral(name);
  const isNumber = (key: ts.Expression): boolean =>
    ts.isNumericLiteral(key) || (isPrimitive(checker, key) && (checker.getTypeAtLocation(key).flags & ts.TypeFlags.NumberLike) !== 0);
  const visit = (node: ts.Node): boolean => {
    if (ts.isPropertyAccessExpression(node) && INHERITED.has(node.name.text) && node.name.text !== "length") {
      if (/^(constructor|prototype|__proto__)$/.test(node.name.text) || !ts.isCallExpression(node.parent) || node.parent.expression !== node) return true;
    }
    if (ts.isElementAccessExpression(node) && !isNumber(unwrap(node.argumentExpression))) return true;
    if (ts.isBindingElement(node) && ts.isObjectBindingPattern(node.parent) && !node.dotDotDotToken && isInherited(node.propertyName ?? node.name)) return true;
    return ts.forEachChild(node, visit) ?? false;
  };
  const result = visit(declaration);
  inheriting.set(declaration, result);
  return result;
};

/** Whether an object that a function changes is inside one of its arguments. */
export const isInsideArgument = (context: Context, declaration: ts.SignatureDeclaration, object: ts.Expression): boolean =>
  parameterAround(context, declaration, object) !== undefined && keepsPart(context, declaration, object);

/** The same for `this`: `this.items` in a method, unless the method puts something in there. */
export const isInsideThis = (context: Context, declaration: ts.SignatureDeclaration, object: ts.Expression): boolean => {
  const root = rootOf(object);
  return root.kind === ts.SyntaxKind.ThisKeyword && isThisOf(root, declaration) && !hasGetter(context, object) && keepsPart(context, declaration, object);
};

/** Whether something on the way is a function that could give any object. */
const hasGetter = ({ checker }: Context, object: ts.Expression): boolean => {
  const node = unwrap(object);
  if (!isPropertyOrElement(node)) return false;
  const { declarations = [] } = checker.getSymbolAtLocation(ts.isPropertyAccessExpression(node) ? node.name : node.argumentExpression) ?? {};
  return declarations.some(ts.isAccessor) || hasGetter({ checker } as Context, node.expression);
};

export const isThisOf = (node: ts.Node, declaration: ts.SignatureDeclaration): boolean =>
  ts.findAncestor(node.parent, (ancestor) => ancestor === declaration || (ts.isFunctionLike(ancestor) && !ts.isArrowFunction(ancestor)) || ts.isClassLike(ancestor)) === declaration;

/** Whether this is a variable that always holds the same object, which was created for it, or which the browser declares. */
const isMadeElsewhere = (context: Context, object: ts.Expression): boolean => {
  const node = unwrap(object);
  const variable = ts.isIdentifier(node) ? symbolOf(context.checker, node)?.valueDeclaration : undefined;
  if (!variable) return false;
  if (ts.isFunctionDeclaration(variable) || ts.isClassDeclaration(variable)) return true;
  if (!ts.isVariableDeclaration(variable)) return false;
  if (!keepsInitialValue(context.checker, variable)) return false;
  if (variable.getSourceFile().isDeclarationFile || ts.getCombinedModifierFlags(variable) & ts.ModifierFlags.Ambient) return true;
  if (!variable.initializer) return false;
  const run: Run = outerOf(variable) ?? variable.getSourceFile();
  return ownersOf(context.contextOf(variable.getSourceFile()), run, variable.initializer)?.size === 0;
};

/** Whether the fields of a class, or of one that it extends, do more than holding a new value. */
const doFieldsRunCode = (context: Context, expression: ts.Expression): boolean => {
  const declaration = classOf(context.checker, expression);
  if (!declaration || declaration.getSourceFile().isDeclarationFile) return false;
  const runsCode = (node: ts.Node): boolean => {
    if (ts.isFunctionLike(node)) return false;
    return ts.isCallExpression(node) || assignmentTargets(node).some((target) => isPropertyOrElement(unwrap(target))) || (ts.forEachChild(node, runsCode) ?? false);
  };
  const base = declaration.heritageClauses?.find(({ token }) => token === ts.SyntaxKind.ExtendsKeyword)?.types[0]?.expression;
  return declaration.members.some((member) => ts.isPropertyDeclaration(member) && member.initializer !== undefined && runsCode(member.initializer)) || (base !== undefined && doFieldsRunCode(context, base));
};
