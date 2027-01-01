import { useState } from "react";
import { matchesQuery } from "../search";
import { Input, Text } from "../ui";
import { t } from "../texts";

/** A search box for a page's header, the `items` whose name matches it, and what to say when none do. `list` is whose texts it uses. */
export function useHeaderSearch<T>(items: T[], nameOf: (item: T) => string, list: "keySets" | "layers") {
  const [query, setQuery] = useState("");
  const shown = items.filter((item) => matchesQuery(query, nameOf(item)));
  const box = <Input type="search" variant="search" style={{ width: 280, flex: "none" }} value={query} onChange={(e) => setQuery(e.target.value)} placeholder={t(`${list}.searchAll`, { count: items.length })} aria-label={t(`${list}.search`)} />;
  const none = query.trim() && shown.length === 0 ? <Text tone="muted">{t(`${list}.noneMatch`, { query })}</Text> : null;
  return { shown, box, none };
}
