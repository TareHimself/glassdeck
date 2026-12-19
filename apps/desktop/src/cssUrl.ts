/** A CSS `url()` value for `url`, quoted and escaped so brackets and quotes in a file's path don't end it early. */
export function cssUrl(url: string): string {
  return `url("${url.replace(/["\\\n]/g, (c) => `\\${c.charCodeAt(0).toString(16)} `)}")`;
}
