import { describe, expect, test } from "vitest";
import { reasonsFor } from "./required.js";

/** Code that must be reported, and code that must not. */
const cases: Record<string, { reported: Record<string, string>; fine: Record<string, string> }> = {
  "a change that runs without a call": {
    reported: {
      "base": "type I={n:string}; let cur:I={n:\"a\"};\nclass A{x=(cur.n=\"b\")} /** @effects log, throws, readsMutable, dom */ export const f=(i:I)=>{cur=i;new A()};",
      "new in field": "type I={n:string}; let cur:I={n:\"a\"};\nclass B{constructor(){cur.n=\"b\"}} class A{x=new B()} /** @effects log, throws, readsMutable, dom */ export const f=(i:I)=>{cur=i;new A()};",
      "tagged in field": "type I={n:string}; let cur:I={n:\"a\"};\nconst t=(q:TemplateStringsArray)=>{cur.n=\"b\"}; class A{x=t``} /** @effects log, throws, readsMutable, dom */ export const f=(i:I)=>{cur=i;new A()};",
      "getter in field": "type I={n:string}; let cur:I={n:\"a\"};\nconst g={get z(){cur.n=\"b\";return 1}}; class A{x=g.z} /** @effects log, throws, readsMutable, dom */ export const f=(i:I)=>{cur=i;new A()};",
      "toString in field": "type I={n:string}; let cur:I={n:\"a\"};\nconst g={toString(){cur.n=\"b\";return \"\"}}; class A{x=`${g}`} /** @effects log, throws, readsMutable, dom */ export const f=(i:I)=>{cur=i;new A()};",
      "getter called": "type I={n:string}; let cur:I={n:\"a\"};\nconst g={get z(){cur.n=\"b\";return 1}}; /** @effects log, throws, readsMutable, dom */ export const f=(i:I)=>{cur=i;return g.z};",
      "toString called": "type I={n:string}; let cur:I={n:\"a\"};\nconst g={toString(){cur.n=\"b\";return \"\"}}; /** @effects log, throws, readsMutable, dom */ export const f=(i:I)=>{cur=i;return `${g}`};",
      "iterator": "type I={n:string}; let cur:I={n:\"a\"};\nconst g={*[Symbol.iterator](){cur.n=\"b\";yield 1}}; /** @effects log, throws, readsMutable, dom */ export const f=(i:I)=>{cur=i;return [...g]};",
      "computed key": "type I={n:string}; let cur:I={n:\"a\"};\nconst g=()=>{cur.n=\"b\";return \"a\"}; /** @effects log, throws, readsMutable, dom */ export const f=(i:I)=>{cur=i;return {[g()]:1}};",
      "static": "type I={n:string}; let cur:I={n:\"a\"};\nconst g=()=>{cur.n=\"b\";return \"a\"}; /** @effects log, throws, readsMutable, dom */ export const f=(i:I)=>{cur=i;return class{static x=g()}};",
      "static block": "type I={n:string}; let cur:I={n:\"a\"};\n/** @effects log, throws, readsMutable, dom */ export const f=(i:I)=>{return class{static{i.n=\"b\"}}};",
      "setter": "type I={n:string}; let cur:I={n:\"a\"};\nconst g={set z(v:number){cur.n=\"b\"}}; /** @effects log, throws, readsMutable, dom */ export const f=(i:I)=>{cur=i;g.z=1};",
      "destruct": "type I={n:string}; let cur:I={n:\"a\"};\nconst g={get z(){cur.n=\"b\";return 1}}; /** @effects log, throws, readsMutable, dom */ export const f=(i:I)=>{cur=i;const {z}=g;return z};",
      "instanceof": "type I={n:string}; let cur:I={n:\"a\"};\nclass A{static [Symbol.hasInstance](v:unknown){(v as I).n=\"b\";return true}} /** @effects log, throws, readsMutable, dom */ export const f=(i:I)=>i instanceof A;",
      "alias destruct": "type I={n:string}; let cur:I={n:\"a\"};\n/** @effects log, throws, readsMutable, dom */ export const f=(i:I)=>{const l=[i];[l[0]!.n]=[\"b\"]};",
      "for target": "type I={n:string}; let cur:I={n:\"a\"};\n/** @effects log, throws, readsMutable, dom */ export const f=(i:I)=>{for(i.n of [\"b\"]);};",
      "assign": "type I={n:string}; let cur:I={n:\"a\"};\n/** @effects log, throws, readsMutable, dom */ export const f=(i:I)=>Object.assign(i,{n:\"b\"});",
      "reflect": "type I={n:string}; let cur:I={n:\"a\"};\n/** @effects log, throws, readsMutable, dom */ export const f=(i:I)=>Reflect.set(i,\"n\",\"b\");",
      "generator": "type I={n:string}; let cur:I={n:\"a\"};\nfunction* g(i:I){i.n=\"b\";yield 1} /** @effects log, throws, readsMutable, dom */ export const f=(i:I)=>[...g(i)];",
      "param of ctor": "type I={n:string}; let cur:I={n:\"a\"};\nclass A{constructor(public i:I){} m(){this.i.n=\"b\"}} /** @effects log, throws, readsMutable, dom */ export const f=(i:I)=>{new A(i).m()};",
      "extends field": "type I={n:string}; let cur:I={n:\"a\"};\nclass B{constructor(){cur.n=\"b\"}} class C{y=new B()} class A extends C{} /** @effects log, throws, readsMutable, dom */ export const f=(i:I)=>{cur=i;new A()};",
      "delete": "type I={n:string}; let cur:I={n:\"a\"};\n/** @effects log, throws, readsMutable, dom */ export const f=(i:{n?:string})=>{delete i.n};",
      "rest": "type I={n:string}; let cur:I={n:\"a\"};\n/** @effects log, throws, readsMutable, dom */ export const f=(...l:I[])=>{l[0]!.n=\"b\"};",
      "sort copy inner": "type I={n:string}; let cur:I={n:\"a\"};\n/** @effects log, throws, readsMutable, dom */ export const f=(l:I[])=>{[...l][0]!.n=\"b\"};",
      "spread inner": "type I={n:string}; let cur:I={n:\"a\"};\n/** @effects log, throws, readsMutable, dom */ export const f=(l:{a:I})=>{({...l}).a.n=\"b\"};",
    },
    fine: {
      "1": "type I={n:string}; let cur:I={n:\"a\"};\nclass A{x=new Map<string,string>()} /** @effects log, throws, readsMutable, dom */ export const f=(i:I)=>{return new A()};",
      "2": "type I={n:string}; let cur:I={n:\"a\"};\nclass A{x=[1];y=1+1} /** @effects log, throws, readsMutable, dom */ export const f=(i:I)=>new A();",
    },
  },
  "an error between a promise and its await": {
    reported: {
      "0": "const load=async()=>{throw new Error(\"x\")}; const o={toString():string{throw new Error(\"y\")}, valueOf():number{throw new Error(\"z\")}}; declare const b:bigint;\n/** @effects sideEffect, log, readsMutable */ export const f=async()=>{const p=load(); await load(); try{await p}catch{}};",
      "template": "const load=async()=>{throw new Error(\"x\")}; const o={toString():string{throw new Error(\"y\")}, valueOf():number{throw new Error(\"z\")}}; declare const b:bigint;\n/** @effects sideEffect, log, readsMutable */ export const f=async()=>{const p=load(); try{ const s=`${o}`; await p }catch{}};",
      "plus": "const load=async()=>{throw new Error(\"x\")}; const o={toString():string{throw new Error(\"y\")}, valueOf():number{throw new Error(\"z\")}}; declare const b:bigint;\n/** @effects sideEffect, log, readsMutable */ export const f=async()=>{const p=load(); try{ const s=+o; await p }catch{}};",
      "plus text": "const load=async()=>{throw new Error(\"x\")}; const o={toString():string{throw new Error(\"y\")}, valueOf():number{throw new Error(\"z\")}}; declare const b:bigint;\n/** @effects sideEffect, log, readsMutable */ export const f=async()=>{const p=load(); try{ const s=\"\"+o; await p }catch{}};",
      "key": "const load=async()=>{throw new Error(\"x\")}; const o={toString():string{throw new Error(\"y\")}, valueOf():number{throw new Error(\"z\")}}; declare const b:bigint;\n/** @effects sideEffect, log, readsMutable */ export const f=async()=>{const p=load(); try{ const s={[o as unknown as string]:1}; await p }catch{}};",
    },
    fine: {
      "1": "const load=async()=>{throw new Error(\"x\")}; const o={toString():string{throw new Error(\"y\")}, valueOf():number{throw new Error(\"z\")}}; declare const b:bigint;\n/** @effects sideEffect, log, readsMutable */ export const f=async()=>{const p=load(); try{ const s=1+1; await p }catch{}};",
      "2": "const load=async()=>{throw new Error(\"x\")}; const o={toString():string{throw new Error(\"y\")}, valueOf():number{throw new Error(\"z\")}}; declare const b:bigint;\n/** @effects sideEffect, log, readsMutable */ export const f=async()=>{const p=load(); try{ const s=`a${1}`; await p }catch{}};",
    },
  },
  "a hidden function that gets the argument": {
    reported: {
      "setter": "type I={n:string}; type W={z:I};\nconst o={set z(v:I){v.n=\"b\"}}; /** @effects log, throws, readsMutable, dom */ export const f=(i:I)=>{o.z=i};",
      "class setter": "type I={n:string}; type W={z:I};\nclass A{set z(v:I){v.n=\"b\"}} /** @effects log, throws, readsMutable, dom */ export const f=(i:I)=>{new A().z=i};",
      "assign setter": "type I={n:string}; type W={z:I};\nconst o={set z(v:I){v.n=\"b\"}}; /** @effects log, throws, readsMutable, dom */ export const f=(i:I)=>{Object.assign(o,{z:i})};",
      "for setter": "type I={n:string}; type W={z:I};\nconst o={set z(v:I){v.n=\"b\"}}; /** @effects log, throws, readsMutable, dom */ export const f=(i:I)=>{for(o.z of [i]);};",
      "destruct setter": "type I={n:string}; type W={z:I};\nconst o={set z(v:I){v.n=\"b\"}}; /** @effects log, throws, readsMutable, dom */ export const f=(i:I)=>{[o.z]=[i]};",
      "tag": "type I={n:string}; type W={z:I};\nconst t=(q:TemplateStringsArray,v:I)=>{v.n='b'}; /** @effects log, throws, readsMutable, dom */ export const f=(i:I)=>t`${i}`;",
      "getter of i": "type I={n:string}; type W={z:I};\nclass A{n=\"\";get z(){this.n=\"b\";return 1}} /** @effects log, throws, readsMutable, dom */ export const f=(i:A)=>i.z;",
      "toString of i": "type I={n:string}; type W={z:I};\nclass A{n='';toString(){this.n='b';return ''}} /** @effects log, throws, readsMutable, dom */ export const f=(i:A)=>`${i}`;",
      "iterator of i": "type I={n:string}; type W={z:I};\nclass A{n=\"\";*[Symbol.iterator](){this.n=\"b\";yield 1}} /** @effects log, throws, readsMutable, dom */ export const f=(i:A)=>[...i];",
      "next": "type I={n:string}; type W={z:I};\n/** @effects log, throws, readsMutable, dom */ export const f=(i:Iterator<number>)=>i.next();",
      "spread iterator": "type I={n:string}; type W={z:I};\n/** @effects log, throws, readsMutable, dom */ export const f=(i:IterableIterator<number>)=>[...i];",
      "hasInstance pure": "type I={n:string}; type W={z:I};\nclass A{static [Symbol.hasInstance](v:unknown){(v as I).n=\"b\";return true}} /** @pure */ export const f=(i:I)=>i instanceof A;",
    },
    fine: {
      "instanceof": "type I={n:string}; type W={z:I};\nclass A{} /** @effects log, throws, readsMutable, dom */ export const f=(i:I)=>i instanceof A || i instanceof Map;",
    },
  },
  "an iterator that is used up": {
    reported: {
      "shared iterator": "type I={n:string};\nconst it=[1].values(); /** @pure */ export const f=()=>[...it];",
      "shared next": "type I={n:string};\nconst it=[1].values(); /** @pure */ export const f=()=>it.next();",
      "shared generator": "type I={n:string};\nfunction* g(){yield 1} const it=g(); /** @pure */ export const f=()=>[...it];",
      "for of": "type I={n:string};\nconst it=new Map([[1,2]]).entries(); /** @pure */ export const f=()=>{for(const a of it)return a;return 0};",
      "Array.from": "type I={n:string};\nconst it=[1].values(); /** @pure */ export const f=()=>Array.from(it);",
      "new Set": "type I={n:string};\nconst it=[1].values(); /** @pure */ export const f=()=>new Set(it);",
      "destruct": "type I={n:string};\nconst it=[1].values(); /** @pure */ export const f=()=>{const [a]=it;return a};",
      "yield*": "type I={n:string};\nconst it=[1].values(); /** @pure */ export function* f(){yield* it};",
      "spread arg": "type I={n:string};\nconst it=[1].values(); /** @pure */ export const f=()=>Math.max(...it);",
      "matchAll": "type I={n:string};\nconst it=\"a\".matchAll(/a/g); /** @pure */ export const f=()=>[...it].length;",
      "iterator helper": "type I={n:string};\nconst it=[1].values(); /** @pure */ export const f=()=>it.toArray();",
      "param": "type I={n:string};\n/** @effects log, throws, readsMutable, dom */ export const f=(i:Generator<number>)=>[...i];",
      "nested": "type I={n:string};\nconst o={it:[1].values()}; /** @pure */ export const f=()=>[...o.it];",
      "fromEntries": "type I={n:string};\nconst it=new Map([[\"a\",1]]).entries(); /** @pure */ export const f=()=>Object.fromEntries(it);",
      "hasInstance": "class A{static [Symbol.hasInstance](v:{n:string}){v.n=\"b\";return true}} /** @effects log, throws, readsMutable, dom */ export const f=(i:{n:string})=>{return i instanceof A};",
      "concat map": "type I={n:string};\nconst it=[1].values(); /** @pure */ export const f=()=>new Map([[1,2]].concat([...it].map(x=>[x,x])));",
      "assigned": "type I={n:string};\nconst it=[1].values(); /** @pure */ export const f=()=>{let a=0;[a]=it;return a};",
      "reflect.set": "type I={n:string};\nconst o={set z(v:I){v.n=\"b\"}}; /** @effects log, throws, readsMutable, dom */ export const f=(i:I)=>{Reflect.set(o,\"z\",i)};",
    },
    fine: {
      "1": "type I={n:string};\n/** @pure */ export const f=(m:Map<number,number>)=>[...m.values()];",
      "2": "type I={n:string};\nconst m=new Set([1] as const); const l=[1,2] as const; /** @pure */ export const f=()=>[...l];",
      "3": "type I={n:string};\n/** @pure */ export const f=(s:string)=>{const it=s.matchAll(/a/g);return [...it].length};",
      "4": "type I={n:string};\n/** @pure */ export const f=(l:Iterable<number>)=>[...l];",
      "5": "type I={n:string};\n/** @pure */ export const f=(l:readonly number[])=>{for(const [i,x] of l.entries())if(i)return x;return 0};",
      "own generator": "type I={n:string};\nfunction* g(){yield 1} /** @pure */ export const f=()=>[...g()];",
      "own gen var": "type I={n:string};\nfunction* g(){yield 1} /** @pure */ export const f=()=>{const i=g();const [a]=i;return [a,...i]};",
      "entries for": "type I={n:string};\n/** @pure */ export const f=(o:Map<string,number>)=>{let n=0;for(const [,v] of o.entries())n+=v;return n};",
      "yield star": "type I={n:string};\nfunction* g():Generator<number>{yield 1;yield* g()} /** @pure */ export const f=()=>[...g()].length;",
      "helper": "type I={n:string};\nconst h=(i:Iterable<number>)=>[...i]; /** @pure */ export const f=(m:Map<number,number>)=>h(m.keys());",
      "string": "type I={n:string};\n/** @pure */ export const f=(l:string)=>Array.from(l.matchAll(/a/g),m=>m[0]);",
      "class gen": "type I={n:string};\nclass T{*w(){yield 1} *a():Generator<number>{yield* this.w()}} /** @pure */ export const f=()=>[...new T().a()];",
      "async gen": "type I={n:string};\nasync function* g(){yield 1} /** @pure */ export const f=async()=>{let n=0;for await(const a of g())n+=a;return n};",
      "cond": "type I={n:string};\n/** @pure */ export const f=(m:Map<number,number>,k:boolean)=>[...(k?m.keys():m.values())];",
      "iterable class": "type I={n:string};\nclass L{constructor(private i:number[]){} [Symbol.iterator](){return this.i.values()}} /** @pure */ export const f=()=>[...new L([1])];",
      "gen param": "type I={n:string};\nconst h=function*(i:Iterable<number>){for(const a of i)yield a+1}; /** @pure */ export const f=(l:number[])=>[...h(h(l))];",
      "fn returns it": "type I={n:string};\nconst h=(m:Map<number,number>)=>m.keys(); /** @pure */ export const f=(m:Map<number,number>)=>[...h(m)];",
    },
  },
};

describe.each(Object.entries(cases))("%s", (_, { reported, fine }) => {
  test.each(Object.entries(reported))("reported: %s", (_, code) => expect(reasonsFor(code)).not.toEqual([]));
  test.each(Object.entries(fine))("fine: %s", (_, code) => expect(reasonsFor(code)).toEqual([]));
});
