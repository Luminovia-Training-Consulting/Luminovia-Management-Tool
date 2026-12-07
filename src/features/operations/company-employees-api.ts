/** Actor- and company-scoped roster reads. Account creation and revocation use the existing accounts service. */
import { infiniteQueryOptions } from "@tanstack/react-query";
import { z } from "zod";
import { db } from "../../lib/supabase";

const employeeSchema = z.object({
  id: z.uuid(),
  display_name: z.string(),
  email: z.string().nullable(),
  active: z.boolean(),
  added_at: z.iso.datetime({ offset: true }),
  can_manage: z.boolean(),
});
export const companyEmployeePageSchema = z.object({
  items: z.array(employeeSchema).max(50),
  has_more: z.boolean(),
});
export type CompanyEmployee = z.infer<typeof employeeSchema>;

export const companyEmployeesKey = (actor: string, company: string) =>
  ["company-employee-accounts", actor, company] as const;

/** A stable server cursor keeps invitation and removal history out of the active roster. */
export function companyEmployeeAccountsQuery(actor: string, company: string) {
  return infiniteQueryOptions({
    queryKey: companyEmployeesKey(actor, company),
    initialPageParam: null as Pick<CompanyEmployee, "id" | "added_at"> | null,
    queryFn: async ({ pageParam, signal }) => {
      const { data, error } = await db()
        .rpc("company_employee_accounts", {
          p_organisation_id: company,
          ...(pageParam && {
            p_before_at: pageParam.added_at,
            p_before_id: pageParam.id,
          }),
        })
        .abortSignal(signal);
      if (error) throw error;
      return companyEmployeePageSchema.parse(data);
    },
    getNextPageParam: (last) => {
      const final = last.has_more ? last.items.at(-1) : undefined;
      return final && { id: final.id, added_at: final.added_at };
    },
    refetchOnMount: "always",
    retry: false,
  });
}
