---
layout: home
hero:
  name: pure-program
  text: Correctness for TypeScript
  tagline: Checks types, unsafe code, and side effects with one command.
  actions:
    - theme: brand
      text: Getting started
      link: /guide/getting-started
    - theme: alt
      text: Rules
      link: /correctness/
features:
  - title: Unsafe code
    details: Reports type assertions, incorrect type guards, and other code that TypeScript accepts without checking.
    link: /correctness/
  - title: Side effects
    details: A function tagged @pure cannot have side effects, throw, or depend on mutable state. The check follows every call.
    link: /guide/pure-functions
  - title: Speed
    details: Written in Rust. Checks a project of 1,000 files in about two seconds on four cores.
    link: /reference/performance
  - title: Standard TypeScript
    details: Tags are comments. There is no runtime library and no change to the build.
    link: /guide/tags
---
