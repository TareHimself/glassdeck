export type Version = { name: string; note: string; href: string };

const base = import.meta.env.BASE_URL.replace(/\/$/, "");

/** Newest first. Released versions join this list when the site builds them from their tags. */
export const versions: Version[] = [{ name: "main", note: "unreleased", href: `${base}/main/` }];

/** The version a page belongs to, by its first folder; pages outside every version, like the 404 page, count as the newest. */
export const versionOf = (entryId: string): Version => versions.find((version) => version.name === entryId.split("/")[0]) ?? versions[0];
