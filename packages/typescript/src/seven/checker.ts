/** The type checker of TypeScript 7, with the methods of version 6 that the analysis uses. */
import type ts from "typescript";
import type * as ast from "typescript7/ast";
import { SignatureKind, SymbolFlags, TypeFlags } from "typescript7/sync";
import type { API, InterfaceType, Project, Signature, Symbol, Type, TypeReference } from "typescript7/sync";
import { hasSymbol, hasType, isCall, remember, type Remembered, rememberByFile, unknownOf } from "./batches.js";
import { createSymbolFinder } from "./javascript.js";
import { TypeView, type SignatureView, type SymbolView, createViews } from "./objects.js";

/** Finds the node of the program for one of a file that was read apart from it. */
export type FindNode = <T extends ast.Node>(node: T) => T;

/** Whether it was put together by a program, and not read from code. Version 6 has no answers about those, and 7 throws. */
const isMade = (node: ast.Node): boolean => typeof (node as { index?: number }).index !== "number";

/** Remembers the answers about two things together. */
const rememberPair = <First, Second, Answer>(ask: (first: First, second: Second) => Answer): ((first: First, second: Second) => Answer) => {
  const answers = remember((first: First) => remember((second: Second) => ask(first, second)));
  return (first, second) => answers(first)(second);
};

export const createChecker = (api: API, project: Project, findNode: FindNode): ts.TypeChecker => {
  const { checker } = project;
  const views = createViews(project);
  const symbolAt = (find: (node: ast.Node) => Symbol | undefined) => remember((node: ast.Node): SymbolView | undefined => (isMade(node) ? undefined : views.symbol(find(findNode(node)))));
  const typeOf = (find: (type: Type) => Type | undefined) => remember(({ raw }: TypeView): TypeView | undefined => views.type(find(raw)));
  const isType = (test: (type: Type) => boolean) => remember(({ raw }: TypeView): boolean => test(raw));
  const constant = (find: () => Type): (() => TypeView) => {
    let type: TypeView | undefined;
    return () => (type ??= views.type(find()));
  };

  const aliased = remember((symbol: Symbol): Symbol => checker.getAliasedSymbol(symbol));
  const getAliasedSymbol = remember(({ raw }: SymbolView) => {
    const found = aliased(raw);
    // It stops at `module.exports = other`, where version 6 goes on. If there are two of those, the first says nothing about the other.
    const isOther = found !== raw && found.name === "export=" && (found.flags & SymbolFlags.Alias) !== 0 && found.declarations.length === 1;
    return views.symbol(isOther ? aliased(found) : found);
  });
  const getImmediateAliasedSymbol = remember(({ raw }: SymbolView) => views.symbol(checker.getImmediateAliasedSymbol(raw)));
  const getPropertiesOfType = remember(({ raw }: TypeView) => checker.getPropertiesOfType(raw).map((symbol) => views.symbol(symbol)));
  const isArrayType = isType((type) => checker.isArrayType(type));

  const prepareSymbols = (nodes: readonly ast.Node[]): void => {
    const found = checker.getSymbolAtLocation(nodes);
    for (const [index, node] of nodes.entries()) nameAt.know(node, found[index]);
    const aliases = unknownOf(aliased, found, ({ flags }) => (flags & SymbolFlags.Alias) !== 0);
    const targets = api.batch(...aliases.map((symbol) => checker.getAliasedSymbol.gen(symbol)));
    const nearest = api.batch(...aliases.map((symbol) => checker.getImmediateAliasedSymbol.gen(symbol)));
    for (const [index, symbol] of aliases.entries()) {
      aliased.know(symbol, targets[index]!);
      getImmediateAliasedSymbol.know(views.symbol(symbol), views.symbol(nearest[index]));
    }
  };
  const nameAt: Remembered<ast.Node, Symbol | undefined> = rememberByFile(hasSymbol, (node) => checker.getSymbolAtLocation(node), prepareSymbols);
  const typeAt: Remembered<ast.Node, Type | undefined> = rememberByFile(
    hasType,
    (node) => checker.getTypeAtLocation(node),
    (nodes) => {
      const found = checker.getTypeAtLocation(nodes);
      for (const [index, node] of nodes.entries()) typeAt.know(node, found[index]);
      const types = unknownOf(getPropertiesOfType, found.map((type) => views.type(type)), ({ flags }) => (flags & TypeFlags.Object) !== 0);
      const properties = api.batch(...types.map(({ raw }) => checker.getPropertiesOfType.gen(raw)));
      const signatures = api.batch(...types.map(({ raw }) => checker.getSignaturesOfType.gen(raw, SignatureKind.Call)));
      const isArray = api.batch(...types.map(({ raw }) => checker.isArrayType.gen(raw)));
      for (const [index, type] of types.entries()) {
        getPropertiesOfType.know(type, properties[index]!.map((symbol) => views.symbol(symbol)));
        type.knowCallSignatures(signatures[index]!);
        isArrayType.know(type, isArray[index]!);
      }
    },
  );
  const signatureAt: Remembered<ast.Node, Signature> = rememberByFile(
    isCall,
    (node) => checker.getResolvedSignature(node),
    (nodes) => {
      const found = api.batch(...nodes.map((node) => checker.getResolvedSignature.gen(node)));
      for (const [index, node] of nodes.entries()) signatureAt.know(node, found[index]!);
    },
  );

  const getIndexInfosOfType = remember(({ raw }: TypeView) =>
    checker.getIndexInfosOfType(raw).map(({ keyType, valueType, isReadonly, declaration }) => ({
      keyType: views.type(keyType),
      type: views.type(valueType),
      isReadonly,
      declaration: declaration?.resolve(project),
    })),
  );

  const any = constant(() => checker.getAnyType());
  const methods = {
    // Not in version 6.
    prepareSymbols: (nodes: readonly ast.Node[]) => prepareSymbols(nodes.map(findNode).filter((node) => !nameAt.isKnown(node))),
    getTypeAtLocation: remember((node: ast.Node) => isMade(node) ? any() : views.type(typeAt(findNode(node)))),
    getSymbolAtLocation: symbolAt(createSymbolFinder(project, checker, nameAt)),
    getShorthandAssignmentValueSymbol: symbolAt((node) => checker.getShorthandAssignmentValueSymbol(node)),
    getResolvedSignature: remember((node: ast.Node): SignatureView | undefined => isMade(node) ? undefined : views.signature(signatureAt(findNode(node)))),
    getSignatureFromDeclaration: remember((node: ast.Node): SignatureView | undefined => isMade(node) ? undefined : views.signature(checker.getSignatureFromDeclaration(findNode(node)))),
    getContextualType: remember((node: ast.Expression) => views.type(checker.getContextualType(findNode(node)))),
    getTypeOfSymbolAtLocation: rememberPair((symbol: SymbolView, node: ast.Node) => views.type(checker.getTypeOfSymbolAtLocation(symbol.raw, findNode(node)))),
    getTypeOfSymbol: remember(({ raw }: SymbolView) => views.type(checker.getTypeOfSymbol(raw))),
    getDeclaredTypeOfSymbol: remember(({ raw }: SymbolView) => views.type(checker.getDeclaredTypeOfSymbol(raw))),
    getAliasedSymbol,
    getImmediateAliasedSymbol,
    getFullyQualifiedName: remember(({ raw }: SymbolView) => checker.getFullyQualifiedName(raw)),
    getExportsOfModule: remember(({ raw }: SymbolView) => checker.getExportsOfModule(raw).map((symbol) => views.symbol(symbol))),
    resolveName: (name: string, location: ast.Node | undefined, meaning: number, excludeGlobals: boolean) =>
      views.symbol(checker.resolveName(name, meaning, location && findNode(location), excludeGlobals)),
    getPropertiesOfType,
    getPropertyOfType: rememberPair(({ raw }: TypeView, name: string) => views.symbol(checker.getPropertyOfType(raw, name))),
    getSignaturesOfType: (type: TypeView, kind: ts.SignatureKind) => type.signatures(kind),
    getReturnTypeOfSignature: (signature: SignatureView) => signature.getReturnType(),
    getIndexInfosOfType,
    getIndexInfoOfType: rememberPair(({ raw }: TypeView, kind: number) => {
      const found = checker.getIndexInfoOfType(raw, kind);
      return found && { keyType: views.type(found.keyType), type: views.type(found.valueType), isReadonly: found.isReadonly, declaration: found.declaration?.resolve(project) };
    }),
    getIndexTypeOfType: rememberPair(({ raw }: TypeView, kind: number) => views.type(checker.getIndexTypeOfType(raw, kind))),
    getTypeArguments: remember(({ raw }: TypeView) => (raw.isTypeReference() || raw.isTupleType() ? checker.getTypeArguments(raw as TypeReference).map((type) => views.type(type)) : [])),
    getBaseTypes: remember(({ raw }: TypeView) => checker.getBaseTypes(raw as InterfaceType).map((type) => views.type(type))),
    getAwaitedType: typeOf((type) => checker.getAwaitedType(type)),
    getApparentType: typeOf((type) => checker.getApparentType(type)),
    getNonNullableType: typeOf((type) => checker.getNonNullableType(type)),
    getBaseConstraintOfType: typeOf((type) => checker.getBaseConstraintOfType(type)),
    isArrayType,
    isTupleType: isType((type) => checker.isTupleType(type)),
    isArrayLikeType: isType((type) => checker.isArrayLikeType(type)),
    isTypeAssignableTo: rememberPair((source: TypeView, target: TypeView) => checker.isTypeAssignableTo(source.raw, target.raw)),
    typeToString: remember(({ raw }: TypeView) => checker.typeToString(raw)),
    getAnyType: any,
    getNeverType: constant(() => checker.getNeverType()),
    getUndefinedType: constant(() => checker.getUndefinedType()),
  };
  // Only what the analysis uses is there. Its tests run with this too, so a method that is missing shows.
  return methods as unknown as ts.TypeChecker;
};
