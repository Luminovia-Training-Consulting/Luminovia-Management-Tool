/** Match derived finance data without reloading report access, account choices or unrelated sources. */
import type { QueryClient, QueryKey } from "@tanstack/react-query";

export function matchesFinanceReport(
  key: QueryKey,
  settlement?: "lecturer" | "customer",
) {
  const [family, , scope] = key;
  if (family === "lecturer-finance")
    return (
      scope !== "accounts" &&
      (settlement === undefined ||
        (settlement === "lecturer" && key.at(-1) !== "assignments"))
    );
  return (
    family === "analytics" &&
    (scope === "staff" ||
      (scope === "personal" && settlement !== "customer") ||
      (scope === "company" && settlement !== "lecturer"))
  );
}

/** A confirmed customer cash entry affects the current actor's staff/company totals. */
export function refreshCustomerCashReports(client: QueryClient, actor: string) {
  return client.invalidateQueries({
    predicate: ({ queryKey }) =>
      queryKey[1] === actor && matchesFinanceReport(queryKey, "customer"),
  });
}
