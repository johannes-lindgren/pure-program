/**
 * Adds to a generated app what a typical React project has: a page for each feature, with routes, requests, validation
 * and a store. So most libraries of the app are used in every feature.
 */
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

/** Returns the number of files and of lines that it wrote. */
export const addStack = (root, features) => {
  const written = [];
  const write = (path, code) => {
    mkdirSync(join(root, path, ".."), { recursive: true });
    writeFileSync(join(root, path), code);
    written.push(code);
  };
  for (const feature of features) {
    write(`src/${feature}/schema.ts`, schema);
    write(`src/${feature}/api.ts`, api(feature));
    write(`src/${feature}/store.ts`, store);
    write(`src/${feature}/Page.tsx`, page(feature));
  }
  write("src/main.tsx", main(features));
  return { files: written.length, lines: written.reduce((total, code) => total + code.split("\n").length, 0) };
};

const schema = `import { z } from "zod";

export const orderSchema = z.object({
  id: z.number(),
  name: z.string(),
  price: z.number(),
  createdAt: z.string(),
});

export const ordersSchema = z.array(orderSchema);

export type Order = z.infer<typeof orderSchema>;
`;

const api = (feature) => `import { useQuery } from "@tanstack/react-query";
import axios from "axios";
import { ordersSchema, type Order } from "./schema";

const fetchOrders = async (page: number): Promise<Order[]> => {
  const response = await axios.get<unknown>("/api/${feature}/orders", { params: { page } });
  return ordersSchema.parse(response.data);
};

export const useOrders = (page: number) => useQuery({ queryKey: ["${feature}", page], queryFn: () => fetchOrders(page) });
`;

const store = `import { create } from "zustand";

interface Filter {
  readonly text: string;
  readonly setText: (text: string) => void;
}

export const useFilter = create<Filter>()((set) => ({
  text: "",
  setText: (text) => {
    set({ text });
  },
}));
`;

const page = (feature) => `import clsx from "clsx";
import { format, parseISO } from "date-fns";
import { useMemo } from "react";
import { Link, useParams } from "react-router";
import { useOrders } from "./api";
import type { Order } from "./schema";
import { useFilter } from "./store";

const matching = (orders: readonly Order[], text: string): Order[] => orders.filter(({ name }) => name.includes(text));

export const Page = () => {
  const { page } = useParams();
  const { data, isPending } = useOrders(Number.parseInt(page ?? "1", 10));
  const text = useFilter((state) => state.text);
  const setText = useFilter((state) => state.setText);
  const orders = useMemo(() => matching(data ?? [], text), [data, text]);

  return (
    <main className={clsx("page", isPending && "pending")}>
      <Link to="/${feature}/1">First page</Link>
      <input value={text} onChange={(event) => { setText(event.target.value); }} />
      <ul>
        {orders.map(({ id, name, price, createdAt }) => (
          <li key={id}>
            {name}: {price.toFixed(2)} ({format(parseISO(createdAt), "yyyy-MM-dd")})
          </li>
        ))}
      </ul>
    </main>
  );
};
`;

const main = (features) => `import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createRoot } from "react-dom/client";
import { BrowserRouter, Route, Routes } from "react-router";
${features.map((feature) => `import { Page as ${feature} } from "./${feature}/Page";`).join("\n")}

const client = new QueryClient();
const element = document.getElementById("root");
if (element === null) throw new Error("There is no element with the ID root.");

createRoot(element).render(
  <QueryClientProvider client={client}>
    <BrowserRouter>
      <Routes>
${features.map((feature) => `        <Route path="/${feature}/:page" Component={${feature}} />`).join("\n")}
      </Routes>
    </BrowserRouter>
  </QueryClientProvider>,
);
`;
