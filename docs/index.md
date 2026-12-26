---
layout: home
hero:
  name: pure-program
  text: Correctness for TypeScript
  tagline: Types that are true at run time, and functions without hidden side effects. Your code stays ordinary TypeScript.
  actions:
    - theme: brand
      text: Getting started
      link: /guide/getting-started
    - theme: alt
      text: What it finds
      link: /correctness/
features:
  - title: Closes the holes in the type system
    details: What TypeScript only believes, such as value as User or a wrong type guard, is an error.
    link: /correctness/
  - title: Shows hidden side effects
    details: A function with the tag @pure, and everything that it calls, has no side effects, does not throw, and does not depend on something that changes.
    link: /guide/pure-functions
  - title: One fast command
    details: Type errors, unsafe code and side effects in one run, written in Rust. About a thirtieth of the time of tsc and ESLint together.
    link: /guide/checking
  - title: Nothing to import
    details: Tags are ordinary comments. Nothing is added to the compiled code, and there is no new compiler.
    link: /guide/tags
---
