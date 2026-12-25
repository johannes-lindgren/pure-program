/**
 * Symbols, types and signatures of TypeScript 7, with the properties that they
 * have in version 6. What takes a request is only asked for when it is used, and
 * only once.
 */
import type ts from "typescript";
import type * as ast from "typescript7/ast";
import type { LiteralType, NodeHandle, Project, Signature, Symbol, TupleTypeReference, Type, TypeReference, UnionOrIntersectionType } from "typescript7/sync";
import { ObjectFlags, SignatureKind, SymbolFlags, TypeFlags } from "typescript7/sync";
import { declarationIn, flagsOf, isPlaceholder } from "./javascript.js";

/** Gives the same view for the same object, so that views can be compared. */
export interface Views {
  readonly project: Project;
  symbol(raw: Symbol): SymbolView;
  symbol(raw: Symbol | undefined): SymbolView | undefined;
  type(raw: Type): TypeView;
  type(raw: Type | undefined): TypeView | undefined;
  signature(raw: Signature): SignatureView;
}

export const createViews = (project: Project): Views => {
  // The API keeps these too, as long as the program.
  const symbols = new Map<Symbol, SymbolView>();
  const types = new Map<Type, TypeView>();
  const signatures = new Map<Signature, SignatureView>();
  const viewIn = <Raw, View>(known: Map<Raw, View>, create: (raw: Raw) => View) =>
    (raw: Raw | undefined): View | undefined => {
      if (raw === undefined || raw === null) return undefined;
      let view = known.get(raw);
      if (!view) known.set(raw, (view = create(raw)));
      return view;
    };
  const views = {
    project,
    symbol: viewIn(symbols, (raw) => new SymbolView(raw, views)),
    type: viewIn(types, (raw) => new TypeView(raw, views)),
    signature: viewIn(signatures, (raw) => new SignatureView(raw, views)),
  } as Views;
  return views;
};

const NOTHING = globalThis.Symbol("nothing");

/** A value that is found when it is needed. */
class Lazy<T> {
  #value: T | typeof NOTHING = NOTHING;
  get(find: () => T): T {
    if (this.#value === NOTHING) this.#value = find();
    return this.#value as T;
  }
}

/**
 * Reading a property that only version 6 has would give `undefined`, and code
 * that is not pure could pass because of that. So it is an error.
 */
class Complete {}
Object.setPrototypeOf(
  Complete.prototype,
  new Proxy(Object.prototype, {
    get(target, name, object) {
      if (typeof name === "string" && !(name in target)) throw new Error(`${(object as object).constructor.name} has no property ${name}`);
      return Reflect.get(target, name, object) as unknown;
    },
  }),
);

export class SymbolView extends Complete {
  readonly #declarations = new Lazy<ast.Declaration[] | undefined>();
  readonly #exports = new Lazy<ReadonlyMap<string, SymbolView> | undefined>();
  readonly #members = new Lazy<ReadonlyMap<string, SymbolView> | undefined>();
  readonly #parent = new Lazy<SymbolView | undefined>();
  readonly #valueDeclaration = new Lazy<ast.Declaration | undefined>();
  readonly flags: number;
  readonly name: string;
  readonly escapedName: string;

  constructor(
    readonly raw: Symbol,
    private readonly views: Views,
  ) {
    super();
    this.flags = flagsOf(raw, views.project);
    this.name = raw.name;
    this.escapedName = raw.escapedName;
  }

  #resolve(handle: NodeHandle<ast.Declaration>): ast.Declaration | undefined {
    const declaration = handle.resolve(this.views.project);
    return declaration && declarationIn(this.raw, declaration);
  }
  #table(find: () => ReadonlyMap<string, Symbol>): ReadonlyMap<string, SymbolView> | undefined {
    const table = find();
    return table.size === 0 ? undefined : new Map([...table].map(([name, symbol]) => [name, this.views.symbol(symbol)]));
  }

  get declarations(): ast.Declaration[] | undefined {
    return this.#declarations.get(() => {
      const found = this.raw.declarations.flatMap((handle) => this.#resolve(handle) ?? []);
      const real = found.filter((declaration) => !isPlaceholder(declaration));
      return real.length > 0 ? real : found.length > 0 ? found : undefined;
    });
  }
  get valueDeclaration(): ast.Declaration | undefined {
    return this.#valueDeclaration.get(() => {
      const found = this.raw.valueDeclaration && this.#resolve(this.raw.valueDeclaration);
      return found && isPlaceholder(found) ? this.declarations?.[0] : found;
    });
  }
  get exports(): ReadonlyMap<string, SymbolView> | undefined {
    return this.#exports.get(() => this.#table(() => this.raw.getExports() as ReadonlyMap<string, Symbol>));
  }
  get members(): ReadonlyMap<string, SymbolView> | undefined {
    return this.#members.get(() => this.#table(() => this.raw.getMembers() as ReadonlyMap<string, Symbol>));
  }
  get parent(): SymbolView | undefined {
    return this.#parent.get(() => this.views.symbol(this.raw.getParent()));
  }
  getName(): string {
    return this.name;
  }
  getEscapedName(): string {
    return this.escapedName;
  }
  getFlags(): number {
    return this.flags;
  }
  getDeclarations(): ast.Declaration[] | undefined {
    return this.declarations;
  }
}

export class TypeView extends Complete {
  readonly #symbol = new Lazy<SymbolView | undefined>();
  readonly #aliasSymbol = new Lazy<SymbolView | undefined>();
  readonly #aliasTypeArguments = new Lazy<TypeView[] | undefined>();
  readonly #types = new Lazy<TypeView[] | undefined>();
  readonly #target = new Lazy<TypeView | undefined>();
  readonly #callSignatures = new Lazy<SignatureView[]>();
  readonly #constructSignatures = new Lazy<SignatureView[]>();
  readonly #properties = new Lazy<SymbolView[]>();
  readonly #property = new Map<string, SymbolView | undefined>();
  readonly flags: number;
  readonly objectFlags: number;

  constructor(
    readonly raw: Type,
    private readonly views: Views,
  ) {
    super();
    this.flags = raw.flags;
    this.objectFlags = (raw as { objectFlags?: number }).objectFlags ?? 0;
  }

  get symbol(): SymbolView | undefined {
    return this.#symbol.get(() => this.views.symbol(this.raw.getSymbol()));
  }
  get aliasSymbol(): SymbolView | undefined {
    return this.#aliasSymbol.get(() => this.views.symbol(this.raw.getAliasSymbol()));
  }
  get aliasTypeArguments(): TypeView[] | undefined {
    return this.#aliasTypeArguments.get(() => {
      const found = this.raw.getAliasTypeArguments();
      return found.length > 0 ? found.map((type) => this.views.type(type)) : undefined;
    });
  }
  get types(): TypeView[] | undefined {
    return this.#types.get(() => (this.isUnionOrIntersection() ? (this.raw as UnionOrIntersectionType).getTypes().map((type) => this.views.type(type)) : undefined));
  }
  /** The type that `Array<string>` is made of. */
  get target(): TypeView | undefined {
    return this.#target.get(() => (this.raw.isTypeReference() || this.raw.isTupleType() ? this.views.type((this.raw as TypeReference | TupleTypeReference).getTarget()) : undefined));
  }
  /** The value of a literal type, such as `"text"`. */
  get value(): unknown {
    const { value } = this.raw as LiteralType;
    return typeof value === "bigint" ? { negative: value < 0n, base10Value: String(value < 0n ? -value : value) } : value;
  }
  /** Of the type of one symbol, such as `Symbol.iterator`: the name of properties with it. */
  get escapedName(): string | undefined {
    if (!(this.flags & TypeFlags.UniqueESSymbol) || !this.symbol) return undefined;
    return `__@${this.symbol.escapedName}@${this.symbol.raw.id}`;
  }
  getSymbol(): SymbolView | undefined {
    return this.symbol;
  }
  getFlags(): number {
    return this.flags;
  }
  isUnion(): boolean {
    return (this.flags & TypeFlags.Union) !== 0;
  }
  isIntersection(): boolean {
    return (this.flags & TypeFlags.Intersection) !== 0;
  }
  isUnionOrIntersection(): boolean {
    return (this.flags & TypeFlags.UnionOrIntersection) !== 0;
  }
  isLiteral(): boolean {
    return (this.flags & (TypeFlags.StringLiteral | TypeFlags.NumberLiteral | TypeFlags.BigIntLiteral)) !== 0;
  }
  isStringLiteral(): boolean {
    return (this.flags & TypeFlags.StringLiteral) !== 0;
  }
  isNumberLiteral(): boolean {
    return (this.flags & TypeFlags.NumberLiteral) !== 0;
  }
  isTypeParameter(): boolean {
    return (this.flags & TypeFlags.TypeParameter) !== 0;
  }
  isClassOrInterface(): boolean {
    return (this.objectFlags & (ObjectFlags.Class | ObjectFlags.Interface)) !== 0;
  }
  isClass(): boolean {
    return (this.objectFlags & ObjectFlags.Class) !== 0;
  }
  getCallSignatures(): SignatureView[] {
    return this.#callSignatures.get(() => this.raw.getCallSignatures().map((signature) => this.views.signature(signature)));
  }
  /** For those that were found together with others. */
  knowCallSignatures(found: readonly Signature[]): void {
    this.#callSignatures.get(() => found.map((signature) => this.views.signature(signature)));
  }
  getConstructSignatures(): SignatureView[] {
    return this.#constructSignatures.get(() => this.raw.getConstructSignatures().map((signature) => this.views.signature(signature)));
  }
  signatures(kind: ts.SignatureKind): SignatureView[] {
    return (kind as number) === SignatureKind.Call ? this.getCallSignatures() : this.getConstructSignatures();
  }
  getProperties(): SymbolView[] {
    return this.#properties.get(() => this.raw.getProperties().map((symbol) => this.views.symbol(symbol)));
  }
  getProperty(name: string): SymbolView | undefined {
    if (!this.#property.has(name)) this.#property.set(name, this.views.symbol(this.raw.getProperty(name)));
    return this.#property.get(name);
  }
  getStringIndexType(): TypeView | undefined {
    return this.views.type(this.raw.getStringIndexType());
  }
  getNumberIndexType(): TypeView | undefined {
    return this.views.type(this.raw.getNumberIndexType());
  }
  getBaseTypes(): TypeView[] | undefined {
    return this.raw.getBaseTypes()?.map((type) => this.views.type(type));
  }
  getNonNullableType(): TypeView {
    return this.views.type(this.raw.getNonNullableType());
  }
}

export class SignatureView extends Complete {
  readonly #declaration = new Lazy<ast.Declaration | undefined>();
  readonly #parameters = new Lazy<SymbolView[]>();
  readonly #typeParameters = new Lazy<TypeView[] | undefined>();
  readonly #returnType = new Lazy<TypeView>();

  constructor(
    readonly raw: Signature,
    private readonly views: Views,
  ) {
    super();
  }

  get declaration(): ast.Declaration | undefined {
    return this.#declaration.get(() => this.raw.declaration?.resolve(this.views.project));
  }
  get parameters(): SymbolView[] {
    return this.#parameters.get(() => this.raw.getParameters().map((symbol) => this.views.symbol(symbol)));
  }
  get typeParameters(): TypeView[] | undefined {
    return this.#typeParameters.get(() => {
      const found = this.raw.getTypeParameters();
      return found.length > 0 ? found.map((type) => this.views.type(type)) : undefined;
    });
  }
  getDeclaration(): ast.Declaration | undefined {
    return this.declaration;
  }
  getParameters(): SymbolView[] {
    return this.parameters;
  }
  getTypeParameters(): TypeView[] | undefined {
    return this.typeParameters;
  }
  getReturnType(): TypeView {
    return this.#returnType.get(() => this.views.type(this.raw.getReturnType()));
  }
}
