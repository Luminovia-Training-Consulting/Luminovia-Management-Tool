type Variant = "icon_192" | "icon_512" | "maskable_512";
export type Asset = { manifest: Record<string, unknown> } | {
  variant: Variant;
  version: number | null;
};
type AssetReads = {
  project?: (
    query: [string, string][],
    brand?: unknown,
  ) => Promise<Asset | null>;
  manifest: () => Promise<unknown>;
  image: (variant: Variant, version: number | null) => Promise<unknown>;
};

const headers = {
  "Cache-Control": "no-store",
  "X-Content-Type-Options": "nosniff",
  "Referrer-Policy": "no-referrer",
};

/** Published, installation-local public assets. The signed files are served by the ingress on fallback. */
export async function serveAcademyPwaAsset(
  method: string,
  params: URLSearchParams,
  reads: AssetReads,
): Promise<Response | undefined> {
  const mode = params.get("mode");
  if (
    !((method === "GET" || method === "HEAD") &&
      (mode === "academy-pwa-manifest" || mode === "academy-pwa-image"))
  ) return;
  const missing = () => new Response(null, { status: 404, headers });
  const ok = (type: string, body: BodyInit) =>
    new Response(method === "HEAD" ? null : body, {
      headers: { ...headers, "Content-Type": type },
    });
  try {
    const manifest = mode === "academy-pwa-manifest";
    if (manifest && params.size !== 1) return missing();
    const brand = manifest ? await reads.manifest() : undefined;
    const asset = reads.project
      ? await reads.project([...params], brand)
      : (await import("./pwa-legacy.ts")).project(params, brand);
    if (!asset) return missing();
    if ("manifest" in asset) {
      if (!manifest || !asset.manifest) return missing();
      return ok(
        "application/manifest+json; charset=utf-8",
        JSON.stringify(asset.manifest),
      );
    }
    if (manifest) return missing();
    const payload = await reads.image(asset.variant, asset.version);
    if (
      typeof payload !== "string" || payload.length < 76 ||
      payload.length > 1_333_336
    ) return missing();
    return ok(
      "image/png",
      Uint8Array.from(atob(payload), (byte) => byte.charCodeAt(0)),
    );
  } catch {
    return new Response(null, { status: 503, headers });
  }
}
