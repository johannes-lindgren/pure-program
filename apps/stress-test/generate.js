/**
 * Writes a large React app to `generated/<name>`. The same arguments always
 * give the same code.
 *
 *     node generate.js <files> [share of the features that use useMemo, 0 to 1]
 */
import { mkdirSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

/** Files in a feature. They call each other, and only `shared.ts` outside of it. */
const FEATURE_SIZE = 25;
const CALCULATIONS = 6;

export const generate = (files, share = 1, directory = nameOf(files, share)) => {
  const root = join(import.meta.dirname, "generated", directory);
  rmSync(root, { recursive: true, force: true });
  mkdirSync(join(root, "src"), { recursive: true });
  writeFileSync(join(root, "tsconfig.json"), tsconfig);
  writeFileSync(join(root, "src/shared.ts"), shared);

  let lines = shared.split("\n").length;
  let mistakes = 0;
  for (let file = 0; file < files; file++) {
    const feature = Math.floor(file / FEATURE_SIZE);
    // Spreads the features that use it evenly.
    const usesMemo = Math.floor((feature + 1) * share) > Math.floor(feature * share);
    // One mistake in each feature, at the end of a chain of calls through its files.
    const hasMistake = usesMemo && file % FEATURE_SIZE === FEATURE_SIZE - 1;
    if (hasMistake) mistakes++;
    const code = moduleCode(file, usesMemo, hasMistake);
    lines += code.split("\n").length;
    const folder = join(root, `src/feature${feature}`);
    mkdirSync(folder, { recursive: true });
    writeFileSync(join(folder, `Module${file}.tsx`), code);
  }
  // `useMemo` needs a pure function, and the component around it does and reads the same thing.
  return { root, lines, mistakes, problems: 3 * mistakes };
};

const nameOf = (files, share) => `${files}-${share}`;

const tsconfig = `{
  "compilerOptions": {
    "target": "ES2023",
    "lib": ["ES2023", "DOM", "DOM.Iterable"],
    "module": "ESNext",
    "moduleResolution": "Bundler",
    "jsx": "react-jsx",
    "strict": true,
    "noUncheckedIndexedAccess": true,
    "exactOptionalPropertyTypes": true,
    "noImplicitReturns": true,
    "noImplicitOverride": true,
    "noFallthroughCasesInSwitch": true,
    "allowUnreachableCode": false,
    "allowUnusedLabels": false,
    "skipLibCheck": true,
    "types": [],
    "noEmit": true
  },
  "include": ["src"]
}
`;

const shared = `export interface Item {
  readonly id: number;
  readonly name: string;
  readonly price: number;
  readonly tags: readonly string[];
  readonly children: readonly Item[];
}

export const clamp = (value: number, min: number, max: number): number => Math.min(max, Math.max(min, value));

export const sum = (values: readonly number[]): number => values.reduce((total, value) => total + value, 0);

/** Calls itself. */
export const flatten = (items: readonly Item[]): Item[] => items.flatMap((item) => [item, ...flatten(item.children)]);

export const byTag = (items: readonly Item[]): Map<string, number> => {
  const counts = new Map<string, number>();
  for (const { tags } of items) for (const tag of tags) counts.set(tag, (counts.get(tag) ?? 0) + 1);
  return counts;
};

/** These two call each other. */
export const isEven = (n: number): boolean => (n === 0 ? true : isOdd(n - 1));
export const isOdd = (n: number): boolean => (n === 0 ? false : isEven(n - 1));

let calls = 0;

export const countCall = (value: number): number => {
  calls++;
  return value + calls;
};
`;

const moduleCode = (file, usesMemo, hasMistake) => {
  const first = file - (file % FEATURE_SIZE);
  // The file before, and one further back.
  const imported = [...new Set([file - 1, first + ((file * 7) % FEATURE_SIZE)])].filter((n) => n >= first && n < file);

  const calculations = Array.from({ length: CALCULATIONS }, (_, index) => {
    const calls = [
      ...imported.map((other) => `calculate${other}x${(index * 5 + other) % CALCULATIONS}(items, factor)`),
      ...(index > 0 ? [`calculate${file}x${index - 1}(items, factor)`] : []),
      ...(index === 0 ? ["sum(items.map(({ price }) => price * factor))"] : []),
    ];
    return `export const calculate${file}x${index} = (items: readonly Item[], factor: number): number => {
  const found = flatten(items).filter(({ id, name }) => id % ${index + 2} === 0 || name.includes("${index}"));
  found.sort((a, b) => a.price - b.price);
  const base = clamp(${calls.join(" + ")}, 0, ${1000 + index});
  if (isEven(found.length)) return base + (found[0]?.price ?? 0);
  return base * byTag(found).size;
};`;
  });

  const total = (index) => `calculate${file}x${index}(items, ${index + 1})`;
  const values = Array.from({ length: CALCULATIONS }, (_, index) =>
    usesMemo ? `const value${index} = useMemo(() => ${total(index)}, [items]);` : `const value${index} = ${total(index)};`,
  );
  if (hasMistake) {
    values.push(`const mistake = useMemo(() => ${total(CALCULATIONS - 1)} + countCall(1), [items]);`);
  }
  const names = [...Array.from({ length: CALCULATIONS }, (_, index) => `value${index}`), ...(hasMistake ? ["mistake"] : [])];

  return `import clsx from "clsx";
import { ${usesMemo ? "useMemo, " : ""}useState } from "react";
import { byTag, clamp, ${hasMistake ? "countCall, " : ""}flatten, isEven, sum, type Item } from "../shared";
${imported.map((other) => `import { ${[...new Set(Array.from({ length: CALCULATIONS }, (_, index) => `calculate${other}x${(index * 5 + other) % CALCULATIONS}`))].join(", ")} } from "./Module${other}";`).join("\n")}

${calculations.join("\n\n")}

interface Props {
  readonly items: readonly Item[];
  readonly isActive: boolean;
}

export const Module${file} = ({ items, isActive }: Props) => {
  const [selected, setSelected] = useState(0);
  ${values.join("\n  ")}

  const select = (id: number) => {
    console.log("Selected", id);
    setSelected((old) => (old === id ? 0 : id));
  };

  return (
    <section className={clsx("module", isActive && "active", { selected: selected > 0 })}>
      <h2>
        {${names.join("} {")}}
      </h2>
      <ul>
        {items.map(({ id, name, price }) => (
          <li key={id} className={clsx(id === selected && "selected")} onClick={() => select(id)}>
            {name}: {price.toFixed(2)}
          </li>
        ))}
      </ul>
    </section>
  );
};
`;
};

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const [files = "1000", share = "1"] = process.argv.slice(2);
  console.log(generate(Number(files), Number(share)));
}
