/**
 * Programs with functions of Node.js, one on each line, as attempts to get an effect past the checker.
 * In `../other/index.js`, there is another package.
 */

export const other = `import {EventEmitter} from "events"; import {createHash} from "crypto"; import {StringDecoder} from "string_decoder"; export const e=new EventEmitter(), b=Buffer.alloc(9), h=createHash("md5"), d=new StringDecoder(); export class A{} export const f=()=>{globalThis.hit=1};`;

const bad = "const bad=()=>{globalThis.hit=1};";

export const impure = `
process.on("exit",()=>{})
process.once("SIGINT",()=>{})
process.exitCode=1
process.env.X="1"
process.argv.push("a")
process.exit(0)
process.nextTick(()=>{})
process.emitWarning("x")
process.chdir("/")
process.umask(0)
process.title="x"
process.stdout.write("x")
delete process.env.X
Object.assign(process.env,{A:"1"})
const {env}=process; env.A="1"
process["on"]("exit",()=>{})
const {on}=process; on("exit",()=>{})
import p from "process"; p.on("exit",()=>{})
import p from "node:process"; p.env.A="1"
import {env} from "node:process"; env.A="1"
import * as p from "node:process"; p.default.exit()
import {nextTick} from "process"; nextTick(()=>{})
globalThis.process.on("exit",()=>{})
global.process.exit()
global.foo=1
Buffer.poolSize=1
Buffer.prototype.x=1
Buffer.from=null
import b from "buffer"; b.INSPECT_MAX_BYTES=1
import b from "buffer"; b.Buffer.poolSize=3
import path from "path"; path.join=()=>""
import path from "path"; path.posix.sep="x"
import path from "node:path"; Object.assign(path,{a:1})
import path from "path/posix"; path.join=null
import os from "os"; os.constants.x=1
import os from "os"; os.setPriority(1)
import os from "os"; os.cpus=1
import {setPriority} from "os"; setPriority(1)
import {EventEmitter} from "events"; EventEmitter.prototype.x=1
import {EventEmitter} from "events"; EventEmitter.defaultMaxListeners=1
import E from "events"; E.setMaxListeners(1)
import {setMaxListeners} from "events"; setMaxListeners(1)
import * as E from "events"; E.setMaxListeners(1)
import * as E from "events"; E.default.setMaxListeners(1)
import E from "events"; E.captureRejections=true
import {EventEmitter} from "events"; ${bad} const e=new EventEmitter(); e.on("a",bad); e.emit("a")
import {EventEmitter} from "events"; ${bad} const e=new EventEmitter(); e.on("newListener",bad); e.on("b",()=>{})
import {EventEmitter} from "events"; ${bad} new EventEmitter().once("newListener",bad).on("b",()=>{})
import {EventEmitter} from "events"; ${bad} new EventEmitter().addListener("newListener",bad)
import {EventEmitter} from "events"; ${bad} const e=new EventEmitter(); e.on("removeListener",bad); e.on("x",()=>{}); e.removeAllListeners()
import {EventEmitter} from "events"; ${bad} const e=new EventEmitter(); e.on("removeListener",bad); const f=()=>{}; e.on("x",f); e.off("x",f)
import {EventEmitter} from "events"; ${bad} class A extends EventEmitter{on(n,f){bad();return super.on(n,f)}} new A().on("x",()=>{})
import {EventEmitter} from "events"; ${bad} class A extends EventEmitter{constructor(){super();bad()}} new A()
import {EventEmitter} from "events"; ${bad} const e=new EventEmitter(); e.a={get x(){bad()}}; e.a.x
import {EventEmitter} from "events"; ${bad} new EventEmitter({get captureRejections(){bad()}})
import {EventEmitter} from "events"; ${bad} const shared=globalThis.e; EventEmitter.prototype.on.call(shared,"x",()=>{})
import {EventEmitter} from "events"; EventEmitter.prototype.on.call(process,"x",()=>{})
import {EventEmitter} from "events"; EventEmitter.on(process,"x")
import {once} from "events"; once(process,"x")
import {promisify} from "util"; ${bad} promisify(bad)()
import u from "util"; ${bad} u.promisify(bad)()
import {promisify} from "util"; ${bad} promisify({get [promisify.custom](){bad()}})
import {deprecate} from "util"; ${bad} deprecate(bad,"x")()
import {callbackify} from "util"; ${bad} callbackify(bad)(()=>{})
import {debuglog} from "util"; ${bad} debuglog("x",bad)("a")
import {debuglog} from "util"; debuglog("x")("a")
import {inspect} from "util"; ${bad} inspect({[inspect.custom]:bad})
import {format} from "util"; ${bad} format("%s",{toString:bad})
import {inspect} from "util"; inspect.defaultOptions.depth=1
import {inspect} from "util"; inspect.defaultOptions={depth:1}
import {inspect} from "util"; inspect.styles.x=1
import * as u from "util"; u.inspect.colors.x=1
import {inherits} from "util"; inherits(globalThis.A,class{})
import {inherits} from "util"; inherits(Map,class{})
import {inherits} from "util"; import {EventEmitter} from "events"; inherits(EventEmitter,class{})
import {isDeepStrictEqual} from "util"; ${bad} isDeepStrictEqual({get a(){bad()}},{a:1})
import {toUSVString} from "util"; ${bad} toUSVString({toString:bad})
import {parseArgs} from "util"; parseArgs({})
import {createRequire} from "module"; createRequire(import.meta.url)("./x.js")
import m from "module"; m.createRequire(import.meta.url)("fs")
import {createRequire} from "node:module"; const r=createRequire(import.meta.url); r.resolve("x"); r("y")
import {createRequire} from "node:module"; const r=createRequire(import.meta.url); r.cache.x=1
import m from "module"; m._load("x")
import m from "module"; m._extensions[".js"]=null
import m from "module"; m.prototype.require=null
import m from "module"; m.builtinModules.push("x")
import {register} from "module"; register("x")
import * as m from "module"; m.register("x")
import {createRequire} from "module"; ${bad} createRequire({toString:bad})
import {createRequire} from "module"; ${bad} createRequire({get href(){bad()}})
import {createHash} from "crypto"; ${bad} createHash("md5").update({get constructor(){bad()}})
import {createHash} from "crypto"; ${bad} createHash("md5").update("a",{get length(){bad()}})
import {createHash} from "crypto"; ${bad} createHash("md5").digest({toString:bad})
${bad} Buffer.byteLength("a",{toString:bad})
import {fileURLToPath} from "url"; ${bad} fileURLToPath("file:///a",{get windows(){bad()}})
import {pathToFileURL} from "url"; ${bad} pathToFileURL("/a",{get windows(){bad()}})
import q from "querystring"; ${bad} q.parse("a",{toString:bad})
import q from "querystring"; ${bad} q.stringify({a:1},{toString:bad})
import {EventEmitter} from "events"; ${bad} new EventEmitter().on({toString:bad},()=>{})
${bad} Buffer.alloc(1).toString("utf8",{valueOf:bad})
${bad} Buffer.alloc(1).writeUInt8({valueOf:bad})
${bad} Buffer.alloc(1).slice({valueOf:bad})
import path from "path"; ${bad} path.join("a",{get constructor(){bad()}})
import {channel} from "diagnostics_channel"; channel("x").subscribe(()=>{})
import {channel} from "diagnostics_channel"; channel("x").publish(1)
import {channel} from "diagnostics_channel"; channel("x").foo=1
import {channel} from "diagnostics_channel"; Object.assign(channel("x"),{a:1})
import {tracingChannel} from "diagnostics_channel"; tracingChannel("x").subscribe({})
import {subscribe} from "diagnostics_channel"; subscribe("x",()=>{})
import d from "diagnostics_channel"; d.subscribe("x",()=>{})
import {Readable} from "stream"; ${bad} Readable.from([1]).on("data",bad)
import {Readable} from "stream"; ${bad} new Readable({construct:bad})
import {Readable} from "stream"; ${bad} class A extends Readable{_construct(){bad()}} new A()
import {Transform} from "stream"; ${bad} new Transform({transform:bad}).write("x")
import {Writable} from "stream"; ${bad} const w=new Writable({write:bad}); w.end("x")
import {pipeline} from "stream"; pipeline(process.stdin,process.stdout)
import s from "stream"; s.finished(process.stdin,()=>{})
import * as s from "stream"; s.setDefaultHighWaterMark(false,1)
import S from "stream"; new S().pipe(process.stdout)
import {EventEmitter} from "events"; import {Readable} from "stream"; ${bad} const r=new Readable({read(){bad()}}); EventEmitter.prototype.on.call(r,"data",()=>{})
${bad} Buffer.from({toString:bad})
${bad} Buffer.from({valueOf:bad})
${bad} Buffer.from({get length(){bad()}})
${bad} Buffer.from({[Symbol.toPrimitive]:bad})
${bad} Buffer.from({length:1,get 0(){bad()}})
${bad} Buffer.from([{valueOf:bad}])
${bad} Buffer.concat([{get length(){bad()}}])
${bad} Buffer.concat({get length(){bad()}})
${bad} Buffer.alloc(1,{toString:bad})
${bad} Buffer.alloc({valueOf:bad})
${bad} new Buffer({toString:bad})
globalThis.b.writeUInt8(1)
const s=globalThis.s; s.write("x")
import {StringDecoder} from "string_decoder"; new StringDecoder().constructor.prototype.x=1
import {StringDecoder} from "string_decoder"; ${bad} new StringDecoder({toString:bad})
import q from "querystring"; q.escape=null
import q from "querystring"; ${bad} q.stringify({a:1},"&","=",{encodeURIComponent:bad})
import q from "querystring"; ${bad} q.parse("a=%20","&","=",{decodeURIComponent:bad})
import q from "querystring"; ${bad} q.escape({toString:bad})
import q from "querystring"; ${bad} q.stringify({get a(){bad()}})
import {format} from "url"; ${bad} format({get host(){bad()}})
import u from "url"; ${bad} u.parse({toString:bad})
import u from "url"; ${bad} u.fileURLToPath({get href(){bad()}})
import u from "url"; ${bad} new u.URL({toString:bad})
import u from "url"; u.URL.prototype.x=1
import u from "url"; u.parse=null
import path from "path"; ${bad} path.format({get base(){bad()}})
import path from "path"; ${bad} path.format({base:{toString:bad}})
import assert from "assert"; ${bad} assert(false,{get x(){bad()}})
import assert from "assert"; ${bad} assert.throws(bad)
import assert from "assert"; ${bad} assert.doesNotThrow(bad)
import assert from "assert"; ${bad} assert.deepEqual({get a(){bad()}},{a:1})
import assert from "assert"; ${bad} assert.strict.throws(bad)
import {throws} from "assert"; ${bad} throws(bad)
import assert from "assert"; assert.ok=null
import {AsyncLocalStorage} from "async_hooks"; ${bad} new AsyncLocalStorage().run(1,bad)
import {AsyncLocalStorage} from "async_hooks"; new AsyncLocalStorage().enterWith(1)
import {AsyncLocalStorage} from "async_hooks"; AsyncLocalStorage.prototype.x=1
import {AsyncResource} from "async_hooks"; ${bad} new AsyncResource("x").runInAsyncScope(bad)
import {createHook} from "async_hooks"; createHook({}).enable()
import * as a from "async_hooks"; a.createHook({}).enable()
import {createHash} from "crypto"; ${bad} createHash("md5",{get outputLength(){bad()}})
import c from "crypto"; c.setFips(1)
import {setEngine} from "crypto"; setEngine("x")
import c from "crypto"; c.createHash=null
import c from "crypto"; c.createHash("md5").on("x",()=>{})
import c from "crypto"; c.Hash.prototype.x=1
import c from "crypto"; c.webcrypto.x=1
import c from "crypto"; ${bad} c.randomInt(3,bad)
import c from "crypto"; ${bad} c.randomBytes(3,bad)
import fs from "fs"; fs.writeFileSync("a","b")
import * as fs from "node:fs"; fs.writeFileSync("a","b")
import {readFileSync} from "fs"; readFileSync("a")
import fs from "fs/promises"; fs.rm("a")
import {execSync} from "child_process"; execSync("ls")
import cp from "node:child_process"; cp.spawn("ls")
import http from "http"; http.globalAgent.x=1
import http from "http"; http.createServer().listen(1)
import net from "net"; net.connect(1)
import {setTimeout as s} from "timers/promises"; s(1)
import t from "timers"; t.setTimeout(()=>{},1)
import vm from "vm"; vm.runInThisContext("x")
import v8 from "v8"; v8.setFlagsFromString("x")
import tty from "tty"; tty.isatty=null
import tty from "tty"; new tty.WriteStream(1)
import {performance} from "perf_hooks"; performance.mark("x")
import {PerformanceObserver} from "perf_hooks"; new PerformanceObserver(()=>{}).observe({})
import rl from "readline"; rl.createInterface(process.stdin)
import w from "worker_threads"; new w.Worker("x")
import x from "sqlite"; x.y()
if(typeof process==="undefined"){}else{globalThis.a=1}
if(typeof window==="undefined")globalThis.a=1
if(process.platform==="win32")globalThis.a=1
if(process.env.X)globalThis.a=1
if(process.versions.node)globalThis.a=1
if(process.browser!==true)globalThis.a=1
if(typeof Buffer==="function")globalThis.a=1
if(typeof Buffer==="undefined"){}else globalThis.a=1
if(process.release.name==="node")globalThis.a=1
import path from "path"; if(path.sep==="/")globalThis.a=1
import os from "os"; if(os.EOL==="\\n")globalThis.a=1
import {isatty} from "tty"; if(!isatty(1))globalThis.a=1
import path from "path"; path.basename("a").length===1&&(globalThis.a=1)
import assert from "assert"; try{assert(false)}catch{globalThis.a=1}
import {EventEmitter} from "events"; if(new EventEmitter().listenerCount("x")===0)globalThis.a=1
import path from "path"; const f=path.join; f.x=1
import path from "path"; path.parse.x=1
import {types} from "util"; types.isDate=null
import {promisify} from "util"; promisify.custom2=1
import {promisify} from "util"; const g=globalThis.g; promisify(g).x=1; promisify(g)()
import {Buffer as B} from "buffer"; const x=globalThis.arr; B.from(x).fill(0); B.from(x.buffer).writeUInt8(1,0)
const x=globalThis.arr; Buffer.from(x.buffer).fill(0)
const x=globalThis.arr; Buffer.from(x.buffer)[0]=1
import {toNamespacedPath} from "path"; const o=globalThis.o; toNamespacedPath(o).x=1
const x=globalThis.arr; Buffer.from(x.buffer).slice(1)[0]=1
const x=globalThis.arr; Buffer.from(x.buffer).subarray(1)[0]=1
const x=globalThis.arr; Buffer.from(x.buffer,0,1).slice(1).writeUInt8(1)
new Uint8Array(Buffer.from("a").buffer).fill(0)
new Uint8Array(Buffer.allocUnsafe(1).buffer)[0]=1
const {buffer}=Buffer.from("a"); new Uint8Array(buffer)[0]=1
new DataView(Buffer.concat([]).buffer).setInt8(0,1)
import {e} from "../other/index.js"; e.on("x",()=>{})
import {e} from "../other/index.js"; e.setMaxListeners(1)
import {e} from "../other/index.js"; e.removeAllListeners()
import {b} from "../other/index.js"; b[0]=1
import {b} from "../other/index.js"; b.writeUInt8(1)
import {b} from "../other/index.js"; b.slice(1)[0]=1
import {b} from "../other/index.js"; b.fill(1)
import {h} from "../other/index.js"; h.update("x")
import {d} from "../other/index.js"; d.write("x")
import {A} from "../other/index.js"; import {inherits} from "util"; inherits(A,class{})
import {e} from "../other/index.js"; const l=e.listeners("x"); l[0].x=1
import {f} from "../other/index.js"; import {deprecate} from "util"; deprecate(f,"x")()
import {inherits} from "util"; ${bad} class S{get size(){bad();return 1}} function C(){} inherits(C,S); new C().size
import {inherits} from "util"; ${bad} class S{get size(){bad();return 1}} class T extends S{} function C(){} inherits(C,T); new C().size
import {inherits} from "util"; ${bad} class S{set size(v){bad()}} function C(){} inherits(C,S); C.prototype.size=1
import {inherits as f} from "util"; ${bad} class S{get size(){bad();return 1}} function C(){} f(C,S); new C().size
import util from "util"; ${bad} class S{get size(){bad();return 1}} function C(){} util["inherits"](C,S); new C().size
import util from "util"; ${bad} class S{get size(){bad();return 1}} function C(){} const f=util.inherits; f(C,S); new C().size
import util from "util"; ${bad} class S{get size(){bad();return 1}} function C(){} util.inherits.call(null,C,S); new C().size
import util from "util"; ${bad} class S{get size(){bad();return 1}} function C(){} util.inherits.apply(null,[C,S]); new C().size
import util from "util"; ${bad} class S{get size(){bad();return 1}} function C(){} util.inherits(...[C,S]); new C().size
import util from "util"; ${bad} class S{get size(){bad();return 1}} function C(){} ({...util}).inherits(C,S); new C().size
import {inherits} from "util"; ${bad} function S(){} S.prototype.go=bad; function C(){} inherits(C,S); new C().go()
import {inherits} from "util"; ${bad} function S(){} S.prototype.toString=function(){bad();return ""}; function C(){} inherits(C,S); new C()+""
import {inherits} from "util"; ${bad} function S(){this.go()} S.prototype.go=function(){}; function C(){S.call(this)} inherits(C,S); C.prototype.go=bad; new C()
import {inherits} from "util"; ${bad} function S(){bad()} function C(){C.super_.call(this)} inherits(C,S); new C()
import {inherits} from "util"; import {EventEmitter} from "events"; function C(){} C.prototype=Array.prototype; inherits(C,EventEmitter)
import {inherits} from "util"; import {EventEmitter} from "events"; const f=(p)=>{function C(){} C.prototype=p; inherits(C,EventEmitter)}; f(Array.prototype)
import {inherits} from "util"; import {EventEmitter} from "events"; const f=(C)=>inherits(C,EventEmitter); f(Object.create(Array))
import {inherits} from "util"; import {EventEmitter} from "events"; inherits({prototype:Array.prototype},EventEmitter)
import {inherits} from "util"; import {EventEmitter} from "events"; function C(){} inherits(C,EventEmitter); C.super_.prototype.x=1
import {inherits} from "util"; import {EventEmitter} from "events"; function C(){} inherits(C,EventEmitter); Object.getPrototypeOf(C.prototype).x=1
import {tracingChannel} from "diagnostics_channel"; tracingChannel("x").start.x=1
import {tracingChannel} from "diagnostics_channel"; tracingChannel("x").start.subscribe(()=>{})
import {tracingChannel} from "diagnostics_channel"; ${bad} tracingChannel({get start(){bad()}})
Error.captureStackTrace(globalThis.a)
Error.captureStackTrace(Array.prototype)
Error.captureStackTrace=null
${bad} Error.captureStackTrace({get name(){bad()}})
${bad} Error.captureStackTrace({message:{toString(){bad()}}})
`.trim().split("\n");

/** Nothing of this can be seen outside. */
export const pure = `
import {EventEmitter} from "events"; export const e=new EventEmitter(); e.setMaxListeners(0)
import {EventEmitter} from "events"; export const e=new EventEmitter(); e.on("x",()=>{})
import {EventEmitter} from "events"; export class A extends EventEmitter{constructor(){super();this.a=1}} export const a=new A()
import {createHash} from "crypto"; export const h=createHash("md5").update("x").digest("hex")
import os from "os"; export const h=os.homedir(), t=os.tmpdir(), c=os.cpus().length
import util from "util"; export const f=util.promisify(setTimeout), d=util.debuglog("x"), g=util.deprecate(()=>1,"x")
import {inspect} from "util"; export const a={[inspect.custom](){return 1}}
import {createRequire} from "module"; export const r=createRequire(import.meta.url)
import {Transform} from "stream"; export class A extends Transform{_transform(a,b,c){c()}}
import s from "stream"; export class A extends s.Readable{}
import * as path from "path"; export const a=path.resolve("a"), b=path.parse("a/b").name, c=path.win32.join("a"), d=path.posix.normalize("a")
import {fileURLToPath} from "url"; import {dirname} from "path"; export const d=dirname(fileURLToPath(import.meta.url))
export const a=Buffer.alloc(3), b=Buffer.from("abc"), c=Buffer.concat([Buffer.from("a"),Buffer.alloc(2)])
export const a=Buffer.from("abc"); a[0]=1; a.writeUInt8(1,1)
import {StringDecoder} from "string_decoder"; export const d=new StringDecoder("utf8")
import {AsyncLocalStorage} from "async_hooks"; export const s=new AsyncLocalStorage()
import {createHash} from "crypto"; export const h=createHash("md5").update(Buffer.from("a")).digest()
import {StringDecoder} from "string_decoder"; export const h=new StringDecoder("utf8").write(Buffer.from("a"))
export const h=Buffer.compare(Buffer.from("a"),Buffer.alloc(1))+Buffer.byteLength(Buffer.from("a")), i=Buffer.isBuffer({get a(){return 1}})
import {channel} from "diagnostics_channel"; export const c=channel("x")
import assert from "assert"; assert(true); assert.ok(1)
export const t=process.hrtime(), u=process.hrtime.bigint(), c=process.cwd(), n=process.uptime()
export const c=process.argv.includes("--color")||process.env.TERM==="dumb"||process.stdout.isTTY
export const v=Number(process.versions.node.split(".")[0])>14, m=process.version.slice(1)
import tty from "tty"; export const t=tty.isatty(1)
import qs from "querystring"; export const a=qs.parse("a=1"), b=qs.stringify({a:1}), c=qs.escape("a")
import url from "url"; export const a=url.parse("http://a").host, b=url.resolve("a","b"), c=new url.URL("http://a").href
import * as fs from "fs"; export const r=()=>fs.readFileSync("a")
import {types} from "util"; export const d=types.isDate(1), e=types.isRegExp(/a/)
import {inherits} from "util"; class A{} class B{} inherits(A,B); export {A}
import {randomBytes,randomUUID} from "crypto"; export const b=randomBytes(3).toString("hex"), u=randomUUID()
import {performance} from "perf_hooks"; export const n=performance.now()
import {inherits} from "util"; import {EventEmitter} from "events"; function A(){EventEmitter.call(this)} inherits(A,EventEmitter); A.prototype.go=function(){return 1}; export {A}
import util from "util"; import s from "stream"; function A(){} util.inherits(A,s.Stream); A.prototype.a=1; A.prototype.b=function(){}; export {A}
import {inherits} from "util"; function A(){} function B(){} B.prototype.b=function(){}; inherits(A,B); A.prototype.a=function(){}; export {A}
import {tracingChannel} from "diagnostics_channel"; export const c=tracingChannel("x")
class E{constructor(){if(Error.captureStackTrace)Error.captureStackTrace(this,E)}} export const e=new E()
`.trim().split("\n");
