export const lecturerFinancePath = "/admin/finance/analytics?view=lecturer";

export type LecturerFinanceNavigation = {
  actor: string;
  boundary: string;
  lecturer: string;
  search: string;
  from: string;
  through: string;
};

/** Restore the selection from client-side navigation for the same native session. */
export function lecturerFinanceNavigation(
  value: unknown,
  actor: string,
  boundary: string | null,
): LecturerFinanceNavigation | null {
  if (!boundary || !value || typeof value !== "object") return null;
  const selection = value as Partial<LecturerFinanceNavigation>;
  if (
    selection.actor !== actor ||
    selection.boundary !== boundary ||
    typeof selection.lecturer !== "string" ||
    !/^[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}$/i.test(
      selection.lecturer,
    ) ||
    typeof selection.from !== "string" ||
    typeof selection.through !== "string"
  )
    return null;
  return {
    actor,
    boundary,
    lecturer: selection.lecturer,
    search:
      typeof selection.search === "string"
        ? selection.search.slice(0, 100).trim()
        : "",
    from: selection.from,
    through: selection.through,
  };
}
