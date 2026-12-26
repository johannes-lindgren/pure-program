// The times of the tools for the bar chart, which is on the start page and, as a picture, in the README.
export const CORES = 4;

export const secondsText = (seconds) => `${seconds.toFixed(1)} s`;

/** `same` is the time for the rules that all three tools have, and `more` for all others of pure-program. In seconds. */
export const barsOf = (data) => {
  // The names are those in apps/stress-test/measure-check.js. Results from before a setup was added do not have it.
  const secondsOf = (setup) => data.results[setup]?.find(({ cores }) => cores === CORES)?.median;
  const same = secondsOf("`pure-program check`, same rules");
  const all = secondsOf("`pure-program check`, all rules") ?? same;
  return [
    { name: "pure-program", same, more: Math.max(0, all - same) },
    { name: "Oxlint", same: secondsOf("Oxlint, same rules (tsrs)"), more: 0 },
    { name: "ESLint", same: secondsOf("ESLint, same rules"), more: 0 },
  ];
};

export const legendOf = (data) => ({ same: `Subset of ${data.rules.same} type-aware rules that all three have`, more: "Checks that only pure-program has" });

const THEMES = {
  light: { text: "#1f2328", muted: "#59636e", line: "#d1d9e0", same: "#f2a600", more: "#2b7df5" },
  dark: { text: "#f0f6fc", muted: "#9198a1", line: "#3d444d", same: "#d28e05", more: "#2b7df5" },
};

/** The chart as a picture for the README, where styles and scripts do not work. */
const pictureOf = (data, colors) => {
  const bars = barsOf(data);
  const legend = legendOf(data);
  const longest = Math.max(...bars.map(({ same, more }) => same + more));
  const [bottom, highest, width, gap] = [252, 230, 48, 4];
  const parts = bars.map(({ name, same, more }, index) => {
    const middle = 120 + index * 240;
    const [low, high] = [same, more].map((seconds) => (seconds / longest) * highest);
    const bar = (top, height, fill) => `<rect x="${middle - width / 2}" y="${top}" width="${width}" height="${height}" fill="${fill}"/>`;
    return [
      bar(bottom - low, low, colors.same),
      ...(more > 0 ? [bar(bottom - low - gap - high, high, colors.more)] : []),
      `<text x="${middle}" y="${bottom + 24}" fill="${colors.text}" font-weight="600">${name}</text>`,
      `<text x="${middle}" y="${bottom + 45}" fill="${colors.text}">${secondsText(same)}</text>`,
      ...(more > 0 ? [`<text x="${middle}" y="${bottom + 66}" fill="${colors.muted}">+ ${secondsText(more)} for more checks</text>`] : []),
    ].join("\n");
  });
  const label = bars.map(({ name, same, more }) => `${name} ${secondsText(same)}${more > 0 ? ` and ${secondsText(more)} for more checks` : ""}`).join(", ");
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 720 370" width="720" height="370" font-family="system-ui, -apple-system, 'Segoe UI', Helvetica, Arial, sans-serif" font-size="14" text-anchor="middle" role="img" aria-label="${label}">
<path d="M0 ${bottom + 0.5}H720" stroke="${colors.line}"/>
${parts.join("\n")}
<g text-anchor="start" fill="${colors.muted}">
<rect x="50" y="345" width="12" height="12" rx="3" fill="${colors.same}"/>
<text x="70" y="356">${legend.same}</text>
<rect x="435" y="345" width="12" height="12" rx="3" fill="${colors.more}"/>
<text x="455" y="356">${legend.more}</text>
</g>
</svg>
`;
};

/** The names and contents of the files. */
export const picturesOf = (data) => Object.entries(THEMES).map(([theme, colors]) => [`speed-${theme}.svg`, pictureOf(data, colors)]);
