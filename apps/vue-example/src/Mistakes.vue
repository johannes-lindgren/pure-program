<script setup lang="ts">
import { computed, ref } from "vue";

// Each computed property here is a mistake that the rule reports.

const props = defineProps<{ names: string[] }>();

const count = ref(0);
let clicks = 0;

const click = () => {
  clicks++;
  count.value++;
};

// Vue does not know when `clicks` changes, so this stays "0 clicks".
const label = computed(() => `${clicks} clicks`);

// The same, through a function.
const isEven = () => clicks % 2 === 0;
const parity = computed(() => (isEven() ? "even" : "odd"));

// The time changes, but this does not.
const time = computed(() => `${count.value} at ${new Date().toLocaleTimeString()}`);

// Sorts the array of the parent component.
const sorted = computed(() => props.names.sort());

// Changes another value.
const doubled = computed(() => {
  clicks = 0;
  return count.value * 2;
});
</script>

<template>
  <section>
    <h2>Mistakes</h2>
    <button @click="click">Click</button>
    <p>{{ label }}, {{ parity }}, {{ time }}, {{ sorted.join(", ") }}, {{ doubled }}</p>
  </section>
</template>
