/** Tells whether a call of a standard function can throw. The catalog says when, and here, the arguments can rule that out. */
import ts from "typescript";
import type { Builtin } from "./builtins.js";
import type { Context } from "./context.js";
import { isPrimitive, referencesTo } from "./ownership.js";
import { argumentsOf, assignmentTargets, isIndirect, keepsInitialValue, symbolOf, unwrap, type Call } from "./syntax.js";

/** Without a call, this is about the function itself, which can be called with anything that its type allows. */
export const canThrow = (context: Context, builtin: Builtin | undefined, call?: Call): boolean => {
  if (!builtin?.throws) return false;
  const { throwsUnless } = builtin;
  if (throwsUnless === undefined) return true;
  // An assignment to a frozen object throws too, and no type tells that.
  if (/^(the types are right|nothing is (frozen|detached))$/.test(throwsUnless)) return false;
  const args = call && !isIndirect(call) ? argumentsOf(call) : undefined;
  if (!args || args.some(ts.isSpreadElement)) return true;
  return !(RULES[throwsUnless]?.(context, builtin, args) ?? false);
};

/** The function itself, or one that throws for the same values. */
type Validator = (...values: any[]) => unknown;

type Rule = (context: Context, builtin: Builtin, args: readonly ts.Expression[]) => boolean;

const RULES: Record<string, Rule> = {
  "it has argument 1": (_, __, args) => args.length > 1,
  "there is no argument 1": (_, __, args) => args.length < 2,
  "argument 0 is text": ({ checker }, _, [text]) => {
    if (!text) return false;
    const pattern = unwrap(text);
    return isOfType(checker, text, ts.TypeFlags.StringLike) || (ts.isRegularExpressionLiteral(pattern) && /[^/]*g[^/]*$/.test(pattern.text));
  },
  "argument 0 can be JSON": (context, _, [value]) => value !== undefined && typesOf(context, value).every((type) => canBeJson(context.checker, type)),
  "the length is valid": ({ checker }, { name }, [length, ...others]) => {
    if (!length) return true;
    const isArray = /^(new )?ArrayConstructor$/.test(name);
    if (isArray && others.length > 0) return true;
    if (isLengthOfList(checker, length)) return true;
    const value = valueOf(checker, length)?.value;
    if (typeof value === "number") return Number.isInteger(value) && value >= 0 && value < 2 ** 31;
    const type = checker.getTypeAtLocation(length);
    if (isArray) return !mayBeNumber(type);
    return others.length === 0 && (checker.isArrayType(type) || checker.isTupleType(type) || /Array$/.test(type.symbol?.name ?? ""));
  },
  "the number is in range": ({ checker }, { name }, args) => tries(checker, args, (...values) => {
    const [value] = values as [number | undefined];
    if (/^(IteratorObject|String)\./.test(name)) return value !== undefined && value >= 0 && value <= 1e6 ? value : fail();
    const method = name.split(".")[1] as "toFixed";
    return (name.startsWith("BigInt.") ? (1n as unknown as number) : 1)[method](value);
  }),
  "the locale and options are valid": ({ checker }, { name }, args) => {
    // These come after the text that is compared.
    if (name === "String.localeCompare") return tries(checker, args.slice(1), (...values) => "a".localeCompare("b", ...values));
    if (name.startsWith("Temporal.")) return args.length === 0;
    return tries(checker, args, (...values) => {
      const [type = "", method = ""] = name.replace(/^new /, "").split(".");
      const samples: Record<string, unknown> = { BigInt: 1n, Date: new Date(0), Number: 1, String: "a" };
      if (Object.hasOwn(samples, type)) return (samples[type] as Record<string, (...values: unknown[]) => unknown>)[method]!(...values);
      if (method === "getCanonicalLocales") return Intl.getCanonicalLocales(...values);
      const constructor = (type === "Intl" ? method : type).replace(/Constructor$/, "") as "Collator";
      return new Intl[constructor](...values);
    });
  },
  "the arguments are valid": ({ checker }, { name }, args) => {
    const [first] = args;
    if (name === "BigIntConstructor" && first && isOfType(checker, first, ts.TypeFlags.BigIntLike | ts.TypeFlags.BooleanLike)) return true;
    if (/RegExpConstructor$/.test(name) && first && args.length === 1 && ts.isRegularExpressionLiteral(unwrap(first))) return true;
    const run = VALIDATORS[name.replace(/^new /, "")];
    return run !== undefined && tries(checker, args, run);
  },
};

const VALIDATORS: Record<string, Validator> = {
  BigIntConstructor: BigInt,
  RegExpConstructor: (pattern: string, flags?: string) => new RegExp(pattern, flags),
  "JSON.parse": (text: string) => JSON.parse(text) as unknown,
  "String.normalize": (form?: string) => "a".normalize(form),
  "StringConstructor.fromCodePoint": (...codes: number[]) => String.fromCodePoint(...codes),
  decodeURI,
  decodeURIComponent,
  encodeURI,
  encodeURIComponent,
};

const fail = (): never => {
  throw new RangeError();
};

/** Whether all arguments are written in the code, and the function takes them. */
const tries = (checker: ts.TypeChecker, args: readonly ts.Expression[], run: Validator): boolean => {
  const values = args.map((argument) => valueOf(checker, argument));
  if (values.includes(undefined)) return false;
  try {
    run(...(values.map((known) => known!.value)));
    return true;
  } catch {
    return false;
  }
};

/** The value of a literal, or of a variable that always holds one. */
const valueOf = (checker: ts.TypeChecker, expression: ts.Expression, seen: readonly ts.Node[] = []): { value: unknown } | undefined => {
  const node = unwrap(expression);
  if (ts.isStringLiteralLike(node)) return { value: node.text };
  if (ts.isNumericLiteral(node)) return { value: Number(node.text) };
  if (node.kind === ts.SyntaxKind.TrueKeyword) return { value: true };
  if (node.kind === ts.SyntaxKind.FalseKeyword) return { value: false };
  if (ts.isIdentifier(node) && node.text === "undefined") return { value: undefined };
  if (ts.isPrefixUnaryExpression(node) && node.operator === ts.SyntaxKind.MinusToken) {
    const value = valueOf(checker, node.operand, seen)?.value;
    return typeof value === "number" ? { value: -value } : undefined;
  }
  if (ts.isArrayLiteralExpression(node)) {
    const values = node.elements.map((element) => valueOf(checker, element, seen));
    return values.includes(undefined) ? undefined : { value: values.map((known) => known!.value) };
  }
  if (ts.isObjectLiteralExpression(node)) {
    const entries = node.properties.map((property) => {
      const known = ts.isPropertyAssignment(property) && !ts.isComputedPropertyName(property.name) ? valueOf(checker, property.initializer, seen) : undefined;
      return known && ([property.name!.getText().replace(/^["']|["']$/g, ""), known.value] as const);
    });
    return entries.includes(undefined) ? undefined : { value: Object.fromEntries(entries as [string, unknown][]) };
  }
  const declaration = ts.isIdentifier(node) ? symbolOf(checker, node)?.valueDeclaration : undefined;
  if (!declaration || !ts.isVariableDeclaration(declaration) || !declaration.initializer || seen.includes(declaration)) return undefined;
  if (!keepsInitialValue(checker, declaration)) return undefined;
  const known = valueOf(checker, declaration.initializer, [...seen, declaration]);
  // What is in an object can change.
  return known && typeof known.value !== "object" ? known : undefined;
};

/** `list.length` is always a valid length. */
const isLengthOfList = (checker: ts.TypeChecker, expression: ts.Expression): boolean => {
  const node = unwrap(expression);
  if (!ts.isPropertyAccessExpression(node) || node.name.text !== "length") return false;
  const type = checker.getTypeAtLocation(node.expression);
  return checker.isArrayType(type) || checker.isTupleType(type) || (type.flags & ts.TypeFlags.StringLike) !== 0;
};

const isOfType = (checker: ts.TypeChecker, expression: ts.Expression, flags: ts.TypeFlags): boolean => {
  const type = checker.getTypeAtLocation(expression);
  return type.isUnion() ? type.types.every((part) => (part.flags & flags) !== 0) : (type.flags & flags) !== 0;
};

const mayBeNumber = (type: ts.Type): boolean =>
  type.isUnionOrIntersection()
    ? type.types.some(mayBeNumber)
    : (type.flags & (ts.TypeFlags.Any | ts.TypeFlags.Unknown | ts.TypeFlags.NumberLike | ts.TypeFlags.Instantiable)) !== 0;

/**
 * JavaScript gives no types for parameters. For a function that is only called
 * by its name, in the same file, the types of what those calls pass count.
 */
const typesOf = (context: Context, expression: ts.Expression, seen: readonly ts.Node[] = []): readonly ts.Type[] => {
  const { checker } = context;
  const type = checker.getTypeAtLocation(expression);
  const node = unwrap(expression);
  const parameter = type.flags & ts.TypeFlags.Any && ts.isIdentifier(node) ? symbolOf(checker, node)?.valueDeclaration : undefined;
  if (!parameter || !ts.isParameter(parameter) || parameter.dotDotDotToken || !ts.isIdentifier(parameter.name) || seen.includes(parameter)) return [type];
  const isAssigned = (reference: ts.Identifier): boolean => ts.findAncestor(reference, (ancestor) => ancestor === parameter.parent || assignmentTargets(ancestor).some((target) => target.pos <= reference.pos && reference.end <= target.end)) !== parameter.parent;
  if (referencesTo(context, parameter).some(isAssigned)) return [type];
  const { parent: called } = parameter;
  const owner = ts.isFunctionDeclaration(called) ? called : ts.isVariableDeclaration(called.parent) && keepsInitialValue(checker, called.parent) ? called.parent : undefined;
  if (!owner || (ts.canHaveModifiers(called) && ts.getModifiers(called)?.length)) return [type];
  const uses = referencesTo(context, owner).filter(({ parent }) => parent !== owner);
  const passed = uses.map(({ parent }, index) => (ts.isCallExpression(parent) && parent.expression === uses[index] && !parent.arguments.some(ts.isSpreadElement) ? { value: parent.arguments[called.parameters.indexOf(parameter)] } : undefined));
  if (passed.length === 0 || passed.includes(undefined)) return [type];
  return passed.flatMap((argument) => (argument!.value ? typesOf(context, argument!.value, [...seen, parameter]) : []));
};

/** A bigint, or an object that contains itself, cannot. A type that contains itself allows the latter. */
const canBeJson = (checker: ts.TypeChecker, type: ts.Type, around: readonly ts.Type[] = []): boolean => {
  if (type.isUnionOrIntersection()) return type.types.every((part) => canBeJson(checker, part, around));
  const { Any, Unknown, BigIntLike, NonPrimitive, Instantiable, Object: IsObject } = ts.TypeFlags;
  if (type.flags & (Any | Unknown | BigIntLike | NonPrimitive | Instantiable)) return false;
  if (!(type.flags & IsObject)) return true;
  if (around.includes(type) || around.length > 20) return false;
  const inside = [...around, type];
  if (checker.isArrayType(type) || checker.isTupleType(type)) return checker.getTypeArguments(type as ts.TypeReference).every((part) => canBeJson(checker, part, inside));
  if (type.getCallSignatures().length > 0) return true;
  // Nothing of a map or a set gets into JSON, and a date becomes text.
  if (/^(Date|Map|ReadonlyMap|ReadonlySet|RegExp|Set)$/.test(type.symbol?.name ?? "")) return true;
  const properties = checker.getPropertiesOfType(type);
  const indexes = checker.getIndexInfosOfType(type);
  // Anything fits the type `{}`.
  if (properties.length + indexes.length === 0) return false;
  return properties.every((property) => canBeJson(checker, checker.getTypeOfSymbol(property), inside)) && indexes.every((info) => canBeJson(checker, info.type, inside));
};

/** Whether dividing these can throw, as `1n / 0n` does. */
export const canDivisionThrow = (checker: ts.TypeChecker, node: ts.BinaryExpression): boolean => {
  if (!/^(\/|%|\*\*)=?$/.test(ts.tokenToString(node.operatorToken.kind) ?? "")) return false;
  const type = checker.getTypeAtLocation(node.right);
  const mayBeBigInt = (part: ts.Type): boolean => (part.isUnion() ? part.types.some(mayBeBigInt) : (part.flags & ts.TypeFlags.BigIntLike) !== 0);
  if (!mayBeBigInt(type) || !isPrimitive(checker, node.right)) return false;
  const divisor = unwrap(node.right);
  const isPower = node.operatorToken.getText().startsWith("**");
  return !(ts.isBigIntLiteral(divisor) && (isPower || !/^0+n$/.test(divisor.text)));
};
