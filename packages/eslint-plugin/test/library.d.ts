// Packages for the tests of `pure-arguments`.
declare module "library" {
  export function memo<T>(create: () => T, onError?: () => void): T;
  export class Lazy { constructor(create: () => number); }
  export type Setter<T> = (value: T | ((old: T) => T)) => void;
  export function state<T>(): [T, Setter<T>];
}
declare module "other" { export function memo<T>(create: () => T): T; }
