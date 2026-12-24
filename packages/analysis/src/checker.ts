/** The type checker of TypeScript, for an analysis that asks it the same questions many times. */
import ts from "typescript";

const checkers = new WeakMap<ts.Program, ts.TypeChecker>();

/**
 * The type checker of a program, which remembers what it answered. TypeScript
 * finds most types only once, but still takes time to look them up again. The
 * answers cannot change, because a changed file leads to a new program.
 */
export const checkerOf = (program: ts.Program): ts.TypeChecker => {
  const known = checkers.get(program);
  if (known) return known;
  const checker = program.getTypeChecker();
  const remembering: ts.TypeChecker = {
    ...checker,
    getTypeAtLocation: remember(checker.getTypeAtLocation),
    getSymbolAtLocation: remember(checker.getSymbolAtLocation),
    getAliasedSymbol: remember(checker.getAliasedSymbol),
    getFullyQualifiedName: remember(checker.getFullyQualifiedName),
    getPropertiesOfType: remember(checker.getPropertiesOfType),
  };
  checkers.set(program, remembering);
  return remembering;
};

const remember = <Key, Answer>(ask: (key: Key) => Answer): ((key: Key) => Answer) => {
  const answers = new Map<Key, Answer>();
  return (key) => {
    const known = answers.get(key);
    if (known !== undefined || answers.has(key)) return known as Answer;
    const answer = ask(key);
    answers.set(key, answer);
    return answer;
  };
};
