// What code uses of Cloudflare Workers while it is imported, next to what browsers and Node.js have
// too. Names are the same as in `@cloudflare/workers-types`, because `cloudflare.json` is about both.

interface CacheStorage {
  readonly default: Cache;
}
interface Navigator {
  readonly userAgent: string;
}
interface SubtleCrypto {
  timingSafeEqual(a: ArrayBuffer | ArrayBufferView, b: ArrayBuffer | ArrayBufferView): boolean;
}
declare class HTMLRewriter {
  constructor();
  on(selector: string, handlers: any): HTMLRewriter;
  onDocument(handlers: any): HTMLRewriter;
  transform(response: Response): Response;
}
declare const WebSocketPair: {
  new (): { 0: WebSocket; 1: WebSocket };
};
interface ExecutionContext {
  waitUntil(promise: Promise<any>): void;
  passThroughOnException(): void;
}

declare namespace CloudflareWorkersModule {
  /** The classes only keep what they get. */
  export abstract class WorkerEntrypoint {
    protected ctx: any;
    protected env: any;
    constructor(ctx: any, env: any);
  }
  export abstract class WorkflowEntrypoint {
    protected ctx: any;
    protected env: any;
    constructor(ctx: any, env: any);
  }
  export abstract class DurableObject {
    protected ctx: any;
    protected env: any;
    constructor(ctx: any, env: any);
  }
  export abstract class RpcTarget {}
  export class RpcStub {
    constructor(value: any);
  }
  export const env: any;
  export function waitUntil(promise: Promise<any>): void;
}
declare module "cloudflare:workers" {
  export = CloudflareWorkersModule;
}
declare module "cloudflare:sockets" {
  function _connect(address: any, options?: any): any;
  export { _connect as connect };
}
