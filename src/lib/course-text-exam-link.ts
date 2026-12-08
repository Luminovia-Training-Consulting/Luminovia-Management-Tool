/** A course result link can select one positive PostgreSQL integer revision. */
export function parseTextExamRevision(value: string | null) {
  if (!value || !/^[1-9][0-9]{0,9}$/.test(value)) return;
  const revision = Number(value);
  return revision <= 2_147_483_647 ? revision : undefined;
}
