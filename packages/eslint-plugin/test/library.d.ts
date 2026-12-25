// Packages for the tests of callbacks.
declare module "library" {
  export function remote(): Promise<number>;
  export function memo<T>(create: () => T, onError?: () => void): T;
  export function run(...parts: any[]): () => void;
  export class Lazy { constructor(create: () => number); }
  export type Setter<T> = (value: T | ((old: T) => T)) => void;
  export function state<T>(): [T, Setter<T>];
}
declare module "other" { export function memo<T>(create: () => T): T; }
/** For descriptions of functions that go several levels deep. */
declare module "nested" {
  type Run = () => void;
  interface Item { name: string; tags: string[] }
  export function withLock<T>(work: (release: Run) => T, other?: Run): T;
  export function open(use: (api: { release: Run; close: Run; on: (done: () => void) => void }) => void): void;
  export function connect(): { release: Run; close: Run; parts: { stop: Run }; items: Item };
  export function pair(): [number, Run];
  export function wait(): Promise<{ release: Run }>;
  export function deep(first: (second: (third: (fourth: Run) => void) => void) => void): void;
  export function transaction<T>(work: (db: { query: <R>(text: string, map: (row: { id: number }) => R) => R[] }) => T): T;
  export function watch(run: Run): { stop: Run };
  export function setup(create: () => void | ((release: Run) => void)): void;
  export function start(all: { ready?: Run; done?: (stop: Run) => void; steps?: { first?: Run } }): void;
  export function same<F>(value: F): F;
  export function curry(first: Run): (second: Run) => Run;
  export function produce(state: Item, recipe: (draft: Item) => void): Item;
  export function each<T>(list: T[], use: (item: T) => void): void;
}
/** For arguments that a function keeps. */
declare module "keeper" {
  /** Keeps it outside. */
  export function save(item: object): void;
  export function saveAll(...items: object[]): void;
  /** Keeps the second in the first. */
  export function attach(target: object, item: object): void;
  export class Store { items: object[]; add(item: object): void; }
}
