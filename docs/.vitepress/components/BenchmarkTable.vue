<script setup lang="ts">
import { data } from "../../reference/benchmark.data.mjs";

/** `tool` is the name in apps/stress-test/measure-check.js, and `label` the text to show. */
defineProps<{ headings?: string[]; rows: { tool: string; label: string; cells?: string[] }[] }>();

const cores = Object.values(data.results)[0].map((result) => result.cores);
const range = ({ lowest, highest }) => `Between ${lowest.toFixed(2)} and ${highest.toFixed(2)} s`;
</script>

<template>
  <table>
    <thead>
      <tr>
        <th>Tool</th>
        <th v-for="heading of headings" :key="heading">{{ heading }}</th>
        <th v-for="count of cores" :key="count" style="text-align: right; white-space: nowrap">{{ count === 1 ? "1 core" : `${count} cores` }}</th>
      </tr>
    </thead>
    <tbody>
      <tr v-for="{ tool, label, cells } of rows.filter((row) => row.tool in data.results)" :key="tool">
        <td>{{ label }}</td>
        <td v-for="(cell, index) of cells" :key="index">{{ cell }}</td>
        <td v-for="result of data.results[tool]" :key="result.cores" style="text-align: right; white-space: nowrap" :title="range(result)">
          {{ result.median.toFixed(1) }} s
        </td>
      </tr>
    </tbody>
  </table>
</template>
