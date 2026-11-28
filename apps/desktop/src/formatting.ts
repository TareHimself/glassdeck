import { commands } from "./bindings";

/**
 * The files with each `.luau` one formatted, for saving. One that doesn't parse stays as typed: the
 * editor already marks why.
 */
export async function formatScripts(files: Record<string, string>): Promise<Record<string, string>> {
  const formatted = await Promise.all(
    Object.entries(files).map(async ([name, text]) => {
      if (!name.endsWith(".luau")) return [name, text] as const;
      const result = await commands.formatLuau(text);
      return [name, result.status === "ok" ? result.data : text] as const;
    }),
  );
  return Object.fromEntries(formatted);
}
