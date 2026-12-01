/**
 * Only absolute http(s) URLs without credentials survive. The parser has
 * already decoded entities, and URL normalizes case and strips control
 * characters, so obfuscated javascript:/data:/file: schemes fail here too.
 * Relative and fragment URLs are dropped: under the hash router they would
 * navigate the app.
 */
export function safeHref(url: string): string | undefined {
  let parsed: URL;
  try {
    parsed = new URL(url);
  } catch {
    return undefined;
  }
  if (parsed.protocol !== "http:" && parsed.protocol !== "https:") return undefined;
  if (parsed.username || parsed.password) return undefined;
  return url;
}
