<!-- Lists what only pure-program checks, and leads from there to the part of its bar that stands for those checks. -->
<script setup>
import { withBase } from "vitepress";
import { data } from "../../reference/benchmark.data.mjs";
import { barsOf, CORES, legendOf, secondsText } from "../speed.js";

const HEIGHT = 300;
const bars = barsOf(data);
const legend = legendOf(data);
const longest = Math.max(...bars.map(({ same, more }) => same + more));
const height = (seconds) => `${(seconds / longest) * HEIGHT}px`;

/** The outline of the shape between the list and the bar: wide at the top, and as wide as the bar at the bottom. */
const side = (sign) =>
  Array.from({ length: 21 }, (_, index) => {
    const down = index / 20;
    const narrowed = down ** 2 * (3 - 2 * down);
    return `calc(50% + ${sign} * (${50 * (1 - narrowed)}% + ${narrowed} * var(--bar) / 2)) ${down * 100}%`;
  });
const flow = `polygon(${[...side(-1), ...side(1).toReversed()].join(", ")})`;
</script>

<template>
  <figure class="speed-chart">
    <div class="checks"><slot /></div>
    <div class="bars">
      <div v-for="{ name, same, more } of bars" :key="name" class="slot" :style="{ height: `${HEIGHT + 40}px` }">
        <div v-if="more > 0" class="flow" :style="{ clipPath: flow }" />
        <div v-if="more > 0" class="bar more" :style="{ height: height(more) }" :title="`${legend.more}: ${secondsText(more)}`" />
        <div class="bar same" :class="{ top: more === 0 }" :style="{ height: height(same) }" :title="`${legend.same}: ${secondsText(same)}`" />
      </div>
      <div v-for="{ name, same, more } of bars" :key="name" class="label">
        <strong>{{ name }}</strong>
        <span>{{ secondsText(same) }}</span>
        <span v-if="more > 0" class="muted">+ {{ secondsText(more) }} for more checks</span>
      </div>
    </div>
    <ul class="legend">
      <li><i class="same" />{{ legend.same }}</li>
      <li v-if="bars.some(({ more }) => more > 0)"><i class="more" />{{ legend.more }}</li>
    </ul>
    <figcaption>
      Time to check a React app with {{ data.files.toLocaleString("en") }} files on {{ CORES }} cores. Oxlint uses tsrs, its faster option. An app with more
      libraries takes longer: see <a :href="withBase('/reference/performance')">Performance</a>.
    </figcaption>
  </figure>
</template>

<style scoped>
.speed-chart {
  --bar: 48px;
  --more: var(--water);
  --same: #f2a600;
  --tint: color-mix(in srgb, var(--more) 6%, var(--vp-c-bg));
  margin: 0;
}

.dark .speed-chart {
  --same: #d28e05;
}

.checks {
  padding: 28px 32px;
  border-radius: 12px 12px 12px 0;
  background: var(--tint);
}

.checks :deep(ul) {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 24px 40px;
  margin: 0;
  padding: 0;
  list-style: none;
}

.checks :deep(li) {
  position: relative;
  margin: 0;
  padding-left: 32px;
  color: var(--vp-c-text-1);
  font-size: 15px;
  line-height: 24px;
}

.checks :deep(li)::before {
  content: "✓";
  position: absolute;
  left: 0;
  color: var(--vp-c-brand-1);
  font-size: 18px;
  font-weight: 700;
}

.checks :deep(strong) {
  display: block;
  color: var(--vp-c-text-1);
}

.bars {
  display: grid;
  grid-template-columns: repeat(3, 1fr);
}

.slot {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: flex-end;
  border-bottom: 1px solid var(--vp-c-divider);
}

.flow {
  flex: 1;
  width: 100%;
  background: linear-gradient(var(--tint), color-mix(in srgb, var(--more) 32%, var(--vp-c-bg)));
}

.bar {
  width: var(--bar);
}

.top {
  border-radius: 4px 4px 0 0;
}

.same {
  background: var(--same);
}

.more {
  background: var(--more);
}

.bar.more {
  margin-bottom: 4px;
}

.label {
  padding: 12px 0;
  text-align: center;
  font-size: 14px;
  line-height: 22px;
}

.label strong,
.label span {
  display: block;
}

.muted {
  color: var(--vp-c-text-2);
}

.legend {
  display: flex;
  flex-wrap: wrap;
  justify-content: center;
  gap: 4px 24px;
  margin: 12px 0 0;
  padding: 0;
  list-style: none;
  font-size: 14px;
}

.legend li {
  margin: 0;
}

.legend i {
  display: inline-block;
  width: 12px;
  height: 12px;
  margin-right: 8px;
  border-radius: 3px;
  vertical-align: -1px;
}

figcaption {
  margin-top: 8px;
  color: var(--vp-c-text-2);
  text-align: center;
  font-size: 13px;
  line-height: 20px;
}

@media (max-width: 640px) {
  .speed-chart {
    --bar: 40px;
  }

  .checks {
    padding: 24px 20px;
  }

  .checks :deep(ul) {
    grid-template-columns: 1fr;
    gap: 16px;
  }
}
</style>
