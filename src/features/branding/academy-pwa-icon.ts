import { queryOptions } from "@tanstack/react-query";
import type { AcademyPwaImages } from "../../../frontend/shared/branding/pwa-images.ts";
import { installationBrand } from "../../lib/installation-brand";
import { requireOnline } from "../../lib/online";
import { db } from "../../lib/supabase";
import { academyLogoVersion } from "./academy-logo-schema";
import { academyPwaIcon } from "./academy-pwa-icon-schema";

export {
  prepareAcademyPwaImages,
  type AcademyPwaImages,
} from "../../../frontend/shared/branding/pwa-images.ts";
function verifyIcon(value: unknown) {
  const result = academyPwaIcon.parse(value);
  if (result.installation_id !== installationBrand.installationId)
    throw new Error("academy_pwa_icon_unavailable");
  return result;
}

export function academyPwaIconQuery() {
  return queryOptions({
    queryKey: ["academy-pwa-icon", installationBrand.installationId],
    staleTime: 30_000,
    retry: false,
    queryFn: async ({ signal }) => {
      const { data, error } = await db()
        .rpc("academy_pwa_icon", {}, { get: true })
        .abortSignal(signal);
      if (error) throw error;
      return verifyIcon(data);
    },
  });
}

function fileEndpoint() {
  return new URL(
    `${import.meta.env.VITE_SUPABASE_URL.replace(/\/$/, "")}/functions/v1/files`,
    location.origin,
  );
}

export function publishedAcademyPwaIcon(version: number) {
  const endpoint = new URL("/backend/functions/v1/files", location.origin);
  endpoint.searchParams.set("mode", "academy-pwa-image");
  endpoint.searchParams.set("variant", "icon_512");
  endpoint.searchParams.set("version", String(version));
  return endpoint.href;
}

export async function saveAcademyPwaIcon(
  version: number,
  images: AcademyPwaImages | null,
) {
  requireOnline();
  const expectedVersion = academyLogoVersion.parse(version);
  if (!images) {
    const { data, error } = await db().rpc("clear_academy_pwa_icon", {
      p_expected_version: expectedVersion,
    });
    if (error) throw error;
    return verifyIcon(data);
  }
  const { data, error } = await db().auth.getSession();
  if (error || !data.session) throw new Error("access_denied");
  const endpoint = fileEndpoint();
  endpoint.searchParams.set("mode", "academy-pwa-icon");
  endpoint.searchParams.set("expected_version", String(expectedVersion));
  const form = new FormData();
  for (const [variant, image] of Object.entries(images))
    form.set(variant, image, `${variant}.png`);
  const response = await fetch(endpoint, {
    method: "POST",
    headers: {
      Authorization: `Bearer ${data.session.access_token}`,
      apikey: import.meta.env.VITE_SUPABASE_PUBLISHABLE_KEY,
    },
    cache: "no-store",
    body: form,
  });
  if (response.status === 409)
    throw Object.assign(new Error("icon_changed"), { code: "PT409" });
  if (!response.ok) throw new Error("icon_upload_failed");
  return verifyIcon(await response.json());
}
