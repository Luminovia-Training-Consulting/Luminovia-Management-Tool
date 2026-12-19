/** The public installation projection contains no private course or account data. */
import { useQuery } from "@tanstack/react-query";
import { isDatabasePermissionDenied } from "../../lib/database-errors";
import { portalInternalEdition } from "../../lib/installation-brand";
import { useOnline } from "../../lib/online";
import { db } from "../../lib/supabase";

export const internalLmsAvailabilityKey = [
  "internal-lms-availability",
] as const;

type InstallationCapabilitiesPayload = {
  edition?: unknown;
  lms_available?: unknown;
} | null;

async function readPublicInternalCapabilities(
  signal: AbortSignal,
): Promise<InstallationCapabilitiesPayload> {
  const baseUrl = import.meta.env.VITE_SUPABASE_URL;
  const apiKey = import.meta.env.VITE_SUPABASE_PUBLISHABLE_KEY;
  if (!baseUrl || !apiKey) return null;
  const response = await fetch(
    `${baseUrl.replace(/\/+$/, "")}/rest/v1/rpc/installation_capabilities`,
    {
      method: "POST",
      headers: {
        apikey: apiKey,
        "Content-Type": "application/json",
      },
      body: "{}",
      signal,
    },
  );
  if (!response.ok) return null;
  return (await response.json()) as InstallationCapabilitiesPayload;
}

/** Share one public capability read between navigation and feature routes. */
export function useInternalLmsAvailabilityQuery(enabled = true) {
  const online = useOnline();
  return useQuery({
    queryKey: internalLmsAvailabilityKey,
    enabled: enabled && portalInternalEdition && online,
    staleTime: 15_000,
    refetchInterval: 30_000,
    retry: false,
    queryFn: async ({ signal }) => {
      const { data, error } = await db()
        .rpc("installation_capabilities")
        .abortSignal(signal);
      let payload: InstallationCapabilitiesPayload = data;
      if (error) {
        if (!isDatabasePermissionDenied(error)) throw error;
        const fallback = await readPublicInternalCapabilities(signal);
        if (!fallback) throw error;
        payload = fallback;
      }
      if (
        payload?.edition !== "internal" ||
        typeof payload.lms_available !== "boolean"
      )
        throw new Error("installation_capabilities_invalid");
      return payload.lms_available;
    },
  });
}

/** The native entitlement gates every request, including requests from older tabs. */
export function useInternalLmsAvailability(): boolean | undefined {
  const availability = useInternalLmsAvailabilityQuery();
  return portalInternalEdition ? availability.data : undefined;
}
