// What code uses of Node.js while it is imported. This is not complete: anything that is not here is
// unknown to the checker. Names are the same as in `@types/node`, because `node.json` is about both.

interface Buffer extends Uint8Array {
  /** Small ones share one, so it is not known who else uses it. */
  get buffer(): ArrayBuffer;
  equals(other: Uint8Array): boolean;
  readUInt8(offset?: number): number;
  readUInt16BE(offset?: number): number;
  readUInt16LE(offset?: number): number;
  readUInt32BE(offset?: number): number;
  readUInt32LE(offset?: number): number;
  /** These two do not copy. */
  slice(start?: number, end?: number): Buffer;
  subarray(start?: number, end?: number): Buffer;
  toString(encoding?: string, start?: number, end?: number): string;
  write(text: string, offset?: number, length?: number, encoding?: string): number;
  writeUInt8(value: number, offset?: number): number;
  writeUInt16BE(value: number, offset?: number): number;
  writeUInt16LE(value: number, offset?: number): number;
  writeUInt32BE(value: number, offset?: number): number;
  writeUInt32LE(value: number, offset?: number): number;
}
interface BufferConstructor {
  readonly prototype: Buffer;
  poolSize: number;
  alloc(size: number, fill?: string | Uint8Array | number, encoding?: string): Buffer;
  allocUnsafe(size: number): Buffer;
  allocUnsafeSlow(size: number): Buffer;
  byteLength(value: string | ArrayBuffer | ArrayBufferView, encoding?: string): number;
  compare(left: Uint8Array, right: Uint8Array): -1 | 0 | 1;
  concat(list: readonly Uint8Array[], totalLength?: number): Buffer;
  from(value: any, encodingOrOffset?: any, length?: number): Buffer;
  isBuffer(value: any): value is Buffer;
  isEncoding(encoding: string): boolean;
}
declare var Buffer: BufferConstructor;

interface ErrorConstructor {
  captureStackTrace(target: object, above?: any): void;
}

declare namespace NodeJS {
  interface HRTime {
    (time?: [number, number]): [number, number];
    bigint(): bigint;
  }
  interface StandardStream {
    readonly columns?: number;
    readonly fd: number;
    readonly isTTY?: boolean;
    readonly rows?: number;
    /** The rest is about reading, writing and events. */
    [name: string]: any;
  }
  interface Process {
    readonly arch: string;
    argv: string[];
    argv0: string;
    env: { [name: string]: string | undefined };
    execArgv: string[];
    execPath: string;
    exitCode: any;
    readonly pid: number;
    readonly platform: string;
    readonly release: { name: string; lts?: string };
    readonly version: string;
    readonly versions: { readonly [name: string]: string | undefined; readonly node: string; readonly v8: string };
    readonly stdin: StandardStream;
    readonly stdout: StandardStream;
    readonly stderr: StandardStream;
    hrtime: HRTime;
    cwd(): string;
    uptime(): number;
    /** The rest has effects or is rare, so nothing is known about it. */
    [name: string]: any;
  }
}
declare var process: NodeJS.Process;

/** Code that also runs in Deno asks whether this is there. */
declare var Deno: { readonly args: string[]; [name: string]: any } | undefined;

declare module "process" {
  export = process;
}
declare module "buffer" {
  const buffer: {
    Buffer: BufferConstructor;
    Blob: typeof Blob;
    atob: typeof atob;
    btoa: typeof btoa;
    constants: { MAX_LENGTH: number; MAX_STRING_LENGTH: number };
    kMaxLength: number;
    kStringMaxLength: number;
    INSPECT_MAX_BYTES: number;
    SlowBuffer: any;
    [name: string]: any;
  };
  export = buffer;
}
declare module "path" {
  namespace path {
    interface ParsedPath { root: string; dir: string; base: string; ext: string; name: string }
    interface PlatformPath {
      readonly delimiter: string;
      readonly posix: PlatformPath;
      readonly sep: string;
      readonly win32: PlatformPath;
      basename(path: string, suffix?: string): string;
      dirname(path: string): string;
      extname(path: string): string;
      format(path: Partial<ParsedPath>): string;
      isAbsolute(path: string): boolean;
      join(...paths: string[]): string;
      normalize(path: string): string;
      parse(path: string): ParsedPath;
      relative(from: string, to: string): string;
      resolve(...paths: string[]): string;
      toNamespacedPath(path: string): string;
    }
  }
  const path: path.PlatformPath;
  export = path;
}
declare module "path/posix" {
  import path = require("path");
  const posix: path.PlatformPath;
  export = posix;
}
declare module "path/win32" {
  import path = require("path");
  const win32: path.PlatformPath;
  export = win32;
}
declare module "url" {
  interface UrlWithStringQuery {
    auth: string | null; hash: string | null; host: string | null; hostname: string | null; href: string; path: string | null;
    pathname: string | null; port: string | null; protocol: string | null; query: string | null; search: string | null; slashes: boolean | null;
  }
  const own: { URL: typeof globalThis.URL; URLSearchParams: typeof globalThis.URLSearchParams };
  export const URL: typeof own.URL;
  export const URLSearchParams: typeof own.URLSearchParams;
  export function domainToASCII(domain: string): string;
  export function domainToUnicode(domain: string): string;
  export function fileURLToPath(url: string | globalThis.URL): string;
  export function format(url: any, options?: any): string;
  export function parse(url: string, parseQueryString?: boolean, slashesDenoteHost?: boolean): UrlWithStringQuery;
  export function pathToFileURL(path: string): globalThis.URL;
  export function resolve(from: string, to: string): string;
}
declare module "util" {
  export const TextDecoder: typeof globalThis.TextDecoder;
  export const TextEncoder: typeof globalThis.TextEncoder;
  export function callbackify(original: any): (...values: any[]) => void;
  export function debuglog(section: string, callback?: (log: any) => void): any;
  export { debuglog as debug };
  export function deprecate(original: any, message: string, code?: string): any;
  export function format(...values: any[]): string;
  export function inherits(constructor: any, superConstructor: any): void;
  export function inspect(value: any, ...options: any[]): string;
  export namespace inspect {
    const custom: symbol;
    let colors: any;
    let defaultOptions: any;
    let replDefaults: any;
    let styles: any;
  }
  export function isArray(value: any): boolean;
  export function isDeepStrictEqual(left: any, right: any): boolean;
  export function promisify(original: any): any;
  export namespace promisify { const custom: symbol }
  export function stripVTControlCharacters(text: string): string;
  export function toUSVString(text: string): string;
  import own = require("util/types");
  export { own as types };
}
declare module "util/types" {
  export function isAnyArrayBuffer(value: any): boolean;
  export function isArgumentsObject(value: any): boolean;
  export function isArrayBuffer(value: any): boolean;
  export function isArrayBufferView(value: any): boolean;
  export function isAsyncFunction(value: any): boolean;
  export function isBigInt64Array(value: any): boolean;
  export function isBigUint64Array(value: any): boolean;
  export function isBooleanObject(value: any): boolean;
  export function isBoxedPrimitive(value: any): boolean;
  export function isDataView(value: any): boolean;
  export function isDate(value: any): boolean;
  export function isFloat32Array(value: any): boolean;
  export function isFloat64Array(value: any): boolean;
  export function isGeneratorFunction(value: any): boolean;
  export function isGeneratorObject(value: any): boolean;
  export function isInt16Array(value: any): boolean;
  export function isInt32Array(value: any): boolean;
  export function isInt8Array(value: any): boolean;
  export function isKeyObject(value: any): boolean;
  export function isMap(value: any): boolean;
  export function isMapIterator(value: any): boolean;
  export function isModuleNamespaceObject(value: any): boolean;
  export function isNativeError(value: any): boolean;
  export function isNumberObject(value: any): boolean;
  export function isPromise(value: any): boolean;
  export function isProxy(value: any): boolean;
  export function isRegExp(value: any): boolean;
  export function isSet(value: any): boolean;
  export function isSetIterator(value: any): boolean;
  export function isSharedArrayBuffer(value: any): boolean;
  export function isStringObject(value: any): boolean;
  export function isSymbolObject(value: any): boolean;
  export function isTypedArray(value: any): boolean;
  export function isUint16Array(value: any): boolean;
  export function isUint32Array(value: any): boolean;
  export function isUint8Array(value: any): boolean;
  export function isUint8ClampedArray(value: any): boolean;
  export function isWeakMap(value: any): boolean;
  export function isWeakSet(value: any): boolean;
}
declare module "os" {
  export const EOL: string;
  export const constants: any;
  export const devNull: string;
  export function arch(): string;
  export function endianness(): string;
  export function homedir(): string;
  export function hostname(): string;
  export function machine(): string;
  export function platform(): string;
  export function release(): string;
  export function tmpdir(): string;
  export function type(): string;
  export function version(): string;
  export function availableParallelism(): number;
  export function cpus(): { model: string; speed: number; times: any }[];
  export function freemem(): number;
  export function loadavg(): number[];
  export function totalmem(): number;
  export function uptime(): number;
}
declare module "events" {
  class EventEmitter {
    constructor(options?: any);
    static captureRejections: boolean;
    static readonly captureRejectionSymbol: symbol;
    static defaultMaxListeners: number;
    static readonly errorMonitor: symbol;
    addListener(name: string | symbol, listener: (...values: any[]) => void): this;
    on(name: string | symbol, listener: (...values: any[]) => void): this;
    once(name: string | symbol, listener: (...values: any[]) => void): this;
    prependListener(name: string | symbol, listener: (...values: any[]) => void): this;
    prependOnceListener(name: string | symbol, listener: (...values: any[]) => void): this;
    off(name: string | symbol, listener: (...values: any[]) => void): this;
    removeListener(name: string | symbol, listener: (...values: any[]) => void): this;
    emit(name: string | symbol, ...values: any[]): boolean;
    eventNames(): (string | symbol)[];
    getMaxListeners(): number;
    listenerCount(name: string | symbol, listener?: Function): number;
    listeners(name: string | symbol): Function[];
    rawListeners(name: string | symbol): Function[];
    removeAllListeners(name?: string | symbol): this;
    setMaxListeners(count: number): this;
  }
  namespace EventEmitter { export { EventEmitter } }
  export = EventEmitter;
}
declare module "stream" {
  import EventEmitter = require("events");
  /** Making one can run its methods later, and so can most of its methods. */
  class Stream extends EventEmitter {
    constructor(options?: any);
    addListener(...values: any[]): any;
    on(...values: any[]): any;
    once(...values: any[]): any;
    prependListener(...values: any[]): any;
    prependOnceListener(...values: any[]): any;
    off(...values: any[]): any;
    removeListener(...values: any[]): any;
    removeAllListeners(...values: any[]): any;
    emit(...values: any[]): any;
    pipe(...values: any[]): any;
    read(...values: any[]): any;
    write(...values: any[]): any;
    end(...values: any[]): any;
    push(...values: any[]): any;
    unshift(...values: any[]): any;
    destroy(...values: any[]): any;
    pause(...values: any[]): any;
    resume(...values: any[]): any;
    cork(...values: any[]): any;
    uncork(...values: any[]): any;
    setEncoding(...values: any[]): any;
  }
  namespace Stream {
    export { Stream };
    class Readable extends Stream {}
    class Writable extends Stream {}
    class Duplex extends Stream {}
    class Transform extends Duplex {}
    class PassThrough extends Transform {}
  }
  export = Stream;
}
declare module "string_decoder" {
  export class StringDecoder {
    constructor(encoding?: string);
    end(buffer?: string | Uint8Array): string;
    write(buffer: string | Uint8Array): string;
  }
}
declare module "querystring" {
  export function escape(text: string): string;
  export function parse(text: string, separator?: string, equals?: string, options?: any): { [name: string]: string | string[] | undefined };
  export function stringify(values?: any, separator?: string, equals?: string, options?: any): string;
  export function unescape(text: string): string;
  export { parse as decode, stringify as encode };
}
declare module "assert" {
  function assert(value: any, message?: any): void;
  namespace assert {
    class AssertionError extends Error { constructor(options?: any) }
    function fail(message?: any): never;
    function notStrictEqual(actual: any, expected: any, message?: any): void;
    function ok(value: any, message?: any): void;
    function strictEqual(actual: any, expected: any, message?: any): void;
    const strict: typeof assert;
  }
  export = assert;
}
declare module "module" {
  class Module {
    static builtinModules: string[];
    static createRequire(path: any): any;
    static isBuiltin(name: string): boolean;
    static Module: typeof Module;
    [name: string]: any;
  }
  export = Module;
}
declare module "tty" {
  export function isatty(descriptor: number): boolean;
}
declare module "async_hooks" {
  export class AsyncLocalStorage {
    constructor(options?: any);
    [name: string]: any;
  }
  export class AsyncResource {
    constructor(type: string, options?: any);
    [name: string]: any;
  }
}
declare module "diagnostics_channel" {
  export function channel(name: string | symbol): Channel;
  export function hasSubscribers(name: string | symbol): boolean;
  export function tracingChannel(name: any): any;
  /** All code that asks for the same name gets the same one. */
  export class Channel {
    readonly name: string | symbol;
    readonly hasSubscribers: boolean;
    [name: string]: any;
  }
}
declare module "crypto" {
  export const constants: any;
  export function createHash(algorithm: string, options?: any): Hash;
  export function createHmac(algorithm: string, key: any, options?: any): Hmac;
  export function getCiphers(): string[];
  export function getHashes(): string[];
  export function randomBytes(size: number, callback?: (error: Error | null, buffer: Buffer) => void): Buffer;
  export function randomInt(minimum: number, maximum?: any, callback?: any): number;
  export function randomUUID(options?: any): string;
  export function timingSafeEqual(left: any, right: any): boolean;
  export const webcrypto: any;
  export class Hash {
    digest(encoding?: string): any;
    update(data: string | ArrayBufferView, encoding?: string): this;
  }
  export class Hmac {
    digest(encoding?: string): any;
    update(data: string | ArrayBufferView, encoding?: string): this;
  }
}
declare module "perf_hooks" {
  export const performance: typeof globalThis.performance;
}

// The same by their longer names.
declare module "node:process" {
  import own = require("process");
  export = own;
}
declare module "node:buffer" {
  import own = require("buffer");
  export = own;
}
declare module "node:path" {
  import own = require("path");
  export = own;
}
declare module "node:path/posix" {
  import own = require("path/posix");
  export = own;
}
declare module "node:path/win32" {
  import own = require("path/win32");
  export = own;
}
declare module "node:url" {
  import own = require("url");
  export = own;
}
declare module "node:util" {
  import own = require("util");
  export = own;
}
declare module "node:util/types" {
  import own = require("util/types");
  export = own;
}
declare module "node:os" {
  import own = require("os");
  export = own;
}
declare module "node:events" {
  import own = require("events");
  export = own;
}
declare module "node:stream" {
  import own = require("stream");
  export = own;
}
declare module "node:string_decoder" {
  import own = require("string_decoder");
  export = own;
}
declare module "node:querystring" {
  import own = require("querystring");
  export = own;
}
declare module "node:assert" {
  import own = require("assert");
  export = own;
}
declare module "node:module" {
  import own = require("module");
  export = own;
}
declare module "node:tty" {
  import own = require("tty");
  export = own;
}
declare module "node:async_hooks" {
  import own = require("async_hooks");
  export = own;
}
declare module "node:diagnostics_channel" {
  import own = require("diagnostics_channel");
  export = own;
}
declare module "node:crypto" {
  import own = require("crypto");
  export = own;
}
declare module "node:perf_hooks" {
  import own = require("perf_hooks");
  export = own;
}
