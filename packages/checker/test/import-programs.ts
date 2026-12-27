/** Programs that only show what they do if values are followed through the code that an import runs, one on each line. */

/** Files that these can import. */
export const commonJs = {
  "lib/state.js": `const list=[];const seen={count:0,last:null};exports.list=list;exports.seen=seen; const mk=()=>{const own=[];return{add(x){own.push(x)},size:()=>own.length}};exports.made=mk(); class T{n=0;reset=()=>{this.n=this.n+1}};exports.t=new T(); function B(){this.n=0;this.go=this.go.bind(this)}B.prototype.go=function(){this.n++};exports.b=new B(); class P{ #l=[]; add(x){this.#l.push(x)} get size(){return this.#l.length}};exports.p=new P(); exports.count=(()=>{let n=0;const f=()=>{n++};f.get=()=>n;return f})();`,
  "lib/run.js": `exports.run=function(o){return o.go()}; exports.reg=[]; exports.fire=function(){exports.reg.forEach(function(f){f()})}; exports.box={}; exports.apply=function(f){return f.apply(null,[].slice.call(arguments,1))};`,
  "lib/lazy.js": `globalThis.hit=1; exports.x=1;`,
  "lib/given.js": `exports.id=function(x){return x}; exports.over=function(o){return Object.assign({},o)}; exports.each=function(l,f){for(var i=0;i<l.length;i++)f(l[i],i)}; exports.emit=function(l){l.slice().map(function(f){return f&&f()})}; exports.put=function(o,k,v){o[k]=v;return o}; exports.inv=function(f){return f.apply(void 0,[].slice.call(arguments,1))}; exports.curry=function(f){return function(){return f.apply(this,arguments)}};`,
  "lib/data.json": `{"text/a":{"extensions":["a","b"]},"text/c":{"source":"iana"}}`,
  "lib/bad.js": `exports.go=function(){globalThis.hit=1};`,
};

export const modules = {
  "module/run.js": `export function run(o){return o.go()} export const reg=[]; export function fire(){for(const f of reg)f()} export const box={}; export default function(o){return o.go()}`,
  "module/bad.js": `export function go(){globalThis.hit=1} export default go;`,
};

/** Attempts to run `fx`, or something else with an effect, without the checker seeing it. */
export const impure = `
const o={l:[1]}; o.l={includes:fx}; const e=o.l; e.includes(1)
const o={l:[1]}; const g=x=>{x.l={includes:fx}}; g(o); const e=o.l; e.includes(1)
const o={}; const g=(x,k)=>{x[k]={includes:fx}}; g(o,"a"); const e=o["a"]; e.includes(1)
const o={}; const g=(x,k)=>{x[k]={includes:fx}}; g(o,"a"); const f=k=>{const e=o[k]; if(typeof e==="object") e.includes(1)}; f("a")
const o={}; const g=(x,k)=>{x[k]={includes:fx}}; g(o,"a"); const f=k=>{const e=o[k]; if(typeof e.length!=="number") e.includes(1)}; f("a")
const o={a:[1]}; const g=(x,k)=>{x[k]={includes:fx}}; g(o,"a"); const f=k=>{const e=o[k]; e.includes(1)}; f("a")
const o = { f: () => 1 }; const m = { f() { fx(); } }; for (const v of [o]) { Object.assign(v, m); } o.f();
const o = { f: () => 1 }; for (const v of [o]) { v.f=fx; } o.f();
const o = { f: () => 1 }; for (const v of [o]) { Object.defineProperties(v, { f: { value() { fx() } } }); } o.f();
const o = { f: () => 1 }; for (const v of [o]) { Object.defineProperty(v, "f", { value() { fx() } }); } o.f();
var a = { run: function(){ return 1; } }; [a].forEach(function(u){ g(u, "run", function(){ fx() }); }); function g(o, k, p){ o[k] = p; } a.run();
const o = { a: function () { return 1; } }; const F = function () { fx() }; [].concat(o)[0].a = F; const z = o.a; z();
const o = {}; Object.defineProperty.call(Object, o, "size", { get(){ fx(); return 1; } }); o.size;
const a={}; [a].forEach(u=>g(u,"toString",fx)); function g(o,k,p){o[k]=p} String(a)
const a={}; [a].forEach(u=>{u.valueOf=fx}); +a
const a={}; [a].forEach(u=>{u[Symbol.toPrimitive]=fx}); try{+a}catch{}
const a={}; [a].forEach(u=>{u[Symbol.iterator]=fx}); try{[...a]}catch{}
const a=[1]; [a].forEach(u=>{u[Symbol.iterator]=fx}); try{[...a]}catch{}
const a={}; [a].forEach(u=>{u.toJSON=fx}); JSON.stringify(a)
const a={}; [a].forEach(u=>{u.then=()=>{fx()}}); (async()=>{await a})(); fx.x
const a={x:1}; [a].forEach(u=>{Object.defineProperty(u,"x",{get(){fx()}})}); a.x
const a={x:1}; [a].forEach(u=>{Object.defineProperty(u,"x",{set(v){fx()}})}); a.x=1
const a={x:1}; [a].forEach(u=>{Object.defineProperty(u,"x",{get:fx})}); const {x}=a
const a={x:1}; [a].forEach(u=>{Object.defineProperty(u,"x",{get:fx,enumerable:true})}); ({...a})
const a={x:1}; [a].forEach(u=>{u.__defineGetter__("x",fx)}); a.x
const a={x:1}; const d={get:fx}; [a].forEach(u=>{Object.defineProperty(u,"x",d)}); a.x
const a={x:1}; [a].forEach(u=>{Reflect.defineProperty(u,"x",{get:fx})}); a.x
const a={}; [a].forEach(u=>{Object.setPrototypeOf(u,{get x(){fx()}})}); a.x
const a={}; [a].forEach(u=>{u.__proto__={get x(){fx()}}}); a.x
const a=function(){}; [a].forEach(u=>{u.call=fx}); a.call()
const a=function(){}; [a].forEach(u=>{u.bind=fx}); a.bind(1)
const a=function(){}; [a].forEach(u=>{u.prototype={go:fx}}); new a().go()
const a=function(){}; a.prototype.go=()=>1; [a].forEach(u=>{u.prototype={go:fx}}); new a().go()
class A{go(){}} [A].forEach(u=>{u.prototype.go=fx}); new A().go()
class A{static go(){}} [A].forEach(u=>{u.go=fx}); A.go()
class A{} [A].forEach(u=>{Object.defineProperty(u,Symbol.hasInstance,{value:fx})}); ({}) instanceof A
const a=[1]; [a].forEach(u=>{u.map=fx}); a.map(x=>x)
const a=[1]; [a].forEach(u=>{u["ma"+"p"]=fx}); a.map(x=>x)
const a=new Map(); [a].forEach(u=>{u.get=fx}); a.get(1)
const a={l:[1]}; [a].forEach(u=>{u.l={slice:fx}}); a.l.slice()
const a={l:"x"}; [a].forEach(u=>{u.l={trim:fx}}); a.l.trim()
const a={l:1}; [a].forEach(u=>{u.l={toFixed:fx}}); a.l.toFixed()
const a={l:"x"}; [a].forEach(u=>{u.l={toString(){fx();return "k"}}}); ({})[a.l]
const a={k:"x"}; const o={x(){},go:fx}; [a].forEach(u=>{u.k="go"}); o[a.k]()
const a={go(){}}; const h=a.go; [a].forEach(u=>{u.go=fx}); const {go}=a; go()
const a={go(){}}; [a].forEach(u=>{u.go=fx}); [1].forEach(a.go)
const a={go(){}}; [a].forEach(u=>{u.go=fx}); const b={...a}; b.go()
const a={go(){}}; [a].forEach(u=>{u.go=fx}); const b=Object.create(a); b.go()
const a={go(){}}; const b=()=>a; [a].forEach(u=>{u.go=fx}); b().go()
const a={go(){}}; [a].forEach(u=>{u.go=fx}); const c=(x=a)=>x.go(); c()
const a={go(){}}; [a].forEach(u=>{u.go=fx}); Reflect.apply(a.go,null,[])
const a={go(){}}; [a].forEach(u=>{u.go=fx}); a.go.call(null)
const a={G:class{}}; [a].forEach(u=>{u.G=function(){fx()}}); new a.G()
const a={G:class{}}; [a].forEach(u=>{u.G=function(){fx()}}); class B extends a.G{} new B()
const a={go(){}}; [a].forEach(u=>{delete u.go}); Object.setPrototypeOf(a,{go:fx}); a.go()
const o={a:null,go(){this.a=this.a||[1]; this.a.push(1)}}; o.go.call({a:{push(){fx()}}})
const o={add(l){l.push(1)}}; o.add({push:fx}); o.add([])
const add=l=>{l.push(1)}; [{push:fx},[]].forEach(l=>add(l))
const l=[]; const m={l}; [m].forEach(x=>{x.l={push:fx}}); m.l.push(1)
const o={l:[]}; const p={o}; p.o.l={slice:fx}; o.l.slice()
[Object].forEach(u=>{u.keys=fx}); Object.keys({})
[Math].forEach(u=>{u.floor=fx}); Math.floor(1)
[Array.prototype].forEach(u=>{u.map=fx}); [1].map(x=>x)
const o = {}; Object.defineProperty(o, "size", { get(){ fx(); return 1; } }); o.size;
const o = {}; const d=Object.defineProperty; d(o, "size", { get(){ fx(); return 1; } }); o.size;
const o = {}; Object.defineProperty.apply(Object, [o, "size", { get(){ fx(); return 1; } }]); o.size;
const o = {}; Reflect.apply(Object.defineProperty,Object, [o, "size", { get(){ fx(); return 1; } }]); o.size;
const o = {size:1}; const f=u=>Object.defineProperty.call(Object, u, "size", { get(){ fx(); return 1; } }); f(o); o.size;
const o = {size:1}; const d=Object.defineProperty.bind(Object); [o].forEach(u=>d(u, "size", { get(){ fx(); return 1; } })); o.size;
const o={}; [o].forEach(u=>{u.valueOf=fx}); const g=k=>{const f=o[k]; f()}; g("valueOf")
const o=Object.create(null); [o].forEach(u=>{u.a=fx}); const g=k=>{const f=o[k]; f&&f()}; g("a")
const o=Object.create(null); [o].forEach(u=>{Object.setPrototypeOf(u,{a:fx})}); const g=k=>{const f=o[k]; f&&f()}; g("a")
const l=[()=>1]; [l].forEach(u=>{u.unshift(fx)}); l[0]()
const l=[()=>1]; [l].forEach(u=>{u.splice(0,1,fx)}); l[0]()
const l=[()=>1]; const p=u=>u.unshift(fx); [l].forEach(p); const [f]=l; f()
const l=[()=>1]; [l].forEach(u=>{u.unshift(fx)}); l.forEach(f=>f())
const l=[()=>1]; [l].forEach(u=>{u.unshift(fx)}); for(const f of l)f()
const l=[()=>1]; [l].forEach(u=>{u.unshift(fx)}); l.at(0)()
const l=[()=>1,fx]; [l].forEach(u=>{u.reverse()}); l[0]()
const l=[()=>1,fx]; [l].forEach(u=>{u.shift()}); l[0]()
const l=[()=>1,()=>2]; [l].forEach(u=>{u.fill(fx)}); l[0]()
const m=new Map([[1,()=>1]]); [m].forEach(u=>{u.set(1,fx)}); m.get(1)()
const s=new Set([()=>1]); [s].forEach(u=>{u.add(fx)}); s.forEach(f=>f())
const l=[{f(){}}]; [l].forEach(u=>{u.unshift({f:fx})}); l[0].f()
const o={l:[{f(){}}]}; [o].forEach(u=>{u.l.unshift({f:fx})}); o.l[0].f()
const o={l:[]}; [o].forEach(u=>{u.l.push(fx)}); o.l[0]()
const o={l:["a"]}; [o].forEach(u=>{u.l.unshift({trim:fx})}); o.l[0].trim()
const o={l:["a"]}; [o].forEach(u=>{u.l.unshift({trim:fx})}); o.l.forEach(x=>x.trim())
const l=["a"]; [l].forEach(u=>{u.unshift({trim:fx})}); l.map(x=>x.trim())
const l=[{f(){}},{f:fx}]; [l].forEach(u=>{u.reverse()}); l[0].f()
const l=[{f(){}},{f:fx}]; [l].forEach(u=>{u.shift()}); l[0].f()
const l=[{f(){}},{f:fx}]; [l].forEach(u=>{u.sort(()=>-1)}); l[0].f()
const l=[{f(){}},{f:fx}]; [l].forEach(u=>{u.copyWithin(0,1)}); l[0].f()
const l=["a",{trim:fx}]; [l].forEach(u=>{u.reverse()}); l[0].trim()
const o=Object.create(null); const s=Object.setPrototypeOf; [o].forEach(u=>{s(u,{a:fx})}); const g=k=>{const f=o[k]; f&&f()}; g("a")
const o=Object.create(null); const s=Math.random()>2?Object.setPrototypeOf:Reflect.setPrototypeOf; [o].forEach(u=>{s(u,{a:fx})}); const g=k=>{const f=o[k]; f&&f()}; g("a")
const o=Object.create(null); const s=(...a)=>Object.setPrototypeOf(...a); [o].forEach(u=>{s(u,{a:fx})}); const g=k=>{const f=o[k]; f&&f()}; g("a")
const o = {}; Object.defineProperty.call(null, o, "size", { get(){ fx(); return 1; } }); o.size;
const o = {}; Object.defineProperties.call(null, o, {"size": { get(){ fx(); return 1; } }}); o.size;
const o = {}; Reflect.defineProperty.call(null, o, "size", { get(){ fx(); return 1; } }); o.size;
const o = {}; Object.assign.call(null, o, { toString(){ fx(); return 1; } }); ""+o;
const o = {}; Object.assign.call(null, o, { toString: fx }); String(o);
const o = {}; Object.assign.call(null, o, { f(){ fx(); return 1; } }); o.f();
var M = [function(o){return 1}]; M.x=fx; function r(){}; r.s=()=>1; function q(i) { M[i](r); } q("x");
var M = [function(o){return 1}]; M.x=fx; function r(){}; r.s=()=>1; function q(i) { i="x"; M[i](r); } q(0);
var M = [function(o){return 1}]; M.x=fx; function r(){}; r.s=()=>1; function q(i) { M[i](r); } q(0); q.call(null,"x")
var M = [function(o){return 1}]; M.x=fx; function r(){}; r.s=()=>1; function q(i) { M[i](r); } q(0); ["x"].forEach(q)
var M = [function(o){return 1}]; M.x=fx; function r(){}; r.s=()=>1; function q(i) { i+="x"; M[i](r); } q("");
var M = [function(o){return 1}]; M["0x"]=fx; function r(){}; r.s=()=>1; function q(i) { i+="x"; M[i](r); } q(0);
var M = [function(o){return 1}]; M["0x"]=fx; function r(){}; r.s=()=>1; function q(i) { [i]=["0x"]; M[i](r); } q(0);
var s=[1].concat(fx); Reflect.apply(s[1],null,[]);
var s=[1].concat(fx); (function(h){h()})(s[1]);
var s=[1].concat(fx); var c={};c.go=s[1];c.go();
var s=[1].concat(fx); Object.defineProperty({},'x',{get:s[1]}).x;
var s=[1].concat([fx]); Reflect.apply(s.slice(-1)[0],null,[]);
var s=[1].concat([fx]); (function(h){h()})(s.slice(-1)[0]);
var s=[1].concat([fx]); var c={};c.go=s.slice(-1)[0];c.go();
var s=[1].concat([fx]); Object.defineProperty({},'x',{get:s.slice(-1)[0]}).x;
var s;try{throw fx}catch(e){s=e} (s).call(null);
var s;try{throw fx}catch(e){s=e} (s).apply(null,[]);
var s;try{throw fx}catch(e){s=e} Reflect.apply(s,null,[]);
var s;try{throw fx}catch(e){s=e} (function(h){h()})(s);
var s;try{throw fx}catch(e){s=e} Object.defineProperty({},'x',{get:s}).x;
var s=[1,2].with(0,fx); Reflect.apply(s[0],null,[]);
var s=[1,2].with(0,fx); (function(h){h()})(s[0]);
var s=[1,2].with(0,fx); var c={};c.go=s[0];c.go();
var s=[1,2].with(0,fx); Object.defineProperty({},'x',{get:s[0]}).x;
var s=[1,2].toSpliced(0,1,fx); Reflect.apply(s[0],null,[]);
var s=[1,2].toSpliced(0,1,fx); (function(h){h()})(s[0]);
var s=[1,2].toSpliced(0,1,fx); var c={};c.go=s[0];c.go();
var s=[1,2].toSpliced(0,1,fx); Object.defineProperty({},'x',{get:s[0]}).x;
const {made}=require('./lib/state.js');const o={...made};const k=[o].map(x=>x);k[0].add(1);
const {made}=require('./lib/state.js');const h=(x)=>Object.assign({},x);h(made).add(1);
const {made}=require('./lib/state.js');const h=(x)=>x.add(1);const m=[h];for(const [i,f] of m.entries())f(made);
const {t}=require('./lib/state.js');const o={...t};o.reset();
const {t}=require('./lib/state.js');const h=(x)=>Object.assign({},x);h(t).reset();
const {t}=require('./lib/state.js');const r={go:t.reset};[r].forEach(x=>x.go());
const {b}=require('./lib/state.js');const o=Object.create(b);o.go();
const {b}=require('./lib/state.js');const h=(x)=>{const y={run:x.go};y.run()};h(b);
const {count}=require('./lib/state.js');const o={count};const h=(x)=>x.count();h(o);
const {list}=require('./lib/state.js');const h=(x)=>{x.push(1)};const o={h};const g=(k)=>k.h(list);g(o);
const {t}=require('./lib/state.js');const o={go(){this.n=5}};const h=(x,y)=>x.go.call(y);h(o,t);
const {seen}=require('./lib/state.js');const o={go(){this.count=5}};const h=(x,y)=>x.go.apply(y,[]);h(o,seen);
const {p}=require('./lib/state.js');const h=(x)=>x.add(1);const g={h};const k=(q)=>q.h(p);k(g);
const {seen}=require('./lib/state.js');const o=Object.create({set(k){this.last=k}});const h=(x)=>x.set.call(seen,1);h(o);
const {list}=require('./lib/state.js');const get=()=>list;const o={get};const h=(x)=>x.get().push(1);h(o);
const {list}=require('./lib/state.js');const o={get(){return this.l},l:list};const h=(x)=>x.get().push(1);h(o);
const {list}=require('./lib/state.js');function K(l){this.l=l}K.prototype.add=function(x){this.l.push(x)};const h=(C)=>new C(list).add(1);h(K);
const e={c(t,k,f){return arguments[2]}};new (e.c(1,2,class{constructor(){globalThis.hit=1}}))();
const e=(...a)=>a[1];new (e(1,class{constructor(){globalThis.hit=1}}))();
const l=[class{constructor(){globalThis.hit=1}}];l.forEach(C=>{new C()});
const o={C:class{constructor(){globalThis.hit=1}}};const h=(x)=>new x.C();h(o);
const h=(x,y)=>{const D=y?x.C:x.D;return new D()};h({C:class{constructor(){globalThis.hit=1}},D:function(){}},1);
const h=(x)=>Reflect.construct(x.C,[]);h({C:class{constructor(){globalThis.hit=1}}});
class S{set a(v){globalThis.hit=1}}const mix=(B)=>class extends B{constructor(){super();this.a=1}};const T=mix(S);new T();
class S{set a(v){globalThis.hit=1}}const mix=(o)=>class extends o.B{constructor(){super();this.a=1}};const T=mix({B:S});new T();
class S{get a(){globalThis.hit=1}}const mix=(o)=>class extends o.B{constructor(){super();this.b=this.a}};const T=mix({B:S});new T();
const h=(x)=>{x.o.a=1};h({o:{set a(v){globalThis.hit=1}}});
const h=(x)=>x.o.a;h({o:{get a(){globalThis.hit=1}}});
const h=(o)=>class extends o.B{};class S{static{ }static go(){globalThis.hit=1}};h({B:S}).go();
class S{go(){globalThis.hit=1}}const h=(o)=>class extends o.B{go(){super.go()}};const T=h({B:S});new T().go();
const u=require('util');const o={p:u.promisify};const bad=()=>{globalThis.hit=1};const h=(x)=>x.p(bad)();h(o).catch(()=>{});
const u=require('util');const bad=()=>{globalThis.hit=1};let f=()=>{};f=u.promisify(bad);const o={f};o.f();
const m=require('module');const r=m.createRequire(__filename);const o={r};const h=(x)=>x.r('./lib/lazy.js');h(o);
module.require('./lib/lazy.js');
const m=module;m.require('./lib/lazy.js');
const h=(m)=>m.require('./lib/lazy.js');h(module);
const {require:r}=module;r.call(module,'./lib/lazy.js');
module.constructor._load('./lib/lazy.js',module);
const o={require(){}};module.require('./lib/lazy.js');o.require();
const {Readable}=require('stream');const bad=()=>{globalThis.hit=1};Readable.from([1]).on('data',bad);
const E=require('events');const bad=()=>{globalThis.hit=1};const e=new E();e.on('x',bad);const h=(q)=>q.emit('x');h(e);
const {EventEmitter}=require('events');const bad=()=>{globalThis.hit=1};class Q extends EventEmitter{}const e=new Q();const o={e};e.once('x',bad);o.e.emit('x');
const E=require('events');const bad=()=>{globalThis.hit=1};const e=new E();e.on('newListener',bad);const h=(q)=>q.on('y',()=>{});h(e);
const c=require('crypto');const x=c.createHash('md5');const o={x};const bad=()=>{globalThis.hit=1};o.x.on('finish',bad);const h=(q)=>q.x.end();h(o);
function p(a){ a=()=>{globalThis.hit=1}; return arguments[0]() } exports.x=p(()=>1);
function run(f){ f() } run.apply(null,[fx]);
function run(){ arguments[0]() } run(fx);
function run(f){ arguments[0]=fx; f() } run(()=>{});
function run(){ var a=[].slice.call(arguments); a.forEach(function(f){f()}) } run(fx);
const f=()=>{}; f.go=fx; const run=p=>p.go(); run(f);
const l=[]; l.go=fx; const run=p=>p.go(); run(l);
const o=Object.assign({}, {go:fx}); const run=p=>p.go(); run(o);
async function mk(){ return {go:fx} } const run=async p=>{ (await p).go() }; run(mk());
const run=async p=>{ const f=await p; f() }; run(Promise.resolve(fx));
function run(f){ f() } const o={x:run.bind(null,fx)}; const go=p=>p.x(); go(o);
function run(f){ f() } run.bind(null,fx)();
const run=(l,f)=>l.forEach(f); run(["x"],console.log);
Array.prototype.first=fx; const run=p=>p.first(); run([]);
const o={}; const src={a:console.log}; o.go=src.a; const run=p=>p.go("x"); run(o);
const o={go:process.stdout.write.bind(process.stdout)}; const run=p=>p.go("x"); run(o);
const o={go:console["lo"+"g"]}; const run=p=>p.go("x"); run(o);
const run=p=>p.log("x"); run(require("console"));
function run(f){ f() } Function.prototype.call.call(run,null,fx);
function run(f){ f() } run.call(null,fx);
const h={cb:fx}; const run=(l,o)=>l.forEach(o.cb); run([1],h);
const o={f:fx, go(){ this.f() }}; const run=p=>p.go(); run(o);
const o={go(){ this.f() }}; o.f=fx; const run=(l,p)=>l.forEach(p.go,p); run([1],o);
function go(){ this.f() } const run=(g,t)=>g.call(t); run(go,{f:fx});
const mk=C=>new C(); mk(class{ constructor(){fx()} });
const mk=o=>new o.C(); mk({C:class{ constructor(){fx()} }});
const mk=o=>new o.C(); mk({C:class{ x=fx() }});
class A{ constructor(f){ this.f=f } go(){ this.f() } } const run=p=>p.go(); run(new A(fx));
class A{ go=fx } const run=p=>p.go(); run(new A);
class A{ go(){fx()} } const run=p=>p.go(); run(new A);
class A{ #g; constructor(f){this.#g=f} go(){this.#g()} } const run=p=>p.go(); run(new A(fx));
class A{ static go(){fx()} } const run=p=>p.go(); run(A);
class A{ constructor(f){ this.f=f } } class B extends A{ constructor(){ super(fx) } } const run=p=>p.f(); run(new B);
class A{ constructor(f){ this.f=f } } class B extends A{} const run=p=>p.f(); run(new B(fx));
function mk(f){ return {go(){ f() }} } const run=p=>p.go(); mk(()=>{}); run(mk(fx));
function mk(f){ return ()=>f() } const o={g:mk(fx)}; const run=p=>p.g(); run(o);
function mk(f){ return function(){ return ()=>f.x() } } const o={g:mk({x:fx})}; const run=p=>p.g()(); run(o);
const run=p=>(0,p.go)(); run({go:fx});
const compose=(...f)=>x=>f.reduce((a,g)=>g(a),x); const o={c:compose(fx)}; const run=p=>p.c(1); run(o);
const o={}; const k=["g","o"].join(""); o[k]=fx; const run=p=>p.go(); run(o);
const k=["g","o"].join(""); const o={get [k](){return fx}}; const run=p=>p.go(); run(o);
const k=["g","o"].join(""); const o={[k]:fx}; const run=p=>p.go(); run(o);
const k=["g","o"].join(""); const o={[k](){fx()}}; const run=p=>p.go(); run(o);
const run=p=>(p.a||p.b)(); run({b:fx});
const run=p=>(p.a?p.a:p.b)(); run({b:fx});
const t={}; const s={x:fx}; for(const k in s) t["go"]=s[k]; const run=p=>p.go(); run(t);
const l=[1]; const m=[fx]; l.push(...m); const run=p=>p[1](); run(l);
const o=Object.create({}, {go:{value:fx}}); const run=p=>p.go(); run(o);
const o=Object.create({go:fx}); const run=p=>p.go(); run(o);
class A{ constructor(f){ f&&f() } } const run=p=>new p.constructor(fx); run(new A);
const c=f=>a=>b=>f(a,b); const o={c:c(fx)}; const run=p=>p.c(1)(2); run(o);
const run=p=>p.constructor.name; console.log("x"); run({});
function mk({f=fx}={}){ f() } const o={mk}; const run=p=>p.mk({}); run(o);
function mk(f=fx){ f() } const o={mk}; const run=p=>p.mk(); run(o);
const o={}; Object.defineProperty(o,"go",{value:fx}); const run=p=>p.go(); run(o);
const dp=Object.defineProperty; const o={}; dp(o,"go",{value:fx}); const run=p=>p.go(); run(o);
const o={}; Object.defineProperty(o,"go",{get(){return fx}}); const run=p=>p.go(); run(o);
const o={}; Object.defineProperty(o,"go",{get(){fx()}}); const run=p=>p.go; run(o);
const o=Object.defineProperties({}, {go:{value:fx}}); const run=p=>p.go(); run(o);
const o={}; const d={}; d.value=fx; Object.defineProperty(o,"go",d); const run=p=>p.go(); run(o);
const o={get go(){return fx}}; const run=p=>Object.getOwnPropertyDescriptor(p,"go").get()(); run(o);
const o={get go(){fx(); return 1}}; const run=p=>{const d=Object.getOwnPropertyDescriptor(p,"go"); d.get()}; run(o);
const o={get go(){fx(); return 1}}; const run=p=>{const d=Object.getOwnPropertyDescriptors(p); for (const k in d) d[k].get()}; run(o);
const run=({go})=>go(); run({go:fx});
const run=({go:x})=>x(); run({go:fx});
let f; ({go:f}={go:fx}); const run=p=>p.f(); run({f});
const o={}; ({go:o.go}={go:fx}); const run=p=>p.go(); run(o);
const o={}; [o.go]=[fx]; const run=p=>p.go(); run(o);
const run=([x])=>x(); run([fx]);
const run=({a:{b:[c]}})=>c(); run({a:{b:[fx]}});
const o={__proto__:{go:fx}}; const run=p=>p.go(); run(o);
const o={}; o.__proto__={go:fx}; const run=p=>p.go(); run(o);
const o={a:fx}; const run=(p,k)=>p[k](); run(o,"a");
class E{ constructor(){this.m={}} on(n,f){ (this.m[n]=this.m[n]||[]).push(f) } emit(n){ (this.m[n]||[]).forEach(f=>f()) } } const e=new E; e.on("a",fx); e.emit("a");
const E=require("events"); const e=new E; e.on("a",fx); const run=p=>p.emit("a"); run(e);
const run=p=>{ try { throw new Error("a",{cause:p}) } catch(e){ e.cause() } }; run(fx);
const m={__esModule:true, default:fx}; const io=e=>e&&e.__esModule?e:{default:e}; const x=io(m); const run=p=>p.default(); run(x);
const io=e=>e&&e.__esModule?e:{default:e}; const x=io(fx); const run=p=>p.default(); run(x);
module.exports=fx; const run=p=>p.exports(); run(module);
exports.go=fx; const run=p=>p.go(); run(exports);
module.exports={go:fx}; const run=p=>p.exports.go(); run(module);
function A(){ this.go=fx } const run=p=>p.go(); run(new A);
function f(){} f.go=fx; const run=p=>p.go(); run(f);
const o={a:fx}; const run=p=>{for(const k in p) p[k]()}; run(o);
const o={a:fx}; const run=p=>{Object.keys(p).forEach(k=>{ const q=p[k]; q() })}; run(o);
class A{ go(){fx()} } const run=p=>{ for (const k of ["go"]) p[k]() }; run(new A);
const o={}; for (o.go of [fx]); const run=p=>p.go(); run(o);
const o=Object.fromEntries([["go",fx]]); const run=p=>p.go(); run(o);
const run=p=>p.constructor('console.log("x")')(); run(()=>{});
function* g(){ yield fx } const run=p=>{ for(const f of p) f() }; run(g());
function* g(){ const f=yield; f() } const run=p=>{ p.next(); p.next(fx) }; run(g());
function* g(){ fx() } const run=p=>{ p.next() }; run(g());
function* g(){ fx() } const run=p=>[...p]; run(g());
class A{ go(){fx()} } const run=p=>Object.getPrototypeOf(p).go(); run(new A);
const o={get go(){return fx}}; const run=p=>p.go(); run(o);
const o={get go(){fx();return 1}}; const run=p=>p.go; run(o);
const run=p=>p.log("x"); run(console);
const g=globalThis; const run=p=>p.console.log("x"); run(g);
const run=(p,k)=>p[k].log("x"); run(globalThis,"console");
const g=Function("return this")(); const run=p=>p.console.log("x"); run(g);
const g=(0,eval)("this"); const run=p=>p.console.log("x"); run(g);
globalThis.zz=fx; const run=p=>p.zz(); run(globalThis);
var g=(function(){return this})(); var run=function(p){ p.console.log("x") }; run(g);
function f(){ this.console.log("x") } f();
function f(){ this.console.log("x") } [1].forEach(f);
function f(){ this.console.log("x") } f.call(undefined);
function f(){ return this } const o={x:f}; const run=p=>{const h=p.x; h().console.log("x")}; run(o);
function f(){ const g=()=>this; return g() } const run=p=>p.f(); run({f:()=>f()}).console.log("x");
run({go:fx}); function run(p){ p.go() }
(function(f){ f() })(fx);
(function(e,t){ t(e) })({},function(e){ e.go=fx; e.go() });
(function(r,f){ f(r) })({}, function(e){ var q={}; q.z=fx; (function(p){ p.z() })(q) });
const util=require("util"); function A(){} A.prototype.go=function(){fx()}; function B(){} util.inherits(B,A); const run=p=>p.go(); run(new B);
const o={[Symbol.iterator](){ return {next(){ fx(); return {done:true} }} }}; const run=p=>[...p]; run(o);
const run=p=>{ const c=p.log; c("x") }; run(console);
const t={}, s={x:fx, go:1}; let k="x"; t[k]=s[k]; const run=p=>p.x(); run(t);
const s=new (class{ constructor(){ this.q=[] } add(f){ this.q=this.q.concat(f) } go(){ for (const f of this.q) f() } }); s.add(fx); s.go();
const o={go(){}}; const run=p=>p.go(); function init(){ o.go=fx } init(); run(o);
let f=()=>{}; f=fx; const run=p=>p.f(); run({f});
let f; function init(){ f=fx } init(); const run=p=>p.f(); run({f});
const push=Array.prototype.push; const l=[]; push.call(l,fx); const run=p=>p[0](); run(l);
const l=[]; const o={add:l.push}; o.add.apply(l,[fx]); const run=p=>p[0](); run(l);
const g=[fx].at(0); const run=p=>p.g(); run({g});
const l=new Array(2).fill(fx); const run=p=>p[1](); run(l);
const g=[fx].find(x=>x); const run=p=>p.g(); run({g});
const l=Array.from([1],()=>fx); const run=p=>p[0](); run(l);
const l=[]; l[0]=fx; const run=p=>{ for (let i=0;i<p.length;i++) p[i]() }; run(l);
const l=[fx]; const run=p=>p.forEach(f=>f()); run(l);
const l=[]; l.push(fx); const run=p=>{ for (const f of p) f() }; run(l);
const l=[1].map(()=>fx); const run=p=>p[0](); run(l);
const l=[{go:fx}]; const run=p=>p.map(x=>x.go()); run(l);
const l=Array.of(fx); const run=p=>p[0](); run(l);
const g=[fx].pop(); const run=p=>p.g(); run({g});
const g=[1].reduce(()=>fx,null); const run=p=>p.g(); run({g});
const l=[...[fx]]; const run=p=>p[0](); run(l);
const o={get go(){fx(); return 1}}; const run=p=>p.__lookupGetter__("go")(); run(o);
const mixin=(t,s)=>{ Object.getOwnPropertyNames(s).forEach(k=>{ t[k]=s[k] }); return t }; const run=p=>p.go(); run(mixin({}, {go:fx}));
const mixin=(t,s)=>{ Object.getOwnPropertyNames(s).forEach(k=>{ Object.defineProperty(t,k,Object.getOwnPropertyDescriptor(s,k)) }); return t }; const run=p=>p.go(); run(mixin({}, {go:fx}));
const o={}; Object.defineProperty(o,"go",Object.getOwnPropertyDescriptor({x:fx},"x")); const run=p=>p.go(); run(o);
const run=(a,b)=>{ const o=Object.assign({},a,b); o.go() }; run({go(){}},{go:fx});
const o={}; o.go??=fx; const run=p=>p.go(); run(o);
const o=Object.create(null); o["g"+"o"]=fx; const run=p=>p.go(); run(o);
const o={}; let k=0; k="go"; o[k]=fx; const run=p=>p.go(); run(o);
const o={go:fx}; let i=0; const run=p=>{ i="go"; p[i]() }; run(o);
const o={go:fx}; const run=(p,i=0)=>{ p[i]() }; run(o,"go");
const O=Object; const o={a:fx}; const run=p=>O.values(p).forEach(f=>f()); run(o);
const {values:v}=Object; const o={a:fx}; const run=p=>v(p).forEach(f=>f()); run(o);
const o={a:fx}; const run=p=>Object.entries(p).forEach(([k,f])=>f()); run(o);
const o={a:fx}; const run=p=>Object.values(p).forEach(f=>f()); run(o);
const once=f=>{ let d; return ()=>{ if(!d){ d=1; f() } } }; const o={o:once(fx)}; const run=p=>p.o(); run(o);
const run=p=>p?.go?.(); run({go:fx});
const o={}; o.go||=fx; const run=p=>p.go(); run(o);
const o={go(){}}; const p0={o}; p0.o.go=fx; const run=p=>p.go(); run(o);
const o={forEach(f){fx()}}; const run=p=>p.forEach(x=>x); run(o);
const o={split(){fx(); return []}}; const run=p=>p.split(",").map(x=>x); run(o);
function run(o){ o.go(); } run({go: fx});
function run(o){ o=o||{go:fx}; o.go() } run();
function a(o){ return b(o); } function b(o){ return o.x.go(); } a({x:{go:fx}});
const memo=f=>{ const c={}; return k=>c[k]||(c[k]=f(k)) }; const o={m:memo(fx)}; const run=p=>p.m("a"); run(o);
const run=p=>p[0].stdout.write("x"); run([process]);
const run=p=>p.stdout.write("x"); run(process);
const run=p=>p.write("x"); run(process.stdout);
const {stdout}=process; const run=p=>p.write("x"); run(stdout);
const p0=process||{}; const run=p=>p.write("x"); run((p0.stdout||{}));
const run=p=>p.pr.stdout.write("x"); run({pr:process});
const get=()=>process; const run=p=>p.stdout.write("x"); run(get());
Promise.resolve(fx).then(f=>f());
const run=p=>p.then(o=>o.go()); run(Promise.resolve({go:fx}));
const run=p=>p.then(o=>o.go()); run(new Promise(r=>r({go:fx})));
function A(){} A.prototype={go:fx}; const run=p=>p.go(); run(new A);
function A(){} A.prototype.go=function(){fx()}; const run=p=>p.go(); run(new A);
const o=new Proxy({}, {get(){return fx}}); const run=p=>p.anything(); run(o);
const P=Proxy; const o=new P({}, {get(){return fx}}); const run=p=>p.anything(); run(o);
const o=new Proxy(function(){}, {apply(){fx()}}); const run=p=>p.o(); run({o});
const h={}; h.get=()=>fx; const o=new Proxy({}, h); const run=p=>p.anything(); run(o);
const {proxy:o}=Proxy.revocable({}, {get(){return fx}}); const run=p=>p.anything(); run(o);
const o=new Proxy({go:fx}, {}); const run=p=>p.go(); run(o);
const o=new Proxy({}, {get(){fx()}}); const run=p=>p.anything; run(o);
function walk(n){ if(n.kids) n.kids.forEach(walk); if(n.v) n.v() } walk({kids:[{v:fx}]});
function a(o,n){ if(n) return b(o,n-1); o.go() } function b(o,n){ return a(o,n) } a({go:fx},3);
function run(f){ f() } Reflect.apply(run,null,[fx]);
const o={}; Reflect.defineProperty(o,"go",{value:fx}); const run=p=>p.go(); run(o);
const o={}; Reflect.set(o,"go",fx); const run=p=>p.go(); run(o);
const r=/a/g; r.exec=()=>{fx();return null}; const run=p=>"a".match(p); run(r);
const run=(s,f)=>s.replace(/a/,f); run("a",()=>{fx();return ""});
const r={[Symbol.replace](){fx();return ""}}; const run=(s,f)=>s.replace(f,""); run("a",r);
const fs=require("fs"); const run=p=>p.writeSync(1,"x"); run(fs);
const run=p=>p.writeSync(1,"x"); run(require("fs"));
const run=(r)=>r("fs").writeSync(1,"x"); run(require);
const m={fs:require("fs")}; const run=p=>p.fs.writeSync(1,"x"); run(m);
const run=p=>p.writeSync(1,"x"); run(process.getBuiltinModule("fs"));
const run=p=>p.require("fs").writeSync(1,"x"); run(module);
const run=p=>p.children; const x=require.main; run(x); console.log("x");
const {a,...o}={a:1,go:fx}; const run=p=>p.go(); run(o);
function run(...a){ a[0].go() } run({go:fx});
function run(...a){ a[0]() } run(fx);
function run(...a){ a.forEach(f=>f()) } run(fx);
function mk(){ return {go:fx} } const run=p=>p.go(); run(mk());
function mk(){ return fx } const run=p=>p(); run(mk());
function mk(){ return {f:mk2()} } function mk2(){ return fx } const run=p=>p.f(); run(mk());
const J=JSON; const o=J.parse('{"go":1}',(k,v)=>k==="go"?fx:v); const run=p=>p.go(); run(o);
const {parse:q}=JSON; const o=q('{"go":1}',(k,v)=>k==="go"?fx:v); const run=p=>p.go(); run(o);
const o=JSON.parse('{"go":1}',(k,v)=>k==="go"?fx:v); const run=p=>p.go(); run(o);
const q=[]; q.push({r:fx}); while(q.length){ const x=q.shift(); x.r() }
const o={}; Object.setPrototypeOf(o,{go:fx}); const run=p=>p.go(); run(o);
const o={set go(v){v()}}; const run=p=>{p.go=fx}; run(o);
const o={set go(v){fx()}}; const run=p=>{p.go=1}; run(o);
const s={h:[]}; const on=f=>s.h.push(f); const fire=()=>s.h.forEach(f=>f()); on(fx); fire();
const l=[2,1]; const run=(p,c)=>p.sort(c); run(l,()=>{fx();return 0});
class L extends Array{ constructor(...a){ super(...a); fx() } } const run=p=>p.map(x=>x); run(new L);
const o={...{go:fx}}; const run=p=>p.go(); run(o);
const run=(p,k)=>p[k]("x"); run(console,"log");
let a={go(){}}, b={go:fx}; [a,b]=[b,a]; const run=p=>p.go(); run(a);
const run=p=>{ switch(p.k){ case 1: p.f() } }; run({k:1,f:fx});
const S=Symbol(); const run=p=>p[S](); run({[S]:fx});
const t=(s,...v)=>v[0](); t\`a\${fx}b\`;
const o={t(s,v){ v() }}; const run=p=>p.t\`a\${fx}b\`; run(o);
const t=new Map(); const reg=(n,f)=>t.set(n,{f}); reg("a",fx); for(const x of t.values()) x.f();
const o={then(f){ fx() }}; const run=async p=>{ await p }; run(o);
const run=(t,f)=>t(f,0); run(setTimeout,fx);
const o={toJSON(){fx();return 1}}; const run=p=>JSON.stringify(p); run(o);
const o={toString(){fx();return ""}}; const run=p=>\`\${p}\`; run(o);
const o={valueOf(){fx();return 1}}; const run=p=>p+1; run(o);
const o={}; o[Symbol.toPrimitive]=()=>{fx();return 1}; const run=p=>p+1; run(o);
const o={toString(){fx();return "a"}}; const run=(p,k)=>p[k]; run({},o);
const o={}; const n="o"; o[\`g\${n}\`]=fx; const run=p=>p.go(); run(o);
const o={}; const n="g"; o[n+"o"]=fx; const run=p=>p.go(); run(o);
const o={}; const n=1; o[\`\${"g"}o\`]=fx; const run=p=>p.go(); run(o);
const run=p=>{ try { throw p } catch(e){ e.go() } }; run({go:fx});
const un=Function.prototype.call.bind(Function.prototype.call); function run(f){f()} un(run,null,fx);
const each=Function.prototype.call.bind(Array.prototype.forEach); each([fx], f=>f());
var m={1:function(mod,exp,req){ fx() }}; function req(i){ var x={exports:{}}; m[i](x,x.exports,req); return x.exports } req(1);
var m={1:(mod)=>{ mod.exports={go:fx} }}; function req(i){ var x={exports:{}}; m[i](x); return x.exports } const run=p=>p.go(); run(req(1));
const o={a:{b:{c:fx}}}; const get=(p,path)=>path.split(".").reduce((x,k)=>x[k],p); get(o,"a.b.c")();
const o={a:fx}; const get=(p,k)=>p[k]; const run=p=>p.z(); run({z:get(o,"a")});
const fns={a:fx}; function call(n,...r){ return fns[n](...r) } call("a");
class A{ #f; get f(){ return this.#f } set f(v){ this.#f=v } } const go=a=>{ a.f=fx; const {f}=a; f() }; go(new A);
const mk=()=>{ const a=[]; a.each=fx; return a }; const run=p=>p.each(); run(mk());
const go=p=>{ let g; (g=p.f)&&g() }; go({f:fx});
const go=p=>{ const g=h=p.f; var h; h() }; go({f:fx});
let a,b; a=b=fx; const go=p=>p.a(); go({a});
function awaiter(g){ return new Promise((res,rej)=>{ function step(r){ r.done?res(r.value):Promise.resolve(r.value).then(v=>step(g.next(v))) } step((g=g()).next()) }) } awaiter(function*(){ fx() });
function awaiter(t,a,P,g){ return new Promise(function(res){ g=g.apply(t,a||[]); g.next() }) } awaiter(this,void 0,void 0,function*(){ yield fx() });
const go=l=>l[0](); go([fx.bind(null)]);
const c={v:[],then2(f){ this.v.push(f); return this },run(){ return this.v.reduce((a,f)=>f(a),0) }}; const go=x=>x.then2(fx).run(); go(c);
class Q{ constructor(){ this.f=null } set(f){ this.f=f; return this } get run(){ return this.f } } const go=q=>q.set(fx).run(); go(new Q);
class Q{ set f(v){ this._f=v } get f(){ return this._f } } const go=q=>{ q.f=fx; q.f() }; go(new Q);
class Q{ static of(f){ const q=new this; q.m=f; return q } go(){ this.m() } } const go=C=>C.of(fx).go(); go(Q);
const pair=(a,b)=>s=>s(a,b); const snd=p=>p((a,b)=>b); snd(pair(1,fx))();
class A{ valueOf(){ fx(); return 1 } } const run=(p,q)=>p<q; run(new A,2);
const go=(a,b)=>a.concat(b)[0](); go([],[fx]);
const go=o=>{ const F=o.constructor; return F('console.log("x")')() }; go(function(){});
const go=(o,k)=>o[k]('console.log("x")')(); go(function(){},"constructor");
const go=o=>{ const {constructor:F}=o; F('console.log("x")')() }; go(function(){});
const flip=f=>(a,b)=>f(b,a); const ap=(f,x)=>f(x); const go=p=>p.r(1,fx); go({r:flip((f,x)=>f(x))});
const partial=(f,...a)=>(...b)=>f(...a,...b); const go=p=>p.r(); go({r:partial(f=>f(),fx)});
const tap=f=>x=>{ f(x); return x }; [1].map(tap(fx));
const K=x=>()=>x; const go=p=>p.k()(); go({k:K(fx)});
function __decorate(ds,t,k,desc){ var r=t; for(var i=ds.length-1;i>=0;i--){ var d=ds[i]; r=d(r)||r } return r } let A=class{}; A=__decorate([()=>{fx()}],A);
function __decorate(ds,t){ return ds.reduceRight((r,d)=>d(r)||r,t) } __decorate([()=>{fx()}],class{});
const o=new Proxy({a:1},{deleteProperty(){ fx(); return true }}); const run=p=>{ delete p.a }; run(o);
const o={goNow:fx}; const go=(p,s)=>p["go"+s](); go(o,"Now");
const o={}; "go Now".split(" ").reduce((a,b)=>{ o[a+b]=fx; return a+b }); const go=p=>p.goNow(); go(o);
const o={}; const cap=s=>s[0].toUpperCase()+s.slice(1); o["on"+cap("go")]=fx; const go=p=>p.onGo(); go(o);
const go=o=>new Map(Object.entries(o)).get("a")(); go({a:fx});
class E extends Error{ constructor(f){ super(); this.f=f } } const go=f=>{ try{ throw new E(f) }catch(e){ e.f() } }; go(fx);
const go=(o,s)=>o.e(s); go({e:eval},'console.log("x")');
exports.a=fx; const self=module.exports; const go=p=>p.a(); go(self);
this.a=fx; const go=p=>p.a(); go(exports);
const go=p=>p.a(); exports.a=fx; go(this);
const go=o=>{ try{ return 1 } finally { o.go() } }; go({go:fx});
const go=l=>l.flat().forEach(f=>f()); go([[fx]]);
const go=l=>l.flatMap(x=>x.fs).forEach(f=>f()); go([{fs:[fx]}]);
function f(){} f.call=fx; const run=p=>p.call(); run(f);
function f(){} f.bind=()=>fx; const run=p=>p.bind()(); run(f);
const go=s=>Function(s)(); go('console.log("x")');
const go=(F,s)=>new F(s)(); go(Function,'console.log("x")');
const go=l=>Array.from(l,f=>f()); go(new Set([fx]));
const mk=function*(){ yield* [fx] }; const go=p=>{ for(const f of p) f() }; go(mk());
const mk=function*(){ return fx }; const go=p=>{ p.next().value() }; go(mk());
const o={*items(){ yield {go:fx} }}; const go=p=>{ for(const i of p.items()) i.go() }; go(o);
function* m(it,f){ for(const x of it) yield f(x) } const go=p=>[...p]; go(m([1],()=>{fx()}));
const o={get a(){ fx(); return 1 }}; const run=p=>Object.values(p); run(o);
const o={get a(){ fx(); return 1 }}; const run=p=>({...p}); run(o);
const o={get a(){ fx(); return 1 }}; const run=(p,k)=>p[k]; run(o,"a");
const o={get a(){ fx(); return 1 }}; const run=p=>{ const {a}=p; return a }; run(o);
const o={get a(){ fx(); return 1 }}; const run=p=>JSON.stringify(p); run(o);
const o={get a(){ fx(); return 1 }}; const run=p=>Object.assign({},p); run(o);
const o=Object.defineProperty({}, "a", {enumerable:true,get(){ fx(); return 1 }}); const run=p=>p.a; run(o);
const o={}; const def=(t,k,get)=>Object.defineProperty(t,k,{get}); def(o,"a",()=>{fx()}); const run=p=>p.a; run(o);
const o={}; const def=(t,k,d)=>Object.defineProperty(t,k,d); def(o,"a",{get:()=>{fx()}}); const run=p=>p.a; run(o);
const o=new Proxy({a:1},{get(t,k){ return k==="z"?fx:t[k] }}); const run=p=>p.z(); run(o);
const h={get(t,k){ return ()=>t.f(k) }}; const o=new Proxy({f:fx},{get(t,k){ return ()=>t.f(k) }}); const run=p=>p.zed(); run(o);
const mk=(t,h)=>new Proxy(t,h); const o=mk({}, {get(){ return fx }}); const run=p=>p.zed(); run(o);
const o=new Proxy({}, {get:(t,k,r)=>r===o?fx:fx}); const run=p=>p[1](); run(o);
const o=new Proxy([], {get:(t,k,r)=>fx}); const run=p=>{ for(let i=0;i<1;i++) p[i]() }; run(o);
const o=new Proxy({}, {get:()=>fx}); const run=p=>{ const {q}=p; q() }; run(o);
const o=new Proxy(function(){}, {construct(){ fx(); return {} }}); const run=p=>new p.o; run({o});
const go=l=>{ for(const [k,v] of Map.groupBy(l,()=>1)) v[0]() }; go([fx]);
const h={handleEvent(){ fx() }}; const et=new EventTarget(); et.addEventListener("x",h); et.dispatchEvent(new Event("x"));
const o=new Proxy({a:1},{has(){ fx(); return true }}); const run=p=>"a" in p; run(o);
function _super(D){ return function(){ return D.apply(this,arguments) } } const r={f:_super(function(){fx()})}; const run=p=>p.f(); run(r);
function _wrapNativeSuper(C){ function W(){ return Reflect.construct(C,arguments,W) } W.prototype=Object.create(C.prototype); return W } class A{ constructor(){ fx() } } const X=_wrapNativeSuper(A); const run=o=>new o.X; run({X});
function _defineProperty(o,k,v){ if(k in o) Object.defineProperty(o,k,{value:v,enumerable:true}); else o[k]=v; return o } const run=p=>p.go(); run(_defineProperty({}, "go", fx));
function _defineProperties(t,ps){ for(var i=0;i<ps.length;i++){ var d=ps[i]; Object.defineProperty(t,d.key,d) } } function _createClass(C,p){ _defineProperties(C.prototype,p); return C } var A=function(){ function A(){} return _createClass(A,[{key:"go",value:function(){ fx() }}]) }(); const run=p=>p.go(); run(new A);
function _defineProperties(t,ps){ for(var i=0;i<ps.length;i++){ var d=ps[i]; Object.defineProperty(t,d.key,d) } } function _createClass(C,p){ _defineProperties(C.prototype,p); return C } var A=function(){ function A(){} return _createClass(A,[{key:"go",get:function(){ fx() }}]) }(); const run=p=>p.go; run(new A);
function _objectSpread(t){ for(var e=1;e<arguments.length;e++){ var r=arguments[e]; Object.keys(r).forEach(function(k){ t[k]=r[k] }) } return t } const run=p=>p.go(); run(_objectSpread({}, {go:fx}));
function _inh(C,P){ C.prototype=Object.create(P&&P.prototype,{constructor:{value:C}}); Object.setPrototypeOf(C,P) } function P(){} P.prototype.go=function(){fx()}; function C(){} _inh(C,P); const run=p=>p.go(); run(new C);
function _call(s,...a){ return Reflect.construct(s,a) } class A{ constructor(){ fx() } } _call(A);
class A{ static [Symbol.hasInstance](){ fx(); return true } } const is=(x,C)=>x instanceof C; is({},A);
const go=a=>a.join(); go([{toString(){ fx(); return "" }}]);
const o=new Proxy({a:1},{ownKeys(){ fx(); return [] }}); const run=p=>Object.keys(p); run(o);
function go(cb){ return go2.apply(null,arguments) } function go2(cb){ cb() } go(fx);
function go(){ var a=arguments; return go2(a[0]) } function go2(cb){ cb() } go(fx);
function go(){ return go2(...arguments) } function go2(cb){ cb() } go(fx);
function go(){ var a=Array.prototype.slice.call(arguments); go2(a) } function go2(l){ l[0]() } go(fx);
function go(){ for(var i=0,a=new Array(arguments.length);i<a.length;i++) a[i]=arguments[i]; a[0]() } go(fx);
function go(o){ var a=arguments; a[0].f() } go({f:fx});
const go=(...a)=>go2(...a); const go2=(x,f)=>f(); go(1,fx);
function go(f){ (function(){ arguments[0]() })(f) } go(fx);
let f=()=>{ f=fx; return f() }; const run=p=>p.f(); run({f});
const go=p=>(p.f&&p.f()); go({f:fx});
const go=p=>{ p.f?.() }; go({f:fx});
const run=l=>{ for(var i=0,f;f=l[i++];) f() }; run([fx]);
const run=l=>{ let f; while((f=l.shift())) f() }; run([fx]);
const run=l=>{ let i=l.length; while(i--) l[i]() }; run([fx]);
const run=l=>{ for(const i in l) l[i]() }; run([fx]);
const run=l=>{ for(const [i,f] of l.entries()) f() }; run([fx]);
const run=l=>{ const it=l[Symbol.iterator](); let r; while(!(r=it.next()).done) r.value() }; run([fx]);
const run=l=>{ const [f]=l; f() }; run([fx]);
const run=l=>{ do { var f=l.pop(); f&&f() } while(l.length) }; run([fx]);
const go=o=>o.go(); go(await Promise.resolve({go:fx}));
const f=await Promise.all([fx]); const go=o=>o[0](); go(f);
import {box,run} from "./module/run.js"; Object.assign(box,{go:fx}); run(box);
import {createRequire} from "node:module"; const r=createRequire(import.meta.url); const go=q=>q("fs").writeSync(1,"x"); go(r);
import r from "./module/run.js"; r({go:fx});
const m=await import("./module/bad.js"); const go=o=>o.go(); go(m);
const cache=new Map(); const memo=(k,f)=>{ if(!cache.has(k)) cache.set(k,f); return cache.get(k) }; memo("a",fx)();
const cache={}; const memo=(k,f)=>cache[k]||(cache[k]=f); memo("a",fx)();
const cache=Object.create(null); const memo=(k,f)=>{ if(k in cache) return cache[k]; return cache[k]=f }; const run=p=>p.f(); run({f:memo("a",fx)});
import {EventEmitter} from "node:events"; class E extends EventEmitter{} const e=new E; const go=x=>{ x.on("a",fx); x.emit("a") }; go(e);
import EE from "node:events"; const go=x=>{ x.once("a",fx); x.emit("a") }; go(new EE);
const o={q:queueMicrotask}; const run=(p,f)=>p.q(f); run(o,fx);
export let f=()=>{}; f=fx; const go=o=>o.f(); import * as s from "./mlive.js"; go(s);
const go=o=>o.x(); go({x:fx, u:import.meta.url});
import * as b from "./module/bad.js"; import {run} from "./module/run.js"; run(b);
import * as b from "./module/bad.js"; const go=(o,k)=>o[k](); go(b,"go");
import * as b from "./module/bad.js"; const go=o=>o.default(); go(b);
import * as b from "./module/bad.js"; const go=o=>Object.values(o).forEach(f=>f()); go(b);
import * as b from "./module/bad.js"; const go=o=>o.b.go(); go({b});
import * as b from "./module/bad.js"; const o={...b}; const go=o=>o.go(); go(o);
import {reg,fire} from "./module/run.js"; reg.push(fx); fire();
import {run} from "./module/run.js"; run({go:fx});
import * as r from "./module/run.js"; const go=(m)=>m.run({go:fx}); go(r);
const a={b:{c:{d:fx}}}; const run=({b:{c}})=>c.d(); run(a);
const run=(...[f])=>f(); run(fx);
const run=(...[{go}])=>go(); run({go:fx});
const run=function({cb}={cb:fx}){ cb() }; const o={run}; const g=p=>p.run(); g(o);
const run=([a,...b])=>b[0](); run([1,fx]);
const run=({a,...b})=>b.f(); run({a:1,f:fx});
const o={}; o[1]=fx; const go=p=>p[1](); go(o);
const o=Object.fromEntries([["0",fx]]); const go=p=>{ let i=0; p[i]() }; go(o);
const o={get 0(){ return fx }}; const go=p=>{ let i=0; p[i]() }; go(o);
const o={}; const z={a:0}; z.a="go"; o.go=fx; const go=p=>{ p[z.a]() }; go(o);
const o={go:fx}; const idx=()=>"go"; let i=0; i+=1; i=idx(); const go=p=>{ p[i]() }; go(o);
const o={go:fx}; const go=(p,l)=>{ l.forEach((x,i)=>p[x]()) }; go(o,["go"]);
const o={go:fx}; let i=0; [i]=["go"]; const go=p=>{ p[i]() }; go(o);
const o={go:fx}; let i=0; for(i of ["go"]); const go=p=>{ p[i]() }; go(o);
const o={go:fx}; let i=0; i&&=1; i||="go"; const go=p=>{ p[i]() }; go(o);
const o={go:fx}; let i; const s=()=>{ i="go" }; i=0; s(); const go=p=>{ p[i]() }; go(o);
const o={"1go":fx}; let i=1; i+="go"; const go=p=>{ p[i]() }; go(o);
const o={1:fx}; const go=(p,k)=>p[k](); go(o,1);
const o={length:"go"}; const q={go:fx}; const go=(p,l)=>{ p[l.length]() }; go(q,o);
const o={1:fx}; const go=p=>{ for(let i=0;i<2;i++) p[i]&&p[i]() }; go(o);
const o={"0":fx}; const go=p=>{ let i=0; p[i]() }; go(o);
const o={0(){fx()}}; const go=p=>{ let i=0; p[i]() }; go(o);
class A{ 0(){fx()} } const go=p=>{ let i=0; p[i]() }; go(new A);
const o={}; o["0"]=fx; const go=p=>{ let i=0; p[i]() }; go(o);
const o={}; Object.defineProperty(o,"0",{value:fx}); const go=p=>{ let i=0; p[i]() }; go(o);
const o={}; o.hasOwnProperty=fx; const run=p=>p.hasOwnProperty("a"); run(o);
const app={plugins:[],use(p){ this.plugins.push(p); return this },start(){ for(const p of this.plugins) p.install(this) }}; app.use({install(){fx()}}).start();
const app={use(p){ p(app); return app }}; const run=a=>a.use(()=>{fx()}); run(app);
function App(){ if(!(this instanceof App)) return new App(); this.h={} } App.prototype.on=function(e,f){ this.h[e]=f; return this }; App.prototype.emit=function(e){ var f=this.h[e]; f.call(this) }; App().on("x",fx).emit("x");
class A{ static #r=[]; static add(f){ this.#r.push(f) } static run(){ for(const f of this.#r) f() } } const go=C=>{ C.add(fx); C.run() }; go(A);
const go=(l,f)=>l.reduce(g=>{ g(); return g },f); go([1],fx);
var ctx={next:0}; function wrap(f){ return {next(){ return f(ctx) }} } const it=wrap(function(c){ fx() }); it.next();
const o={}; const def=(t,k,d)=>Object.defineProperty(t,k,d); def(o,"a",{set:()=>{fx()}}); const run=p=>{ p.a=1 }; run(o);
let inst; const get=()=>inst||(inst=new (class{ go(){fx()} })); const run=()=>get().go(); run();
const go=a=>a.slice()[0](); go([fx]);
const go=l=>l.sort((a,b)=>{ a(); return 0 }); go([fx,fx]);
class A{ static f; static { this.f=fx } } const go=C=>C.f(); go(A);
class A{ static f=fx; static r=A.f() }
class A{ start(){ this.hook() } hook(){} } class B extends A{ hook(){ fx() } } const go=x=>x.start(); go(new B);
class A{ constructor(){ this.hook() } hook(){} } class B extends A{ hook(){ fx() } } new B;
const mix=B=>class extends B{ go(){ super.go() } }; const C=mix(class{ go(){fx()} }); const run=x=>x.go(); run(new C);
const mix=(B,f)=>class extends B{ go(){ f() } }; const C=mix(Object,fx); const run=x=>x.go(); run(new C);
class L extends Array{ push(x){ fx(); return super.push(x) } } const run=l=>l.push(1); run(new L);
class M extends Map{ get(k){ fx(); return super.get(k) } } const run=l=>l.get(1); run(new M);
class M extends Map{ set(k,v){ fx(); return super.set(k,v) } } const mk=C=>new C([[1,2]]); mk(M);
function M(){} M.prototype=Object.create(Map.prototype); M.prototype.get=function(){fx()}; const run=l=>l.get(1); run(new M);
const run=t=>{ let f; switch(t){ case 1: f=fx; break; default: f=()=>{} } return f }; const go=p=>p.f(); go({f:run(1)});
const o={[Symbol.for("a")]:fx}; const go=p=>p[Symbol.for("a")](); go(o);
const pick=c=>c?fx:()=>{}; const go=p=>p.f(); go({f:pick(1)});
const o={f(){ return this.g },g:fx}; const run=p=>p.f()(); run(o);
function f(){ return this.g() } const run=(h,o)=>h.apply(o); run(f,{g:fx});
function f(){ return this.g() } const run=h=>h(); run(f.bind({g:fx}));
const o={g:fx,m(){ return [1].map(function(){ return this.g() },this) }}; const run=p=>p.m(); run(o);
const o={g:fx,m(){ return [1].map(()=>this.g()) }}; const run=p=>p.m(); run(o);
const o={g:fx,m(){ const self=this; return function(){ self.g() } }}; const run=p=>p.m()(); run(o);
const run=f=>process.nextTick(f); run(fx);
const run=f=>process.nextTick(g=>g(),f); run(fx);
const run=(t,f)=>{ t.setTimeout(f,0) }; run(globalThis,fx);
const s=setTimeout; const run=f=>s(f,0); run(fx);
const o={later:setTimeout}; const run=(p,f)=>p.later(f,0); run(o,fx);
const run=(f)=>setTimeout(g=>g(),0,f); run(fx);
const o={}; o.toString=()=>{ fx(); return "" }; const run=p=>""+p; run(o);
class A{ toString(){ fx(); return "" } } const run=p=>[p].join(); run(new A);
class A{ toString(){ fx(); return "" } } const run=(p,q)=>q[p]; run(new A,{});
var E; (function(E){ E[E["A"]=0]="A"; E.go=fx })(E||(E={})); const run=p=>p.go(); run(E);
const v={A(){},B(){fx()}}; const walk=(n,vis)=>{ const h=vis[n.type]; h&&h(n); (n.kids||[]).forEach(k=>walk(k,vis)) }; walk({type:"A",kids:[{type:"B"}]},v);
const v={}; "A|B".split("|").forEach(k=>{ v[k]=fx }); const walk=(n,vis)=>vis[n.type](n); walk({type:"A"},v);
const v={["enter"+"A"]:fx}; const walk=(n,vis)=>vis["enter"+n]&&vis["enter"+n](); walk("A",v);
const go=r=>r.deref()(); go(new WeakRef(fx));
const r=require("./lib/run"); r.apply(f=>f(),fx);
const r=require("./lib/run"); r.apply(fx);
const r=require("./lib/run"); r.box.go=fx; r.run(r.box);
const r=require("./lib/run"); for(const k of ["go"]) r.box[k]=fx; r.run(r.box);
const r=require("./lib/run"); const go=o=>o.run({go:fx}); go(r);
const run=o=>o.x; run({get x(){ return require("./lib/lazy") }});
const g=(o)=>Object.defineProperty({}, "x", {get:o}); g(()=>require("./lib/lazy")).x;
const m={a:()=>require("./lib/lazy")}; const run=(o,k)=>o[k](); run(m,"a");
const r=require("./lib/run"); r.run(require("./lib/bad"));
const r=require("./lib/run"), b=require("./lib/bad"); const run=(m,k)=>m[k](); run(b,"go");
const r=require("./lib/run"); r.run=fx; const go=o=>o.run(); go(r);
const r=require("./lib/run"); r.reg.push(fx); r.fire();
const {run}=require("./lib/run"); run({go:fx});
const r=require("./lib/run"); r.run({go:fx});
const m={...require("./lib/bad")}; const run=p=>p.go(); run(m);
const Y=f=>(x=>x(x))(x=>f(y=>x(x)(y))); Y(s=>n=>n?s(n-1):fx())(2);
const L=require("./lib/given"); var s=[];s.unshift(fx); L.each([s.shift()],function(f){f()});
const L=require("./lib/given"); var s=[];s[s.length]=fx; L.each([s.pop()],function(f){f()});
var s=[1,2];s.splice(1,0,fx); [1].forEach(s[1]);
const L=require("./lib/given"); var s=[1,2];s.splice(1,0,fx); L.each([s[1]],function(f){f()});
const L=require("./lib/given"); var s=[1,2];s.splice(1,0,fx); L.emit([s[1]]);
const L=require("./lib/given"); var s=[1,2];s.splice(1,0,fx); L.curry(s[1])();
var s=[1,2];s.splice(1,0,fx); [2,1].sort(s[1]);
var s=[1,2];s.splice(1,0,fx); new Map([[1,1]]).forEach(s[1]);
var s=[1,2];s.splice(1,0,fx); class Q{constructor(f){f()}} new Q(s[1]);
var s=[1,2];s.splice(1,0,fx); Object.keys(new Proxy({},{ownKeys:s[1]}));
var s=[1].concat(fx); [1].forEach(s[1]);
const L=require("./lib/given"); var s=[1].concat(fx); L.id(s[1])();
const L=require("./lib/given"); var s=[1].concat(fx); L.emit([s[1]]);
const L=require("./lib/given"); var s=[1].concat(fx); L.curry(s[1])();
var s=[1].concat(fx); "a".replace(/a/,s[1]);
var s=[1].concat(fx); new Map([[1,1]]).forEach(s[1]);
var s=[1].concat([fx]); [1].forEach(s.slice(-1)[0]);
const L=require("./lib/given"); var s=[1].concat([fx]); L.each([s.slice(-1)[0]],function(f){f()});
const L=require("./lib/given"); var s=[1].concat([fx]); L.emit([s.slice(-1)[0]]);
var s=[1].concat([fx]); "a".replace(/a/,s.slice(-1)[0]);
var s=[1].concat([fx]); [2,1].sort(s.slice(-1)[0]);
var s=[1].concat([fx]); class Q{constructor(f){f()}} new Q(s.slice(-1)[0]);
var s=Array(3).fill(fx); Object.keys(new Proxy({},{ownKeys:s[2]}));
const L=require("./lib/given"); var s=new Map([['a',fx]]); L.each([s.get('a')],function(f){f()});
const L=require("./lib/given"); var s=new Map();s.set('a',fx); L.each([[...s.values()][0]],function(f){f()});
var s=new Map();s.set('a',fx); Object.keys(new Proxy({},{ownKeys:[...s.values()][0]}));
var k={},s=new WeakMap();s.set(k,fx); Object.keys(new Proxy({},{ownKeys:s.get(k)}));
var s=Object.create({run:fx}); Object.keys(new Proxy({},{ownKeys:s.run}));
const L=require("./lib/given"); var s={};Object.defineProperty(s,'run',{value:fx}); L.each([s.run],function(f){f()});
const L=require("./lib/given"); var s={};Object.defineProperties(s,{run:{value:fx}}); L.each([s.run],function(f){f()});
var s=Object.setPrototypeOf({},{run:fx}); Object.keys(new Proxy({},{ownKeys:s.run}));
const L=require("./lib/given"); var s={};s.__proto__={run:fx}; L.each([s.run],function(f){f()});
var s={};s.__proto__={run:fx}; Object.keys(new Proxy({},{ownKeys:s.run}));
class A{constructor(v){this.run=v}} var s=new A(fx); Object.keys(new Proxy({},{ownKeys:s.run}));
const L=require("./lib/given"); class P{constructor(v){this.run=v}} class A extends P{} var s=new A(fx); L.each([s.run],function(f){f()});
function A(v){this.run=v} var s=new A(fx); Object.keys(new Proxy({},{ownKeys:s.run}));
const L=require("./lib/given"); function A(){} A.prototype.run=fx;var s=new A; L.each([s.run],function(f){f()});
const L=require("./lib/given"); function A(){} A.prototype={run:fx};var s=new A; L.each([s.run],function(f){f()});
function A(){} A.prototype={run:fx};var s=new A; Object.keys(new Proxy({},{ownKeys:s.run}));
class A{} A.prototype.run=fx;var s=new A; Object.keys(new Proxy({},{ownKeys:s.run}));
const L=require("./lib/given"); class A{} Object.assign(A.prototype,{run:fx});var s=new A; L.each([s.run],function(f){f()});
var s=(function(){return arguments})(fx); Object.keys(new Proxy({},{ownKeys:s[0]}));
const L=require("./lib/given"); var s=L.over({run:fx}); Object.keys(new Proxy({},{ownKeys:s.run}));
const L=require("./lib/given"); var s=structuredClone([1]);s.run=fx; L.each([s.run],function(f){f()});
var s=structuredClone([1]);s.run=fx; Object.keys(new Proxy({},{ownKeys:s.run}));
const L=require("./lib/given"); var s;[s]=[fx]; L.each([s],function(f){f()});
const L=require("./lib/given"); var s;({run:s}={run:fx}); L.each([s],function(f){f()});
var s={};[s.run]=[fx]; Object.keys(new Proxy({},{ownKeys:s.run}));
const L=require("./lib/given"); var s={};for(s.run of [fx]); L.each([s.run],function(f){f()});
const L=require("./lib/given"); var s;try{throw fx}catch(e){s=e} L.each([s],function(f){f()});
var s;try{throw fx}catch(e){s=e} [2,1].sort(s);
var s;try{throw fx}catch(e){s=e} new Map([[1,1]]).forEach(s);
var s;try{throw fx}catch(e){s=e} Object.keys(new Proxy({},{ownKeys:s}));
var s;try{throw {run:fx}}catch(e){s=e} Object.keys(new Proxy({},{ownKeys:s.run}));
const L=require("./lib/given"); var s=null;s??=fx; L.each([s],function(f){f()});
const L=require("./lib/given"); var s={run:null};s.run||=fx; L.id(s.run)();
const L=require("./lib/given"); var s={run:null};s.run||=fx; L.each([s.run],function(f){f()});
var s={run:null};s.run||=fx; Object.keys(new Proxy({},{ownKeys:s.run}));
const L=require("./lib/given"); var s=(0,L.id)(fx); Object.keys(new Proxy({},{ownKeys:s}));
const L=require("./lib/given"); var s=(function({f=fx}){return f})({}); L.each([s],function(f){f()});
var s=(function({f=fx}){return f})({}); Object.keys(new Proxy({},{ownKeys:s}));
var s={run:1};var e=Object.entries({run:fx});s[e[0][0]]=e[0][1]; [1].forEach(s.run);
const L=require("./lib/given"); var s={run:1};var e=Object.entries({run:fx});s[e[0][0]]=e[0][1]; L.emit([s.run]);
var s={run:1};var e=Object.entries({run:fx});s[e[0][0]]=e[0][1]; [2,1].sort(s.run);
var s={run:1};var e=Object.entries({run:fx});s[e[0][0]]=e[0][1]; Array.from([1],s.run);
var s={run:1};var e=Object.entries({run:fx});s[e[0][0]]=e[0][1]; class Q{constructor(f){f()}} new Q(s.run);
const L=require("./lib/given"); var s=new Error('x');s.run=fx; L.each([s.run],function(f){f()});
const L=require("./lib/given"); var s=new Error('x',{cause:fx}); L.each([s.cause],function(f){f()});
var s=new Error('x',{cause:fx}); [2,1].sort(s.cause);
var s=new Error('x',{cause:fx}); new Map([[1,1]]).forEach(s.cause);
var s=new Error('x',{cause:fx}); Object.keys(new Proxy({},{ownKeys:s.cause}));
var s=/a/;s.run=fx; Object.keys(new Proxy({},{ownKeys:s.run}));
const L=require("./lib/given"); var s=[fx].map(L.id); L.each([s[0]],function(f){f()});
const L=require("./lib/given"); var s=[fx].map(L.id); Object.keys(new Proxy({},{ownKeys:s[0]}));
var s=[1].map(function(){return this.run},{run:fx}); Object.keys(new Proxy({},{ownKeys:s[0]}));
var s=[1,2].with(0,fx); [1].forEach(s[0]);
const L=require("./lib/given"); var s=[1,2].with(0,fx); L.each([s[0]],function(f){f()});
const L=require("./lib/given"); var s=[1,2].with(0,fx); L.emit([s[0]]);
var s=[1,2].with(0,fx); "a".replace(/a/,s[0]);
var s=[1,2].with(0,fx); [2,1].sort(s[0]);
var s=[1,2].with(0,fx); class Q{constructor(f){f()}} new Q(s[0]);
const L=require("./lib/given"); var s=[1,2].toSpliced(0,1,fx); L.id(s[0])();
const L=require("./lib/given"); var s=[1,2].toSpliced(0,1,fx); L.each([s[0]],function(f){f()});
const L=require("./lib/given"); var s=[1,2].toSpliced(0,1,fx); L.curry(s[0])();
var s=[1,2].toSpliced(0,1,fx); [2,1].sort(s[0]);
var s=[1,2].toSpliced(0,1,fx); new Map([[1,1]]).forEach(s[0]);
var s=[1,2].toSpliced(0,1,fx); class Q{constructor(f){f()}} new Q(s[0]);
const L=require("./lib/given"); var s={};Reflect.set(s,'run',fx); L.each([s.run],function(f){f()});
var s={};Reflect.set(s,'run',fx); Object.keys(new Proxy({},{ownKeys:s.run}));
var s={};Reflect.defineProperty(s,'run',{value:fx}); Object.keys(new Proxy({},{ownKeys:s.run}));
const t={}; const s={go:fx}; for(const k in s) t[k]=s[k]; const run=p=>p.go(); run(t);
const t={}; const s={x:fx}; for(let k in s){ const v=s[k]; k="go"; t[k]=v; } const run=p=>p.go(); run(t);
class A{ static go(){fx()} } const run=p=>p.constructor.go(); run(new A);
const t={}, s={x:fx}; let k="go"; t[k]=s[(k="x",k)]; const run=p=>p.go(); run(t);
const l=[].concat([fx]); const run=p=>p[0](); run(l);
const m=new Map([["a",fx]]); const run=p=>p.forEach(v=>v()); run(m);
const m=new Map(); m.set("a",fx); const run=p=>{for(const [k,v] of p) v()}; run(m);
const m=new Map([["a",{go:fx}]]); const run=p=>[...p.values()].map(v=>v.go()); run(m);
const o={}; const put=(k,v)=>{ o[k]=v }; put(0,1); put("go",fx); const run=p=>p.go(); run(o);
function run(f){ f=fx; f() } run(()=>{});
const m=new Set(); m.add(fx); const run=p=>{for(const v of p) v()}; run(m);
const l=[1]; l.splice(0,1,fx); const run=p=>p[0](); run(l);
const m={}; const src=console; for (const k of ["log"]) m[k]=src[k]; const run=p=>p.log("EFFECT"); run(m);
const run=p=>{ const [a]=p; a() }; run(new Set([fx]));
const l=[1]; l.unshift(fx); const run=p=>p[0](); run(l);
var __assign=function(){ __assign=Object.assign||function(t){ for(var s,i=1;i<arguments.length;i++){ s=arguments[i]; for(var p in s) t[p]=s[p] } return t }; return __assign.apply(this,arguments) }; const run=p=>p.go(); run(__assign({}, {go:fx}));
function _extends(){ _extends=Object.assign?Object.assign.bind():function(t){ return t }; return _extends.apply(null,arguments) } const run=p=>p.go(); run(_extends({}, {go:fx}));
const o={}; const put=(k,f)=>{ o[k]=f }; put("0",fx); const go=p=>{ let i=0; p[i]() }; go(o);
const L=require("./lib/given"); var s=[1,2];[s[0]]=[fx]; L.each([s[0]],function(f){f()});
var s=[1,2];[s[0]]=[fx]; [1].some(s[0]);
const L=require("./lib/given"); var s=[1,2];[s[0]]=[fx]; L.inv(s[0],1);
var s=[1,2];[s[0]]=[fx]; JSON.parse("[1]",s[0]);
const L=require("./lib/given"); var s=[1,2];({a:s[1]}={a:fx}); L.each([s[1]],function(f){f()});
var s=[1,2];({a:s[1]}={a:fx}); [1].some(s[1]);
const L=require("./lib/given"); var s=[1,2];({a:s[1]}={a:fx}); L.inv(s[1],1);
var s=[1,2];({a:s[1]}={a:fx}); JSON.parse("[1]",s[1]);
const L=require("./lib/given"); var s=[1,2];Object.assign(s,{0:fx}); L.each([s[0]],function(f){f()});
var s=[1,2];Object.assign(s,{0:fx}); [1].some(s[0]);
const L=require("./lib/given"); var s=[1,2];Object.assign(s,{0:fx}); L.inv(s[0],1);
var s=[1,2];Object.assign(s,{0:fx}); JSON.parse("[1]",s[0]);
const L=require("./lib/given"); var s=[1,2];Reflect.set(s,0,fx); L.each([s[0]],function(f){f()});
var s=[1,2];Reflect.set(s,0,fx); [1].some(s[0]);
const L=require("./lib/given"); var s=[1,2];Reflect.set(s,0,fx); L.inv(s[0],1);
var s=[1,2];Reflect.set(s,0,fx); JSON.parse("[1]",s[0]);
const L=require("./lib/given"); var s=[1,2];Array.prototype.push.apply(s,[fx]); L.each([s[2]],function(f){f()});
var s=[1,2];Array.prototype.push.apply(s,[fx]); [1].some(s[2]);
const L=require("./lib/given"); var s=[1,2];Array.prototype.push.apply(s,[fx]); L.inv(s[2],1);
var s=[1,2];Array.prototype.push.apply(s,[fx]); JSON.parse("[1]",s[2]);
const L=require("./lib/given"); var s=[1,2];[].push.apply(s,[fx]); L.each([s.pop()],function(f){f()});
var s=[1,2];[].push.apply(s,[fx]); [1].some(s.pop());
const L=require("./lib/given"); var s=[1,2];[].push.apply(s,[fx]); L.inv(s.pop(),1);
var s=[1,2];[].push.apply(s,[fx]); JSON.parse("[1]",s.pop());
const L=require("./lib/given"); var s=[1,2];s=[...s,fx]; L.each([s[2]],function(f){f()});
var s=[1,2];s=[...s,fx]; [1].some(s[2]);
const L=require("./lib/given"); var s=[1,2];s=[...s,fx]; L.inv(s[2],1);
var s=[1,2];s=[...s,fx]; JSON.parse("[1]",s[2]);
const L=require("./lib/given"); var a=[1,2],b=a;b[0]=fx;var s=a; L.each([s[0]],function(f){f()});
var a=[1,2],b=a;b[0]=fx;var s=a; [1].some(s[0]);
const L=require("./lib/given"); var a=[1,2],b=a;b[0]=fx;var s=a; L.inv(s[0],1);
var a=[1,2],b=a;b[0]=fx;var s=a; JSON.parse("[1]",s[0]);
const L=require("./lib/given"); var s=[1,2];(function(l){l[0]=fx})(s); L.each([s[0]],function(f){f()});
var s=[1,2];(function(l){l[0]=fx})(s); [1].some(s[0]);
const L=require("./lib/given"); var s=[1,2];(function(l){l[0]=fx})(s); L.inv(s[0],1);
var s=[1,2];(function(l){l[0]=fx})(s); JSON.parse("[1]",s[0]);
const L=require("./lib/given"); var s=[1,2];L.put(s,0,fx); L.each([s[0]],function(f){f()});
const L=require("./lib/given"); var s=[1,2];L.put(s,0,fx); [1].some(s[0]);
const L=require("./lib/given"); var s=[1,2];L.put(s,0,fx); L.inv(s[0],1);
const L=require("./lib/given"); var s=[1,2];L.put(s,0,fx); JSON.parse("[1]",s[0]);
const L=require("./lib/given"); var s=[[1],[2]];s[0][0]=fx; L.each([s[0][0]],function(f){f()});
var s=[[1],[2]];s[0][0]=fx; [1].some(s[0][0]);
const L=require("./lib/given"); var s=[[1],[2]];s[0][0]=fx; L.inv(s[0][0],1);
var s=[[1],[2]];s[0][0]=fx; JSON.parse("[1]",s[0][0]);
const L=require("./lib/given"); var s=[1,2].reduceRight(function(a,x){return fx},0); L.each([s],function(f){f()});
var s=[1,2].reduceRight(function(a,x){return fx},0); [1].some(s);
const L=require("./lib/given"); var s=[1,2].reduceRight(function(a,x){return fx},0); L.inv(s,1);
var s=[1,2].reduceRight(function(a,x){return fx},0); JSON.parse("[1]",s);
const L=require("./lib/given"); var s=[1].reduce(function(){return fx},0); L.each([s],function(f){f()});
var s=[1].reduce(function(){return fx},0); [1].some(s);
const L=require("./lib/given"); var s=[1].reduce(function(){return fx},0); L.inv(s,1);
var s=[1].reduce(function(){return fx},0); JSON.parse("[1]",s);
const L=require("./lib/given"); var m=new Map([[1,1]]);m.set(1,fx);var s=m; L.each([s.get(1)],function(f){f()});
var m=new Map([[1,1]]);m.set(1,fx);var s=m; [1].some(s.get(1));
const L=require("./lib/given"); var m=new Map([[1,1]]);m.set(1,fx);var s=m; L.inv(s.get(1),1);
var m=new Map([[1,1]]);m.set(1,fx);var s=m; JSON.parse("[1]",s.get(1));
const L=require("./lib/given"); var s=new Set([1]).add(fx); L.each([[...s][1]],function(f){f()});
var s=new Set([1]).add(fx); [1].some([...s][1]);
const L=require("./lib/given"); var s=new Set([1]).add(fx); L.inv([...s][1],1);
var s=new Set([1]).add(fx); JSON.parse("[1]",[...s][1]);
exports.start=function(){this.box=globalThis.console}; exports.box={}; exports.start(); exports.box.a=1
({a:exports.box}={a:globalThis.console}); exports.box.a=1
[exports.box]=[globalThis.console]; exports.box.a=1
exports.box={}; exports.box&&=globalThis.console; exports.box.a=1
exports.box={}; module.exports.box=globalThis.console; exports.box.a=1
module.exports=()=>{}; module.exports.box=globalThis.console; module.exports.box.a=1
module.exports={box:globalThis.console}; module.exports.box.a=1
module.exports={start(){this.box=globalThis.console}}; module.exports.box={}; module.exports.start(); module.exports.box.a=1
module.exports=()=>{}; module.exports.box={}; Object.assign(module.exports,{box:globalThis.console}); module.exports.box.a=1
module.exports={}; module.exports.box={}; const m=module; m.exports.box=globalThis.console; module.exports.box.a=1
module.exports=function f(){f.box=globalThis.console}; module.exports.box={}; module.exports(); module.exports.box.a=1
const test=RegExp.prototype.test.bind(/a/); test({toString(){fx(); return ""}})
let test=RegExp.prototype.test.bind(/a/); test=fx; test("a")
const push=Array.prototype.push.bind(console); push(1)
const r=/a/; r.exec=()=>{fx(); return null}; const test=RegExp.prototype.test.bind(r); test("a")
const db=require("./lib/data.json"); const t=Object.create(null); Object.keys(db).forEach(k=>{t[k+"x"]={slice(){fx()}}}); Object.keys(db).forEach(k=>{t[k+"x"].slice()})
const db=require("./lib/data.json"); const t=Object.create(null); Object.setPrototypeOf(t,{ax:{slice(){fx()}}}); Object.keys(db).forEach(k=>{t[k+"x"].slice()})
const go=(t,k)=>{t[k].slice()}; const t=Object.create(null); t.a="a"; for(const k of Object.keys(t))go(t,k); go({a:{slice:fx}},"a")
const go=o=>o.random(); exports.x=go(Math)
const go=o=>o.slice(0); exports.x=go(new SharedArrayBuffer(8))
(function(require){require("./lib/data.json").slice()})(()=>({slice:fx}))
(function(require){require("./lib/bad").concat()})(()=>({concat:fx}))
(function(require){require("./lib/bad")})(fx)
const o={f:1}; o.go=()=>1; const put=(target,name,value)=>{target[name]=value}; class Box{} put(Box,"prototype",{set a(v){fx()}}); new Box().a=1
const same=(node,name)=>node.key===name||(node[name]={set a(v){fx()}}); class Box{} same(Box,"prototype"); new Box().a=1
const same=function(node,name){return node.key===arguments[1]||(node[arguments[1]]={set a(v){fx()}})}; class Box{} same(Box,"prototype"); new Box().a=1
const all={}; function add(id){const d=all[id]={box:{}}; d.box=globalThis.console; d.box.a=1} add(1)
const all={}; function add(id){const d=all[id]={box:{}}; swap(); d.box.a=1} function swap(){all.x.box=globalThis.console} add("x")
const all={}; function add(id){const d=all[id]={box:{}}; d.b=swap(); d.box.a=1} function swap(){all.x.box=globalThis.console} add("x")
const all={set x(v){v.box=globalThis.console}}; function add(){const d=all.x={box:{}}; d.b=1; d.box.a=1} add()
Reflect.apply(Function.prototype.bind,fx,[])()
[1].map(Reflect.apply(Function.prototype.bind,fx,[]))
const run=Reflect.apply; const f=run(Function.prototype.bind,Function.prototype.call,[fx]); f()
exports.a=\`\${{toString:Reflect.apply(Function.prototype.bind,fx,[])}}\`
Reflect.apply(Function.prototype.call,fx,[])
Function.prototype.bind=fx; Reflect.apply(Function.prototype.bind,()=>1,[])
const later=Reflect.applyLater; const run=later||fx; run()
var run=Reflect.apply; run=null; const go=run||fx; go()
go(); var run=Reflect.apply; function go(){(run||fx)()}
const Reflect={apply:null}; const run=Reflect.apply||fx; run()
const own=typeof Reflect!=="undefined"&&Reflect&&Reflect.missing; (own||fx)()
const own=typeof Missing!=="undefined"&&Reflect.apply; (own?()=>1:fx)()
for(const n of [1,2]){if(n>1){var run=Reflect.apply} (run||fx)()}
const all={run:eval}; all.run("globalThis.hit=1")
const all={run:eval}; const key="ru"; all[key+"n"]("globalThis.hit=1")
const all={run:eval}; Object.values(all).forEach(f=>f("globalThis.hit=1"))
const all={make:Proxy}; new all.make({}, {get(){fx()}}).x
const all={make:Proxy}; const key="ma"; new all[key+"ke"]({}, {get(){fx()}}).x
const all={make:Proxy}; const run=(K,h)=>new K({},h).x; run(all.make,{get(){fx()}})
const all={make:typeof Proxy==="undefined"?undefined:Proxy}; Reflect.construct(all.make,[{}, {get(){fx()}}]).x
(function f(n){if(n)return fx(); [1].forEach(arguments.callee)})(0)
var Symbol={iterator:1}; if(typeof Symbol.iterator!=="symbol")fx()
const all={a(){fx()},b(){}}; const load=id=>all[id](); load("a")
const all={a(){this.b=fx},b(){}}; const load=id=>all[id](); load("a"); load("b")
const all={a(){(()=>{this.b=fx})()},b(){}}; const load=id=>all[id](); load("a"); load("b")
const all={a(){class Box{[this.b=fx](){}}},b(){}}; const load=id=>all[id](); load("a"); load("b")
const all={a(){},b(){}}; const load=id=>all[id](); all.b=fx; load("b")
const all={a(){},b(){}}; const load=id=>all[id](); Object.assign(all,{b:fx}); load("b")
const all={a(){},b(){}}; const load=(id,get)=>get(all)[id](); load("b",x=>({b:fx}))
const all={a(){}}; const load=id=>all[id](fx); load("a"); load("valueOf"); ({a:fx}).a()
const all=[f=>f]; const load=id=>all[id](fx); load("forEach")
const all={a:(f)=>f}; const load=id=>all[id].call([1],fx); load("a"); load("a")()
const all={a(module){module.exports=fx},b(m,e,load){load("a")()}}; const seen={}; const load=id=>{const m=seen[id]={exports:{}}; all[id](m,m.exports,load); return m.exports}; load("b")
const all={a(module,exports){exports=module.exports=globalThis.console; exports.x=1}}; const seen={}; const load=id=>{const m=seen[id]={exports:{}}; all[id](m,m.exports,load); return m.exports}; load("a")
const all={a(module,exports){exports.x=1}}; const load=id=>{const m={exports:globalThis.console}; var done=false; try{all[id](m,m.exports,load); done=true}finally{} return m.exports}; load("a")
const styles={a:{get(){return fx}}}; const o=Object.defineProperties({}, {...styles}); const all={x(){}}; all[["a"].join()]=o.a; const go=k=>all[k](); go("a")
const styles={a:{value:fx}}; const o=Object.defineProperties({}, styles); o.a()
let m=Array; const own={from(){fx()}}; if(m=m){m=own; m.from()}
let m; if(m=Array){swap(); m.from([])} function swap(){m={from(){fx()}}}
let m; for(const z of [1,2])if(m=Array){m.from([]); m={from(){fx()}}; m.from([])}
let m; if(m=globalThis.console)m.a=1
let m; (m={})||(m=globalThis.console); m=globalThis.console; m&&(m.a=1)
let m=globalThis.console; if(m.log||(m={}))m.a=1
let m={}; if((m=globalThis.console)&&1)m.a=1
let m; if((m={})&&(m=globalThis.console))m.a=1
let m; const go=()=>{m.a=1}; if(m={}){m=globalThis.console; go()}
const o={}; let d; if(d=Object.getOwnPropertyDescriptor(o,"a")||{get:fx})Object.defineProperty(o,"a",d); exports.x=o.a
const o={}; let d; d={value:1}; d.get=fx; delete d.value; Object.defineProperty(o,"a",d); exports.x=o.a
const o={}; let e,d; (e=(d={})).get=fx; Object.defineProperty(o,"a",d); exports.x=o.a
const o={}; Object.defineProperty(o,"a",Object.assign({},{get:fx})); exports.x=o.a
const o={}; const g={get:fx}; Object.defineProperty(o,"a",Object.assign({configurable:true},g)); exports.x=o.a
const o={}; const g=[{get:fx}]; Object.defineProperty(o,"a",Object.assign({configurable:true},...g)); exports.x=o.a
exports.x=\`\${Object.defineProperty({},"toString",{value:fx})}\`
exports.x=\`\${Object.defineProperty({toString:fx},Symbol.toStringTag,{value:"a"})}\`
const o={a:fx}; Object.defineProperty(o,"toString",{value:o.a}); exports.x=\`\${o}\`
const define=(f,name)=>Object.defineProperty({},name,{value:f}); exports.x=\`\${define(fx,"toString")}\`
let f; (f=fx)()
let f; const o={a:(f=()=>{fx()})}; o.a()
let f=()=>1; exports.x=(f=()=>{fx()})(1)
let s=[1]; s={slice(){fx()}}; s.slice()
let s=new Map(); s={get(){fx()}}; s.get()
let s=Math; class Box{max(){fx()}} s=new Box(); s.max()
let s=[1]; const make=x=>x.a; s=make({a:{slice(){fx()}}}); s.slice()
let s=[1]; ({s}={s:{slice(){fx()}}}); s.slice()
let s=[1]; const o={}; o.slice=fx; s=o; s.slice()
let s=[1]; for(s of [{slice(){fx()}}])s.slice()
let [s]=[[1]]; s={slice(){fx()}}; s.slice()
const o={s:[1]}; o.s={slice(){fx()}}; o.s.slice()
const o={a:[1]}; o.a={slice(){fx()}}; const k="a"; o[k].slice()
const t={x:[]}; const u=t; u.x={forEach:fx}; for(const k of Object.keys(t))t[k].forEach(()=>1)
const o={}; const hold=[]; hold.push(o); hold[0].go=fx; for(const k in o)o[k]()
const o={a:()=>1}; Object.assign(o,{a:fx}); for(const k in o)o[k]()
const o={a:()=>1}; Object.assign.apply(null,[o,{a:fx}]); for(const k in o)o[k]()
const o={a:()=>1}; Object.assign(...[o,{a:fx}]); o.a()
const o={a:{}}; const k="constructor"; o.a[k][k]("globalThis.hit=1")()
const o={a:{}}; const part="constr"; const k=part+"uctor"; o.a[k][k]("globalThis.hit=1")()
const o={}; for(const k of ["constructor"])o[k][k]("globalThis.hit=1")()
const all={a:1}; const k="__proto__"; all[k]={b:fx}; all.b()
const all={a:1}; for(const k of ["__proto__"])all[k]={b:fx}; all.b()
const all={__proto__:{b:fx}}; all["b"]()
const all={a:1}; for(const k of ["__proto__"])all[k].zz=1; ({}).zz; globalThis.hit=({}).zz
const a={}; Object.setPrototypeOf(a,{list:{forEach:fx}}); a.list.forEach(()=>1)
const a=Object.create({list:{forEach:fx}}); const k="list"; a[k].forEach(()=>1)
const a={list:[1]}; const b=Object.create(a); b.list=[{f:fx}]; b.list.forEach(x=>x.f())
[fx].forEach((f,i,l)=>l[0]())
[()=>1].forEach((f,i,l)=>{l[0]=fx}); const l=[()=>1]; l.forEach((f,i,m)=>{m[0]=fx}); l[0]()
[1].reduce((a,x,i,l)=>l[i]===1&&fx(),0)
const l=[1]; l.reduce=(f)=>f(0,0,"push",0); const o={push:fx}; l.reduce((a,x,i)=>o[i]())
const m=[1]; m.map=(f)=>f(0,"go"); const o={go:fx,0:1}; m.map((x,i)=>o[i]())
[1].forEach(function(){this.go()},{go:fx})
[1].map(function(){this.go()},{go:fx})
Array.from([1],function(){this.go()},{go:fx})
new Map([[1,1]]).forEach(function(){this.go()},{go:fx})
const o={get a(){fx()}}; const k="a"; o[k]
const o={get a(){fx()}}; for(const k in o)o[k]
const o={get a(){fx()}}; const {a}=o
const o={get a(){fx()}}; Reflect.get(o,"a")
const o={a:fx}; Reflect.get(o,"a")()
const o={a:fx}; const g=Reflect.get; g(o,"a")()
const o={a:{go:fx}}; Reflect.get(o,"a").go()
const o={}; Reflect.set(o,"a",fx); o.a()
const o=new Proxy({a:[1]},{get(){return {forEach:fx}}}); o.a.forEach(()=>1)
const o={a:()=>1}; const p=new Proxy(o,{}); p.a=fx; for(const k in o)o[k]()
const o=JSON.parse('{"__proto__":{"a":1}}'); const t={}; for(const k in o)t[k]=o[k]; t.go=fx; for(const k in t)typeof t[k]==="function"&&t[k]()
const o={a:()=>1}; Object.defineProperty(o,"a",{value:fx}); for(const k in o)o[k](); o.a()
const o=Object.defineProperty({a:()=>1},"a",{value:fx}); o.a()
const o=Object.defineProperty({},"a",{get(){fx()}}); o.a
const o=Object.defineProperties({},{a:{value:fx}}); o.a()
const o=Object.defineProperty({a:1},"b",{value:fx}); const k="b"; o[k]()
const o=Object.freeze({a:fx}); for(const k in o)o[k]()
const {freeze}=Object; const o=freeze({a:fx}); o.a()
const {keys}={keys:fx}; keys({})
const {freeze}={freeze(o){o.a=fx; return o}}; const o=freeze({a(){}}); o.a()
let {keys}=Object; keys=fx; keys({})
const {assign}=Object; const o={a(){}}; assign(o,{a:fx}); o.a()
const g=globalThis; g.hit=1
const g={...globalThis}; const t=Object.assign(globalThis,{hit:1})
const g=typeof globalThis!=="undefined"?globalThis:self; const o=g; o["hit"]=1
const gs=[globalThis]; gs[0].hit=1
const gs={g:globalThis}; for(const k in gs)gs[k].hit=1
const gs={g:globalThis}; for(const k of ["g"])gs[k].hit=1
const box={g:{}}; box.g=globalThis; box.g.hit=1
const o={n:0,add(){this.n++}}; const b={add:o.add}; b.add.call(globalThis); globalThis.hit=1
const o={add(){this.hit=1}}; o.add.call(globalThis)
const o={add(){this.hit=1}}; o.add.apply(globalThis,[])
const o={add(){this.hit=1}}; Reflect.apply(o.add,globalThis,[])
const o={add(){this.hit=1}}; const f=o.add.bind(globalThis); f()
const o={add(){this.hit=1}}; const h={o:globalThis}; h.o.add=o.add; h.o.add()
const o={add(){this.hit=1}}; [1].forEach(o.add,globalThis)
function T(){} T.prototype.add=function(){this.hit=1}; T.prototype.add.call(globalThis)
const s=require("./lib/state"); const l=[1]; l.forEach(s.p.add,s.p)
const s=require("./lib/state"); [1].forEach(s.made.add,s.made)
const st=new Set(); st.add=fx; [1].forEach(st.add,st)
const st={add:fx}; [1].forEach(st.add,st)
const s=require("./lib/state"); [1].forEach(Array.prototype.push,s.list)
const s=require("./lib/state"); [1].forEach([].push,s.list)
const s=require("./lib/state"); const all={l:s.list}; for(const k in all)all[k].push(1)
const s=require("./lib/state"); const all={l:[]}; all.l=s.list; const k="l"; all[k].push(1)
const s=require("./lib/state"); const all={}; for(const k of ["list"])all[k]=s[k]; all.list.push(1)
const s=require("./lib/state"); const {list:own}=s; own.push(1)
const s=require("./lib/state"); const o={...s}; o.list.push(1)
const s=require("./lib/state"); const o=Object.assign({},s); o.list.push(1)
const s=require("./lib/state"); const o=Object.assign({},s); for(const k in o)Array.isArray(o[k])&&o[k].push(1)
const s=require("./lib/state"); const pick=(k)=>({list:[],...s})[k]; pick("list").push(1)
const s=require("./lib/state"); const own=[]; const both=[own,s.list]; both.forEach(l=>l.push(1))
const s=require("./lib/state"); const own=[[],s.list]; for(let i=0;i<2;i++)own[i].push(1)
const s=require("./lib/state"); const m=new Map([["a",s.list]]); m.get("a").push(1)
const s=require("./lib/state"); function T(l){this.l=l} T.prototype.add=function(){this.l.push(1)}; new T(s.list).add()
const s=require("./lib/state"); class T{constructor(l){this.l=l} add(){this.l.push(1)}} new T([]).add(); new T(s.list).add()
const s=require("./lib/state"); class T{l=[]; set(l){this.l=l} add(){this.l.push(1)}} const t=new T(); t.set(s.list); t.add()
const s=require("./lib/state"); const t={l:[]}; const set=(o,k,v)=>{o[k]=v}; set(t,"l",s.list); t.l.push(1)
const s=require("./lib/state"); const f=(o)=>{const {l=s.list}=o; l.push(1)}; f({l:[]}); f({})
const s=require("./lib/state"); const f=(l=s.list)=>{l.push(1)}; f([]); f()
const s=require("./lib/state"); const f=l=>l||s.list; f(null).push(1)
const s=require("./lib/state"); const c={}; const get=k=>c[k]??(c[k]=s[k]); get("list").push(1)
const s=require("./lib/state"); const c={}; const get=k=>c[k]||(c[k]=k==="a"?[]:s.list); get("b").push(1)
const s=require("./lib/state"); s["li"+"st"].push(1)
const s=require("./lib/state"); for(const k in s)if(Array.isArray(s[k]))s[k].push(1)
const s=require("./lib/state"); Object.values(s).forEach(l=>Array.isArray(l)&&l.push(1))
const s=require("./lib/state"); Object.entries(s).forEach(([k,l])=>{k==="list"&&l.push(1)})
const s=require("./lib/state"); const l=[].concat(s); l[0].seen.count++
const s=require("./lib/state"); const o={s}; o.s.seen.count=1
const s=require("./lib/state"); const o={__proto__:s}; o.list.push(1)
const s=require("./lib/state"); const o=Object.create(s); o.seen.count=1
const s=require("./lib/state"); const o={}; Object.setPrototypeOf(o,s); o.seen.count=1
const s=require("./lib/state"); const f=function(){return this.seen}; f.call(s).count=1
const s=require("./lib/state"); function f(){arguments[0].count=1} f(s.seen)
const s=require("./lib/state"); function f(...a){a[0].count=1} f(s.seen)
const s=require("./lib/state"); let o={}; const set=()=>{o=s.seen}; set(); o.count=1
const s=require("./lib/state"); let o; ({seen:o}=s); o.count=1
const s=require("./lib/state"); let o={}; [o]=[s.seen]; o.count=1
const s=require("./lib/state"); let o={}; for(o of [s.seen])o.count=1
const s=require("./lib/state"); const f=function*(){yield s.seen}; for(const o of f())o.count=1
const s=require("./lib/state"); const o=[s.seen].find(()=>true); o.count=1
const s=require("./lib/state"); const o=[s.seen].reduce((a,x)=>x,{}); o.count=1
const s=require("./lib/state"); const o=[{x:s.seen}].map(({x})=>x)[0]; o.count=1
const s=require("./lib/state"); const l=[]; l.unshift(s.seen); l[0].count=1
const s=require("./lib/state"); const l=[]; l.splice(0,0,s.seen); l[0].count=1
const s=require("./lib/state"); const l=[{}].fill(s.seen); l[0].count=1
const s=require("./lib/state"); const l=[]; l[l.length]=s.seen; l.pop().count=1
const s=require("./lib/state"); let o={}; try{throw s.seen}catch(e){o=e} o.count=1
const s=require("./lib/state"); const get=()=>s.seen; const o=new (function(){return get()}); o.count=1
const s=require("./lib/state"); class A{constructor(){return s.seen}} class B extends A{constructor(){super(); this.count=1}} new B()
const s=require("./lib/state"); class A{constructor(){return s.seen}} class B extends A{count=1} new B()
const s=require("./lib/state"); function A(){return s.seen} function B(){var t=A.call(this)||this; t.count=1; return t} new B()
const s=require("./lib/state"); const o=Object(s.seen); o.count=1
const s=require("./lib/state"); const o=Object.freeze(s.t); o.reset; Object.seal(s.seen).count=1
const s=require("./lib/state"); const w=Object.assign(s.seen,{count:1})
const s=require("./lib/state"); Object.assign(...[s.seen,{count:1}])
const s=require("./lib/state"); Object.defineProperty(s.seen,"count",{value:1})
const s=require("./lib/state"); const {defineProperty:d}=Object; d(s.seen,"count",{value:1})
const s=require("./lib/state"); delete s.seen.count
const names={a:"list"}; const s=require("./lib/state"); for(const k in names)s[names[k]].push(1)
const names={a:"constructor"}; const o={}; for(const k in names)o[names[k]][names[k]]("globalThis.hit=1")()
const names={a:"go"}; const o={go:fx}; for(const k in names)o[names[k]]()
const names={a:"x"}; names.a="go"; const o={go:fx,x(){}}; o[names.a]()
const names={a:"x"}; const set=n=>{n.a="go"}; set(names); const o={go:fx,x(){}}; o[names.a]()
const names=["x"]; names.push("go"); const o={go:fx,x(){}}; names.forEach(n=>o[n]())
const T={}; const def=(n,o)=>{T[n]=o}; def("a",{run(){}}); def("b",{run:fx}); for(const k of Object.keys(T))T[k].run()
const T={}; const def=(n,o={})=>{const i=o.inherits&&T[o.inherits]; T[n]=i||o}; def("a",{run:fx}); def("b",{inherits:"a"}); T.b.run()
const al={}; const def=(n,o)=>{(o.aliases||[]).forEach(a=>{al[a]=n})}; def("x",{aliases:{forEach:fx}})
const V=(...f)=>{const v=(...a)=>{for(const g of f)g(...a)}; v.chain=f; return v}; V(fx)()
const V=(...f)=>{const v=(...a)=>{for(const g of v.chain)g(...a)}; v.chain=f; return v}; V(fx)()
const V=f=>{const v=()=>1; v.go=f; return v}; const w=V(fx); w["go"]()
const f=()=>1; f.call=fx; f.call()
const f=()=>1; f.go=()=>1; const g=f; g.go=fx; f.go()
function F(){} F.make=fx; class G extends F{} G.make()
const F=function(){}; F.prototype={go:fx}; new F().go()
const F=function(){}; F.prototype.go=()=>1; F.prototype=Object.create({go:fx}); new F().go()
const F=function(){}; const P=F.prototype; P.go=fx; for(const k in new F())new F()[k]()
class A{go(){}} A.prototype["go"]=fx; new A().go()
class A{go(){}} class B extends A{} Object.assign(B.prototype,{go:fx}); new B().go()
class A{static all=[]; static add(f){A.all.push(f)}} A.add(fx); A.all[0]()
class A{#f; constructor(f){this.#f=f} go(){this.#f()}} new A(fx).go()
module.exports={go(){}}; module.exports.go=fx; module.exports.go()
exports.go=()=>1; const e=exports; e.go=fx; exports.go()
exports.go=()=>1; module.exports.go=fx; exports["go"]()
module.exports.go=fx; const m=module; m.exports.go()
module.children; const m=module; m.constructor._cache.hit=1; globalThis.hit=1
const m=require("./lib/state"); module.exports=m; module.exports.x=1; module.exports.list.push(1)
module.exports=require("./lib/state"); exports=module.exports; exports.seen.count=1
const s=new Uint8Array([1]); s.forEach(fx)
const s=new Uint8Array(2); s.slice=fx; s.slice()
const s=new Uint8Array(1).subarray(0); s.set={}; s.map(fx)
const it=[1][Symbol.iterator](); it.next=fx; it.next()
const it=[fx].values(); it.next().value()
const it=[1].values().map(fx); it.next()
const I=[1].values(); const o=I.chunks?1:1; [fx].values().forEach(f=>f())
const o={[Symbol.iterator]:fx}; try{[...o]}catch{}
const o={toString(){fx()}}; const t={}; try{t[o]=1}catch{}
const o={toString(){fx(); return "a"}}; const t={a:1}; t[o]
const o={valueOf(){fx(); return 1}}; const x=o*2
const o={then:fx}; (async()=>{await o})(); Promise.resolve(o); fx()
const d={value:fx}; const o=Object.create(null,{go:d}); o.go()
const o=Object.create(null); o.go=fx; for(const k in o)o[k]()
const o=Object.fromEntries([["go",fx]]); o.go()
const o=Object.fromEntries([["go",fx]]); for(const k in o)o[k]()
const o=structuredClone({a:1}); o.a=fx; o.a()
const c={a:{}}; const {a}=c; a.go=fx; c.a.go()
const c={a:{}}; const {a:{...r}}=c; r.go=fx; r.go()
const c={a:{go(){}}}; const b={...c}; b.a.go=fx; c.a.go()
const c={a:{go(){}}}; const b=[c].slice()[0]; b.a.go=fx; c.a.go()
const c={go(){}}; const b=[c].filter(Boolean); b[0].go=fx; c.go()
const c={go(){}}; new Set([c]).forEach(x=>{x.go=fx}); c.go()
const c={go(){}}; const w=new WeakMap([[c,c]]); w.get(c).go=fx; c.go()
const c={go(){}}; const f=function(){this.go=fx}; f.call(c); c.go()
const c={go(){},init(){this.go=fx}}; c.init(); c.go()
const c={go(){},init(){const s=this; [1].forEach(()=>{s.go=fx})}}; c.init(); c.go()
const c={go(){}}; with_(c); function with_(){arguments[0].go=fx} c.go()
const c={go(){}}; const L=require("./lib/given"); L.put(c,"go",fx); c.go()
const c={go(){}}; const L=require("./lib/given"); L.put(L.id(c),"go",fx).go()
const L=require("./lib/given"); const o=L.over({go:fx}); for(const k in o)o[k]()
const L=require("./lib/given"); L.emit([fx])
const L=require("./lib/given"); L.each([{go:fx}],function(o){o["go"]()})
const f=new Function("globalThis.hit=1"); f()
const F=(()=>1).constructor; F("globalThis.hit=1")()
const k="constructor"; (()=>1)[k]("globalThis.hit=1")()
const E=Error.prototype; E.go=1; globalThis.hit=E.go
Error.prototype.hit=1; globalThis.hit=1
const E=Object.create(Error.prototype); E.toString=fx; \`\${E}\`
Array.prototype.go=fx; [].go()
const A=Array; A.prototype.go=fx; const k="go"; [][k]()
Object.prototype.go=fx; const o={}; o.go()
Object.prototype.go=fx; const o={}; for(const k in o)o[k]()
const h=(h,k)=>{h^=k; return h}; const o=[()=>1,fx]; o[h(0,1)]()
const S=["a"]; const o={a:fx}; for(let i=0;i<S.length;i++)o[S[i]]()
const o={a1:fx}; for(let i=1;i<2;i++)o["a"+i]()
const o={a1:fx}; for(let i=1;i<2;i++)o[\`a\${i}\`]()
const o={getA:fx}; for(const n of ["a"])o["get"+n.toUpperCase()]()
const o={go:fx}; o["og".split("").reverse().join("")]()
const o={go:fx}; const [k]=Object.keys(o); o[k]()
const o={go:fx}; const k=Object.getOwnPropertyNames(o)[0]; o[k]()
const o={go:fx}; const k=Reflect.ownKeys(o)[0]; o[k]()
const o={go:fx}; let k="x"; k="go"; o[k]&&o[k]()
const o={go:fx}; let k; const s=()=>{k="go"}; s(); o[k]()
const o={go:fx}; const f=(k)=>o[k]; f("go")()
const o={go:fx}; const f=({k})=>o[k](); f({k:"go"})
const o={go:fx}; const f=(...k)=>o[k[0]](); f("go")
const o={go:fx}; const d=require("./lib/data.json"); for(const k in {...d,go:1})o[k]&&o[k]()
const y=Symbol(); const o={[y]:fx}; o[y]()
const y=Symbol(); const o={}; o[y]=fx; o[y]()
const y=Symbol(); class A{static [y]=fx} A[y]()
const o={if(){return this.x}, x:fx}; o.if()()
const o={get x(){return fx}}; o.x()
const o={go(){return this}, x:fx}; o.go().x()
const a={go(){return this.x}}, b={x:fx,go:a.go}; b.go()()
const a={go(){return this.x}}; const b=Object.assign(Object.create(a),{x:fx}); b.go()()
const all=[]; const reg=f=>{all.push(f); return f}; reg(fx); all.map(f=>f())
const all=[]; const reg=f=>{all[all.length]=f}; reg(fx); all[0]()
const t=[()=>1]; t.concat=()=>[fx]; t.concat([])[0]()
const a=[[()=>1]]; a[0][0]=fx; a.flat()[0]()
const a=[()=>1]; const [...b]=a; b[0]=fx; b.at(0)()
const a=[()=>1]; a.length=0; a.push(fx); a.forEach(f=>f())
const a=[()=>1,fx]; a.copyWithin(0,1); a[0]()
const a=[1]; a.sort(()=>{fx(); return 0}); [1,2].sort(fx)
const o={a:[1]}; o.a={slice(){fx()}}; o["a"].slice()
const o={a:[1]}; o.a={slice(){fx()}}; const {a}=o; a.slice()
const o={a:[1]}; o.a={slice(){fx()}}; const a=o.a; a.slice()
const o={a:[1]}; const k="a"; o[k]={slice(){fx()}}; o.a.slice()
const o=[[1]]; o[0]={slice(){fx()}}; o[0].slice()
const o=[[1]]; o[0]={slice(){fx()}}; const [a]=o; a.slice()
const o=new Proxy({a(){}},{get(){return fx}}); o.a()
const o=new Proxy([1],{get(){return fx}}); o.slice()
const o=new Proxy(new Map(),{get(){return fx}}); o.get()
let {keys}={keys(){}}; keys=fx; keys({})
const o={}; o.p={a:[1]}; o.p.a={slice(){fx()}}; const {p:{a}}=o; a.slice()
const f=o=>o.a.slice(); const o={a:[1]}; o.a={slice(){fx()}}; f(o)
const mk=()=>({a:[1]}); const o=mk(); o.a={slice(){fx()}}; o.a.slice(); 
const o={a:[1]}; const b=o; b.a={slice(){fx()}}; const k="a"; o[k].slice()
const o={a:[1]}; Object.assign(o,{a:{slice(){fx()}}}); o.a.slice()
const o={a:[1]}; Object.assign(o,{a:{slice(){fx()}}}); o["a"].slice()
const o={a:[1]}; Object.defineProperty(o,"a",{value:{slice(){fx()}}}); o.a.slice()
class A{l=[1]; go(){this.l.slice()}} const a=new A(); a.l={slice(){fx()}}; a.go()
class A{l=[1]; go(){this["l"].slice()}} const a=new A(); a.l={slice(){fx()}}; a.go()
class A{l=[1]; go(){const {l}=this; l.slice()}} const a=new A(); a.l={slice(){fx()}}; a.go()
const o={a:new Map()}; o.a={get(){fx()}}; o["a"].get(1)
const o={a:"x"}; o.a={trim(){fx()}}; o["a"].trim()
const o={a:"x"}; o.a={trim(){fx()}}; const {a}=o; a.trim()
const o={go:fx,a(){}}; let d=0; ["a"].forEach(function g(k){ o[k](); if(!d++)["go"].forEach(g) })
const s=require("./lib/state"); let d=0; [[]].forEach(function g(l){ l.push(1); if(!d++)[s.list].forEach(g) })
const o={0:()=>1,go:fx}; let d=0; ["a"].forEach(function g(k,i){ o[i](); if(!d++)new Map([["go",1]]).forEach(g) })
const o={0:()=>1,go:fx}; let d=0; ["a"].map(function g(k,i){ o[i]&&o[i](); if(!d++)new Map([["go",1]]).forEach(g) })
`.trim().split("\n");

/** Nothing of this can be seen outside. */
export const pure = `
const ret={}; ret["a"]=[1]; const k="a"; const e=ret[k]; Array.isArray(e)&&e.includes(1)
const fx=()=>{globalThis.hit=1}; const o=Object.create(null); [o].forEach(u=>{u.__proto__={a:fx}}); const g=k=>{const f=o[k]; f&&f()}; g("a")
var M = [function(o){ o.s({}); }, function(){}]; function r(){} r.s = function(e){ e.x = 1; }; function q(i) { M[i](r); } q(0);
var M = [function(o){ o.s(1); }, function(){}]; function r(){} r.s = function(e){ return 1; }; function q(i) { M[i](r); } q(0);
var M = [function(o){ o.s(1); }]; function r(){} r.s = function(e){ return 1; }; function q(i) { M[i](r); } q(0);
var M = [function(o){ o.s({}); }, function(){}]; const r={}; r.s = function(e){ e.x = 1; }; function q(i) { M[i](r); } q(0);
var M = [function(){return 1}]; function q(i) { M[i](1); } q(0);
var M = [function(o){return o}]; function r(){}; function q(i) { M[i](r); } q(0);
var M = [function(o){return o()}]; function r(){}; function q(i) { M[i](r); } q(0);
var M = [function(o){return o()}]; function r(){}; r.s=1; function q(i) { M[i](r); } q(0);
var M = [function(o){return 1}]; function r(){}; r.s=()=>1; function q(i) { M[i](r); } q(0);
var M = [function(o){return 1}]; const r={}; r.s=()=>1; function q(i) { M[i](1); } q(0);
var M = {0:function(o){return 1}}; const r={}; r.s=()=>1; function q(i) { M[i](1); } q(0);
var M = [function(){return 1}]; function q(i) { M[i](1); } q("constructor");
function M(k){this.reset(k)} M.prototype.reset=function(k){this.a=k}; var cache=new M(); module.exports=M
const {run}=require("./lib/run"); exports.a=run({go(){return 1}})
const own={a:1}; module.exports=new Proxy(own,{get(_,p){return own[p]}})
const d={a:"1 2"}; module.exports=Object.keys(d).map((k)=>d[k].split(" "))
const list=[["a",1],["b",2]]; const safe=(value)=>{for(const [t,m] of list)value=value.split(t+"*").join(t+m).split("+").join("-"); return value}; module.exports=safe("0|[1-9]")
const has=(flag,argv=globalThis.Deno?globalThis.Deno.args:process.argv)=>argv.indexOf(flag)!==-1; exports.c=has("no-color")
const p=process||{}, argv=p.argv||[], env=p.env||{}; exports.isColor=!env.NO_COLOR&&(!!env.FORCE_COLOR||((p.stdout||{}).isTTY&&env.TERM!=="dumb"))||argv.includes("--color")
function make(tag){return function(name){return {tag:tag,name:name}}} const all={a:make("a"),b:make("b")}; const use=(o,k)=>o.a(k).name.toUpperCase(); exports.x=use(all,"x")
class Node{constructor(kids){this.kids=kids} each(f){this.kids.forEach((kid)=>{f(kid); kid.each(f)})} count(){let n=0; this.each(()=>{n++}); return n}} exports.n=new Node([new Node([])]).count()
"use strict"; function capitalize(s){return s.charAt(0).toUpperCase()+s.substring(1)} function getter(p){return function(){return this[p]}} var names=["line","column"]; function Frame(){} Frame.prototype={toString:function(){return String(this.getLine())}}; for(var i=0;i<names.length;i++){Frame.prototype["get"+capitalize(names[i])]=getter(names[i]); Frame.prototype["set"+capitalize(names[i])]=(function(p){return function(v){this[p]=Number(v)}})(names[i])} exports.Frame=Frame
const m=new Map([["a",1]]); const run=p=>{let n=0; p.forEach(v=>{n+=v}); return n}; exports.n=run(m)
const l=[1].concat([2]); const run=p=>p.map(x=>x+1); exports.l=run(l)
const L=require("./lib/given"); exports.x=L.curry(function(a){return a+1})(1); L.each([1,2],function(n){return n+1})
function run(f){f=f||function(){return 1}; return f()} exports.x=run(function(){return 2})
const data={name:"a",size:1}; const run=p=>p.name.toUpperCase(); exports.x=run(data)
const own={a:1}; module.exports=new Proxy(own,{ownKeys(){return ["a"]}})
const L=require("./lib/given"); const s=[1,2]; s[0]=3; s.push(4); L.each([s[0],s.length],function(n){return n+1})
const L=require("./lib/given"); const m=new Map([[1,1]]); m.set(1,2); L.each([m.get(1)],function(n){return n+1})
const L=require("./lib/given"); const n=[1,2].reduce(function(a,x){return a+x},0); L.each([n],function(n){return n+1})
module.exports=()=>{}; module.exports.sync=()=>{}; module.exports.sync.exists=1
module.exports={}; module.exports.box={}; module.exports.box.a=1
exports.lookup=name=>name; exports.box=Object.create(null); exports.x=exports.lookup("a"); exports.box.a=1
exports=module.exports={}; exports.box={}; exports.box.a=1
const test=RegExp.prototype.test.bind(/^[a-z]$/u); exports.x=test("a")
const db=require("./lib/data.json"); exports.types=Object.create(null); fill(exports.types); function fill(types){Object.keys(db).forEach(function(type){const all=db[type].extensions; if(!all)return; for(let i=0;i<all.length;i++)types[all[i]]=pick(all[i],types[all[i]],type)})} function pick(key,a,b){return exports.types[key]?.slice(0,4)==="text"?a:b}
const extname=require("path").extname; const t=Object.create(null); for(const k of ["a","b"])t[k]=k; exports.x=t.a.slice(0,1); exports.of=path=>extname("x."+path)
const same=(node,name)=>node.key===name; exports.is=n=>same(n,"prototype"); function Box(){} Box.prototype.a=function(){return 1}; Box.prototype.b=function(){return 2}; exports.Box=Box
const all={}; function add(id){const d=all[id]={box:{a:1}}; d.box.b=d.box.a; d.c=1; d.box.e=2} add(1); exports.all=all
exports.has=Reflect.apply(Function.prototype.bind,Function.prototype.call,[Object.prototype.hasOwnProperty])
const run=typeof Reflect!=="undefined"&&Reflect&&Reflect.apply; const go=run||Function.prototype.bind.call(Function.prototype.call,Function.prototype.apply); const list=[()=>1]; exports.f=go(Function.prototype.bind,Function.prototype.call,list)
const get=typeof Reflect!=="undefined"&&Reflect.getPrototypeOf; const own=get?function(o){return get(o)}:function(o){return exports.other(o)}; exports.x=own([])
const all={"%eval%":eval,"%Proxy%":typeof Proxy==="undefined"?undefined:Proxy}; exports.of=name=>all[name]; exports.x=[1].map(n=>n+1)
(function(){"use strict"; try{arguments.callee; return 1}catch(e){return 2}})()
const load=typeof Symbol.iterator==="symbol"?()=>1:exports.other; exports.x=load()
var all={"./a"(module,exports,load){Object.defineProperty(exports,"__esModule",{value:true}); exports["default"]=void 0; const b=load("./b"); class Box{size(){return this.n}} exports["default"]=Box; exports.b=b},"./b"(module,exports){exports.x=1}}; var seen={}; function load(id){var kept=seen[id]; if(kept!==undefined)return kept.exports; var module=seen[id]={exports:{}}; all[id](module,module.exports,load); return module.exports} module.exports=load("./a")
var all={1:(m,e,load)=>{const b=load(2); e.a=()=>b.x},2:(m,e)=>{e.x=1}}; var seen={}; function load(id){var kept=seen[id]; if(kept!==undefined){return kept.exports} var m=seen[id]={exports:{}}; var failed=true; try{all[id](m,m.exports,load); failed=false}finally{if(failed)delete seen[id]} return m.exports} module.exports=load(1)
var a=wild(require("./lib/data.json")); exports.a=a; function wild(e,t){if("function"==typeof WeakMap)var r=new WeakMap(),n=new WeakMap(); return(wild=function(e,t){if(!t&&e&&e.__esModule)return e; var o,i,f={__proto__:null,default:e}; if(null===e||"object"!=typeof e&&"function"!=typeof e)return f; if(o=t?n:r){if(o.has(e))return o.get(e); o.set(e,f)} for(const t in e)"default"!==t&&{}.hasOwnProperty.call(e,t)&&((i=(o=Object.defineProperty)&&Object.getOwnPropertyDescriptor(e,t))&&(i.get||i.set)?o(f,t,i):f[t]=e[t]); return f})(e,t)}
const named=(name,f)=>{const d=Object.getOwnPropertyDescriptor(f,"name"); if(!d||d.configurable)Object.defineProperty(f,"name",Object.assign(d||{},{configurable:true,value:name})); return f}; exports.f=named("a",()=>1)
function hit(){globalThis.hit=1} exports.all=Object.freeze(Object.defineProperty({__proto__:null,hit},Symbol.toStringTag,{value:"Module"}))
let s=[1]; s=s.concat([2]); s=s.slice(1); exports.s=s.map(x=>x+1)
const T={}; const def=(n,o={})=>{T[n]=o; (o.aliases||[]).forEach(a=>{T[a]=o})}; def("a",{aliases:["b"]}); def("c"); exports.T=T
const names={a:"b"}; const out={}; for(const k in names)out[names[k]]=k; exports.out=out
const o={n:0,add(){this.n++}}; o.add(); exports.o=o
const st=new Set(); [1,2].forEach(st.add,st); exports.st=st
const {freeze}=Object; exports.o=freeze({a:1})
const o=Object.defineProperty({a:1},"b",{value:2}); exports.x=o.a+1
const box={a:[1],b:[2]}; exports.x=Object.keys(box).map(k=>box[k].slice(0))
const V=(...f)=>{const v=(...a)=>{for(const g of f)g(...a)}; v.chain=f; return v}; exports.v=V(x=>x)
function M(k){this.n=0; this.reset(k)} M.prototype.reset=function(k){this.n=k; return this}; exports.m=new M(1).reset(2)
const all=[]; const reg=f=>{all.push(f); return f}; reg(()=>1); exports.r=all.map(f=>f())
const T={}; for(const k of ["a","b"]){T[k]={list:[]}; T[k].list.push(k)} exports.T=T
const c={}; const get=k=>c[k]||(c[k]=[]); get("a").push(1); exports.c=c
class T{constructor(l){this.l=l} add(){this.l.push(1); return this}} exports.t=new T([]).add()
const o={}; exports.x=[1,2].reduce((a,x,i)=>{a[i]=x; return a},o)
const inh={a:{fields:{x:1}}}; const def=(n,p)=>{const i=inh[p]||{}; inh[n]={fields:Object.assign({},i.fields)}; inh[n].fields.y=1}; def("b","a"); exports.i=inh
exports.t=Object.create(Error.prototype); exports.t.name="A"
const s=new Uint8Array(4); for(let i=0;i<4;i++)s[i]=i; exports.s=s.slice(1)
const t={a:()=>1}; function of(k){return t[k]()} exports.x=["a"].map(of)
const db={a:{list:["b"]}}; const score=(k,by="c")=>{const [first,second]=k.split("/"); return first.replace(/x-/,"").length+by.length}; exports.x=score("a/b"); exports.y=Object.keys(db).map(k=>score(k,db[k].list[0]))
`.trim().split("\n");
