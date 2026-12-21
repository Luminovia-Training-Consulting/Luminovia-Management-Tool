/** Downloadable templates describe the resource types served by the plan API. */
import { courseJsonExample } from "../courses/course-json-package.ts";
import { extendedResources } from "./extended-resources.ts";
import type {
  PlatformAction,
  PlatformOperation,
  PlatformPlan,
  PlatformPlanResult,
} from "./contracts.ts";

const exampleId = "f521b9f1-72e5-4efe-8189-39473e42c266";
const secondCourseId = "f521b9f1-72e5-4efe-8189-39473e42c267";
const exampleRevision = "revision-aus-der-vorschau";
const sampleSession = {
  starts_at: "2027-10-25T09:00:00+02:00",
  ends_at: "2027-10-25T12:00:00+02:00",
};
const times = { ...sampleSession, time_zone: "Europe/Berlin" };
const course = courseJsonExample("offer");
const offer = { ...course.offer!, publication: "draft" };
delete offer.assignee;

type Values = NonNullable<PlatformOperation["values"]>;
export type Resource = {
  kind: string;
  section: "courses" | "directory" | "calendar" | "platform";
  label: readonly [string, string];
  singleton?: boolean;
  targetKind?: string;
  actions: readonly PlatformAction[];
  example?: Partial<Record<PlatformAction, Values>>;
  editable?: readonly string[];
};

export const platformResources: readonly Resource[] = [
  {
    kind: "job",
    section: "courses",
    label: ["Aufträge", "Assignments"],
    targetKind: "job",
    actions: ["read", "create", "update", "archive", "delete"],
    example: {
      create: {
        organisation_id: exampleId,
        publish: false,
        package: {
          ...course,
          offer,
          materials: [],
        },
      },
      update: {
        title: "Excel für Fortgeschrittene",
        reason: "Überarbeitete Kursbezeichnung.",
      },
    },
    editable: [
      "title",
      "description",
      "terms",
      "claim_deadline",
      "location",
      "time_zone",
      "delivery_type",
      "sessions",
      "amount",
      "total_amount",
      "gross_amount",
      "gross_total_amount",
      "platform_share_per_teaching_day",
      "rate_unit",
      "currency",
      "requires_contract",
      "topic_ids",
    ],
  },
  {
    kind: "course_template",
    section: "courses",
    label: ["Kursvorlagen", "Course templates"],
    targetKind: "course_template",
    actions: ["read", "create", "update", "archive", "delete"],
    example: {
      create: {
        title: "Excel-Grundlagen",
        description: "Übungen zu Tabellen und Formeln.",
      },
      update: { description: "Aktualisierte Übungen." },
    },
    editable: [
      "title",
      "description",
      "syllabus",
      "prerequisites",
      "topic_ids",
      "owner_organisation_id",
      "planning_budget",
      "exam_required",
      "archived",
    ],
  },
  {
    kind: "course_run",
    section: "courses",
    label: ["Kursdurchläufe", "Course runs"],
    targetKind: "course_run",
    actions: ["read", "create", "update", "archive", "delete"],
    example: {
      create: {
        template_id: exampleId,
        organisation_id: exampleId,
        time_zone: "Europe/Berlin",
        delivery_type: "online",
        sessions: [sampleSession],
      },
      update: { teaching_language: "de" },
    },
    editable: [
      "template_id",
      "organisation_id",
      "time_zone",
      "delivery_type",
      "venue",
      "teaching_language",
      "sessions",
      "exam_required",
      "archived",
    ],
  },
  {
    kind: "learning_program",
    section: "courses",
    label: ["Lernprogramme", "Learning programmes"],
    targetKind: "learning_program",
    actions: ["read", "create", "update", "archive"],
    example: {
      create: {
        organisation_id: exampleId,
        title: "Office-Kompetenz",
        course_ids: [exampleId, secondCourseId],
        sequential: false,
      },
      update: { description: "Überarbeiteter Lehrplan." },
    },
    editable: [
      "title",
      "description",
      "sequential",
      "course_ids",
      "curriculum",
      "path_rules",
      "archived",
    ],
  },
  {
    kind: "company",
    section: "directory",
    label: ["Unternehmen", "Companies"],
    targetKind: "company",
    actions: ["read", "create", "update", "archive", "delete"],
    example: {
      create: {
        name: "Beispiel Lernbetrieb GmbH",
        city: "Berlin",
        time_zone: "Europe/Berlin",
      },
      update: { city: "Berlin" },
    },
    editable: [
      "name",
      "country",
      "time_zone",
      "industry",
      "city",
      "tags",
      "private_notes",
      "archived",
      "assignment_customer_visibility",
    ],
  },
  {
    kind: "company_lms",
    section: "directory",
    label: ["Unternehmens-LMS", "Company LMS"],
    targetKind: "company_lms",
    actions: ["read", "update"],
    example: { update: { entitled: true, active: true } },
    editable: ["entitled", "active", "delegated"],
  },
  {
    kind: "company_class",
    section: "directory",
    label: ["Klassen", "Classes"],
    targetKind: "company_class",
    actions: ["read", "create", "update"],
    example: {
      create: { organisation_id: exampleId, name: "Office 2027" },
      update: { name: "Office für Fortgeschrittene" },
    },
    editable: ["name"],
  },
  {
    kind: "company_contact",
    section: "directory",
    label: ["Unternehmenskontakte", "Company contacts"],
    targetKind: "company_contact",
    actions: ["read", "create", "update", "archive", "delete"],
    example: {
      create: {
        organisation_id: exampleId,
        name: "Alex Beispiel",
        email: "alex@example.invalid",
      },
      update: { position: "Kurskoordination" },
    },
    editable: ["name", "position", "email", "phone", "archived"],
  },
  {
    kind: "lecturer",
    section: "directory",
    label: ["Dozierendenprofile", "Lecturer profiles"],
    targetKind: "lecturer",
    actions: ["read", "update"],
    example: { update: { locale: "de", time_zone: "Europe/Berlin" } },
    editable: ["display_name", "locale", "time_zone", "expertise_topic_ids"],
  },
  {
    kind: "calendar_personal",
    section: "calendar",
    label: ["Eigene Termine", "Personal events"],
    actions: ["read", "create", "update", "delete"],
    editable: [
      "title",
      "description",
      "meeting_url",
      "starts_at",
      "ends_at",
      "time_zone",
    ],
    example: {
      read: {
        from: "2027-10-01T00:00:00+02:00",
        to: "2027-11-01T00:00:00+01:00",
      },
      create: { ...times, title: "Beispieltermin" },
      update: { title: "Neuer Termintitel" },
    },
  },
  {
    kind: "calendar_availability",
    section: "calendar",
    label: ["Eigene Verfügbarkeit", "Personal availability"],
    actions: ["read", "create", "update", "delete"],
    editable: [
      "kind",
      "notes",
      "share_with_management",
      "starts_at",
      "ends_at",
      "time_zone",
    ],
    example: {
      read: {
        from: "2027-10-01T00:00:00+02:00",
        to: "2027-11-01T00:00:00+01:00",
      },
      create: { ...times, kind: "available", share_with_management: false },
      update: { kind: "unavailable" },
    },
  },
  {
    kind: "calendar_global",
    section: "calendar",
    label: ["Plattformtermine", "Platform events"],
    actions: ["read", "create", "update", "archive", "delete"],
    editable: [
      "title",
      "description",
      "link_url",
      "starts_at",
      "ends_at",
      "time_zone",
    ],
    example: {
      read: {
        from: "2027-10-01T00:00:00+02:00",
        to: "2027-11-01T00:00:00+01:00",
      },
      create: { ...times, title: "Plattformsprechstunde" },
      update: { title: "Offene Sprechstunde" },
    },
  },
  {
    kind: "assignment_customer_visibility",
    section: "platform",
    label: ["Sichtbarkeit von Auftragsdaten", "Assignment customer visibility"],
    singleton: true,
    actions: ["read", "update"],
    example: { update: { mode: "scheduled", lead_hours: 168 } },
    editable: ["mode", "lead_hours"],
  },
  {
    kind: "chat_retention",
    section: "platform",
    label: ["Chat-Löschfristen", "Chat retention"],
    singleton: true,
    actions: ["read", "update"],
    example: { update: { hours: 336 } },
    editable: ["hours"],
  },
  {
    kind: "lecturer_compensation_policy",
    section: "platform",
    label: ["Vergütungsstandards", "Lecturer compensation defaults"],
    singleton: true,
    actions: ["read", "update"],
    example: {
      update: { regular_lecturer_percent: 50, senior_lecturer_percent: 55 },
    },
    editable: ["regular_lecturer_percent", "senior_lecturer_percent"],
  },
  {
    kind: "notification_channels",
    section: "platform",
    label: ["Eigene Benachrichtigungskanäle", "Personal notification channels"],
    singleton: true,
    actions: ["read", "update"],
    example: { update: { channels: { email: { chat: false } } } },
    editable: ["channels"],
  },
  {
    kind: "job_publication_window",
    section: "platform",
    label: ["Auftragsfreigabe planen", "Assignment publication window"],
    targetKind: "job",
    actions: ["read", "update"],
    example: {
      update: {
        operation: "schedule",
        audience: "marketplace",
        lecturer_ids: [],
        opens_at: "2027-10-18T09:00:00+02:00",
      },
    },
  },
  {
    kind: "course_chat_protection",
    section: "platform",
    label: ["Kurschatschutz", "Course chat protection"],
    singleton: true,
    actions: ["read", "update"],
    example: { update: { enabled: true } },
    editable: ["enabled"],
  },
  {
    kind: "taxonomy_topic",
    section: "platform",
    label: ["Fachgebiete", "Topics"],
    actions: ["read", "create", "update", "delete"],
    targetKind: "taxonomy_topic",
    example: {
      create: {
        label_de: "Tabellen und Formeln",
        label_en: "Spreadsheets and formulas",
        kind: "topic",
      },
      update: { archived: true },
    },
    editable: [
      "label_de",
      "label_en",
      "kind",
      "parent_id",
      "aliases",
      "description_de",
      "description_en",
    ],
  },
  {
    kind: "announcement_draft",
    section: "platform",
    label: ["Ankündigungsentwürfe", "Announcement drafts"],
    actions: ["read", "create", "update", "delete"],
    targetKind: "announcement_draft",
    example: {
      create: {
        ...times,
        title_de: "Neue Kurszeiten",
        title_en: "New class times",
        body_de: "Die Termine stehen im Kalender.",
        body_en: "See the sessions in the calendar.",
      },
      update: { title_de: "Aktualisierte Kurszeiten" },
    },
    editable: [
      "title_de",
      "title_en",
      "body_de",
      "body_en",
      "important",
      "audience_roles",
      "starts_at",
      "ends_at",
      "time_zone",
      // Publication and archival use their own reviewed operation.
    ],
  },
  ...extendedResources,
];

/** A worked example shows how later records use an ID created earlier in the plan. */
export const linkedPlanExample: PlatformPlan = {
  format: "luminovia.platform.plan",
  version: 1,
  operations: [
    {
      key: "company",
      kind: "company",
      action: "create",
      values: { name: "Beispiel Lernbetrieb GmbH", time_zone: "Europe/Berlin" },
    },
    {
      key: "template",
      kind: "course_template",
      action: "create",
      values: {
        title: "Excel-Grundlagen",
        owner_organisation_id: { $ref: "company" },
      },
    },
    {
      key: "course",
      kind: "course_run",
      action: "create",
      values: {
        organisation_id: { $ref: "company" },
        template_id: { $ref: "template" },
        time_zone: "Europe/Berlin",
        delivery_type: "online",
        sessions: [sampleSession],
      },
    },
    {
      key: "assignment",
      kind: "job",
      action: "create",
      values: {
        organisation_id: { $ref: "company" },
        run_id: { $ref: "course" },
        publish: false,
        offer,
      },
    },
  ],
};

/** Publish an entire priced offer without an assignee, ready for eligible claimants. */
export const publishAssignmentExample: PlatformPlan = {
  format: "luminovia.platform.plan",
  version: 1,
  operations: [
    {
      key: "publish_assignment",
      kind: "job",
      action: "create",
      values: {
        organisation_id: exampleId,
        publish: true,
        package: {
          ...course,
          offer: { ...offer, publication: "published" },
          materials: [],
        },
      },
    },
  ],
};

/** Build the scaffold for the selected action, using a current revision when available. */
export function resourcePlan(
  resource: Resource,
  action: PlatformAction,
  target?: string,
  revision = exampleRevision,
): PlatformPlan {
  const isCalendarRead = action === "read" && resource.section === "calendar";
  const needsTarget =
    action !== "create" &&
    (!resource.singleton || Boolean(target)) &&
    (!isCalendarRead || Boolean(target));
  const values =
    isCalendarRead && target ? undefined : resource.example?.[action];
  return {
    format: "luminovia.platform.plan",
    version: 1,
    operations: [
      {
        key: "record",
        kind: resource.kind,
        action,
        ...(needsTarget ? { id: target || exampleId } : {}),
        ...(action === "update" || action === "archive" ? { revision } : {}),
        ...(values ? { values } : {}),
      },
    ],
  };
}

/** Turn reviewed existing values into a versioned edit without copying read-only fields. */
export function editableResultPlan(
  result: PlatformPlanResult,
): PlatformPlan | null {
  const operations: PlatformOperation[] = [];
  for (const entry of result.results) {
    if (entry.action !== "read" || !entry.revision || !entry.values) continue;
    const resource: Resource | undefined = platformResources.find(
      ({ kind }) => kind === entry.kind,
    );
    const editable = entry.editable ?? resource?.editable;
    if (!resource || !editable?.length || (!resource.singleton && !entry.id))
      continue;
    const values = entry.values;
    const portable = Object.fromEntries(
      Object.entries(values).filter(([field]) => editable.includes(field)),
    );
    if (!Object.keys(portable).length) continue;
    operations.push({
      key: entry.key,
      kind: entry.kind,
      action: "update",
      ...(entry.id ? { id: entry.id } : {}),
      revision: entry.revision,
      values: portable,
    });
  }
  return operations.length
    ? { format: "luminovia.platform.plan", version: 1, operations }
    : null;
}

/** These resource types need current LMS access in the native plan dispatcher. */
export function isLmsResource(kind: string) {
  return [
    "company_lms",
    "company_class",
    "learning_program",
    "course_exam_configuration",
    "course_quiz_draft",
    "course_curriculum_draft",
  ].includes(kind);
}
