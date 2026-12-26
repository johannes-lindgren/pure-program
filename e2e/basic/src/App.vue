<script setup lang="ts">
import { submit, type Form } from "./parts/form";
import { classOf, idOf } from "./parts/names";

const props = defineProps<{ name: string }>();
const form: Form = { name: "a" };
/** @pure */
const label = () => `${classOf(props.name)} ${idOf()}`;
</script>

<template>
  <p :class="label()">{{ nam }}</p>
  <button @click="submit({ ...form, name: 'b' })">Submit</button>
</template>
