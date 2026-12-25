<script setup lang="ts">
import { computed, reactive, ref } from "vue";
import { useTotal, type Item } from "./cart";

// Everything here is fine: each computed property only reads reactive values.

const props = defineProps<{ discount: number }>();

const items = ref<Item[]>([
  { name: "Tea", price: 40, count: 2 },
  { name: "Coffee", price: 60, count: 1 },
]);
const view = reactive({ search: "", descending: false });

const total = useTotal(items);

// Reads another computed property and a prop.
const discounted = computed(() => total.value * (1 - props.discount / 100));

// Reads `reactive` values, and sorts its own copy.
const visible = computed(() => {
  const found = items.value.filter(({ name }) => name.toLowerCase().includes(view.search.toLowerCase()));
  found.sort((a, b) => (view.descending ? b.price - a.price : a.price - b.price));
  return found;
});

// The setter of a computed property may change things.
const firstCount = computed<number | "">({
  get: () => items.value[0]?.count ?? 0,
  // An empty input gives "".
  set: (count) => {
    if (items.value[0]) items.value[0].count = count || 0;
  },
});
</script>

<template>
  <section>
    <h2>Cart</h2>
    <input v-model="view.search" placeholder="Search" />
    <label><input v-model="view.descending" type="checkbox" /> Most expensive first</label>
    <ul>
      <li v-for="item in visible" :key="item.name">{{ item.count }} × {{ item.name }}, {{ item.price }} kr</li>
    </ul>
    <label>Cups of tea: <input v-model.number="firstCount" type="number" min="0" /></label>
    <p>Total: {{ total }} kr, with discount: {{ discounted }} kr</p>
  </section>
</template>
