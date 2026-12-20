import { useState } from "react";
import { matchesQuery } from "../search";
import { Input, Text } from "../ui";

/** A search box for a page's header, the `items` whose name matches it, and what to say when none do. `things` names them, like "key sets". */
export function useHeaderSearch<T>(items: T[], nameOf: (item: T) => string, things: string) {
  const [query, setQuery] = useState("");
  const shown = items.filter((item) => matchesQuery(query, nameOf(item)));
  const box = <Input type="search" variant="search" style={{ width: 280, flex: "none" }} value={query} onChange={(e) => setQuery(e.target.value)} placeholder={`Search ${items.length} ${things}`} aria-label={`Search ${things}`} />;
  const none = query.trim() && shown.length === 0 ? <Text tone="muted">No {things} match “{query}”</Text> : null;
  return { shown, box, none };
}
