import ts from "@pure-program/typescript";
import { on, visitor, type Rule } from "../rule.js";

/**
 * Uses of a value with the type `any`, which can come from a library:
 * `JSON.parse(text).name`. Only having such a value is fine, and so is passing it
 * to where any value is accepted.
 */
export const noUnsafeAny: Rule = {
  name: "no-unsafe-any",
  create: ({ file, program, report }) => {
    const checker = program.getTypeChecker();
    const isAny = (node: ts.Node): boolean => (checker.getTypeAtLocation(node).flags & ts.TypeFlags.Any) !== 0;
    /** In `data.user.name`, only the first use is reported. */
    const isReported = (node: ts.Expression): boolean => {
      const inner = unwrap(node);
      return isUse(inner) && (isAny(operandOf(inner)) || isReported(operandOf(inner)));
    };
    const text = (node: ts.Node): string => {
      const code = node.getText(file);
      return code.length > 40 ? "This" : `\`${code}\``;
    };
    const checkUse = (node: Use): void => {
      const operand = operandOf(node);
      if (operand.kind === ts.SyntaxKind.ImportKeyword || operand.kind === ts.SyntaxKind.SuperKeyword || !isAny(operand) || isReported(operand)) return;
      const action = ts.isPropertyAccessExpression(node) || ts.isElementAccessExpression(node) ? "reading a property of it" : ts.isNewExpression(node) ? "creating an object with it" : "calling it";
      report(operand, `${text(operand)} has the type \`any\`, so nothing checks that ${action} works.`);
    };
    const checkValue = (node: ts.Expression): void => {
      const type = checker.getTypeAtLocation(node);
      if (!hasAny(checker, type) || !isValue(node)) return;
      const expected = expectedAt(checker, node);
      if (!expected || !loses(checker, type, expected) || isReported(node)) return;
      report(node, `${text(node)} has the type \`${checker.typeToString(type)}\`, so nothing checks that it is a \`${checker.typeToString(expected)}\`.`);
    };
    const checkPattern = (node: ts.VariableDeclaration | ts.ParameterDeclaration): void => {
      if (ts.isIdentifier(node.name) || (ts.isObjectBindingPattern(node.name) && node.name.elements.length === 0)) return;
      const source = node.initializer && !node.type ? node.initializer : node.name;
      if (isAny(source) && !(node.initializer && isReported(node.initializer))) report(source, "This has the type `any`, so nothing checks that taking it apart works.");
    };
    return visitor(
      on([ts.SyntaxKind.CallExpression, ts.SyntaxKind.ElementAccessExpression, ts.SyntaxKind.NewExpression, ts.SyntaxKind.PropertyAccessExpression, ts.SyntaxKind.TaggedTemplateExpression], (node) => {
        checkUse(node);
        checkValue(node);
      }),
      on([ts.SyntaxKind.Identifier], (node) => {
        if (isValue(node)) checkValue(node);
      }),
      on([ts.SyntaxKind.VariableDeclaration, ts.SyntaxKind.Parameter], checkPattern),
    );
  },
};

type Use = ts.PropertyAccessExpression | ts.ElementAccessExpression | ts.CallExpression | ts.NewExpression | ts.TaggedTemplateExpression;

const isUse = (node: ts.Node): node is Use =>
  ts.isPropertyAccessExpression(node) || ts.isElementAccessExpression(node) || ts.isCallExpression(node) || ts.isNewExpression(node) || ts.isTaggedTemplateExpression(node);

const operandOf = (node: Use): ts.Expression => (ts.isTaggedTemplateExpression(node) ? node.tag : node.expression);

const unwrap = (node: ts.Expression): ts.Expression => (ts.isParenthesizedExpression(node) || ts.isNonNullExpression(node) ? unwrap(node.expression) : node);

/** Not the name of something that is declared, imported or accessed. */
const isValue = (node: ts.Expression): boolean => {
  const { parent } = node;
  if (ts.isCallExpression(parent) || ts.isNewExpression(parent)) return parent.expression !== node;
  if (ts.isPropertyAccessExpression(parent)) return false;
  if (ts.isBinaryExpression(parent)) return parent.right === node;
  if (ts.isVariableDeclaration(parent) || ts.isPropertyAssignment(parent) || ts.isPropertyDeclaration(parent) || ts.isParameter(parent)) return parent.initializer === node;
  if (ts.isShorthandPropertyAssignment(parent)) return parent.name === node;
  return (
    ts.isReturnStatement(parent) ||
    ts.isArrowFunction(parent) ||
    ts.isParenthesizedExpression(parent) ||
    ts.isConditionalExpression(parent) ||
    ts.isArrayLiteralExpression(parent) ||
    ts.isSpreadElement(parent) ||
    ts.isSpreadAssignment(parent) ||
    ts.isJsxExpression(parent) ||
    ts.isJsxSpreadAttribute(parent) ||
    ts.isYieldExpression(parent) ||
    ts.isAwaitExpression(parent)
  );
};

const expectedAt = (checker: ts.TypeChecker, node: ts.Expression): ts.Type | undefined => {
  const { parent } = node;
  if (ts.isBinaryExpression(parent)) return parent.operatorToken.kind === ts.SyntaxKind.EqualsToken ? checker.getTypeAtLocation(parent.left) : checker.getContextualType(node);
  // Without a type, a variable just gets the one of the value.
  if ((ts.isVariableDeclaration(parent) || ts.isPropertyDeclaration(parent)) && !parent.type) return undefined;
  return checker.getContextualType(node);
};

const isAnyType = (type: ts.Type): boolean => (type.flags & ts.TypeFlags.Any) !== 0;

const argumentsOf = (checker: ts.TypeChecker, type: ts.Type): readonly ts.Type[] => ((type as ts.ObjectType).objectFlags & ts.ObjectFlags.Reference ? checker.getTypeArguments(type as ts.TypeReference) : []);

const hasAny = (checker: ts.TypeChecker, type: ts.Type, depth = 0): boolean => isAnyType(type) || (depth < 3 && (type.flags & ts.TypeFlags.Object) !== 0 && argumentsOf(checker, type).some((part) => hasAny(checker, part, depth + 1)));

/** Whether a value gets a more exact type than it has. For `any[]`, the type of what is inside counts too. */
const loses = (checker: ts.TypeChecker, from: ts.Type, to: ts.Type, depth = 0): boolean => {
  if (to.flags & (ts.TypeFlags.Any | ts.TypeFlags.Unknown | ts.TypeFlags.TypeParameter)) return false;
  if (isAnyType(from)) return true;
  if (depth > 3) return false;
  const targets = to.isUnion() ? to.types : [to];
  if (targets.some((target) => (target.flags & ts.TypeFlags.Unknown) !== 0)) return false;
  const parts = argumentsOf(checker, from);
  const same = targets.map((target) => argumentsOf(checker, target)).filter((others, index) => others.length === parts.length && (targets[index] as ts.TypeReference).target === (from as ts.TypeReference).target);
  return same.length > 0 && same.every((others) => parts.some((part, index) => loses(checker, part, others[index]!, depth + 1)));
};
