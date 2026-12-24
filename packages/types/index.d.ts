declare const pure: unique symbol;

/**
 * A function that must be pure.
 *
 * To TypeScript this is `F`: any function of type `F` can be assigned to it.
 * The lint plugins check that the function is pure.
 *
 * The optional property is never set. It is there because TypeScript forgets
 * the name of a plain alias, `type Pure<F> = F`, and the plugins would then not
 * recognize the type once it is inferred or comes from another library.
 */
export type Pure<F extends (...args: never[]) => unknown> = F & {
  readonly [pure]?: never;
};
