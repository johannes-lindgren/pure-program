/**
 * Tags in comments, such as `@pure`, that ask to check a function. A tag never
 * makes the checker believe something: on a function, the function is checked,
 * and on a parameter, what is passed for it.
 */
import ts from "typescript";
import { calleeOf, calls, changes, changesMadeIn, classOf, isChanged, isFunctionType, isRunInPlace, keyOf, listChangedBy, listOfCallback } from "./callees.js";
import { builtinIn, effectsIn, isCallbackAt } from "./builtins.js";
import type { Context } from "./context.js";
import { isPrimitive, ownersOf, type Run, type Source } from "./ownership.js";
import { argumentsOf, assignmentTargets, bodyOf, isFunctionLiteral, isPropertyOrElement, isWithin, keepsInitialValue, rootOf, symbolOf, unwrap, type Call } from "./syntax.js";

export const TAGS = ["pure", "noThrow", "noMutation", "noEffect"] as const;

export type Tag = (typeof TAGS)[number];

/** A tag in a comment that starts with two asterisks. */
export interface Tagged {
  tag: Tag;
  /** Where the comment starts. */
  comment: number;
  /** What the comment stands before. */
  before: ts.Node;
  /** The function to check. Undefined for the tag of a parameter, which is checked where the function is called. */
  checked?: ts.Expression | ts.FunctionDeclaration | ts.MethodDeclaration | ts.AccessorDeclaration | ts.ConstructorDeclaration;
}

/** An argument that must be a function with this tag. */
export interface RequiredTag {
  tag: Tag;
  /** After `...list`, it is not clear what the argument is. */
  isClear: boolean;
  argument: ts.Expression;
}

/** Tags stand at the start of a line, and there can be more on one line: `@noThrow @noMutation`. */
export const tagNamesIn = (comment: string): string[] =>
  comment
    .split("\n")
    .flatMap((line) => /^[\s*]*((?:@[\w-]+\s+)*@[\w-]+)/.exec(line)?.[1]?.split(/\s+/) ?? [])
    .map((name) => name.slice(1));

const isTag = (name: string): name is Tag => (TAGS as readonly string[]).includes(name);

/** This reads the text, because the parser of TypeScript can be set to skip these comments. */
const tagsBefore = (node: ts.Node): { tag: Tag; comment: number }[] => {
  const { text } = node.getSourceFile();
  const start = node.getFullStart();
  if (!text.slice(start, node.getStart()).includes("@")) return [];
  // A comment on the same line as what goes before only belongs to this if this follows on that line.
  const trailing = (ts.getTrailingCommentRanges(text, start) ?? []).filter(({ end }) => !text.slice(end, node.getStart()).includes("\n"));
  const all = new Map([...trailing, ...(ts.getLeadingCommentRanges(text, start) ?? [])].map((range) => [range.pos, range]));
  return [...all.values()].flatMap(({ pos, end }) => {
    const comment = text.slice(pos, end);
    return comment.startsWith("/**") ? tagNamesIn(comment.slice(3, -2)).filter(isTag).map((tag) => ({ tag, comment: pos })) : [];
  });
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
    const isCallback = ts.isParameter(node) && mayTakeFunction(checker, node);
    const tags = isCallback || ts.isStatement(node) || ts.isClassElement(node) || ts.isObjectLiteralElement(node) || isFunctionLiteral(node) ? tagsBefore(node).filter(({ comment }) => !seen.has(comment)) : [];
    const checked = tags.length > 0 && !isCallback ? functionAt(checker, node) : undefined;
    if (isCallback || checked) {
      for (const tag of tags) found.push({ ...tag, before: node, ...(checked && { checked }) });
      for (const { comment } of tags) seen.add(comment);
    }
    ts.forEachChild(node, visit);
  };
  visit(file);
  return found;
};

const mayTakeFunction = (checker: ts.TypeChecker, parameter: ts.ParameterDeclaration): boolean => {
  const type = checker.getTypeAtLocation(parameter);
  const passed = parameter.dotDotDotToken ? (checker.getIndexTypeOfType(type, ts.IndexKind.Number) ?? type) : type;
  return (passed.flags & ts.TypeFlags.Any) !== 0 || isFunctionType(checker, checker.getApparentType(passed));
};

const files = new WeakMap<ts.SourceFile, boolean>();

const hasTags = (file: ts.SourceFile): boolean => {
  let isFound = files.get(file);
  if (isFound === undefined) {
    isFound = new RegExp(`@(${TAGS.join("|")})\\b`).test(file.text);
    files.set(file, isFound);
  }
  return isFound;
};

const programs = new WeakMap<ts.Program, boolean>();

/** Without any, there is no need to look for the function of each call. */
const usesTags = (program: ts.Program): boolean => {
  let isFound = programs.get(program);
  if (isFound === undefined) {
    isFound = program.getSourceFiles().some(hasTags);
    programs.set(program, isFound);
  }
  return isFound;
};

const parameterTags = (parameter: ts.ParameterDeclaration): readonly Tag[] => (hasTags(parameter.getSourceFile()) ? tagsBefore(parameter).map(({ tag }) => tag) : []);

/** Whether each caller has to show this about what it passes. The rule does not look at the calls inside of a package. */
export const isTagged = (context: Context, parameter: ts.ParameterDeclaration, tag: Tag): boolean => {
  const file = parameter.getSourceFile();
  const isOwn = context.program.getSourceFile(file.fileName) === file && !file.fileName.includes("/node_modules/");
  if (!isOwn || isChanged(context, parameter)) return false;
  const tags = parameterTags(parameter);
  // The others together are the same as `@pure`.
  return tags.includes(tag) || tags.includes("pure") || (tag === "pure" && TAGS.every((other) => other === "pure" || tags.includes(other)));
};

export const tagsRequiredBy = ({ program, checker }: Context, call: Call): RequiredTag[] => {
  if (!usesTags(program)) return [];
  const parameters = checker.getResolvedSignature(call)?.getDeclaration()?.parameters.filter((parameter) => !isThis(parameter)) ?? [];
  const args = argumentsOf(call);
  const spread = args.findIndex(ts.isSpreadElement);
  const offset = ts.isTaggedTemplateExpression(call) ? 1 : 0;
  return parameters.flatMap((parameter, index) => {
    const tags = parameterTags(parameter);
    if (tags.length === 0) return [];
    const position = index - offset;
    const isAfterSpread = spread >= 0 && spread <= position;
    const passed = isAfterSpread ? [args[spread]!] : parameter.dotDotDotToken ? args.slice(position) : args.slice(position, position + 1);
    return passed.flatMap((argument) =>
      tags.flatMap((tag): RequiredTag[] => {
        const isClear = !ts.isSpreadElement(argument);
        // `undefined` for a callback that can be left out.
        return isClear && !(checker.getTypeAtLocation(argument).flags & ts.TypeFlags.Any) && !isFunctionType(checker, checker.getTypeAtLocation(argument)) ? [] : [{ tag, argument, isClear }];
      }),
    );
  });
};

const isThis = ({ name }: ts.ParameterDeclaration): boolean => ts.isIdentifier(name) && name.text === "this";

export const tagsLostAt = ({ program, checker }: Context, expression: ts.Expression): Tag[] => {
  if (!usesTags(program) || !isFunctionType(checker, checker.getTypeAtLocation(expression))) return [];
  const tagged = parametersOf(checker, checker.getTypeAtLocation(expression)).filter(([parameter]) => parameterTags(parameter).length > 0);
  if (tagged.length === 0) return [];
  // `f.call(null, x)` does not call the declaration of `f`.
  const { parent } = expression;
  if (ts.isPropertyAccessExpression(parent) && parent.expression === expression && /^(call|apply|bind)$/.test(parent.name.text)) return tagged.flatMap(([parameter]) => parameterTags(parameter));
  const type = checker.getContextualType(expression);
  const expected = type && parametersOf(checker, checker.getNonNullableType(type));
  if (!expected || !isFunctionType(checker, checker.getNonNullableType(type))) return [];
  return tagged.flatMap(([parameter, index]) => {
    const others = expected.filter(([, position]) => position === index).map(([other]) => parameterTags(other));
    // Without that parameter, nothing is passed for it.
    return others.length === 0 ? [] : parameterTags(parameter).filter((tag) => !others.every((tags) => tags.includes(tag) || tags.includes("pure")));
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
export const outerCallbackIn = (context: Context, declaration: ts.SignatureDeclaration, tag: Tag, node: ts.Node): ts.ParameterDeclaration | undefined => {
  if (!bodyOf(declaration)) return undefined;
  const own = context.contextOf(declaration.getSourceFile());
  for (let outer = outerOf(declaration); outer; outer = outerOf(outer)) {
    if (!isWithin(node, outer)) continue;
    const found = outer.parameters.find((parameter) => !isTagged(context, parameter, tag) && calls(own, declaration, keyOf(parameter, false)));
    if (found) return found;
  }
  return undefined;
};

const outerOf = (node: ts.Node): ts.SignatureDeclaration | undefined => ts.findAncestor(node.parent, ts.isFunctionLike);

/** Whether a function gets anything that can be changed. */
export const takesObjects = ({ checker }: Context, declaration: ts.SignatureDeclaration): boolean =>
  // The declaration of one that is described has no parameters.
  effectsIn(declaration) !== undefined ||
  declaration.parameters.some((parameter) => !isThis(parameter) && !(ts.isIdentifier(parameter.name) && isPrimitive(checker, parameter.name)));

/**
 * Finds a place where a function changes an object that was passed to it, itself
 * or through the functions that it calls. If it changes an object of which the
 * origin is not clear, that counts too, but is not certain.
 */
export const changeOfArgument = (context: Context, declaration: ts.SignatureDeclaration, reached: () => readonly ts.Node[]): { site: ts.Node; isCertain: boolean } | undefined => {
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
        const result = originOf(own, declaration, unit, object);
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
const originOf = (context: Context, declaration: ts.SignatureDeclaration, unit: ts.SignatureDeclaration, object: ts.Expression): "argument" | "elsewhere" | "unclear" => {
  const { checker } = context;
  const owners = ownersOf(context, unit, object);
  if (!owners) {
    if (isPrimitive(checker, object) || isMadeElsewhere(context, object)) return "elsewhere";
    return isWithin(unit, declaration) && isPartOfParameter(context, declaration, object) ? "argument" : "unclear";
  }
  let isUnclear = false;
  for (const source of owners) {
    const owner = ts.isParameter(source) ? (source.parent as ts.SignatureDeclaration) : (source as ts.SignatureDeclaration);
    // `this` is not an argument.
    if (owner === declaration && source !== declaration) return "argument";
    // The callers of `unit` are looked at too. What a function around `declaration` got is not an argument of this call.
    if (owner !== unit && !isWithin(declaration, owner)) isUnclear = true;
  }
  return isUnclear ? "unclear" : "elsewhere";
};

/** Whether this is something inside an argument: `item.tags`, or `item` in `for (const item of items)`. */
const isPartOfParameter = (context: Context, declaration: ts.SignatureDeclaration, object: ts.Expression): boolean => {
  const { checker } = context;
  const seen = new Set<ts.Node>();
  let next: ts.Expression | undefined = object;
  while (next) {
    const root: ts.Expression = rootOf(next);
    const variable: ts.Declaration | undefined = ts.isIdentifier(root) ? symbolOf(checker, root)?.valueDeclaration : undefined;
    if (!variable || seen.has(variable)) return false;
    seen.add(variable);
    const definition = ts.findAncestor(variable, (node) => (ts.isParameter(node) || ts.isVariableDeclaration(node) ? true : ts.isBindingElement(node) || ts.isBindingName(node) ? hasDefault(node) && "quit" : "quit"));
    if (!definition) return false;
    if (ts.isParameter(definition)) {
      if (definition.initializer) return false;
      if (definition.parent === declaration) return true;
      next = listOfCallback(context, definition);
    } else if (ts.isVariableDeclaration(definition)) {
      if (!(ts.getCombinedNodeFlags(definition) & ts.NodeFlags.Const)) return false;
      const loop = definition.parent.parent;
      next = ts.isForOfStatement(loop) ? loop.expression : definition.initializer;
    }
  }
  return false;
};

const hasDefault = (node: ts.Node): boolean => ts.isBindingElement(node) && node.initializer !== undefined;

const keeping = new WeakMap<ts.SignatureDeclaration, boolean>();

/**
 * Whether what is inside the arguments of a function was there when it was
 * called. Not if the function may put another object in there, as in
 * `item.tags = shared; item.tags.push("b")`, or replaces an argument.
 */
const keepsArguments = (context: Context, declaration: ts.SignatureDeclaration): boolean => {
  const { checker } = context;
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
      return builtin?.mutates !== undefined && argumentsOf(call).some((argument) => !isPrimitive(checker, argument) && !isCallbackAt(builtin, call, argument));
    });
  const visit = (node: ts.Node): boolean => {
    const isStored = assignmentTargets(node).some((target) => {
      const place = unwrap(target);
      if (ts.isIdentifier(place)) return isParameter(place);
      if (ts.isDeleteExpression(node)) return false;
      return !isPrimitive(checker, place) || (ts.isBinaryExpression(node) && !isPrimitive(checker, node.right));
    });
    if (isStored) return true;
    if ((ts.isCallExpression(node) || ts.isNewExpression(node) || ts.isTaggedTemplateExpression(node)) && mayStore(node)) return true;
    return ts.forEachChild(node, visit) ?? false;
  };
  let result = keeping.get(declaration);
  if (result === undefined) keeping.set(declaration, (result = !visit(declaration)));
  return result;
};

/** Whether an object that a function changes is inside one of its arguments. */
export const isInsideArgument = (context: Context, declaration: ts.SignatureDeclaration, object: ts.Expression): boolean =>
  isPartOfParameter(context, declaration, object) && keepsArguments(context, declaration);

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
