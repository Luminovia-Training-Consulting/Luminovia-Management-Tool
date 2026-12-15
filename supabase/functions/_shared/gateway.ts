/** Scope each Auth or Storage client to its configured Supabase origin.
 * A redirect must never forward a bearer or service credential. */
export function gateway(url: string, scope?: "auth" | "storage") {
  const base = new URL(url);
  if (
    !["https:", "http:"].includes(base.protocol) || base.username ||
    base.password || base.search || base.hash
  ) {
    throw new Error("invalid Supabase gateway");
  }
  const root = base.href.replace(/\/+$/, "");
  const endpoint = scope ? root + "/" + scope + "/v1" : root;
  const path = new URL(endpoint).pathname;
  const pinnedFetch = (input: string | URL | Request, init?: RequestInit) => {
    const target = new URL(input instanceof Request ? input.url : input);
    if (
      target.origin !== base.origin || target.username || target.password ||
      (scope && target.pathname !== path &&
        !target.pathname.startsWith(path + "/"))
    ) {
      throw new Error("invalid Supabase target");
    }
    return fetch(input, { ...init, redirect: "error" });
  };
  return {
    url: endpoint,
    fetch: pinnedFetch,
  };
}

export function gatewayHeaders(key: string) {
  if (!key) throw new Error("missing Supabase credential");
  return { apikey: key, Authorization: `Bearer ${key}` };
}
