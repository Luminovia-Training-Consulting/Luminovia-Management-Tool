/** Business rules that the replayed SQL signatures cannot express for internal portal operations. */
const id = { type: "string", format: "uuid" };
const accountRole = {
  type: "string",
  enum: [
    "admin",
    "management",
    "senior_lecturer",
    "lecturer",
    "client",
    "participant",
    "guest",
  ],
};
const accountRoleReceipt = {
  type: "object",
  properties: {
    id,
    roles: {
      type: "array",
      minItems: 1,
      uniqueItems: true,
      items: accountRole,
    },
  },
  required: ["id", "roles"],
  additionalProperties: false,
};
const requestId = {
  ...id,
  description: "Caller-generated UUID. Keep it for an identical retry.",
};
const withdrawalReason = {
  type: "string",
  description: "Between 5 and 1,000 characters after trimming.",
};

export const operationsRpcDocumentation = {
  organisation_contracts: {
    summary: "List format-validated private PDFs filed for one company",
    description:
      "Internal edition only. Active company members see format-validated member uploads for their own current company only. Malware scanning also applies if enabled for this installation. Authorised staff with organisations.manage and contracts.manage also see staff-filed PDFs, including archived companies. A company upload needs staff approval. Staff filings count after validation. The active flag includes the expiry check. Returns up to 30 contracts in descending creation-time and ID order. If has_more is true, send both cursor fields from the last item. Download through the private files gateway; no Storage URL is returned.",
    parameters: {
      p_organisation_id: id,
      p_before_at: { type: "string", format: "date-time" },
      p_before_id: id,
    },
    result: {
      type: "object",
      required: ["items", "has_more", "can_review"],
      properties: {
        items: {
          type: "array",
          items: {
            type: "object",
            required: [
              "id",
              "file_name",
              "created_at",
              "approved",
              "valid_until",
              "active",
            ],
            properties: {
              id,
              file_name: { type: "string" },
              approved: { type: "boolean" },
              valid_until: { type: ["string", "null"], format: "date" },
              active: { type: "boolean" },
              created_at: { type: "string", format: "date-time" },
            },
          },
        },
        has_more: { type: "boolean" },
        can_review: { type: "boolean" },
      },
    },
    errors: {
      "400": "Both cursor parts must be supplied together.",
      "403":
        "The account or installation is not authorised to view company contracts.",
    },
  },
  review_organisation_contract: {
    summary: "Approve or deactivate a company framework agreement",
    description:
      "Internal edition only. Administration or management with organisations.manage and contracts.manage can review a validated PDF for the selected active company. A company member cannot approve an upload through membership alone. When approving, the optional expiry date is inclusive in the company's time zone. Omit p_valid_until or supply null for open-ended approval or when withdrawing approval with p_approved set to false. Reload organisation_contracts and client_organisations after a successful review.",
    parameters: {
      p_organisation_id: id,
      p_document_id: id,
      p_approved: { type: "boolean" },
      p_valid_until: { type: ["string", "null"], format: "date" },
    },
    errors: {
      "400": "Invalid approval or validity date.",
      "403": "The caller may not review this agreement.",
    },
  },
  acknowledge_announcement: {
    summary: "Acknowledge the currently published announcement revision",
    description:
      "The caller must be active and in the audience of the current, unarchived revision during its display window. Acknowledging records the caller's first acknowledgement time and marks the corresponding notification read. An unchanged retry while the revision is still visible returns the same timestamp.",
    parameters: { p_revision_id: id },
    result: { type: "string", format: "date-time" },
    errors: {
      "403":
        "The revision is outside the caller's current announcement audience or display window.",
    },
  },
  cancel_client_request: {
    summary: "Cancel an unpublished company course request",
    description:
      "Requires finance.gross.read or current contact access to the request's company. A submitted request with no linked job becomes cancelled. Repeating cancellation while still authorised has no further effect. After publication use the audited job workflow.",
    parameters: { p_request_id: id },
    errors: {
      "400":
        "SQLSTATE 22023 if the request was published or its status no longer permits cancellation.",
      "403": "The request is unavailable to this caller.",
    },
  },
  cancel_job_assignment: {
    summary: "Release a confirmed future teaching assignment",
    description:
      "Use the claim ID for the active assigned lecturer or a caller with jobs.manage. A lecturer's withdrawal inside seven days must use the reviewed withdrawal workflow. Started and invoice-backed assignments require separate review. Company rejection follows its own workflow. The release updates the calendar and course-chat access. Eligible future marketplace positions may reopen. Repeating the same request UUID and trimmed reason returns the original claim ID.",
    parameters: {
      p_claim_id: id,
      p_reason: withdrawalReason,
      p_request_id: requestId,
    },
    result: id,
    errors: {
      "400":
        "SQLSTATE 22023 for invalid or changed retry input, an unavailable claim state or an assignment that needs another workflow.",
      "403": "The assignment is outside the caller's current authority.",
    },
  },
  cancel_replacement: {
    summary: "Close an open marketplace replacement request",
    description:
      "The active original lecturer or a caller with jobs.manage can close the offer using its observed version. The confirmed assignment stays in place. An identical retry returns the offer ID without applying a second update.",
    parameters: {
      p_offer_id: id,
      p_expected_version: {
        type: "integer",
        description: "Version of the open offer from the latest read.",
      },
      p_request_id: requestId,
    },
    result: id,
    errors: {
      "400":
        "SQLSTATE 22023 for missing input or changed parameters under the same request ID.",
      "403": "The offer is outside the caller's current authority.",
      "500":
        "SQLSTATE 40001 if the offer changed or is no longer open. Reload it before deciding whether to retry.",
    },
  },
  preview_course_deletions: {
    summary: "Review a batch of course runs before permanent deletion",
    description:
      "Returns one actor-bound preview per course in input order. An inaccessible or missing target can return null. Check each plan for blockers and expiration. No courses are deleted by this call.",
    parameters: {
      p_ids: {
        type: "array",
        minItems: 1,
        maxItems: 10,
        uniqueItems: true,
        items: id,
      },
    },
    result: { type: "array", items: { type: ["object", "null"] } },
  },
  company_jobs_for_deletion: {
    summary: "List company jobs for a permanent-deletion preview",
    description:
      "An active company contact sees at most 500 jobs whose current ownership links identify one company in their scope. Rows are ordered by creation time descending and job ID. The projection excludes prices and lecturer terms. can_delete reflects authority to request a preview. The separate preview determines whether dependencies block deletion.",
    errors: {
      "403": "The current session cannot use the internal company projection.",
    },
  },
  duplicate_course_template: {
    summary: "Copy a course template and its topic links",
    description:
      "Requires courses.manage. Supply a new title. The copy retains the description, syllabus, prerequisites, topic links and building-block source references. It receives a new UUID on every successful call. Course runs, sessions and enrolments are separate resources.",
    parameters: {
      p_id: id,
      p_title: {
        type: "string",
        description: "Between 1 and 200 characters after trimming.",
      },
    },
    result: id,
    errors: {
      "400":
        "SQLSTATE 22023 if the source template cannot be found or the title is invalid.",
      "403": "The caller lacks course-management authority.",
    },
  },
  get_my_permissions: {
    summary: "Read the current account's effective portal capabilities",
    description:
      "Returns the distinct effective permission names for the authenticated caller, or an empty array. The result describes the current account and is unordered. Secured operations still recheck current membership and the requested resource.",
    result: { type: "array", uniqueItems: true, items: { type: "string" } },
  },
  publish_client_request: {
    summary: "Publish a company request as a role-priced teaching offer",
    description:
      "Requires finance.gross.read. The request must belong to an active company and contain future sessions. The server creates the course and offer using configured compensation rates or an explicit platform share. For new publications, repeat the original options to recover the same job ID after later changes to the offer. Older publication receipts require matching stored offer values. Changing the publication terms requires the relevant job workflow.",
    parameters: {
      p_request_id: id,
      p_platform_percent: {
        type: ["number", "null"],
        minimum: 0,
        maximum: 100,
        multipleOf: 0.01,
        default: null,
        description:
          "Optional platform share. Null uses the applicable role or individual rates.",
      },
      p_terms: {
        type: "string",
        default: "Accepted lecturer assignment terms.",
        description: "Between 1 and 12,000 characters after trimming.",
      },
      p_requires_contract: { type: "boolean", default: true },
      p_claim_deadline: {
        default: null,
        description:
          "Optional deadline with an explicit offset. On first publication it must be in the future and at or before the first session.",
      },
    },
    result: id,
    errors: {
      "400":
        "SQLSTATE 22023 for invalid publication details, an unavailable request or a conflicting retry.",
      "403": "The caller lacks gross-finance authority.",
    },
  },
  request_replacement: {
    summary: "Open a replacement offer for a complete confirmed assignment",
    description:
      "The active original lecturer or a caller with jobs.manage may open an offer for future, uninvoiced work. An original lecturer inside the seven-day window must use reviewed withdrawal. Use an empty invite list in open mode. Selected mode requires between 1 and 50 distinct eligible lecturers. The original assignment stays confirmed until the replacement transaction succeeds. An identical retry returns the original offer ID.",
    parameters: {
      p_claim_id: id,
      p_reason: withdrawalReason,
      p_mode: { type: "string", enum: ["open", "selected"] },
      p_invited_user_ids: {
        type: "array",
        items: id,
        maxItems: 50,
        uniqueItems: true,
      },
      p_emergency: { type: "boolean" },
      p_request_id: requestId,
    },
    result: id,
    errors: {
      "400":
        "SQLSTATE 22023 for invalid input, ineligible invitations, conflicting retries or an assignment that requires another workflow.",
      "403": "The assignment is outside the caller's current authority.",
    },
  },
  set_account_roles: {
    summary: "Replace a managed account's roles",
    description:
      "Requires users.roles.manage and current authority over the target and requested roles. An internal administrator can change their own administrator, management, lecturer, participant and client roles and must retain any protected roles. The last active administrative account and active teaching assignments are protected. Use the atomic organisation variant to add the client role with its company. Returns the authoritative normalized role list.",
    parameters: {
      p_user_id: id,
      p_roles: { type: "array", minItems: 1, maxItems: 8, items: accountRole },
    },
    result: accountRoleReceipt,
    errors: {
      "400":
        "Invalid role list, an active teaching assignment, or the last active administrator would lose their role.",
      "403":
        "The caller lacks role assignment authority or attempted an unsupported change to their own account.",
    },
  },
  set_account_roles_checked: {
    summary: "Apply reviewed account roles and optional placements",
    description:
      "Requires current role assignment authority. Supply the last-read complete role set and the desired replacement roles. An optional company or participant placement is committed in the same transaction. Reload the target's roles after a conflict.",
    parameters: {
      p_user_id: id,
      p_roles: { type: "array", minItems: 1, maxItems: 8, items: accountRole },
      p_expected_roles: { type: "array", maxItems: 8, items: accountRole },
      p_organisation_id: id,
      p_participant_organisation_id: id,
      p_participant_class_id: id,
    },
    result: accountRoleReceipt,
    errors: {
      "400":
        "Invalid roles, company or class placement, or a protected final administrative or teaching role.",
      "403":
        "The caller lacks authority over the requested roles, account or placement.",
      "409":
        "The current account roles changed after review. The requested roles and placements were not saved.",
    },
  },
  set_account_roles_with_organisation: {
    summary: "Save account roles with a company",
    description:
      "Confirms the requested role set and company membership in one transaction. Include the client role and select an active organisation. Internal company management can link an organisation for an account below its current authority. Internal administrators can link another administrator and update their own roles within the self-service boundary.",
    parameters: {
      p_user_id: id,
      p_roles: { type: "array", minItems: 1, maxItems: 8, items: accountRole },
      p_organisation_id: id,
    },
    errors: {
      "400":
        "Invalid role list or protected final administrative or teaching role.",
      "403":
        "The caller lacks authority for the target, requested roles or organisation.",
    },
  },
  set_user_active: {
    summary: "Suspend or reactivate a managed internal account",
    description:
      "Requires users.manage and users.roles.manage. Administrators may manage another administrator. Other callers require higher account authority than the target. Self-service activation changes and disabling the last active administrator are blocked. The target's roles and retained records are preserved. An unchanged state has no additional audit event.",
    parameters: { p_user_id: id, p_active: { type: "boolean" } },
    errors: {
      "400":
        "SQLSTATE 22023 if the decision is invalid or would disable the last active administrator.",
      "403":
        "The target is outside the caller's current account-management authority.",
    },
  },
};
