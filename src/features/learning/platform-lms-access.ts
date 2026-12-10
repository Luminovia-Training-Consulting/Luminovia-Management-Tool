/** The public installation projection contains no private course or account data. */
import { useQuery } from "@tanstack/react-query";
import { portalInternalEdition } from "../../lib/installation-brand";
import { useOnline } from "../../lib/online";
import { db } from "../../lib/supabase";

export const internalLmsAvailabilityKey = [
  "internal-lms-availability",
] as const;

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
      if (error) throw error;
      if (
        data?.edition !== "internal" ||
        typeof data.lms_available !== "boolean"
      )
        throw new Error("installation_capabilities_invalid");
      return data.lms_available;
    },
  });
}

/** The native entitlement gates every request, including requests from older tabs. */
export function useInternalLmsAvailability(): boolean | undefined {
  const availability = useInternalLmsAvailabilityQuery();
  return portalInternalEdition ? availability.data : undefined;
}
