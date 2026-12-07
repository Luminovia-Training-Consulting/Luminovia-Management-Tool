/** Resolve one active tenant for company-only LMS views before they read scoped data. */
import { queryOptions } from "@tanstack/react-query";
import { z } from "zod";
import { db } from "../../lib/supabase";
import { accountMemberships } from "../accounts/api";

const companyIdentity = z.object({ id: z.uuid(), name: z.string() });
type CompanyIdentity = z.infer<typeof companyIdentity>;

export type CompanyLmsMemberContext =
  | { state: "company"; company: CompanyIdentity }
  | { state: "none" | "ambiguous" };

/**
 * Memberships and the current, unarchived company projection are read in sequence.
 * The projection can include additional companies for finance staff, so only rows
 * in this actor's explicit membership set qualify. The server has no primary
 * membership field. Neither a URL nor the ordering of rows may choose a tenant.
 * Consumers must wait for isFetchedAfterMount before using the scoped result.
 */
export function companyLmsMemberContextQuery(actor: string) {
  return queryOptions({
    queryKey: ["company-lms-member-context", actor] as const,
    refetchOnMount: "always",
    refetchOnWindowFocus: "always",
    refetchOnReconnect: "always",
    queryFn: async ({ signal }): Promise<CompanyLmsMemberContext> => {
      const memberships = await accountMemberships(actor);
      signal.throwIfAborted();
      const membershipIds = new Set(
        (memberships ?? []).map(({ organisation_id }) => organisation_id),
      );
      if (!membershipIds.size) return { state: "none" };

      const { data, error } = await db()
        .rpc("client_organisations")
        .in("id", [...membershipIds])
        .abortSignal(signal);
      if (error) throw error;
      const companies = z.array(companyIdentity).parse(data ?? []);
      const eligible = new Map(
        companies
          .filter(({ id }) => membershipIds.has(id))
          .map((company) => [company.id, company]),
      );
      if (eligible.size > 1) return { state: "ambiguous" };
      const company = eligible.values().next().value;
      return company ? { state: "company", company } : { state: "none" };
    },
  });
}
