/** Templates for the native course tools, operations and preference adapters. */
import type { Resource } from "./resources.ts";

const company = "f521b9f1-72e5-4efe-8189-39473e42c266";
const upload = "f521b9f1-72e5-4efe-8189-39473e42c267";

export const extendedResources: readonly Resource[] = [
  {
    kind: "course_teaching_outline",
    section: "courses",
    label: ["Roter Faden", "Course teaching outline"],
    actions: ["read", "update"],
    targetKind: "course_run",
    example: { update: { version_id: upload } },
    editable: ["version_id"],
  },
  {
    kind: "course_readiness",
    section: "courses",
    label: ["Kursvorbereitung", "Course readiness"],
    actions: ["read", "update"],
    targetKind: "course_run",
    example: {
      update: {
        materials_required: true,
        preparation_deadline: "2030-10-10T07:00:00Z",
      },
    },
    editable: ["materials_required", "preparation_deadline"],
  },
  {
    kind: "course_exam_configuration",
    section: "courses",
    label: ["Prüfungskonfiguration", "Exam configuration"],
    actions: ["read", "update"],
    targetKind: "course_run",
    example: {
      update: {
        required: true,
        schedule: {
          title: "Abschlussprüfung",
          visible_from: "2030-10-10T07:00:00Z",
          starts_at: "2030-10-10T08:00:00Z",
          ends_at: "2030-10-10T09:00:00Z",
          pass_percent: 70,
        },
      },
    },
    editable: ["required", "schedule"],
  },
  {
    kind: "course_quiz_draft",
    section: "courses",
    label: ["Quizinhalte im Entwurf", "Quiz draft content"],
    actions: ["read", "update"],
    targetKind: "course_run",
    example: {
      update: {
        questions: [
          {
            prompt: "Welche Zahl ist gerade?",
            options: ["3", "4"],
            correct: 1,
          },
        ],
        pass_percent: 60,
        max_attempts: 2,
      },
    },
    editable: ["questions", "pass_percent", "max_attempts"],
  },
  {
    kind: "course_curriculum_draft",
    section: "courses",
    label: ["Lehrplanentwurf im Kurs", "Course curriculum draft"],
    actions: ["read", "update"],
    targetKind: "course_run",
    example: {
      update: {
        content: {
          modules: [
            {
              id: "33333333-3333-4333-8333-333333333333",
              title: "Kursstart",
              description: "Lernziele und Ablauf",
              lessons: [
                {
                  id: "44444444-4444-4444-8444-444444444444",
                  title: "Erste Übung",
                  objectives: "Grundlagen anwenden",
                  duration_minutes: 30,
                  body: {
                    type: "doc",
                    content: [
                      {
                        type: "paragraph",
                        content: [
                          {
                            type: "text",
                            text: "Führe die ersten Schritte aus.",
                          },
                        ],
                      },
                    ],
                  },
                },
              ],
            },
          ],
        },
      },
    },
    editable: ["content"],
  },
  {
    kind: "training_venue",
    section: "courses",
    label: ["Veranstaltungsorte", "Training venues"],
    actions: ["read", "create", "update", "archive"],
    targetKind: "training_venue",
    example: {
      create: {
        organisation_id: company,
        details: {
          name: "Schulungsraum A",
          city: "Berlin",
          country: "DE",
          time_zone: "Europe/Berlin",
        },
      },
      update: { details: { name: "Schulungsraum B" } },
    },
    editable: ["details", "is_default"],
  },
  {
    kind: "training_delivery",
    section: "courses",
    label: ["Durchführung und Lernorte", "Delivery and venues"],
    actions: ["read", "update"],
    targetKind: "course_run",
    example: { update: { defaults: { mode: "online" } } },
    editable: ["defaults", "overrides_enabled", "overrides"],
  },
  {
    kind: "training_operational_preset",
    section: "courses",
    label: ["Vorlagen zur Kursorganisation", "Course operations presets"],
    actions: ["read", "create", "update", "archive"],
    targetKind: "training_operational_preset",
    example: {
      create: {
        organisation_id: company,
        name: "Unterricht vormittags",
        config: { time_zone: "Europe/Berlin" },
      },
      update: { name: "Unterricht am Vormittag" },
    },
    editable: ["name", "config"],
  },
  {
    kind: "company_dispatch_settings",
    section: "directory",
    label: ["Kontakt für Firmenaufträge", "Company assignment contact"],
    actions: ["read", "update"],
    targetKind: "company_dispatch_settings",
    example: { update: { contact_id: null } },
    editable: ["contact_id"],
  },
  {
    kind: "work_template",
    section: "platform",
    label: ["Aufgabenvorlagen", "Task templates"],
    actions: ["read", "create", "update", "archive"],
    targetKind: "work_template",
    example: {
      create: {
        title: "Unterricht vorbereiten",
        items: [{ title: "Material prüfen", days: 2 }],
      },
      update: { title: "Unterricht und Material vorbereiten" },
    },
    editable: ["title", "items", "shared", "archived"],
  },
  {
    kind: "notification_preferences",
    section: "platform",
    label: ["Eigene Benachrichtigungsthemen", "Personal notification topics"],
    singleton: true,
    actions: ["read", "update"],
    example: { update: { reminders: false } },
    editable: [
      "chat",
      "forum",
      "job_updates",
      "reminders",
      "events",
      "invoices",
    ],
  },
  {
    kind: "contact_visibility",
    section: "platform",
    label: ["Sichtbarkeit eigener Kontaktdaten", "Personal contact visibility"],
    singleton: true,
    actions: ["read", "update"],
    example: { update: { email_visible: false, phone_visible: false } },
    editable: ["email_visible", "phone_visible"],
  },
  {
    kind: "ui_preferences",
    section: "platform",
    label: [
      "Eigene Sprache und Darstellung",
      "Personal language and appearance",
    ],
    singleton: true,
    actions: ["read", "update"],
    example: {
      update: { language: "de", theme: "system", sidebar_collapsed: false },
    },
    editable: ["language", "theme", "sidebar_collapsed"],
  },
  {
    kind: "calendar_colors",
    section: "calendar",
    label: ["Eigene Kalenderfarben", "Personal calendar colours"],
    singleton: true,
    actions: ["read", "update"],
    example: { update: { personal_event_color: "#2563eb" } },
    editable: [
      "personal_event_color",
      "assignment_event_color",
      "customer_event_color",
    ],
  },
  {
    kind: "dashboard_preferences",
    section: "platform",
    label: ["Eigenes Dashboard", "Personal dashboard"],
    singleton: true,
    actions: ["read", "update"],
    example: { update: { hidden_widgets: [] } },
    editable: ["widget_order", "hidden_widgets"],
  },
  {
    kind: "attention_preferences",
    section: "platform",
    label: ["Eigene Ruhezeiten", "Personal quiet hours"],
    singleton: true,
    actions: ["read", "update"],
    example: { update: { enabled: false } },
    editable: ["enabled", "start_time", "end_time", "time_zone"],
  },
  {
    kind: "profile_topic_preferences",
    section: "platform",
    label: ["Fachgebiete im eigenen Profil", "Topics on personal profile"],
    singleton: true,
    actions: ["read", "update"],
    example: { update: { visible: true } },
    editable: ["visible"],
  },
  {
    kind: "delivery_preferences",
    section: "platform",
    label: ["Eigene Zustellpräferenzen", "Personal delivery preferences"],
    singleton: true,
    actions: ["read", "update"],
    example: { update: { email_enabled: false } },
    editable: ["email_enabled", "quiet_start", "quiet_end", "time_zone"],
  },
  {
    kind: "announcement_publication",
    section: "platform",
    label: [
      "Ankündigung veröffentlichen oder archivieren",
      "Publish or archive an announcement",
    ],
    actions: ["read", "update"],
    targetKind: "announcement_publication",
    example: { update: { operation: "publish" } },
  },
];
