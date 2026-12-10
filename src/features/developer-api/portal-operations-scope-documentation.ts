/** Describe the current attention queue and the installation-wide LMS setting. */
const uuid = { type: "string", format: "uuid" };
const instant = { type: "string", format: "date-time" };
const lmsSettings = {
  type: "object",
  properties: {
    enabled: { type: "boolean" },
    version: { type: "integer", minimum: 0 },
  },
  required: ["enabled", "version"],
  additionalProperties: false,
};

export const portalOperationsScopeDocumentation = {
  course_closeout_followups: {
    summary: "List outstanding course closeout follow-ups",
    description:
      "Requires current internal course management and permission for each underlying task. Only open and in-progress tasks linked by a confirmed closeout for a currently active LMS course appear. Supply both fields of the previous next_cursor for the older page.",
    parameters: {
      p_before_at: { anyOf: [instant, { type: "null" }], default: null },
      p_before_id: { anyOf: [uuid, { type: "null" }], default: null },
      p_limit: { type: "integer", minimum: 1, maximum: 100, default: 30 },
    },
    result: {
      type: "object",
      properties: {
        items: {
          type: "array",
          maxItems: 100,
          items: {
            type: "object",
            properties: {
              id: uuid,
              title: { type: "string" },
              course_title: { type: "string" },
              state: { enum: ["open", "doing"] },
              due_at: { anyOf: [instant, { type: "null" }] },
              time_zone: { type: "string" },
            },
            required: [
              "id",
              "title",
              "course_title",
              "state",
              "due_at",
              "time_zone",
            ],
            additionalProperties: false,
          },
        },
        next_cursor: {
          anyOf: [
            {
              type: "object",
              properties: { at: instant, id: uuid },
              required: ["at", "id"],
              additionalProperties: false,
            },
            { type: "null" },
          ],
        },
      },
      required: ["items", "next_cursor"],
      additionalProperties: false,
    },
    errors: {
      "400": "The cursor or page limit is invalid.",
      "403": "Current internal course management permission is required.",
    },
  },
  platform_lms_settings: {
    summary: "Read the platform-wide LMS availability setting",
    description:
      "Requires installation administration authority for the internal portal. The initial setting enables LMS where the existing company and course entitlement allows it.",
    result: lmsSettings,
    errors: {
      "403":
        "The caller lacks current internal installation administration authority.",
    },
  },
  set_platform_lms_enabled: {
    summary: "Set the platform-wide LMS availability",
    description:
      "Requires installation administration authority in the internal portal and the current version. Turning off access pauses LMS functions while preserving stored course and learning data and individual company settings.",
    parameters: {
      p_enabled: { type: "boolean" },
      p_expected_version: { type: "integer", minimum: 0 },
    },
    result: lmsSettings,
    errors: {
      "400": "The setting or version is invalid.",
      "403": "The caller lacks current installation administration authority.",
      "409": "Reload the setting because its version has changed.",
    },
  },
};
