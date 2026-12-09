/** Fixtures and download names used at the owning portal entry points. */
import { z } from "zod";
import { saveBlob } from "../../lib/blob-download";
import {
  calendarCommandsSchema,
  recordPackageSchema,
  type JsonCalendarScope,
  type JsonRecordKind,
} from "./contracts";

const exampleId = "f521b9f1-72e5-4efe-8189-39473e42c266";

/** Read the bounded JSON control file rather than an arbitrary portal upload. */
export async function readPlanningFile(file: File) {
  if (!file.size || file.size > 1024 * 1024) throw new Error("record_size");
  return file.text();
}
const examples = {
  job: {
    title: "Excel-Grundlagen",
    amount: 150,
    total_amount: 900,
    sessions: [
      {
        starts_at: "2027-10-25T09:00:00+02:00",
        ends_at: "2027-10-25T12:00:00+02:00",
      },
      {
        starts_at: "2027-11-02T09:00:00+01:00",
        ends_at: "2027-11-02T12:00:00+01:00",
      },
    ],
  },
  company: {
    name: "Beispiel Lernbetrieb GmbH",
    city: "Berlin",
    time_zone: "Europe/Berlin",
  },
  company_lms: { entitled: true, active: true, delegated: false },
  lecturer: {
    display_name: "Alex Beispiel",
    locale: "de",
    time_zone: "Europe/Berlin",
  },
  course_template: {
    title: "Excel-Grundlagen",
    description: "Übungen zu Tabellen und Formeln.",
    exam_required: false,
    planning_budget: {
      amount: 1200,
      currency: "EUR",
      rate_unit: "fixed_total",
    },
  },
  course_run: {
    time_zone: "Europe/Berlin",
    teaching_language: "de",
    sessions: [
      {
        starts_at: "2027-10-25T09:00:00+02:00",
        ends_at: "2027-10-25T12:00:00+02:00",
      },
    ],
  },
} as const;

/** A record example shows how an exported ID and version bound changes. */
export function planningExample(
  kind: JsonRecordKind,
  target?: { id: string; revision: number | string },
) {
  return {
    format: "luminovia.record.change",
    version: 1,
    kind,
    target: target ?? {
      id: exampleId,
      revision: kind === "job" ? 1 : "revision-aus-dem-export",
    },
    changes: examples[kind],
  };
}

/** A create calendar command demonstrates safe optional defaults and a real UTC offset. */
export function calendarExample(scope: JsonCalendarScope) {
  return {
    format: "luminovia.calendar.commands",
    version: 1,
    scope,
    operations: [
      {
        action: "create",
        values: {
          starts_at: "2027-10-25T09:00:00+02:00",
          ends_at: "2027-10-25T12:00:00+02:00",
          time_zone: "Europe/Berlin",
          ...(scope === "availability"
            ? { kind: "available", share_with_management: false }
            : { title: "Beispieltermin" }),
        },
      },
    ],
  };
}

export function printPlanningJson(value: unknown) {
  return JSON.stringify(value, null, 2) + "\n";
}

export function downloadPlanningJson(value: unknown, filename: string) {
  saveBlob(
    new Blob([printPlanningJson(value)], { type: "application/json" }),
    filename,
  );
}

export function downloadPlanningSchema(kind: JsonRecordKind | "calendar") {
  downloadPlanningJson(
    z.toJSONSchema(
      kind === "calendar" ? calendarCommandsSchema : recordPackageSchema(kind),
    ),
    `luminovia-${kind}-v1.schema.json`,
  );
}

const recordGuide = {
  de: "Nutze zum Ändern eines Datensatzes den aktuellen Export. Ändere nur die Felder unter changes. Behalte ID und Revision bei. Felder, die du weglässt, behalten ihre Werte. Einen neuen Auftrag legst du mit einem vollständigen Kurspaket unter Stellenbörse → JSON importieren an. Firmenänderungen an einem übernommenen Auftrag laufen über Änderungsanträge.",
  en: "To edit a record, use the current export. Change only fields under changes. Keep the ID and revision. Omitted fields keep their values. To create a new assignment, use a complete course package under Job board → Import JSON. Companies request changes to accepted assignments through the change workflow.",
};
const calendarGuide = {
  de: "Eine Kalenderdatei enthält scope und operations. Für create gibst du die Werte an; die Plattform erzeugt die ID. Update verwendet id, expected_version und die geänderten Werte. Delete löscht eigene Termine. Für Plattformtermine stehen publish, unpublish, archive und recover zur Verfügung. Datum und Uhrzeit enthalten einen UTC-Offset. Eine veraltete Revision bricht die gesamte Datei ab.",
  en: "A calendar file contains scope and operations. For create, provide the values; the portal generates the ID. Update uses id, expected_version and the changed values. Delete removes your own events. Publish, unpublish, archive and recover are available for platform events. Use timestamps with UTC offsets. A stale revision rolls back the entire file.",
};

export function downloadPlanningGuide(
  kind: JsonRecordKind | "calendar",
  language: string,
) {
  const locale = language.startsWith("de") ? "de" : "en";
  const guide = kind === "calendar" ? calendarGuide : recordGuide;
  saveBlob(
    new Blob([guide[locale] + "\n"], { type: "text/plain;charset=utf-8" }),
    `luminovia-${kind}-${locale}.txt`,
  );
}
