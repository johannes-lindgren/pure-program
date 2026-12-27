// Made by generate.mjs. Do not edit.

/// The version of TypeScript that this is about.
pub const VERSION: &str = "7.1.2";
pub const PROTOCOL_VERSION: u8 = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u16)]
pub enum SyntaxKind {
    Unknown,
    EndOfFile,
    SingleLineCommentTrivia,
    MultiLineCommentTrivia,
    NewLineTrivia,
    WhitespaceTrivia,
    ConflictMarkerTrivia,
    NonTextFileMarkerTrivia,
    NumericLiteral,
    BigIntLiteral,
    StringLiteral,
    JsxText,
    JsxTextAllWhiteSpaces,
    RegularExpressionLiteral,
    NoSubstitutionTemplateLiteral,
    TemplateHead,
    TemplateMiddle,
    TemplateTail,
    OpenBraceToken,
    CloseBraceToken,
    OpenParenToken,
    CloseParenToken,
    OpenBracketToken,
    CloseBracketToken,
    DotToken,
    DotDotDotToken,
    SemicolonToken,
    CommaToken,
    QuestionDotToken,
    LessThanToken,
    LessThanSlashToken,
    GreaterThanToken,
    LessThanEqualsToken,
    GreaterThanEqualsToken,
    EqualsEqualsToken,
    ExclamationEqualsToken,
    EqualsEqualsEqualsToken,
    ExclamationEqualsEqualsToken,
    EqualsGreaterThanToken,
    PlusToken,
    MinusToken,
    AsteriskToken,
    AsteriskAsteriskToken,
    SlashToken,
    PercentToken,
    PlusPlusToken,
    MinusMinusToken,
    LessThanLessThanToken,
    GreaterThanGreaterThanToken,
    GreaterThanGreaterThanGreaterThanToken,
    AmpersandToken,
    BarToken,
    CaretToken,
    ExclamationToken,
    TildeToken,
    AmpersandAmpersandToken,
    BarBarToken,
    QuestionToken,
    ColonToken,
    AtToken,
    QuestionQuestionToken,
    BacktickToken,
    HashToken,
    EqualsToken,
    PlusEqualsToken,
    MinusEqualsToken,
    AsteriskEqualsToken,
    AsteriskAsteriskEqualsToken,
    SlashEqualsToken,
    PercentEqualsToken,
    LessThanLessThanEqualsToken,
    GreaterThanGreaterThanEqualsToken,
    GreaterThanGreaterThanGreaterThanEqualsToken,
    AmpersandEqualsToken,
    BarEqualsToken,
    BarBarEqualsToken,
    AmpersandAmpersandEqualsToken,
    QuestionQuestionEqualsToken,
    CaretEqualsToken,
    Identifier,
    PrivateIdentifier,
    JSDocCommentTextToken,
    BreakKeyword,
    CaseKeyword,
    CatchKeyword,
    ClassKeyword,
    ConstKeyword,
    ContinueKeyword,
    DebuggerKeyword,
    DefaultKeyword,
    DeleteKeyword,
    DoKeyword,
    ElseKeyword,
    EnumKeyword,
    ExportKeyword,
    ExtendsKeyword,
    FalseKeyword,
    FinallyKeyword,
    ForKeyword,
    FunctionKeyword,
    IfKeyword,
    ImportKeyword,
    InKeyword,
    InstanceOfKeyword,
    NewKeyword,
    NullKeyword,
    ReturnKeyword,
    SuperKeyword,
    SwitchKeyword,
    ThisKeyword,
    ThrowKeyword,
    TrueKeyword,
    TryKeyword,
    TypeOfKeyword,
    VarKeyword,
    VoidKeyword,
    WhileKeyword,
    WithKeyword,
    ImplementsKeyword,
    InterfaceKeyword,
    LetKeyword,
    PackageKeyword,
    PrivateKeyword,
    ProtectedKeyword,
    PublicKeyword,
    StaticKeyword,
    YieldKeyword,
    AbstractKeyword,
    AccessorKeyword,
    AsKeyword,
    AssertsKeyword,
    AssertKeyword,
    AnyKeyword,
    AsyncKeyword,
    AwaitKeyword,
    BooleanKeyword,
    ConstructorKeyword,
    DeclareKeyword,
    GetKeyword,
    InferKeyword,
    IntrinsicKeyword,
    IsKeyword,
    KeyOfKeyword,
    ModuleKeyword,
    NamespaceKeyword,
    NeverKeyword,
    OutKeyword,
    ReadonlyKeyword,
    RequireKeyword,
    NumberKeyword,
    ObjectKeyword,
    SatisfiesKeyword,
    SetKeyword,
    StringKeyword,
    SymbolKeyword,
    TypeKeyword,
    UndefinedKeyword,
    UniqueKeyword,
    UnknownKeyword,
    UsingKeyword,
    FromKeyword,
    GlobalKeyword,
    BigIntKeyword,
    OverrideKeyword,
    OfKeyword,
    DeferKeyword,
    SourceKeyword,
    QualifiedName,
    ComputedPropertyName,
    TypeParameter,
    Parameter,
    Decorator,
    PropertySignature,
    PropertyDeclaration,
    MethodSignature,
    MethodDeclaration,
    ClassStaticBlockDeclaration,
    Constructor,
    GetAccessor,
    SetAccessor,
    CallSignature,
    ConstructSignature,
    IndexSignature,
    TypePredicate,
    TypeReference,
    FunctionType,
    ConstructorType,
    TypeQuery,
    TypeLiteral,
    ArrayType,
    TupleType,
    OptionalType,
    RestType,
    UnionType,
    IntersectionType,
    ConditionalType,
    InferType,
    ParenthesizedType,
    ThisType,
    TypeOperator,
    IndexedAccessType,
    MappedType,
    LiteralType,
    NamedTupleMember,
    TemplateLiteralType,
    TemplateLiteralTypeSpan,
    ImportType,
    ObjectBindingPattern,
    ArrayBindingPattern,
    BindingElement,
    ArrayLiteralExpression,
    ObjectLiteralExpression,
    PropertyAccessExpression,
    ElementAccessExpression,
    CallExpression,
    NewExpression,
    TaggedTemplateExpression,
    TypeAssertionExpression,
    ParenthesizedExpression,
    FunctionExpression,
    ArrowFunction,
    DeleteExpression,
    TypeOfExpression,
    VoidExpression,
    AwaitExpression,
    PrefixUnaryExpression,
    PostfixUnaryExpression,
    BinaryExpression,
    ConditionalExpression,
    TemplateExpression,
    YieldExpression,
    SpreadElement,
    ClassExpression,
    OmittedExpression,
    ExpressionWithTypeArguments,
    AsExpression,
    NonNullExpression,
    MetaProperty,
    SyntheticExpression,
    SatisfiesExpression,
    TemplateSpan,
    SemicolonClassElement,
    Block,
    EmptyStatement,
    VariableStatement,
    ExpressionStatement,
    IfStatement,
    DoStatement,
    WhileStatement,
    ForStatement,
    ForInStatement,
    ForOfStatement,
    ContinueStatement,
    BreakStatement,
    ReturnStatement,
    WithStatement,
    SwitchStatement,
    LabeledStatement,
    ThrowStatement,
    TryStatement,
    DebuggerStatement,
    VariableDeclaration,
    VariableDeclarationList,
    FunctionDeclaration,
    ClassDeclaration,
    InterfaceDeclaration,
    TypeAliasDeclaration,
    EnumDeclaration,
    ModuleDeclaration,
    ModuleBlock,
    CaseBlock,
    NamespaceExportDeclaration,
    ImportEqualsDeclaration,
    ImportDeclaration,
    ImportClause,
    NamespaceImport,
    NamedImports,
    ImportSpecifier,
    ExportAssignment,
    ExportDeclaration,
    NamedExports,
    NamespaceExport,
    ExportSpecifier,
    MissingDeclaration,
    ExternalModuleReference,
    JsxElement,
    JsxSelfClosingElement,
    JsxOpeningElement,
    JsxClosingElement,
    JsxFragment,
    JsxOpeningFragment,
    JsxClosingFragment,
    JsxAttribute,
    JsxAttributes,
    JsxSpreadAttribute,
    JsxExpression,
    JsxNamespacedName,
    CaseClause,
    DefaultClause,
    HeritageClause,
    CatchClause,
    ImportAttributes,
    ImportAttribute,
    PropertyAssignment,
    ShorthandPropertyAssignment,
    SpreadAssignment,
    EnumMember,
    SourceFile,
    JSDocTypeExpression,
    JSDocNameReference,
    JSDocAllType,
    JSDocNullableType,
    JSDocNonNullableType,
    JSDocOptionalType,
    JSDocVariadicType,
    JSDoc,
    JSDocText,
    JSDocTypeLiteral,
    JSDocSignature,
    JSDocLink,
    JSDocLinkCode,
    JSDocLinkPlain,
    JSDocUnknownTag,
    JSDocAugmentsTag,
    JSDocImplementsTag,
    JSDocDeprecatedTag,
    JSDocPublicTag,
    JSDocPrivateTag,
    JSDocProtectedTag,
    JSDocReadonlyTag,
    JSDocOverrideTag,
    JSDocCallbackTag,
    JSDocOverloadTag,
    JSDocParameterTag,
    JSDocReturnTag,
    JSDocThisTag,
    JSDocTypeTag,
    JSDocTemplateTag,
    JSDocTypedefTag,
    JSDocSeeTag,
    JSDocPropertyTag,
    JSDocThrowsTag,
    JSDocSatisfiesTag,
    JSDocImportTag,
    SyntaxList,
    JSTypeAliasDeclaration,
    JSImportDeclaration,
    NotEmittedStatement,
    PartiallyEmittedExpression,
    SyntheticReferenceExpression,
    NotEmittedTypeElement,
    Count,
}

#[allow(non_upper_case_globals)]
impl SyntaxKind {
    pub const FirstAssignment: SyntaxKind = SyntaxKind::EqualsToken;
    pub const LastAssignment: SyntaxKind = SyntaxKind::CaretEqualsToken;
    pub const FirstCompoundAssignment: SyntaxKind = SyntaxKind::PlusEqualsToken;
    pub const LastCompoundAssignment: SyntaxKind = SyntaxKind::CaretEqualsToken;
    pub const FirstReservedWord: SyntaxKind = SyntaxKind::BreakKeyword;
    pub const LastReservedWord: SyntaxKind = SyntaxKind::WithKeyword;
    pub const FirstKeyword: SyntaxKind = SyntaxKind::BreakKeyword;
    pub const LastKeyword: SyntaxKind = SyntaxKind::SourceKeyword;
    pub const FirstFutureReservedWord: SyntaxKind = SyntaxKind::ImplementsKeyword;
    pub const LastFutureReservedWord: SyntaxKind = SyntaxKind::YieldKeyword;
    pub const FirstTypeNode: SyntaxKind = SyntaxKind::TypePredicate;
    pub const LastTypeNode: SyntaxKind = SyntaxKind::ImportType;
    pub const FirstPunctuation: SyntaxKind = SyntaxKind::OpenBraceToken;
    pub const LastPunctuation: SyntaxKind = SyntaxKind::CaretEqualsToken;
    pub const FirstToken: SyntaxKind = SyntaxKind::Unknown;
    pub const LastToken: SyntaxKind = SyntaxKind::SourceKeyword;
    pub const FirstLiteralToken: SyntaxKind = SyntaxKind::NumericLiteral;
    pub const LastLiteralToken: SyntaxKind = SyntaxKind::NoSubstitutionTemplateLiteral;
    pub const FirstTemplateToken: SyntaxKind = SyntaxKind::NoSubstitutionTemplateLiteral;
    pub const LastTemplateToken: SyntaxKind = SyntaxKind::TemplateTail;
    pub const FirstBinaryOperator: SyntaxKind = SyntaxKind::LessThanToken;
    pub const LastBinaryOperator: SyntaxKind = SyntaxKind::CaretEqualsToken;
    pub const FirstStatement: SyntaxKind = SyntaxKind::VariableStatement;
    pub const LastStatement: SyntaxKind = SyntaxKind::DebuggerStatement;
    pub const FirstNode: SyntaxKind = SyntaxKind::QualifiedName;
    pub const FirstJSDocNode: SyntaxKind = SyntaxKind::JSDocTypeExpression;
    pub const LastJSDocNode: SyntaxKind = SyntaxKind::JSDocImportTag;
    pub const FirstJSDocTagNode: SyntaxKind = SyntaxKind::JSDocUnknownTag;
    pub const LastJSDocTagNode: SyntaxKind = SyntaxKind::JSDocImportTag;
    pub const FirstContextualKeyword: SyntaxKind = SyntaxKind::AbstractKeyword;
    pub const LastContextualKeyword: SyntaxKind = SyntaxKind::SourceKeyword;
    pub const LastUnaryOperator: SyntaxKind = SyntaxKind::TildeToken;
    pub const FirstTriviaToken: SyntaxKind = SyntaxKind::SingleLineCommentTrivia;
    pub const LastTriviaToken: SyntaxKind = SyntaxKind::ConflictMarkerTrivia;

    pub(crate) const ALL: [SyntaxKind; 352] = [
        SyntaxKind::Unknown,
        SyntaxKind::EndOfFile,
        SyntaxKind::SingleLineCommentTrivia,
        SyntaxKind::MultiLineCommentTrivia,
        SyntaxKind::NewLineTrivia,
        SyntaxKind::WhitespaceTrivia,
        SyntaxKind::ConflictMarkerTrivia,
        SyntaxKind::NonTextFileMarkerTrivia,
        SyntaxKind::NumericLiteral,
        SyntaxKind::BigIntLiteral,
        SyntaxKind::StringLiteral,
        SyntaxKind::JsxText,
        SyntaxKind::JsxTextAllWhiteSpaces,
        SyntaxKind::RegularExpressionLiteral,
        SyntaxKind::NoSubstitutionTemplateLiteral,
        SyntaxKind::TemplateHead,
        SyntaxKind::TemplateMiddle,
        SyntaxKind::TemplateTail,
        SyntaxKind::OpenBraceToken,
        SyntaxKind::CloseBraceToken,
        SyntaxKind::OpenParenToken,
        SyntaxKind::CloseParenToken,
        SyntaxKind::OpenBracketToken,
        SyntaxKind::CloseBracketToken,
        SyntaxKind::DotToken,
        SyntaxKind::DotDotDotToken,
        SyntaxKind::SemicolonToken,
        SyntaxKind::CommaToken,
        SyntaxKind::QuestionDotToken,
        SyntaxKind::LessThanToken,
        SyntaxKind::LessThanSlashToken,
        SyntaxKind::GreaterThanToken,
        SyntaxKind::LessThanEqualsToken,
        SyntaxKind::GreaterThanEqualsToken,
        SyntaxKind::EqualsEqualsToken,
        SyntaxKind::ExclamationEqualsToken,
        SyntaxKind::EqualsEqualsEqualsToken,
        SyntaxKind::ExclamationEqualsEqualsToken,
        SyntaxKind::EqualsGreaterThanToken,
        SyntaxKind::PlusToken,
        SyntaxKind::MinusToken,
        SyntaxKind::AsteriskToken,
        SyntaxKind::AsteriskAsteriskToken,
        SyntaxKind::SlashToken,
        SyntaxKind::PercentToken,
        SyntaxKind::PlusPlusToken,
        SyntaxKind::MinusMinusToken,
        SyntaxKind::LessThanLessThanToken,
        SyntaxKind::GreaterThanGreaterThanToken,
        SyntaxKind::GreaterThanGreaterThanGreaterThanToken,
        SyntaxKind::AmpersandToken,
        SyntaxKind::BarToken,
        SyntaxKind::CaretToken,
        SyntaxKind::ExclamationToken,
        SyntaxKind::TildeToken,
        SyntaxKind::AmpersandAmpersandToken,
        SyntaxKind::BarBarToken,
        SyntaxKind::QuestionToken,
        SyntaxKind::ColonToken,
        SyntaxKind::AtToken,
        SyntaxKind::QuestionQuestionToken,
        SyntaxKind::BacktickToken,
        SyntaxKind::HashToken,
        SyntaxKind::EqualsToken,
        SyntaxKind::PlusEqualsToken,
        SyntaxKind::MinusEqualsToken,
        SyntaxKind::AsteriskEqualsToken,
        SyntaxKind::AsteriskAsteriskEqualsToken,
        SyntaxKind::SlashEqualsToken,
        SyntaxKind::PercentEqualsToken,
        SyntaxKind::LessThanLessThanEqualsToken,
        SyntaxKind::GreaterThanGreaterThanEqualsToken,
        SyntaxKind::GreaterThanGreaterThanGreaterThanEqualsToken,
        SyntaxKind::AmpersandEqualsToken,
        SyntaxKind::BarEqualsToken,
        SyntaxKind::BarBarEqualsToken,
        SyntaxKind::AmpersandAmpersandEqualsToken,
        SyntaxKind::QuestionQuestionEqualsToken,
        SyntaxKind::CaretEqualsToken,
        SyntaxKind::Identifier,
        SyntaxKind::PrivateIdentifier,
        SyntaxKind::JSDocCommentTextToken,
        SyntaxKind::BreakKeyword,
        SyntaxKind::CaseKeyword,
        SyntaxKind::CatchKeyword,
        SyntaxKind::ClassKeyword,
        SyntaxKind::ConstKeyword,
        SyntaxKind::ContinueKeyword,
        SyntaxKind::DebuggerKeyword,
        SyntaxKind::DefaultKeyword,
        SyntaxKind::DeleteKeyword,
        SyntaxKind::DoKeyword,
        SyntaxKind::ElseKeyword,
        SyntaxKind::EnumKeyword,
        SyntaxKind::ExportKeyword,
        SyntaxKind::ExtendsKeyword,
        SyntaxKind::FalseKeyword,
        SyntaxKind::FinallyKeyword,
        SyntaxKind::ForKeyword,
        SyntaxKind::FunctionKeyword,
        SyntaxKind::IfKeyword,
        SyntaxKind::ImportKeyword,
        SyntaxKind::InKeyword,
        SyntaxKind::InstanceOfKeyword,
        SyntaxKind::NewKeyword,
        SyntaxKind::NullKeyword,
        SyntaxKind::ReturnKeyword,
        SyntaxKind::SuperKeyword,
        SyntaxKind::SwitchKeyword,
        SyntaxKind::ThisKeyword,
        SyntaxKind::ThrowKeyword,
        SyntaxKind::TrueKeyword,
        SyntaxKind::TryKeyword,
        SyntaxKind::TypeOfKeyword,
        SyntaxKind::VarKeyword,
        SyntaxKind::VoidKeyword,
        SyntaxKind::WhileKeyword,
        SyntaxKind::WithKeyword,
        SyntaxKind::ImplementsKeyword,
        SyntaxKind::InterfaceKeyword,
        SyntaxKind::LetKeyword,
        SyntaxKind::PackageKeyword,
        SyntaxKind::PrivateKeyword,
        SyntaxKind::ProtectedKeyword,
        SyntaxKind::PublicKeyword,
        SyntaxKind::StaticKeyword,
        SyntaxKind::YieldKeyword,
        SyntaxKind::AbstractKeyword,
        SyntaxKind::AccessorKeyword,
        SyntaxKind::AsKeyword,
        SyntaxKind::AssertsKeyword,
        SyntaxKind::AssertKeyword,
        SyntaxKind::AnyKeyword,
        SyntaxKind::AsyncKeyword,
        SyntaxKind::AwaitKeyword,
        SyntaxKind::BooleanKeyword,
        SyntaxKind::ConstructorKeyword,
        SyntaxKind::DeclareKeyword,
        SyntaxKind::GetKeyword,
        SyntaxKind::InferKeyword,
        SyntaxKind::IntrinsicKeyword,
        SyntaxKind::IsKeyword,
        SyntaxKind::KeyOfKeyword,
        SyntaxKind::ModuleKeyword,
        SyntaxKind::NamespaceKeyword,
        SyntaxKind::NeverKeyword,
        SyntaxKind::OutKeyword,
        SyntaxKind::ReadonlyKeyword,
        SyntaxKind::RequireKeyword,
        SyntaxKind::NumberKeyword,
        SyntaxKind::ObjectKeyword,
        SyntaxKind::SatisfiesKeyword,
        SyntaxKind::SetKeyword,
        SyntaxKind::StringKeyword,
        SyntaxKind::SymbolKeyword,
        SyntaxKind::TypeKeyword,
        SyntaxKind::UndefinedKeyword,
        SyntaxKind::UniqueKeyword,
        SyntaxKind::UnknownKeyword,
        SyntaxKind::UsingKeyword,
        SyntaxKind::FromKeyword,
        SyntaxKind::GlobalKeyword,
        SyntaxKind::BigIntKeyword,
        SyntaxKind::OverrideKeyword,
        SyntaxKind::OfKeyword,
        SyntaxKind::DeferKeyword,
        SyntaxKind::SourceKeyword,
        SyntaxKind::QualifiedName,
        SyntaxKind::ComputedPropertyName,
        SyntaxKind::TypeParameter,
        SyntaxKind::Parameter,
        SyntaxKind::Decorator,
        SyntaxKind::PropertySignature,
        SyntaxKind::PropertyDeclaration,
        SyntaxKind::MethodSignature,
        SyntaxKind::MethodDeclaration,
        SyntaxKind::ClassStaticBlockDeclaration,
        SyntaxKind::Constructor,
        SyntaxKind::GetAccessor,
        SyntaxKind::SetAccessor,
        SyntaxKind::CallSignature,
        SyntaxKind::ConstructSignature,
        SyntaxKind::IndexSignature,
        SyntaxKind::TypePredicate,
        SyntaxKind::TypeReference,
        SyntaxKind::FunctionType,
        SyntaxKind::ConstructorType,
        SyntaxKind::TypeQuery,
        SyntaxKind::TypeLiteral,
        SyntaxKind::ArrayType,
        SyntaxKind::TupleType,
        SyntaxKind::OptionalType,
        SyntaxKind::RestType,
        SyntaxKind::UnionType,
        SyntaxKind::IntersectionType,
        SyntaxKind::ConditionalType,
        SyntaxKind::InferType,
        SyntaxKind::ParenthesizedType,
        SyntaxKind::ThisType,
        SyntaxKind::TypeOperator,
        SyntaxKind::IndexedAccessType,
        SyntaxKind::MappedType,
        SyntaxKind::LiteralType,
        SyntaxKind::NamedTupleMember,
        SyntaxKind::TemplateLiteralType,
        SyntaxKind::TemplateLiteralTypeSpan,
        SyntaxKind::ImportType,
        SyntaxKind::ObjectBindingPattern,
        SyntaxKind::ArrayBindingPattern,
        SyntaxKind::BindingElement,
        SyntaxKind::ArrayLiteralExpression,
        SyntaxKind::ObjectLiteralExpression,
        SyntaxKind::PropertyAccessExpression,
        SyntaxKind::ElementAccessExpression,
        SyntaxKind::CallExpression,
        SyntaxKind::NewExpression,
        SyntaxKind::TaggedTemplateExpression,
        SyntaxKind::TypeAssertionExpression,
        SyntaxKind::ParenthesizedExpression,
        SyntaxKind::FunctionExpression,
        SyntaxKind::ArrowFunction,
        SyntaxKind::DeleteExpression,
        SyntaxKind::TypeOfExpression,
        SyntaxKind::VoidExpression,
        SyntaxKind::AwaitExpression,
        SyntaxKind::PrefixUnaryExpression,
        SyntaxKind::PostfixUnaryExpression,
        SyntaxKind::BinaryExpression,
        SyntaxKind::ConditionalExpression,
        SyntaxKind::TemplateExpression,
        SyntaxKind::YieldExpression,
        SyntaxKind::SpreadElement,
        SyntaxKind::ClassExpression,
        SyntaxKind::OmittedExpression,
        SyntaxKind::ExpressionWithTypeArguments,
        SyntaxKind::AsExpression,
        SyntaxKind::NonNullExpression,
        SyntaxKind::MetaProperty,
        SyntaxKind::SyntheticExpression,
        SyntaxKind::SatisfiesExpression,
        SyntaxKind::TemplateSpan,
        SyntaxKind::SemicolonClassElement,
        SyntaxKind::Block,
        SyntaxKind::EmptyStatement,
        SyntaxKind::VariableStatement,
        SyntaxKind::ExpressionStatement,
        SyntaxKind::IfStatement,
        SyntaxKind::DoStatement,
        SyntaxKind::WhileStatement,
        SyntaxKind::ForStatement,
        SyntaxKind::ForInStatement,
        SyntaxKind::ForOfStatement,
        SyntaxKind::ContinueStatement,
        SyntaxKind::BreakStatement,
        SyntaxKind::ReturnStatement,
        SyntaxKind::WithStatement,
        SyntaxKind::SwitchStatement,
        SyntaxKind::LabeledStatement,
        SyntaxKind::ThrowStatement,
        SyntaxKind::TryStatement,
        SyntaxKind::DebuggerStatement,
        SyntaxKind::VariableDeclaration,
        SyntaxKind::VariableDeclarationList,
        SyntaxKind::FunctionDeclaration,
        SyntaxKind::ClassDeclaration,
        SyntaxKind::InterfaceDeclaration,
        SyntaxKind::TypeAliasDeclaration,
        SyntaxKind::EnumDeclaration,
        SyntaxKind::ModuleDeclaration,
        SyntaxKind::ModuleBlock,
        SyntaxKind::CaseBlock,
        SyntaxKind::NamespaceExportDeclaration,
        SyntaxKind::ImportEqualsDeclaration,
        SyntaxKind::ImportDeclaration,
        SyntaxKind::ImportClause,
        SyntaxKind::NamespaceImport,
        SyntaxKind::NamedImports,
        SyntaxKind::ImportSpecifier,
        SyntaxKind::ExportAssignment,
        SyntaxKind::ExportDeclaration,
        SyntaxKind::NamedExports,
        SyntaxKind::NamespaceExport,
        SyntaxKind::ExportSpecifier,
        SyntaxKind::MissingDeclaration,
        SyntaxKind::ExternalModuleReference,
        SyntaxKind::JsxElement,
        SyntaxKind::JsxSelfClosingElement,
        SyntaxKind::JsxOpeningElement,
        SyntaxKind::JsxClosingElement,
        SyntaxKind::JsxFragment,
        SyntaxKind::JsxOpeningFragment,
        SyntaxKind::JsxClosingFragment,
        SyntaxKind::JsxAttribute,
        SyntaxKind::JsxAttributes,
        SyntaxKind::JsxSpreadAttribute,
        SyntaxKind::JsxExpression,
        SyntaxKind::JsxNamespacedName,
        SyntaxKind::CaseClause,
        SyntaxKind::DefaultClause,
        SyntaxKind::HeritageClause,
        SyntaxKind::CatchClause,
        SyntaxKind::ImportAttributes,
        SyntaxKind::ImportAttribute,
        SyntaxKind::PropertyAssignment,
        SyntaxKind::ShorthandPropertyAssignment,
        SyntaxKind::SpreadAssignment,
        SyntaxKind::EnumMember,
        SyntaxKind::SourceFile,
        SyntaxKind::JSDocTypeExpression,
        SyntaxKind::JSDocNameReference,
        SyntaxKind::JSDocAllType,
        SyntaxKind::JSDocNullableType,
        SyntaxKind::JSDocNonNullableType,
        SyntaxKind::JSDocOptionalType,
        SyntaxKind::JSDocVariadicType,
        SyntaxKind::JSDoc,
        SyntaxKind::JSDocText,
        SyntaxKind::JSDocTypeLiteral,
        SyntaxKind::JSDocSignature,
        SyntaxKind::JSDocLink,
        SyntaxKind::JSDocLinkCode,
        SyntaxKind::JSDocLinkPlain,
        SyntaxKind::JSDocUnknownTag,
        SyntaxKind::JSDocAugmentsTag,
        SyntaxKind::JSDocImplementsTag,
        SyntaxKind::JSDocDeprecatedTag,
        SyntaxKind::JSDocPublicTag,
        SyntaxKind::JSDocPrivateTag,
        SyntaxKind::JSDocProtectedTag,
        SyntaxKind::JSDocReadonlyTag,
        SyntaxKind::JSDocOverrideTag,
        SyntaxKind::JSDocCallbackTag,
        SyntaxKind::JSDocOverloadTag,
        SyntaxKind::JSDocParameterTag,
        SyntaxKind::JSDocReturnTag,
        SyntaxKind::JSDocThisTag,
        SyntaxKind::JSDocTypeTag,
        SyntaxKind::JSDocTemplateTag,
        SyntaxKind::JSDocTypedefTag,
        SyntaxKind::JSDocSeeTag,
        SyntaxKind::JSDocPropertyTag,
        SyntaxKind::JSDocThrowsTag,
        SyntaxKind::JSDocSatisfiesTag,
        SyntaxKind::JSDocImportTag,
        SyntaxKind::SyntaxList,
        SyntaxKind::JSTypeAliasDeclaration,
        SyntaxKind::JSImportDeclaration,
        SyntaxKind::NotEmittedStatement,
        SyntaxKind::PartiallyEmittedExpression,
        SyntaxKind::SyntheticReferenceExpression,
        SyntaxKind::NotEmittedTypeElement,
        SyntaxKind::Count,
    ];

    pub fn is_expression(self) -> bool {
        matches!(
            self,
            SyntaxKind::NumericLiteral
                | SyntaxKind::BigIntLiteral
                | SyntaxKind::StringLiteral
                | SyntaxKind::RegularExpressionLiteral
                | SyntaxKind::NoSubstitutionTemplateLiteral
                | SyntaxKind::Identifier
                | SyntaxKind::PrivateIdentifier
                | SyntaxKind::FalseKeyword
                | SyntaxKind::ImportKeyword
                | SyntaxKind::NullKeyword
                | SyntaxKind::SuperKeyword
                | SyntaxKind::ThisKeyword
                | SyntaxKind::TrueKeyword
                | SyntaxKind::ArrayLiteralExpression
                | SyntaxKind::ObjectLiteralExpression
                | SyntaxKind::PropertyAccessExpression
                | SyntaxKind::ElementAccessExpression
                | SyntaxKind::CallExpression
                | SyntaxKind::NewExpression
                | SyntaxKind::TaggedTemplateExpression
                | SyntaxKind::TypeAssertionExpression
                | SyntaxKind::ParenthesizedExpression
                | SyntaxKind::FunctionExpression
                | SyntaxKind::ArrowFunction
                | SyntaxKind::DeleteExpression
                | SyntaxKind::TypeOfExpression
                | SyntaxKind::VoidExpression
                | SyntaxKind::AwaitExpression
                | SyntaxKind::PrefixUnaryExpression
                | SyntaxKind::PostfixUnaryExpression
                | SyntaxKind::BinaryExpression
                | SyntaxKind::ConditionalExpression
                | SyntaxKind::TemplateExpression
                | SyntaxKind::YieldExpression
                | SyntaxKind::SpreadElement
                | SyntaxKind::ClassExpression
                | SyntaxKind::OmittedExpression
                | SyntaxKind::ExpressionWithTypeArguments
                | SyntaxKind::AsExpression
                | SyntaxKind::NonNullExpression
                | SyntaxKind::MetaProperty
                | SyntaxKind::SatisfiesExpression
                | SyntaxKind::JsxElement
                | SyntaxKind::JsxSelfClosingElement
                | SyntaxKind::JsxFragment
                | SyntaxKind::JsxExpression
        )
    }

    pub fn is_statement(self) -> bool {
        matches!(
            self,
            SyntaxKind::Block
                | SyntaxKind::EmptyStatement
                | SyntaxKind::VariableStatement
                | SyntaxKind::ExpressionStatement
                | SyntaxKind::IfStatement
                | SyntaxKind::DoStatement
                | SyntaxKind::WhileStatement
                | SyntaxKind::ForStatement
                | SyntaxKind::ForInStatement
                | SyntaxKind::ForOfStatement
                | SyntaxKind::ContinueStatement
                | SyntaxKind::BreakStatement
                | SyntaxKind::ReturnStatement
                | SyntaxKind::WithStatement
                | SyntaxKind::SwitchStatement
                | SyntaxKind::LabeledStatement
                | SyntaxKind::ThrowStatement
                | SyntaxKind::TryStatement
                | SyntaxKind::DebuggerStatement
                | SyntaxKind::FunctionDeclaration
                | SyntaxKind::ClassDeclaration
                | SyntaxKind::InterfaceDeclaration
                | SyntaxKind::TypeAliasDeclaration
                | SyntaxKind::EnumDeclaration
                | SyntaxKind::ModuleDeclaration
                | SyntaxKind::NamespaceExportDeclaration
                | SyntaxKind::ImportEqualsDeclaration
                | SyntaxKind::ImportDeclaration
                | SyntaxKind::ExportAssignment
                | SyntaxKind::ExportDeclaration
                | SyntaxKind::MissingDeclaration
                | SyntaxKind::NotEmittedStatement
        )
    }

    pub fn is_token(self) -> bool {
        matches!(
            self,
            SyntaxKind::Unknown
                | SyntaxKind::EndOfFile
                | SyntaxKind::SingleLineCommentTrivia
                | SyntaxKind::MultiLineCommentTrivia
                | SyntaxKind::NewLineTrivia
                | SyntaxKind::WhitespaceTrivia
                | SyntaxKind::ConflictMarkerTrivia
                | SyntaxKind::NonTextFileMarkerTrivia
                | SyntaxKind::NumericLiteral
                | SyntaxKind::BigIntLiteral
                | SyntaxKind::StringLiteral
                | SyntaxKind::JsxText
                | SyntaxKind::JsxTextAllWhiteSpaces
                | SyntaxKind::RegularExpressionLiteral
                | SyntaxKind::NoSubstitutionTemplateLiteral
                | SyntaxKind::TemplateHead
                | SyntaxKind::TemplateMiddle
                | SyntaxKind::TemplateTail
                | SyntaxKind::OpenBraceToken
                | SyntaxKind::CloseBraceToken
                | SyntaxKind::OpenParenToken
                | SyntaxKind::CloseParenToken
                | SyntaxKind::OpenBracketToken
                | SyntaxKind::CloseBracketToken
                | SyntaxKind::DotToken
                | SyntaxKind::DotDotDotToken
                | SyntaxKind::SemicolonToken
                | SyntaxKind::CommaToken
                | SyntaxKind::QuestionDotToken
                | SyntaxKind::LessThanToken
                | SyntaxKind::LessThanSlashToken
                | SyntaxKind::GreaterThanToken
                | SyntaxKind::LessThanEqualsToken
                | SyntaxKind::GreaterThanEqualsToken
                | SyntaxKind::EqualsEqualsToken
                | SyntaxKind::ExclamationEqualsToken
                | SyntaxKind::EqualsEqualsEqualsToken
                | SyntaxKind::ExclamationEqualsEqualsToken
                | SyntaxKind::EqualsGreaterThanToken
                | SyntaxKind::PlusToken
                | SyntaxKind::MinusToken
                | SyntaxKind::AsteriskToken
                | SyntaxKind::AsteriskAsteriskToken
                | SyntaxKind::SlashToken
                | SyntaxKind::PercentToken
                | SyntaxKind::PlusPlusToken
                | SyntaxKind::MinusMinusToken
                | SyntaxKind::LessThanLessThanToken
                | SyntaxKind::GreaterThanGreaterThanToken
                | SyntaxKind::GreaterThanGreaterThanGreaterThanToken
                | SyntaxKind::AmpersandToken
                | SyntaxKind::BarToken
                | SyntaxKind::CaretToken
                | SyntaxKind::ExclamationToken
                | SyntaxKind::TildeToken
                | SyntaxKind::AmpersandAmpersandToken
                | SyntaxKind::BarBarToken
                | SyntaxKind::QuestionToken
                | SyntaxKind::ColonToken
                | SyntaxKind::AtToken
                | SyntaxKind::QuestionQuestionToken
                | SyntaxKind::BacktickToken
                | SyntaxKind::HashToken
                | SyntaxKind::EqualsToken
                | SyntaxKind::PlusEqualsToken
                | SyntaxKind::MinusEqualsToken
                | SyntaxKind::AsteriskEqualsToken
                | SyntaxKind::AsteriskAsteriskEqualsToken
                | SyntaxKind::SlashEqualsToken
                | SyntaxKind::PercentEqualsToken
                | SyntaxKind::LessThanLessThanEqualsToken
                | SyntaxKind::GreaterThanGreaterThanEqualsToken
                | SyntaxKind::GreaterThanGreaterThanGreaterThanEqualsToken
                | SyntaxKind::AmpersandEqualsToken
                | SyntaxKind::BarEqualsToken
                | SyntaxKind::BarBarEqualsToken
                | SyntaxKind::AmpersandAmpersandEqualsToken
                | SyntaxKind::QuestionQuestionEqualsToken
                | SyntaxKind::CaretEqualsToken
                | SyntaxKind::Identifier
                | SyntaxKind::PrivateIdentifier
                | SyntaxKind::JSDocCommentTextToken
                | SyntaxKind::BreakKeyword
                | SyntaxKind::CaseKeyword
                | SyntaxKind::CatchKeyword
                | SyntaxKind::ClassKeyword
                | SyntaxKind::ConstKeyword
                | SyntaxKind::ContinueKeyword
                | SyntaxKind::DebuggerKeyword
                | SyntaxKind::DefaultKeyword
                | SyntaxKind::DeleteKeyword
                | SyntaxKind::DoKeyword
                | SyntaxKind::ElseKeyword
                | SyntaxKind::EnumKeyword
                | SyntaxKind::ExportKeyword
                | SyntaxKind::ExtendsKeyword
                | SyntaxKind::FalseKeyword
                | SyntaxKind::FinallyKeyword
                | SyntaxKind::ForKeyword
                | SyntaxKind::FunctionKeyword
                | SyntaxKind::IfKeyword
                | SyntaxKind::ImportKeyword
                | SyntaxKind::InKeyword
                | SyntaxKind::InstanceOfKeyword
                | SyntaxKind::NewKeyword
                | SyntaxKind::NullKeyword
                | SyntaxKind::ReturnKeyword
                | SyntaxKind::SuperKeyword
                | SyntaxKind::SwitchKeyword
                | SyntaxKind::ThisKeyword
                | SyntaxKind::ThrowKeyword
                | SyntaxKind::TrueKeyword
                | SyntaxKind::TryKeyword
                | SyntaxKind::TypeOfKeyword
                | SyntaxKind::VarKeyword
                | SyntaxKind::VoidKeyword
                | SyntaxKind::WhileKeyword
                | SyntaxKind::WithKeyword
                | SyntaxKind::ImplementsKeyword
                | SyntaxKind::InterfaceKeyword
                | SyntaxKind::LetKeyword
                | SyntaxKind::PackageKeyword
                | SyntaxKind::PrivateKeyword
                | SyntaxKind::ProtectedKeyword
                | SyntaxKind::PublicKeyword
                | SyntaxKind::StaticKeyword
                | SyntaxKind::YieldKeyword
                | SyntaxKind::AbstractKeyword
                | SyntaxKind::AccessorKeyword
                | SyntaxKind::AsKeyword
                | SyntaxKind::AssertsKeyword
                | SyntaxKind::AssertKeyword
                | SyntaxKind::AnyKeyword
                | SyntaxKind::AsyncKeyword
                | SyntaxKind::AwaitKeyword
                | SyntaxKind::BooleanKeyword
                | SyntaxKind::ConstructorKeyword
                | SyntaxKind::DeclareKeyword
                | SyntaxKind::GetKeyword
                | SyntaxKind::InferKeyword
                | SyntaxKind::IntrinsicKeyword
                | SyntaxKind::IsKeyword
                | SyntaxKind::KeyOfKeyword
                | SyntaxKind::ModuleKeyword
                | SyntaxKind::NamespaceKeyword
                | SyntaxKind::NeverKeyword
                | SyntaxKind::OutKeyword
                | SyntaxKind::ReadonlyKeyword
                | SyntaxKind::RequireKeyword
                | SyntaxKind::NumberKeyword
                | SyntaxKind::ObjectKeyword
                | SyntaxKind::SatisfiesKeyword
                | SyntaxKind::SetKeyword
                | SyntaxKind::StringKeyword
                | SyntaxKind::SymbolKeyword
                | SyntaxKind::TypeKeyword
                | SyntaxKind::UndefinedKeyword
                | SyntaxKind::UniqueKeyword
                | SyntaxKind::UnknownKeyword
                | SyntaxKind::UsingKeyword
                | SyntaxKind::FromKeyword
                | SyntaxKind::GlobalKeyword
                | SyntaxKind::BigIntKeyword
                | SyntaxKind::OverrideKeyword
                | SyntaxKind::OfKeyword
                | SyntaxKind::DeferKeyword
                | SyntaxKind::SourceKeyword
        )
    }

    pub fn is_type_node(self) -> bool {
        matches!(
            self,
            SyntaxKind::VoidKeyword
                | SyntaxKind::AnyKeyword
                | SyntaxKind::BooleanKeyword
                | SyntaxKind::IntrinsicKeyword
                | SyntaxKind::NeverKeyword
                | SyntaxKind::NumberKeyword
                | SyntaxKind::ObjectKeyword
                | SyntaxKind::StringKeyword
                | SyntaxKind::SymbolKeyword
                | SyntaxKind::UndefinedKeyword
                | SyntaxKind::UnknownKeyword
                | SyntaxKind::BigIntKeyword
                | SyntaxKind::TypePredicate
                | SyntaxKind::TypeReference
                | SyntaxKind::FunctionType
                | SyntaxKind::ConstructorType
                | SyntaxKind::TypeQuery
                | SyntaxKind::TypeLiteral
                | SyntaxKind::ArrayType
                | SyntaxKind::TupleType
                | SyntaxKind::OptionalType
                | SyntaxKind::RestType
                | SyntaxKind::UnionType
                | SyntaxKind::IntersectionType
                | SyntaxKind::ConditionalType
                | SyntaxKind::InferType
                | SyntaxKind::ParenthesizedType
                | SyntaxKind::ThisType
                | SyntaxKind::TypeOperator
                | SyntaxKind::IndexedAccessType
                | SyntaxKind::MappedType
                | SyntaxKind::LiteralType
                | SyntaxKind::NamedTupleMember
                | SyntaxKind::TemplateLiteralType
                | SyntaxKind::TemplateLiteralTypeSpan
                | SyntaxKind::ImportType
                | SyntaxKind::JSDocTypeExpression
                | SyntaxKind::JSDocAllType
                | SyntaxKind::JSDocNullableType
                | SyntaxKind::JSDocNonNullableType
                | SyntaxKind::JSDocOptionalType
                | SyntaxKind::JSDocVariadicType
                | SyntaxKind::JSDocTypeLiteral
                | SyntaxKind::JSDocSignature
        )
    }

    pub fn is_function_like(self) -> bool {
        matches!(
            self,
            SyntaxKind::MethodSignature
                | SyntaxKind::MethodDeclaration
                | SyntaxKind::Constructor
                | SyntaxKind::GetAccessor
                | SyntaxKind::SetAccessor
                | SyntaxKind::CallSignature
                | SyntaxKind::ConstructSignature
                | SyntaxKind::IndexSignature
                | SyntaxKind::FunctionType
                | SyntaxKind::ConstructorType
                | SyntaxKind::FunctionExpression
                | SyntaxKind::ArrowFunction
                | SyntaxKind::FunctionDeclaration
                | SyntaxKind::JSDocSignature
        )
    }

    pub fn is_class_element(self) -> bool {
        matches!(
            self,
            SyntaxKind::PropertyDeclaration
                | SyntaxKind::MethodDeclaration
                | SyntaxKind::ClassStaticBlockDeclaration
                | SyntaxKind::Constructor
                | SyntaxKind::GetAccessor
                | SyntaxKind::SetAccessor
                | SyntaxKind::IndexSignature
                | SyntaxKind::SemicolonClassElement
        )
    }

    pub fn is_type_element(self) -> bool {
        matches!(
            self,
            SyntaxKind::PropertySignature
                | SyntaxKind::MethodSignature
                | SyntaxKind::GetAccessor
                | SyntaxKind::SetAccessor
                | SyntaxKind::CallSignature
                | SyntaxKind::ConstructSignature
                | SyntaxKind::IndexSignature
                | SyntaxKind::NotEmittedTypeElement
        )
    }

    pub fn is_literal_expression(self) -> bool {
        matches!(
            self,
            SyntaxKind::NumericLiteral
                | SyntaxKind::BigIntLiteral
                | SyntaxKind::StringLiteral
                | SyntaxKind::RegularExpressionLiteral
                | SyntaxKind::NoSubstitutionTemplateLiteral
        )
    }

    pub fn is_assertion_expression(self) -> bool {
        matches!(
            self,
            SyntaxKind::TypeAssertionExpression | SyntaxKind::AsExpression
        )
    }

    pub fn is_object_literal_element_like(self) -> bool {
        matches!(
            self,
            SyntaxKind::MethodDeclaration
                | SyntaxKind::GetAccessor
                | SyntaxKind::SetAccessor
                | SyntaxKind::PropertyAssignment
                | SyntaxKind::ShorthandPropertyAssignment
                | SyntaxKind::SpreadAssignment
        )
    }

    pub fn is_template_literal_token(self) -> bool {
        matches!(
            self,
            SyntaxKind::NoSubstitutionTemplateLiteral
                | SyntaxKind::TemplateHead
                | SyntaxKind::TemplateMiddle
                | SyntaxKind::TemplateTail
        )
    }

    pub fn can_have_modifiers(self) -> bool {
        matches!(
            self,
            SyntaxKind::TypeParameter
                | SyntaxKind::Parameter
                | SyntaxKind::PropertySignature
                | SyntaxKind::PropertyDeclaration
                | SyntaxKind::MethodSignature
                | SyntaxKind::MethodDeclaration
                | SyntaxKind::Constructor
                | SyntaxKind::GetAccessor
                | SyntaxKind::SetAccessor
                | SyntaxKind::IndexSignature
                | SyntaxKind::ConstructorType
                | SyntaxKind::FunctionExpression
                | SyntaxKind::ArrowFunction
                | SyntaxKind::ClassExpression
                | SyntaxKind::VariableStatement
                | SyntaxKind::FunctionDeclaration
                | SyntaxKind::ClassDeclaration
                | SyntaxKind::InterfaceDeclaration
                | SyntaxKind::TypeAliasDeclaration
                | SyntaxKind::EnumDeclaration
                | SyntaxKind::ModuleDeclaration
                | SyntaxKind::ImportEqualsDeclaration
                | SyntaxKind::ImportDeclaration
                | SyntaxKind::ExportAssignment
                | SyntaxKind::ExportDeclaration
                | SyntaxKind::JSImportDeclaration
        )
    }

    pub fn can_have_decorators(self) -> bool {
        matches!(
            self,
            SyntaxKind::Parameter
                | SyntaxKind::PropertyDeclaration
                | SyntaxKind::MethodDeclaration
                | SyntaxKind::GetAccessor
                | SyntaxKind::SetAccessor
                | SyntaxKind::ClassExpression
                | SyntaxKind::ClassDeclaration
        )
    }

    /// The parts that a node can have, in the order in which they are sent.
    pub(crate) const fn parts(self) -> &'static [Part] {
        match self {
            SyntaxKind::QualifiedName => &[Part::Left, Part::Right],
            SyntaxKind::ComputedPropertyName => &[Part::Expression],
            SyntaxKind::TypeParameter => &[
                Part::Modifiers,
                Part::Name,
                Part::Constraint,
                Part::Expression,
                Part::DefaultType,
            ],
            SyntaxKind::Parameter => &[
                Part::Modifiers,
                Part::DotDotDotToken,
                Part::Name,
                Part::QuestionToken,
                Part::Type,
                Part::Initializer,
            ],
            SyntaxKind::Decorator => &[Part::Expression],
            SyntaxKind::PropertySignature => &[
                Part::Modifiers,
                Part::Name,
                Part::PostfixToken,
                Part::Type,
                Part::Initializer,
            ],
            SyntaxKind::PropertyDeclaration => &[
                Part::Modifiers,
                Part::Name,
                Part::PostfixToken,
                Part::Type,
                Part::Initializer,
            ],
            SyntaxKind::MethodSignature => &[
                Part::Modifiers,
                Part::Name,
                Part::PostfixToken,
                Part::TypeParameters,
                Part::Parameters,
                Part::Type,
            ],
            SyntaxKind::MethodDeclaration => &[
                Part::Modifiers,
                Part::AsteriskToken,
                Part::Name,
                Part::PostfixToken,
                Part::TypeParameters,
                Part::Parameters,
                Part::Type,
                Part::Body,
            ],
            SyntaxKind::ClassStaticBlockDeclaration => &[Part::Modifiers, Part::Body],
            SyntaxKind::Constructor => &[
                Part::Modifiers,
                Part::TypeParameters,
                Part::Parameters,
                Part::Type,
                Part::Body,
            ],
            SyntaxKind::GetAccessor => &[
                Part::Modifiers,
                Part::Name,
                Part::TypeParameters,
                Part::Parameters,
                Part::Type,
                Part::Body,
            ],
            SyntaxKind::SetAccessor => &[
                Part::Modifiers,
                Part::Name,
                Part::TypeParameters,
                Part::Parameters,
                Part::Type,
                Part::Body,
            ],
            SyntaxKind::CallSignature => &[Part::TypeParameters, Part::Parameters, Part::Type],
            SyntaxKind::ConstructSignature => &[Part::TypeParameters, Part::Parameters, Part::Type],
            SyntaxKind::IndexSignature => &[Part::Modifiers, Part::Parameters, Part::Type],
            SyntaxKind::TypePredicate => &[Part::AssertsModifier, Part::ParameterName, Part::Type],
            SyntaxKind::TypeReference => &[Part::TypeName, Part::TypeArguments],
            SyntaxKind::FunctionType => &[Part::TypeParameters, Part::Parameters, Part::Type],
            SyntaxKind::ConstructorType => &[
                Part::Modifiers,
                Part::TypeParameters,
                Part::Parameters,
                Part::Type,
            ],
            SyntaxKind::TypeQuery => &[Part::ExprName, Part::TypeArguments],
            SyntaxKind::TypeLiteral => &[Part::Members],
            SyntaxKind::ArrayType => &[Part::ElementType],
            SyntaxKind::TupleType => &[Part::Elements],
            SyntaxKind::OptionalType => &[Part::Type],
            SyntaxKind::RestType => &[Part::Type],
            SyntaxKind::UnionType => &[Part::Types],
            SyntaxKind::IntersectionType => &[Part::Types],
            SyntaxKind::ConditionalType => &[
                Part::CheckType,
                Part::ExtendsType,
                Part::TrueType,
                Part::FalseType,
            ],
            SyntaxKind::InferType => &[Part::TypeParameter],
            SyntaxKind::ParenthesizedType => &[Part::Type],
            SyntaxKind::TypeOperator => &[Part::Type],
            SyntaxKind::IndexedAccessType => &[Part::ObjectType, Part::IndexType],
            SyntaxKind::MappedType => &[
                Part::ReadonlyToken,
                Part::TypeParameter,
                Part::NameType,
                Part::QuestionToken,
                Part::Type,
                Part::Members,
            ],
            SyntaxKind::LiteralType => &[Part::Literal],
            SyntaxKind::NamedTupleMember => &[
                Part::DotDotDotToken,
                Part::Name,
                Part::QuestionToken,
                Part::Type,
            ],
            SyntaxKind::TemplateLiteralType => &[Part::Head, Part::TemplateSpans],
            SyntaxKind::TemplateLiteralTypeSpan => &[Part::Type, Part::Literal],
            SyntaxKind::ImportType => &[
                Part::Argument,
                Part::Attributes,
                Part::Qualifier,
                Part::TypeArguments,
            ],
            SyntaxKind::ObjectBindingPattern => &[Part::Elements],
            SyntaxKind::ArrayBindingPattern => &[Part::Elements],
            SyntaxKind::BindingElement => &[
                Part::DotDotDotToken,
                Part::PropertyName,
                Part::Name,
                Part::Initializer,
            ],
            SyntaxKind::ArrayLiteralExpression => &[Part::Elements],
            SyntaxKind::ObjectLiteralExpression => &[Part::Properties],
            SyntaxKind::PropertyAccessExpression => {
                &[Part::Expression, Part::QuestionDotToken, Part::Name]
            }
            SyntaxKind::ElementAccessExpression => &[
                Part::Expression,
                Part::QuestionDotToken,
                Part::ArgumentExpression,
            ],
            SyntaxKind::CallExpression => &[
                Part::Expression,
                Part::QuestionDotToken,
                Part::TypeArguments,
                Part::Arguments,
            ],
            SyntaxKind::NewExpression => &[Part::Expression, Part::TypeArguments, Part::Arguments],
            SyntaxKind::TaggedTemplateExpression => &[
                Part::Tag,
                Part::QuestionDotToken,
                Part::TypeArguments,
                Part::Template,
            ],
            SyntaxKind::TypeAssertionExpression => &[Part::Type, Part::Expression],
            SyntaxKind::ParenthesizedExpression => &[Part::Expression],
            SyntaxKind::FunctionExpression => &[
                Part::Modifiers,
                Part::AsteriskToken,
                Part::Name,
                Part::TypeParameters,
                Part::Parameters,
                Part::Type,
                Part::Body,
            ],
            SyntaxKind::ArrowFunction => &[
                Part::Modifiers,
                Part::TypeParameters,
                Part::Parameters,
                Part::Type,
                Part::EqualsGreaterThanToken,
                Part::Body,
            ],
            SyntaxKind::DeleteExpression => &[Part::Expression],
            SyntaxKind::TypeOfExpression => &[Part::Expression],
            SyntaxKind::VoidExpression => &[Part::Expression],
            SyntaxKind::AwaitExpression => &[Part::Expression],
            SyntaxKind::PrefixUnaryExpression => &[Part::Operand],
            SyntaxKind::PostfixUnaryExpression => &[Part::Operand],
            SyntaxKind::BinaryExpression => &[
                Part::Modifiers,
                Part::Left,
                Part::Type,
                Part::OperatorToken,
                Part::Right,
            ],
            SyntaxKind::ConditionalExpression => &[
                Part::Condition,
                Part::QuestionToken,
                Part::WhenTrue,
                Part::ColonToken,
                Part::WhenFalse,
            ],
            SyntaxKind::TemplateExpression => &[Part::Head, Part::TemplateSpans],
            SyntaxKind::YieldExpression => &[Part::AsteriskToken, Part::Expression],
            SyntaxKind::SpreadElement => &[Part::Expression],
            SyntaxKind::ClassExpression => &[
                Part::Modifiers,
                Part::Name,
                Part::TypeParameters,
                Part::HeritageClauses,
                Part::Members,
            ],
            SyntaxKind::ExpressionWithTypeArguments => &[Part::Expression, Part::TypeArguments],
            SyntaxKind::AsExpression => &[Part::Expression, Part::Type],
            SyntaxKind::NonNullExpression => &[Part::Expression],
            SyntaxKind::MetaProperty => &[Part::Name],
            SyntaxKind::SyntheticExpression => &[Part::TupleNameSource],
            SyntaxKind::SatisfiesExpression => &[Part::Expression, Part::Type],
            SyntaxKind::TemplateSpan => &[Part::Expression, Part::Literal],
            SyntaxKind::Block => &[Part::Statements],
            SyntaxKind::VariableStatement => &[Part::Modifiers, Part::DeclarationList],
            SyntaxKind::ExpressionStatement => &[Part::Expression],
            SyntaxKind::IfStatement => {
                &[Part::Expression, Part::ThenStatement, Part::ElseStatement]
            }
            SyntaxKind::DoStatement => &[Part::Statement, Part::Expression],
            SyntaxKind::WhileStatement => &[Part::Expression, Part::Statement],
            SyntaxKind::ForStatement => &[
                Part::Initializer,
                Part::Condition,
                Part::Incrementor,
                Part::Statement,
            ],
            SyntaxKind::ForInStatement => &[
                Part::AwaitModifier,
                Part::Initializer,
                Part::Expression,
                Part::Statement,
            ],
            SyntaxKind::ForOfStatement => &[
                Part::AwaitModifier,
                Part::Initializer,
                Part::Expression,
                Part::Statement,
            ],
            SyntaxKind::ContinueStatement => &[Part::Label],
            SyntaxKind::BreakStatement => &[Part::Label],
            SyntaxKind::ReturnStatement => &[Part::Expression],
            SyntaxKind::WithStatement => &[Part::Expression, Part::Statement],
            SyntaxKind::SwitchStatement => &[Part::Expression, Part::CaseBlock],
            SyntaxKind::LabeledStatement => &[Part::Label, Part::Statement],
            SyntaxKind::ThrowStatement => &[Part::Expression],
            SyntaxKind::TryStatement => &[Part::TryBlock, Part::CatchClause, Part::FinallyBlock],
            SyntaxKind::VariableDeclaration => &[
                Part::Name,
                Part::ExclamationToken,
                Part::Type,
                Part::Initializer,
            ],
            SyntaxKind::VariableDeclarationList => &[Part::Declarations],
            SyntaxKind::FunctionDeclaration => &[
                Part::Modifiers,
                Part::AsteriskToken,
                Part::Name,
                Part::TypeParameters,
                Part::Parameters,
                Part::Type,
                Part::Body,
            ],
            SyntaxKind::ClassDeclaration => &[
                Part::Modifiers,
                Part::Name,
                Part::TypeParameters,
                Part::HeritageClauses,
                Part::Members,
            ],
            SyntaxKind::InterfaceDeclaration => &[
                Part::Modifiers,
                Part::Name,
                Part::TypeParameters,
                Part::HeritageClauses,
                Part::Members,
            ],
            SyntaxKind::TypeAliasDeclaration => &[
                Part::Modifiers,
                Part::Name,
                Part::TypeParameters,
                Part::Type,
            ],
            SyntaxKind::EnumDeclaration => &[Part::Modifiers, Part::Name, Part::Members],
            SyntaxKind::ModuleDeclaration => {
                &[Part::Modifiers, Part::Name, Part::Attributes, Part::Body]
            }
            SyntaxKind::ModuleBlock => &[Part::Statements],
            SyntaxKind::CaseBlock => &[Part::Clauses],
            SyntaxKind::NamespaceExportDeclaration => &[Part::Modifiers, Part::Name],
            SyntaxKind::ImportEqualsDeclaration => {
                &[Part::Modifiers, Part::Name, Part::ModuleReference]
            }
            SyntaxKind::ImportDeclaration => &[
                Part::Modifiers,
                Part::ImportClause,
                Part::ModuleSpecifier,
                Part::Attributes,
            ],
            SyntaxKind::ImportClause => &[Part::Name, Part::NamedBindings],
            SyntaxKind::NamespaceImport => &[Part::Name],
            SyntaxKind::NamedImports => &[Part::Elements],
            SyntaxKind::ImportSpecifier => &[Part::PropertyName, Part::Name],
            SyntaxKind::ExportAssignment => &[Part::Modifiers, Part::Type, Part::Expression],
            SyntaxKind::ExportDeclaration => &[
                Part::Modifiers,
                Part::ExportClause,
                Part::ModuleSpecifier,
                Part::Attributes,
            ],
            SyntaxKind::NamedExports => &[Part::Elements],
            SyntaxKind::NamespaceExport => &[Part::Name],
            SyntaxKind::ExportSpecifier => &[Part::PropertyName, Part::Name],
            SyntaxKind::MissingDeclaration => &[Part::Modifiers],
            SyntaxKind::ExternalModuleReference => &[Part::Expression],
            SyntaxKind::JsxElement => &[Part::OpeningElement, Part::Children, Part::ClosingElement],
            SyntaxKind::JsxSelfClosingElement => {
                &[Part::TagName, Part::TypeArguments, Part::Attributes]
            }
            SyntaxKind::JsxOpeningElement => {
                &[Part::TagName, Part::TypeArguments, Part::Attributes]
            }
            SyntaxKind::JsxClosingElement => &[Part::TagName],
            SyntaxKind::JsxFragment => {
                &[Part::OpeningFragment, Part::Children, Part::ClosingFragment]
            }
            SyntaxKind::JsxAttribute => &[Part::Name, Part::Initializer],
            SyntaxKind::JsxAttributes => &[Part::Properties],
            SyntaxKind::JsxSpreadAttribute => &[Part::Expression],
            SyntaxKind::JsxExpression => &[Part::DotDotDotToken, Part::Expression],
            SyntaxKind::JsxNamespacedName => &[Part::Namespace, Part::Name],
            SyntaxKind::CaseClause => &[Part::Expression, Part::Statements],
            SyntaxKind::DefaultClause => &[Part::Statements],
            SyntaxKind::HeritageClause => &[Part::Types],
            SyntaxKind::CatchClause => &[Part::VariableDeclaration, Part::Block],
            SyntaxKind::ImportAttributes => &[Part::Attributes],
            SyntaxKind::ImportAttribute => &[Part::Name, Part::Value],
            SyntaxKind::PropertyAssignment => &[
                Part::Modifiers,
                Part::Name,
                Part::PostfixToken,
                Part::Type,
                Part::Initializer,
            ],
            SyntaxKind::ShorthandPropertyAssignment => &[
                Part::Modifiers,
                Part::Name,
                Part::PostfixToken,
                Part::Type,
                Part::EqualsToken,
                Part::ObjectAssignmentInitializer,
            ],
            SyntaxKind::SpreadAssignment => &[Part::Expression],
            SyntaxKind::EnumMember => &[Part::Name, Part::Initializer],
            SyntaxKind::SourceFile => &[Part::Statements, Part::EndOfFileToken],
            SyntaxKind::JSDocTypeExpression => &[Part::Type],
            SyntaxKind::JSDocNameReference => &[Part::Name],
            SyntaxKind::JSDocNullableType => &[Part::Type],
            SyntaxKind::JSDocNonNullableType => &[Part::Type],
            SyntaxKind::JSDocOptionalType => &[Part::Type],
            SyntaxKind::JSDocVariadicType => &[Part::Type],
            SyntaxKind::JSDoc => &[Part::Comment, Part::Tags],
            SyntaxKind::JSDocTypeLiteral => &[Part::JsdocPropertyTags],
            SyntaxKind::JSDocSignature => &[Part::TypeParameters, Part::Parameters, Part::Type],
            SyntaxKind::JSDocLink => &[Part::Name],
            SyntaxKind::JSDocLinkCode => &[Part::Name],
            SyntaxKind::JSDocLinkPlain => &[Part::Name],
            SyntaxKind::JSDocUnknownTag => &[Part::TagName, Part::Comment],
            SyntaxKind::JSDocAugmentsTag => &[Part::TagName, Part::ClassName, Part::Comment],
            SyntaxKind::JSDocImplementsTag => &[Part::TagName, Part::ClassName, Part::Comment],
            SyntaxKind::JSDocDeprecatedTag => &[Part::TagName, Part::Comment],
            SyntaxKind::JSDocPublicTag => &[Part::TagName, Part::Comment],
            SyntaxKind::JSDocPrivateTag => &[Part::TagName, Part::Comment],
            SyntaxKind::JSDocProtectedTag => &[Part::TagName, Part::Comment],
            SyntaxKind::JSDocReadonlyTag => &[Part::TagName, Part::Comment],
            SyntaxKind::JSDocOverrideTag => &[Part::TagName, Part::Comment],
            SyntaxKind::JSDocCallbackTag => &[
                Part::TagName,
                Part::TypeExpression,
                Part::Name,
                Part::Comment,
            ],
            SyntaxKind::JSDocOverloadTag => &[Part::TagName, Part::TypeExpression, Part::Comment],
            SyntaxKind::JSDocParameterTag => &[
                Part::TagName,
                Part::Name,
                Part::TypeExpression,
                Part::Comment,
            ],
            SyntaxKind::JSDocReturnTag => &[Part::TagName, Part::TypeExpression, Part::Comment],
            SyntaxKind::JSDocThisTag => &[Part::TagName, Part::TypeExpression, Part::Comment],
            SyntaxKind::JSDocTypeTag => &[Part::TagName, Part::TypeExpression, Part::Comment],
            SyntaxKind::JSDocTemplateTag => &[
                Part::TagName,
                Part::Constraint,
                Part::TypeParameters,
                Part::Comment,
            ],
            SyntaxKind::JSDocTypedefTag => &[
                Part::TagName,
                Part::TypeExpression,
                Part::Name,
                Part::Comment,
            ],
            SyntaxKind::JSDocSeeTag => &[Part::TagName, Part::NameExpression, Part::Comment],
            SyntaxKind::JSDocPropertyTag => &[
                Part::TagName,
                Part::Name,
                Part::TypeExpression,
                Part::Comment,
            ],
            SyntaxKind::JSDocThrowsTag => &[Part::TagName, Part::TypeExpression, Part::Comment],
            SyntaxKind::JSDocSatisfiesTag => &[Part::TagName, Part::TypeExpression, Part::Comment],
            SyntaxKind::JSDocImportTag => &[
                Part::TagName,
                Part::ImportClause,
                Part::ModuleSpecifier,
                Part::Attributes,
                Part::Comment,
            ],
            SyntaxKind::SyntaxList => &[Part::Children],
            SyntaxKind::JSTypeAliasDeclaration => &[
                Part::Modifiers,
                Part::Name,
                Part::TypeParameters,
                Part::Type,
            ],
            SyntaxKind::JSImportDeclaration => &[
                Part::Modifiers,
                Part::ImportClause,
                Part::ModuleSpecifier,
                Part::Attributes,
            ],
            SyntaxKind::PartiallyEmittedExpression => &[Part::Expression],
            SyntaxKind::SyntheticReferenceExpression => &[Part::Expression, Part::ThisArg],
            _ => &[],
        }
    }
}

/// The name of a part of a node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Argument,
    ArgumentExpression,
    Arguments,
    AssertsModifier,
    AsteriskToken,
    Attributes,
    AwaitModifier,
    Block,
    Body,
    CaseBlock,
    CatchClause,
    CheckType,
    Children,
    ClassName,
    Clauses,
    ClosingElement,
    ClosingFragment,
    ColonToken,
    Comment,
    Condition,
    Constraint,
    DeclarationList,
    Declarations,
    DefaultType,
    DotDotDotToken,
    ElementType,
    Elements,
    ElseStatement,
    EndOfFileToken,
    EqualsGreaterThanToken,
    EqualsToken,
    ExclamationToken,
    ExportClause,
    ExprName,
    Expression,
    ExtendsType,
    FalseType,
    FinallyBlock,
    Head,
    HeritageClauses,
    ImportClause,
    Incrementor,
    IndexType,
    Initializer,
    JsdocPropertyTags,
    Label,
    Left,
    Literal,
    Members,
    Modifiers,
    ModuleReference,
    ModuleSpecifier,
    Name,
    NameExpression,
    NameType,
    NamedBindings,
    Namespace,
    ObjectAssignmentInitializer,
    ObjectType,
    OpeningElement,
    OpeningFragment,
    Operand,
    OperatorToken,
    ParameterName,
    Parameters,
    PostfixToken,
    Properties,
    PropertyName,
    Qualifier,
    QuestionDotToken,
    QuestionToken,
    ReadonlyToken,
    Right,
    Statement,
    Statements,
    Tag,
    TagName,
    Tags,
    Template,
    TemplateSpans,
    ThenStatement,
    ThisArg,
    TrueType,
    TryBlock,
    TupleNameSource,
    Type,
    TypeArguments,
    TypeExpression,
    TypeName,
    TypeParameter,
    TypeParameters,
    Types,
    Value,
    VariableDeclaration,
    WhenFalse,
    WhenTrue,
}

pub mod element_flags {
    pub const NONE: u32 = 0;
    pub const REQUIRED: u32 = 1;
    pub const OPTIONAL: u32 = 2;
    pub const REST: u32 = 4;
    pub const VARIADIC: u32 = 8;
    pub const FIXED: u32 = 3;
    pub const VARIABLE: u32 = 12;
    pub const NON_REQUIRED: u32 = 14;
    pub const NON_REST: u32 = 11;
}

pub mod modifier_flags {
    pub const NONE: u32 = 0;
    pub const PUBLIC: u32 = 1;
    pub const PRIVATE: u32 = 2;
    pub const PROTECTED: u32 = 4;
    pub const READONLY: u32 = 8;
    pub const OVERRIDE: u32 = 16;
    pub const EXPORT: u32 = 32;
    pub const ABSTRACT: u32 = 64;
    pub const AMBIENT: u32 = 128;
    pub const STATIC: u32 = 256;
    pub const ACCESSOR: u32 = 512;
    pub const ASYNC: u32 = 1024;
    pub const DEFAULT: u32 = 2048;
    pub const CONST: u32 = 4096;
    pub const IN: u32 = 8192;
    pub const OUT: u32 = 16384;
    pub const DECORATOR: u32 = 32768;
    pub const DEPRECATED: u32 = 65536;
    pub const JS_DOC_PUBLIC: u32 = 8388608;
    pub const JS_DOC_PRIVATE: u32 = 16777216;
    pub const JS_DOC_PROTECTED: u32 = 33554432;
    pub const JS_DOC_READONLY: u32 = 67108864;
    pub const JS_DOC_OVERRIDE: u32 = 134217728;
    pub const HAS_COMPUTED_JS_DOC_MODIFIERS: u32 = 268435456;
    pub const HAS_COMPUTED_FLAGS: u32 = 536870912;
    pub const SYNTACTIC_OR_JS_DOC_MODIFIERS: u32 = 31;
    pub const SYNTACTIC_ONLY_MODIFIERS: u32 = 65504;
    pub const SYNTACTIC_MODIFIERS: u32 = 65535;
    pub const JS_DOC_CACHE_ONLY_MODIFIERS: u32 = 260046848;
    pub const JS_DOC_ONLY_MODIFIERS: u32 = 65536;
    pub const NON_CACHE_ONLY_MODIFIERS: u32 = 131071;
    pub const ACCESSIBILITY_MODIFIER: u32 = 7;
    pub const PARAMETER_PROPERTY_MODIFIER: u32 = 31;
    pub const NON_PUBLIC_ACCESSIBILITY_MODIFIER: u32 = 6;
    pub const TYPE_SCRIPT_MODIFIER: u32 = 28895;
    pub const EXPORT_DEFAULT: u32 = 2080;
    pub const ALL: u32 = 131071;
    pub const MODIFIER: u32 = 98303;
    pub const JAVA_SCRIPT: u32 = 3872;
}

pub mod node_flags {
    pub const NONE: u32 = 0;
    pub const LET: u32 = 1;
    pub const CONST: u32 = 2;
    pub const USING: u32 = 4;
    pub const REPARSED: u32 = 8;
    pub const SYNTHESIZED: u32 = 16;
    pub const OPTIONAL_CHAIN: u32 = 32;
    pub const EXPORT_CONTEXT: u32 = 64;
    pub const CONTAINS_THIS: u32 = 128;
    pub const HAS_IMPLICIT_RETURN: u32 = 256;
    pub const HAS_EXPLICIT_RETURN: u32 = 512;
    pub const DISALLOW_IN_CONTEXT: u32 = 1024;
    pub const YIELD_CONTEXT: u32 = 2048;
    pub const DECORATOR_CONTEXT: u32 = 4096;
    pub const AWAIT_CONTEXT: u32 = 8192;
    pub const DISALLOW_CONDITIONAL_TYPES_CONTEXT: u32 = 16384;
    pub const THIS_NODE_HAS_ERROR: u32 = 32768;
    pub const JAVA_SCRIPT_FILE: u32 = 65536;
    pub const THIS_NODE_OR_ANY_SUB_NODES_HAS_ERROR: u32 = 131072;
    pub const HAS_ASYNC_FUNCTIONS: u32 = 262144;
    pub const POSSIBLY_CONTAINS_DYNAMIC_IMPORT: u32 = 524288;
    pub const POSSIBLY_CONTAINS_IMPORT_META: u32 = 1048576;
    pub const HAS_JS_DOC: u32 = 2097152;
    pub const JS_DOC: u32 = 4194304;
    pub const AMBIENT: u32 = 8388608;
    pub const IN_WITH_STATEMENT: u32 = 16777216;
    pub const JSON_FILE: u32 = 33554432;
    pub const POSSIBLY_CONTAINS_DEPRECATED_TAG: u32 = 67108864;
    pub const UNREACHABLE: u32 = 134217728;
    pub const REPARSER_TRANSFORMED_LITERAL: u32 = 268435456;
    pub const BLOCK_SCOPED: u32 = 7;
    pub const CONSTANT: u32 = 6;
    pub const AWAIT_USING: u32 = 6;
    pub const REACHABILITY_CHECK_FLAGS: u32 = 768;
    pub const REACHABILITY_AND_EMIT_FLAGS: u32 = 262912;
    pub const CONTEXT_FLAGS: u32 = 25263104;
    pub const TYPE_EXCLUDES_FLAGS: u32 = 10240;
    pub const PERMANENTLY_SET_INCREMENTAL_FLAGS: u32 = 1572864;
    pub const IDENTIFIER_HAS_EXTENDED_UNICODE_ESCAPE: u32 = 128;
    pub const IDENTIFIER_IS_IN_JS_DOC_NAMESPACE: u32 = 262144;
    pub const NESTED_NAMESPACE: u32 = 32;
}

pub mod object_flags {
    pub const NONE: u32 = 0;
    pub const CLASS: u32 = 1;
    pub const INTERFACE: u32 = 2;
    pub const REFERENCE: u32 = 4;
    pub const TUPLE: u32 = 8;
    pub const ANONYMOUS: u32 = 16;
    pub const MAPPED: u32 = 32;
    pub const INSTANTIATED: u32 = 64;
    pub const OBJECT_LITERAL: u32 = 128;
    pub const EVOLVING_ARRAY: u32 = 256;
    pub const OBJECT_LITERAL_PATTERN_WITH_COMPUTED_PROPERTIES: u32 = 512;
    pub const REVERSE_MAPPED: u32 = 1024;
    pub const JSX_ATTRIBUTES: u32 = 2048;
    pub const JS_LITERAL: u32 = 4096;
    pub const FRESH_LITERAL: u32 = 8192;
    pub const ARRAY_LITERAL: u32 = 16384;
    pub const PRIMITIVE_UNION: u32 = 32768;
    pub const CONTAINS_WIDENING_TYPE: u32 = 65536;
    pub const CONTAINS_OBJECT_OR_ARRAY_LITERAL: u32 = 131072;
    pub const NON_INFERRABLE_TYPE: u32 = 262144;
    pub const COULD_CONTAIN_TYPE_VARIABLES_COMPUTED: u32 = 524288;
    pub const COULD_CONTAIN_TYPE_VARIABLES: u32 = 1048576;
    pub const MEMBERS_RESOLVED: u32 = 2097152;
    pub const CLASS_OR_INTERFACE: u32 = 3;
    pub const REQUIRES_WIDENING: u32 = 196608;
    pub const PROPAGATING_FLAGS: u32 = 458752;
    pub const INSTANTIATED_MAPPED: u32 = 96;
    pub const INSTANTIATION_EXPRESSION_TYPE: u32 = 16777216;
    pub const SINGLE_SIGNATURE_TYPE: u32 = 33554432;
    pub const OBJECT_TYPE_KIND_MASK: u32 = 50332991;
    pub const CONTAINS_SPREAD: u32 = 4194304;
    pub const OBJECT_REST_TYPE: u32 = 8388608;
    pub const IS_CLASS_INSTANCE_CLONE: u32 = 67108864;
    pub const IDENTICAL_BASE_TYPE_CALCULATED: u32 = 134217728;
    pub const IDENTICAL_BASE_TYPE_EXISTS: u32 = 268435456;
    pub const FROM_TYPE_NODE: u32 = 536870912;
    pub const IS_GENERIC_TYPE_COMPUTED: u32 = 4194304;
    pub const IS_GENERIC_OBJECT_TYPE: u32 = 8388608;
    pub const IS_GENERIC_INDEX_TYPE: u32 = 16777216;
    pub const IS_GENERIC_TYPE: u32 = 25165824;
    pub const CONTAINS_INTERSECTIONS: u32 = 33554432;
    pub const IS_UNKNOWN_LIKE_UNION_COMPUTED: u32 = 67108864;
    pub const IS_UNKNOWN_LIKE_UNION: u32 = 134217728;
    pub const IS_UNIFORM_ENUM_COMPUTED: u32 = 268435456;
    pub const IS_UNIFORM_ENUM: u32 = 536870912;
    pub const IS_NEVER_INTERSECTION_COMPUTED: u32 = 33554432;
    pub const IS_NEVER_INTERSECTION: u32 = 67108864;
    pub const IS_CONSTRAINED_TYPE_VARIABLE: u32 = 134217728;
}

pub mod symbol_flags {
    pub const NONE: u32 = 0;
    pub const FUNCTION_SCOPED_VARIABLE: u32 = 1;
    pub const BLOCK_SCOPED_VARIABLE: u32 = 2;
    pub const PROPERTY: u32 = 4;
    pub const ENUM_MEMBER: u32 = 8;
    pub const FUNCTION: u32 = 16;
    pub const CLASS: u32 = 32;
    pub const INTERFACE: u32 = 64;
    pub const CONST_ENUM: u32 = 128;
    pub const REGULAR_ENUM: u32 = 256;
    pub const VALUE_MODULE: u32 = 512;
    pub const NAMESPACE_MODULE: u32 = 1024;
    pub const TYPE_LITERAL: u32 = 2048;
    pub const OBJECT_LITERAL: u32 = 4096;
    pub const METHOD: u32 = 8192;
    pub const CONSTRUCTOR: u32 = 16384;
    pub const GET_ACCESSOR: u32 = 32768;
    pub const SET_ACCESSOR: u32 = 65536;
    pub const SIGNATURE: u32 = 131072;
    pub const TYPE_PARAMETER: u32 = 262144;
    pub const TYPE_ALIAS: u32 = 524288;
    pub const EXPORT_VALUE: u32 = 1048576;
    pub const ALIAS: u32 = 2097152;
    pub const PROTOTYPE: u32 = 4194304;
    pub const EXPORT_STAR: u32 = 8388608;
    pub const OPTIONAL: u32 = 16777216;
    pub const TRANSIENT: u32 = 33554432;
    pub const ASSIGNMENT: u32 = 67108864;
    pub const MODULE_EXPORTS: u32 = 134217728;
    pub const CONST_ENUM_ONLY_MODULE: u32 = 268435456;
    pub const REPLACEABLE_BY_METHOD: u32 = 536870912;
    pub const GLOBAL_LOOKUP: u32 = 1073741824;
    pub const NAME_PROXY: u32 = 1073741824;
    pub const ALL: u32 = 1073741823;
    pub const ENUM: u32 = 384;
    pub const VARIABLE: u32 = 3;
    pub const VALUE: u32 = 111551;
    pub const TYPE: u32 = 788968;
    pub const NAMESPACE: u32 = 1920;
    pub const MODULE: u32 = 1536;
    pub const ACCESSOR: u32 = 98304;
    pub const FUNCTION_SCOPED_VARIABLE_EXCLUDES: u32 = 111550;
    pub const BLOCK_SCOPED_VARIABLE_EXCLUDES: u32 = 111551;
    pub const PARAMETER_EXCLUDES: u32 = 111551;
    pub const PROPERTY_EXCLUDES: u32 = 13243;
    pub const ENUM_MEMBER_EXCLUDES: u32 = 900095;
    pub const FUNCTION_EXCLUDES: u32 = 110991;
    pub const CLASS_EXCLUDES: u32 = 899503;
    pub const INTERFACE_EXCLUDES: u32 = 788872;
    pub const REGULAR_ENUM_EXCLUDES: u32 = 899327;
    pub const CONST_ENUM_EXCLUDES: u32 = 899967;
    pub const VALUE_MODULE_EXCLUDES: u32 = 110735;
    pub const NAMESPACE_MODULE_EXCLUDES: u32 = 0;
    pub const METHOD_EXCLUDES: u32 = 103359;
    pub const GET_ACCESSOR_EXCLUDES: u32 = 46011;
    pub const SET_ACCESSOR_EXCLUDES: u32 = 78779;
    pub const ACCESSOR_EXCLUDES: u32 = 111547;
    pub const TYPE_PARAMETER_EXCLUDES: u32 = 526824;
    pub const TYPE_ALIAS_EXCLUDES: u32 = 788968;
    pub const ALIAS_EXCLUDES: u32 = 2097152;
    pub const MODULE_MEMBER: u32 = 2623475;
    pub const EXPORT_HAS_LOCAL: u32 = 944;
    pub const BLOCK_SCOPED: u32 = 418;
    pub const PROPERTY_OR_ACCESSOR: u32 = 98308;
    pub const CLASS_MEMBER: u32 = 106500;
    pub const EXPORT_SUPPORTS_DEFAULT_MODIFIER: u32 = 112;
    pub const EXPORT_DOES_NOT_SUPPORT_DEFAULT_MODIFIER: u32 = 4294967183;
    pub const LATE_BINDING_CONTAINER: u32 = 6256;
}

pub mod type_flags {
    pub const NONE: u32 = 0;
    pub const ANY: u32 = 1;
    pub const UNKNOWN: u32 = 2;
    pub const UNDEFINED: u32 = 4;
    pub const NULL: u32 = 8;
    pub const VOID: u32 = 16;
    pub const STRING: u32 = 32;
    pub const NUMBER: u32 = 64;
    pub const BIG_INT: u32 = 128;
    pub const BOOLEAN: u32 = 256;
    pub const ES_SYMBOL: u32 = 512;
    pub const STRING_LITERAL: u32 = 1024;
    pub const NUMBER_LITERAL: u32 = 2048;
    pub const BIG_INT_LITERAL: u32 = 4096;
    pub const BOOLEAN_LITERAL: u32 = 8192;
    pub const UNIQUE_ES_SYMBOL: u32 = 16384;
    pub const ENUM_LITERAL: u32 = 32768;
    pub const ENUM: u32 = 65536;
    pub const NON_PRIMITIVE: u32 = 131072;
    pub const NEVER: u32 = 262144;
    pub const TYPE_PARAMETER: u32 = 524288;
    pub const OBJECT: u32 = 1048576;
    pub const INDEX: u32 = 2097152;
    pub const TEMPLATE_LITERAL: u32 = 4194304;
    pub const STRING_MAPPING: u32 = 8388608;
    pub const SUBSTITUTION: u32 = 16777216;
    pub const INDEXED_ACCESS: u32 = 33554432;
    pub const CONDITIONAL: u32 = 67108864;
    pub const UNION: u32 = 134217728;
    pub const INTERSECTION: u32 = 268435456;
    pub const RESERVED1: u32 = 536870912;
    pub const RESERVED2: u32 = 1073741824;
    pub const RESERVED3: u32 = 2147483648;
    pub const ANY_OR_UNKNOWN: u32 = 3;
    pub const NULLABLE: u32 = 12;
    pub const LITERAL: u32 = 15360;
    pub const UNIT: u32 = 97292;
    pub const FRESHABLE: u32 = 80896;
    pub const STRING_OR_NUMBER_LITERAL: u32 = 3072;
    pub const STRING_OR_NUMBER_LITERAL_OR_UNIQUE: u32 = 19456;
    pub const DEFINITELY_FALSY: u32 = 15388;
    pub const POSSIBLY_FALSY: u32 = 15868;
    pub const INTRINSIC: u32 = 393983;
    pub const STRING_LIKE: u32 = 12583968;
    pub const NUMBER_LIKE: u32 = 67648;
    pub const BIG_INT_LIKE: u32 = 4224;
    pub const BOOLEAN_LIKE: u32 = 8448;
    pub const ENUM_LIKE: u32 = 98304;
    pub const ES_SYMBOL_LIKE: u32 = 16896;
    pub const VOID_LIKE: u32 = 20;
    pub const PRIMITIVE: u32 = 12713980;
    pub const DEFINITELY_NON_NULLABLE: u32 = 13893600;
    pub const DISJOINT_DOMAINS: u32 = 12812284;
    pub const UNION_OR_INTERSECTION: u32 = 402653184;
    pub const STRUCTURED_TYPE: u32 = 403701760;
    pub const TYPE_VARIABLE: u32 = 34078720;
    pub const INSTANTIABLE_NON_PRIMITIVE: u32 = 117964800;
    pub const INSTANTIABLE_PRIMITIVE: u32 = 14680064;
    pub const INSTANTIABLE: u32 = 132644864;
    pub const STRUCTURED_OR_INSTANTIABLE: u32 = 536346624;
    pub const OBJECT_FLAGS_TYPE: u32 = 403963917;
    pub const SIMPLIFIABLE: u32 = 102760448;
    pub const SINGLETON: u32 = 394239;
    pub const NARROWABLE: u32 = 536575971;
    pub const INCLUDES_MASK: u32 = 416808959;
    pub const INCLUDES_MISSING_TYPE: u32 = 524288;
    pub const INCLUDES_NON_WIDENING_TYPE: u32 = 2097152;
    pub const INCLUDES_WILDCARD: u32 = 33554432;
    pub const INCLUDES_EMPTY_OBJECT: u32 = 67108864;
    pub const INCLUDES_INSTANTIABLE: u32 = 16777216;
    pub const INCLUDES_CONSTRAINED_TYPE_VARIABLE: u32 = 536870912;
    pub const INCLUDES_ERROR: u32 = 1073741824;
    pub const NOT_PRIMITIVE_UNION: u32 = 286523411;
}
