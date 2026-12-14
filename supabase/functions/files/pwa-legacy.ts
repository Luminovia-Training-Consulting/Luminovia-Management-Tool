import type { Asset } from "./academy-pwa-assets.ts";
const assets = {
  icon_192: { sizes: "192x192" },
  icon_512: { sizes: "512x512" },
  maskable_512: { sizes: "512x512", purpose: "maskable" },
} as const;

type Variant = keyof typeof assets;
type ManifestBrand = {
  version: number;
  name: string;
  short_name: string;
  theme_color: string;
};
function hasManifest(value: unknown): value is ManifestBrand {
  if (!value || typeof value !== "object") return false;
  const brand = value as Record<string, unknown>;
  return typeof brand.version === "number" && Number.isInteger(brand.version) &&
    brand.version > 0 && brand.version <= 2_147_483_647 &&
    typeof brand.name === "string" && brand.name.length > 0 &&
    brand.name.length <= 144 &&
    typeof brand.short_name === "string" && brand.short_name.length > 0 &&
    brand.short_name.length <= 40 &&
    typeof brand.theme_color === "string" &&
    /^#[a-f0-9]{6}$/.test(brand.theme_color);
}

export function project(params: URLSearchParams, brand: unknown): Asset | null {
  const mode = params.get("mode");
  if (mode === "academy-pwa-manifest") {
    if (params.size !== 1) return null;

    if (!hasManifest(brand)) return null;
    return {
      manifest: {
        id: "/",
        start_url: "/",
        scope: "/",
        display: "standalone",
        name: brand.name,
        short_name: brand.short_name,
        description: brand.name,
        theme_color: brand.theme_color,
        background_color: "#f8f5ee",
        icons: Object.entries(assets).map(([variant, options]) => ({
          ...options,
          type: "image/png",
          src:
            `/backend/functions/v1/files?mode=academy-pwa-image&variant=${variant}&version=${brand.version}`,
        })),
      },
    };
  }
  const variant = params.get("variant");
  const revision = params.get("version");
  if (
    params.size !== (revision === null ? 2 : 3) || !variant ||
    !Object.hasOwn(assets, variant)
  ) return null;
  if (
    revision !== null &&
    (!/^[1-9]\d{0,9}$/.test(revision) || Number(revision) > 2_147_483_647)
  ) return null;
  return {
    variant: variant as Variant,
    version: revision === null ? null : Number(revision),
  };
}
