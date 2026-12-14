/** Compatibility for installations without a native entry worker. */
const emailPattern = /^[^\s@]+@[^\s@]+\.[^\s@]+$/;

export async function reserveLegacy(
  raw: string,
  reserve: (hash: string) => Promise<boolean>,
) {
  const identifier = raw.trim().toLowerCase();
  if (identifier.length > 254 || !emailPattern.test(identifier)) return null;
  const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(identifier));
  const hash = Array.from(new Uint8Array(digest), byte => byte.toString(16).padStart(2, "0")).join("");
  return { identifier, limited: !await reserve(hash) };
}
