/**
 * The next beta of a version: 0.1.0-beta.0, then 0.1.0-beta.1 and so on.
 * @param base the version that the betas lead to, such as "0.1.0"
 * @param published every version that any of the packages has on npm
 */
export const nextBeta = (base, published) => {
  if (!/^\d+\.\d+\.\d+$/.test(base)) throw new Error(`"${base}" in package.json must be a version such as 0.1.0`);
  if (published.includes(base)) throw new Error(`${base} is already on npm. Raise the version in package.json`);
  const prefix = `${base}-beta.`;
  const numbers = published
    .filter((version) => version.startsWith(prefix))
    .map((version) => Number(version.slice(prefix.length)))
    .filter(Number.isInteger);
  return `${prefix}${Math.max(-1, ...numbers) + 1}`;
};
