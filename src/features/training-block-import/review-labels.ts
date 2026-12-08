const labels: Record<string, readonly [string, string]> = {
  module_code_unconfirmed: [
    "Kürzel noch nicht bestätigt",
    "Module code needs confirmation",
  ],
  outline_requires_review: [
    "Aktuelle Kursinhalte bestätigen",
    "Confirm the current course outline",
  ],
  title_requires_review: ["Titeländerung prüfen", "Review the title change"],
  document_missing: [
    "Bausteinbeschreibung fehlt",
    "Building block document is missing",
  ],
  document_version_unconfirmed: [
    "Aktualität der Bausteinbeschreibung bestätigen",
    "Confirm the current building block document",
  ],
  fee_exception: ["Abweichendes Honorar prüfen", "Review the fee exception"],
  customer_fee_open: ["Kundenhonorar offen", "Customer fee is undecided"],
  amount_unclassified: [
    "Ungeklärten Betrag einordnen",
    "Review the unclassified amount",
  ],
  title: ["Titel", "Title"],
  code: ["Kürzel", "Code"],
  provisional_code: ["Vorläufiges Kürzel", "Provisional code"],
  description: ["Beschreibung", "Description"],
  sessions: ["Unterrichtstermine", "Teaching sessions"],
  documents: ["Dokumentnachweise", "Document evidence"],
  department: ["Fachbereich", "Department"],
  provisional: ["Vorbehalt", "Provisional status"],
  document_status: ["Dokumentstatus", "Document status"],
  source_notes: ["Interne Quellennotizen", "Internal source notes"],
  review_flags: ["Prüfpunkte", "Review tasks"],
  module_key: ["Modulzuordnung", "Module reference"],
  customer_fee_cents: ["Kundenhonorar", "Customer fee"],
  target_margin_cents: ["Ziel-Deckungsbeitrag", "Target contribution margin"],
  lecturer_budget_cents: ["Dozentenbudget", "Lecturer budget"],
  standard_fee_cents: ["Standardhonorar", "Standard fee"],
};

export function trainingBlockReviewLabel(value: string, de: boolean) {
  return labels[value]?.[de ? 0 : 1] ?? value;
}

const departments: Record<string, readonly [string, string]> = {
  it: ["IT", "IT"],
  wirtschaft: ["Wirtschaft", "Business"],
  sap_hfi: ["SAP und HFI", "SAP and HFI"],
  scrum: ["Scrum", "Scrum"],
  offen: ["Fachbereich offen", "Department pending"],
};

export function trainingBlockDepartment(value: string, de: boolean) {
  return departments[value.toLowerCase()]?.[de ? 0 : 1] ?? value;
}

export function trainingBlockProvisionalNotice(de: boolean) {
  return de
    ? "Unter Vorbehalt – Absage bis zu 1 Monat vorher möglich"
    : "Provisional – may be cancelled up to one month before the start";
}
