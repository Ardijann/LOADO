/** What somebody typed: words to look for, or the address of a video (or several). */
export type Typed = "nothing" | "words" | "link" | "links";

/** Only a guess, to choose the button's label; the core checks links properly. */
function isAddress(word: string): boolean {
  const withScheme = /^https?:/i.test(word);
  try {
    const { hostname, pathname } = new URL(withScheme ? word : `https://${word}`);
    return withScheme || (hostname.includes(".") && pathname !== "/");
  } catch {
    return false;
  }
}

export function whatIs(text: string): Typed {
  const words = text.split(/\s+/).filter(Boolean);
  if (words.length === 0) return "nothing";
  const addresses = words.filter(isAddress).length;
  if (addresses > 1) return "links";
  return addresses === 1 && words.length === 1 ? "link" : "words";
}
