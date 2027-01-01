/** An address that is safe to open: a web page, an email, a note in
 * Obsidian, or a place in Takt. Nothing for anything else, such as
 * `javascript:`. */
export function safeLink(url: string): string | null {
  const typed = url.trim();
  // Of this site: `/list/…`, but not `//elsewhere`.
  if (/^\/(?![/\\])/.test(typed)) return typed;
  try {
    const { protocol } = new URL(typed);
    return ['http:', 'https:', 'mailto:', 'obsidian:'].includes(protocol) ? typed : null;
  } catch {
    return null;
  }
}
