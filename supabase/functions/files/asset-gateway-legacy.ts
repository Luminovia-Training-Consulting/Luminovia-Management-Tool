// Only mixed installations serve anonymous Academy requests through Edge.
import type { SupabaseClient } from "npm:@supabase/supabase-js@2.119.0";
import {
  nativeEnabled,
  nativePublic,
  workerRequest,
} from "../_shared/native.ts";
import { type Asset, serveAcademyPwaAsset } from "./academy-pwa-assets.ts";

export function publicAssetResponse(
  service: SupabaseClient,
  method: "GET" | "HEAD",
  params: URLSearchParams,
) {
  return serveAcademyPwaAsset(
    method,
    params,
    {
      project: nativeEnabled("PORTAL_RUST_FILES_WORKER")
        ? async (query, brand) => {
          const result = await workerRequest<
            Asset
          >(
            "files",
            "academy_public_asset",
            JSON.stringify({ query, brand }),
          );
          if (result.error) throw new Error("asset_unavailable");
          return result.data;
        }
        : undefined,
      manifest: async () => {
        const { data, error } = await nativePublic(
          "academy_pwa_manifest",
          {},
          () => service.rpc("academy_pwa_manifest", {}, { get: true }),
        );
        if (error) throw error;
        return data;
      },
      image: async (variant, version) => {
        const name = "read_academy_pwa_icon";
        const args = { p_variant: variant, p_version: version };
        const { data, error } = await nativePublic(
          name,
          args,
          () => service.rpc(name, args),
        );
        if (error) throw error;
        return data;
      },
    },
  );
}
