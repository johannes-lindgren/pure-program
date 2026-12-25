/**
 * The files of a program. Reading one takes time with TypeScript 7, which runs
 * in a process of its own. So only the files that are needed should be read.
 */
import ts from "@pure-program/typescript";

interface Selective {
  getCodeFiles?(): readonly ts.SourceFile[];
  getOwnFiles?(isWanted: (fileName: string) => boolean): readonly ts.SourceFile[];
  getOwnTexts?(): Iterable<string>;
}

/** Those with code, not only types. */
export const codeFilesOf = (program: ts.Program): readonly ts.SourceFile[] =>
  (program as Selective).getCodeFiles?.() ?? program.getSourceFiles().filter((file) => !file.isDeclarationFile);

/** Those that do not belong to TypeScript's standard library. TypeScript 6 gives those too, as it has them anyway. */
export const ownFilesOf = (program: ts.Program, isWanted: (fileName: string) => boolean = () => true): readonly ts.SourceFile[] =>
  (program as Selective).getOwnFiles?.(isWanted) ?? program.getSourceFiles().filter(({ fileName }) => isWanted(fileName));

/** The texts of these files, which are there before anything is parsed. */
export const ownTextsOf = (program: ts.Program): Iterable<string> => (program as Selective).getOwnTexts?.() ?? program.getSourceFiles().map(({ text }) => text);

/** Finds the symbols of many names at once, which is faster with TypeScript 7 than asking for them one by one later. */
export const askTogether = (checker: ts.TypeChecker, names: readonly ts.Node[]): void => (checker as { prepareSymbols?(names: readonly ts.Node[]): void }).prepareSymbols?.(names);
