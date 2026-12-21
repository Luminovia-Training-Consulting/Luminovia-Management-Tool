/** Scope the available company classes and primary contact to the selected organisation. */
import { queryOptions } from "@tanstack/react-query";
import { companyClassDirectorySchema } from "../../../frontend/shared/operations/company-class-directory.ts";
export * from "../../../frontend/shared/operations/company-class-directory.ts";
import { db } from "../../lib/supabase";

export const companyClassDirectoryQuery = (
  actor: string,
  organisationId: string,
) =>
  queryOptions({
    queryKey: ["company-class-directory", actor, organisationId],
    queryFn: async ({ signal }) => {
      const { data, error } = await db()
        .rpc("company_class_directory", { p_organisation_id: organisationId })
        .abortSignal(signal);
      if (error) throw error;
      return companyClassDirectorySchema.parse(data);
    },
  });
