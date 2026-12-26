<script setup lang="ts">
import type { Animal } from "./animals";

const props = defineProps<{ animals: Animal[] }>();

const add = () => {
  props.animals.push({ name: "Tom" });
};
</script>

<template><button @click="add">Add</button></template>
