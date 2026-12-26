import { useMemo } from "react";
import { parseLoggedPeople, parsePeople } from "./parsePeople.js";

export const People = ({ json }: { json: string }) => {
  const people = useMemo(() => parsePeople(json), [json]);
  const logged = useMemo(() => parseLoggedPeople(json), [json]); // Mistake: one of its parsers logs.

  if (people.tag === "failure" || logged.tag === "failure") return <p>These are not people.</p>;
  return (
    <p>
      People: {people.value.items.map(({ name, age }) => `${name} (${age ?? "unknown"})`).join(", ")}, logged: {logged.value.items.length}
    </p>
  );
};
