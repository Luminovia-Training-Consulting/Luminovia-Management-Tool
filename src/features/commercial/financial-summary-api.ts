/** Minimal actor-scoped original-currency totals for the dashboard. */
import { queryOptions } from "@tanstack/react-query";
import { db } from "../../lib/supabase";
import { dashboardTotals } from "./dashboard-totals";

/** Reload on dashboard return after changes in a separate course or finance route. */
export const dashboardFinancialSummaryQuery = (actor: string) =>
  queryOptions({
    queryKey: ["dashboard-financial-summary", actor],
    queryFn: async ({ signal }) => {
      const client = db();
      const snapshot = await client
        .rpc("dashboard_financial_summary", { p_projection: "inputs" })
        .abortSignal(signal);
      // The installed compatibility schema only exposes the zero-argument
      // endpoint. Never retry a denial, cancellation or transport failure.
      const { data, error } =
        snapshot.error?.code === "PGRST202" && !signal.aborted
          ? await client
              .rpc("dashboard_financial_summary", {})
              .abortSignal(signal)
          : snapshot;
      if (error) throw error;
      return dashboardTotals(data);
    },
    refetchOnMount: "always",
    staleTime: 1000,
  });
