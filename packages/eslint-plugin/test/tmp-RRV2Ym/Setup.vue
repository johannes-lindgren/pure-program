<template><p>{{ now }}</p></template>
<script setup lang="ts" generic="T extends Array<string>">
import { one } from "./pure"; const now = Date.now() + one;
</script>
<style>p { color: red }</style>