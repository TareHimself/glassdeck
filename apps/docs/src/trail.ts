import type { StarlightRouteData } from "@astrojs/starlight/route-data";

type Entry = StarlightRouteData["sidebar"][number];
type Group = Extract<Entry, { type: "group" }>;
type Link = Extract<Entry, { type: "link" }>;

/** Where the page is in the sidebar: the groups around it, outermost first, and the entries beside it. */
export type Trail = { groups: Group[]; siblings: Entry[] };

export function trail(entries: Entry[], groups: Group[] = []): Trail | undefined {
  for (const entry of entries) {
    if (entry.type === "link" && entry.isCurrent) return { groups, siblings: entries };
    if (entry.type === "group") {
      const found = trail(entry.entries, [...groups, entry]);
      if (found) return found;
    }
  }
  return undefined;
}

export function firstLink(group: Group): Link | undefined {
  for (const entry of group.entries) {
    if (entry.type === "link") return entry;
    const inside = firstLink(entry);
    if (inside) return inside;
  }
  return undefined;
}

/** "Reference › Everywhere", or "Guides › 2 of 6" for a page right inside a top-level group. */
export function crumb(found: Trail | undefined): string {
  if (!found || found.groups.length === 0) return "";
  const labels = found.groups.map((group) => group.label);
  if (found.groups.length > 1) return labels.join(" › ");
  const links = found.siblings.filter((entry): entry is Link => entry.type === "link");
  if (links.every((link) => link.href.includes("/guides/"))) {
    return `${labels[0]} › ${links.findIndex((link) => link.isCurrent) + 1} of ${links.length}`;
  }
  return labels[0];
}
