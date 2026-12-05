export type Version = { name: string; note: string; href: string };

const base = import.meta.env.BASE_URL.replace(/\/$/, "");

/** Newest first. Released versions join this list when the site builds them from their tags. */
export const versions: Version[] = [{ name: "main", note: "unreleased", href: `${base}/main/` }];
