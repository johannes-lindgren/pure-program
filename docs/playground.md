---
description: Edit TypeScript code in the browser, and see what pure-program reports
sidebar: false
aside: false
---

<script setup>
import Playground from "./.vitepress/playground/Playground.vue";
</script>

# Playground

Edit the code, or choose another example. pure-program checks it again after each change.

<Playground />

The checker runs in your browser, and your code is not sent to a server. It is the same program as the command, compiled to [WebAssembly](./guide/webassembly.md).

All [rules](./correctness/index.md) are enabled, including [`pure-modules`](./guide/pure-modules.md), and the platform is a browser. The code can import [base64-js](https://www.npmjs.com/package/base64-js), [currency-codes](https://www.npmjs.com/package/currency-codes), and [PureParse](https://www.npmjs.com/package/pure-parse). The checker reads the code of these libraries, as it does in a project.
