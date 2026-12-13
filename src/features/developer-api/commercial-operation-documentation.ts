/** Business rules for the replayed commercial RPCs in the internal API. */
import { currencyCodes } from "../../lib/currencies.ts";
import { z } from "zod";
import {
  staffLecturerFinanceAccountsSchema,
  staffLecturerFinanceAssignmentPageSchema,
  staffLecturerFinanceReportSchema,
} from "../analytics/lecturer-finance-schema.ts";
import nativeRpc from "../../../data/native-rpc.generated.json" with { type: "json" };
import { financeEarningsSnapshotSchema } from "./commercial-records-contract.ts";

const text = { type: "string" };
const uuid = { ...text, format: "uuid" };
const currency = { type: "string", enum: [...currencyCodes] };
const localMinute = {
  type: "string",
  pattern: "^([01][0-9]|2[0-3]):[0-5][0-9]$",
};
const calculation = {
  type: "object",
  additionalProperties: false,
  required: ["mode", "rate"],
  properties: {
    mode: {
      type: "string",
      enum: ["per_day", "per_hour", "per_teaching_unit"],
    },
    rate: { type: "number", minimum: 0.01, maximum: 1000000, multipleOf: 0.01 },
    max_units: { type: "number", minimum: 0.01, maximum: 32, multipleOf: 0.01 },
    breaks: {
      type: "array",
      minItems: 1,
      items: {
        type: "object",
        additionalProperties: false,
        required: ["index", "start", "end"],
        properties: {
          index: { type: "integer", minimum: 0 },
          start: localMinute,
          end: localMinute,
        },
      },
    },
    pause: { type: "integer", minimum: 0, maximum: 1439 },
    units: { type: "number", minimum: 0.01, maximum: 32, multipleOf: 0.01 },
  },
};
const reportDate = { ...text, format: "date" };
const lecturerFinanceAccess =
  "Requires an active Internal administrator or management account with finance.manage.";
const lecturerFinanceForbidden =
  "Current Internal admin or management access with finance.manage is required (SQLSTATE 42501).";
const reviewReason = ["cancelled", "partial_delivery", "schedule_mismatch"];
const reviewState = {
  type: ["string", "null"],
  enum: ["pending", "resolved", null],
};
const reviewNote = {
  ...text,
  description: "An audit note of 10 to 1,000 characters after trimming.",
  examples: ["Reviewed the assignment and recorded the agreed resolution."],
};
const grossAmount = {
  type: "number",
  minimum: 0.01,
  maximum: 9999999999.99,
  multipleOf: 0.01,
};

/** Extend only the result fields with business rules beyond the SQL signature. */
function describeRows<Rows extends { items: { properties: object } }>(
  schema: Rows,
  fields: Record<string, object>,
) {
  return {
    ...schema,
    items: {
      ...schema.items,
      properties: { ...schema.items.properties, ...fields },
    },
  };
}

const commissionReportResult = describeRows(
  nativeRpc.commission_report.overloads[0].response,
  {
    currency,
    pricing_model: { type: "string", enum: ["commission", "legacy_net"] },
  },
);

/** These entries retain the generated request defaults and per-session REST grants. */
export const commercialOperationDocumentation = {
  internal_course_price: {
    summary: "Read the agreed price for an internal course",
    description:
      "Requires finance.manage and finance.gross.read, plus current access to the job. Returns the agreed internal course price and job currency when the job is an internal company course. The amount is null until a price is recorded. An accessible non-internal job returns null.",
    requestBodyOnly:
      "The job ID belongs in the POST body to keep private finance lookup filters out of URLs and access logs.",
    parameters: { p_job_id: uuid },
    result: {
      anyOf: [
        {
          type: "object",
          additionalProperties: false,
          required: ["amount", "currency"],
          properties: {
            amount: {
              type: ["number", "null"],
              minimum: 0.01,
              maximum: 9999999999.99,
              multipleOf: 0.01,
            },
            currency,
            calculation: { anyOf: [calculation, { type: "null" }] },
          },
        },
        { type: "null" },
      ],
    },
    errors: {
      "403":
        "Current finance permissions and access to the job are required (SQLSTATE 42501).",
    },
  },
  save_internal_course_prices: {
    summary: "Save reviewed prices for confirmed internal courses",
    description:
      "Requires finance.manage and finance.gross.read, and current access to every job. Send 1 to 120 entries with distinct job IDs. Each job must be an internal company course with a confirmed claim. The proposed amount must be from 0.01 to 1,000,000 in the job currency, with at most two decimal places. Set expected to the last-read amount, or null when no price is recorded; unchanged entries are idempotent. For an optional calculation, day rates count distinct local dates. Hour and teaching-unit rates accept either pause (minutes per session) or breaks (up to 12 disjoint local HH:mm intervals per session, zero-based index by ascending session start). Only teaching-unit rates accept units (net units per day) and max_units (cap per local start date). Omit units to calculate from duration less pauses at 45 minutes per unit. Do not mix explicit units and break windows. The total must match. A successful change is audited.",
    parameters: {
      p_prices: {
        type: "array",
        minItems: 1,
        maxItems: 120,
        description:
          "Distinct job IDs are required; JSON Schema cannot express uniqueness by one object property.",
        items: {
          type: "object",
          additionalProperties: false,
          required: ["job_id", "amount", "expected"],
          properties: {
            job_id: uuid,
            amount: {
              type: "number",
              minimum: 0.01,
              maximum: 1000000,
              multipleOf: 0.01,
            },
            expected: { type: ["number", "null"] },
            calculation,
          },
        },
      },
    },
    result: { type: ["integer", "null"], minimum: 0, maximum: 120 },
    errors: {
      "400":
        "The price entries are invalid or a job is not an eligible confirmed internal course (SQLSTATE 22023).",
      "403":
        "Current finance permissions or access to a job are missing (SQLSTATE 42501).",
      "409":
        "The recorded price changed since it was read (SQLSTATE PT409). Reload the price before retrying.",
    },
  },
  acknowledge_contract: {
    summary: "Acknowledge receipt of an exact contract version",
    description:
      "Requires an active account and the recipient of the PDF-backed contract record. Send its stored SHA-256 and a stable client request ID. The result is the receipt ID for this account and contract version. Receipt records are idempotent and record delivery acknowledgement only. Contract effectiveness and signatures are determined separately.",
    parameters: {
      p_contract_id: uuid,
      p_sha256: {
        ...text,
        pattern: "^[a-f0-9]{64}$",
        description: "Exact SHA-256 of the registered contract PDF version.",
      },
      p_client_id: uuid,
    },
    result: uuid,
    errors: {
      "400":
        "The recorded client request ID was reused for different receipt data (SQLSTATE 22023).",
      "403":
        "The contract version or hash is unavailable to the current recipient. An active account and a non-null request ID are required (SQLSTATE 42501).",
    },
  },
  client_organisations: {
    summary: "List current organisations available for client work",
    description:
      "A caller with finance.gross.read can list every nonarchived organisation. A current client can list only nonarchived organisations with a live membership for that account. Other operational callers receive an empty list. Rows include the ID, name and company framework contract readiness, sorted by name, then ID. Contract files and metadata stay private.",
    result: describeRows(nativeRpc.client_organisations.overloads[0].response, {
      has_framework_contract: {
        type: "boolean",
        description:
          "Whether a verified organisation contract is on file for company course planning.",
      },
      id: uuid,
      name: text,
    }),
  },
  commercial_people: {
    summary: "List people available to contract and finance workflows",
    description:
      "An active account can see its own ID and display name. Current contracts.manage, contracts.read or finance.manage grants also include active holders of the lecturer, senior lecturer or administrator role. This selector returns only IDs and display names, sorted by display name and ID. The consuming contract or invoice operation independently authorizes each selected account.",
    result: describeRows(nativeRpc.commercial_people.overloads[0].response, {
      id: uuid,
      display_name: text,
    }),
  },
  commission_report: {
    summary: "Read gross, platform and lecturer amounts for priced jobs",
    description:
      "Requires finance.gross.read. Omit the organisation ID or pass null for all records in the report. Accepted rows use the confirmed claim's stored amounts and applicable accepted assignment amendments. Unallocated offers can have null claim, lecturer and acceptance fields. Legacy net-only rows carry null gross and platform values. Amounts retain their original currencies. Use commission_report_snapshot for one complete JSON array independent of the Data API table row cap.",
    parameters: {
      p_organisation_id: {
        default: null,
        description:
          "Filter to one organisation. Omit or send null for all report rows.",
      },
    },
    result: commissionReportResult,
    errors: {
      "403": "Current gross finance permission is required (SQLSTATE 42501).",
    },
  },
  commission_report_snapshot: {
    summary: "Read the complete authorised gross finance report",
    description:
      "Requires finance.gross.read. Returns the same original-currency offer, accepted amounts and effective amendments as commission_report in one JSON array, ordered by job ID and claim ID. Legacy net-only rows preserve null gross and platform amounts.",
    parameters: {
      p_organisation_id: {
        default: null,
        description:
          "Optional organisation filter. Supply it in the JSON body.",
      },
    },
    requestBodyOnly:
      "Commission report selections belong in the JSON request body.",
    result: commissionReportResult,
    errors: {
      "403": "Current gross finance permission is required (SQLSTATE 42501).",
      "405": "Use POST with a JSON request body.",
    },
  },
  job_commission_report: {
    summary: "Read the price split for one assignment",
    description:
      "Requires finance.gross.read. Reads the selected job with the same original-currency offer, accepted amounts and effective amendments as commission_report. Internal company staffing and unknown job IDs return an empty array.",
    parameters: {
      p_job_id: { ...uuid, description: "The job whose price split to read." },
    },
    result: describeRows(
      nativeRpc.job_commission_report.overloads[0].response,
      {
        currency,
        pricing_model: { type: "string", enum: ["commission", "legacy_net"] },
      },
    ),
    errors: {
      "400": "A job ID is required (SQLSTATE 22023).",
      "403": "Current gross finance permission is required (SQLSTATE 42501).",
    },
  },
  contract_registration_candidates: {
    summary: "List clean contract PDF versions for one account",
    description:
      "Requires contracts.manage. Lists current clean personal contract PDFs owned by the supplied account with a recorded hash. The documents must be live and outside a deletion fence. The result contains version IDs and original file names, newest documents first. Registering a contract separately validates the account and chosen version.",
    parameters: {
      p_user_id: {
        ...uuid,
        description: "Account that owns the contract PDF.",
      },
    },
    result: describeRows(
      nativeRpc.contract_registration_candidates.overloads[0].response,
      {
        version_id: uuid,
        file_name: text,
      },
    ),
    errors: {
      "403":
        "Current contract management permission is required (SQLSTATE 42501).",
    },
  },
  decide_company_lecturer: {
    summary: "Accept or reject a company's lecturer allocation",
    description:
      "Requires a current client membership for the job's single owning organisation. An acceptance records the company's decision for a confirmed allocation. Rejecting a future unbilled allocation releases it transactionally. If invoice items already exist, rejection instead opens a finance review and keeps the allocation. A 204 may therefore indicate either a recorded decision or a pending review. Reload company_lecturer_decisions to see the outcome. Repeating the recorded decision returns success.",
    parameters: {
      p_claim_id: uuid,
      p_decision: { type: "string", enum: ["accepted", "rejected"] },
    },
    errors: {
      "400":
        "The allocation is inactive, eligible work has started, or finance review blocks the acceptance (SQLSTATE 22023).",
      "403":
        "A current client membership for the owning organisation and a permitted decision are required (SQLSTATE 42501).",
    },
  },
  staff_lecturer_finance_accounts: {
    summary: "Find lecturer accounts for financial analytics",
    description:
      lecturerFinanceAccess +
      " Returns up to 50 account IDs and display names. Includes active lecturers and senior lecturers and accounts with a confirmed assignment or a submitted, approved or paid lecturer invoice. Search uses a trimmed, case-insensitive literal substring of the display name.",
    requestBodyOnly:
      "Lecturer name searches belong in the request body to keep names out of URLs and access logs.",
    parameters: {
      p_search: {
        type: ["string", "null"],
        maxLength: 100,
        default: "",
        description:
          "Optional name filter. Omit or send null for an unfiltered list.",
      },
    },
    result: z.toJSONSchema(staffLecturerFinanceAccountsSchema),
    errors: {
      "400": "The trimmed search exceeds 100 characters (SQLSTATE 22023).",
      "403": lecturerFinanceForbidden,
    },
  },
  staff_lecturer_finance_report: {
    summary: "Read one lecturer's monthly finances and period totals",
    description:
      lecturerFinanceAccess +
      " The inclusive range covers up to 731 calendar days in the viewer’s profile time zone. A confirmed assignment and its agreed fee are attributed to its first active session. Sessions count by start date and teaching minutes are clipped to each month. Invoiced and outstanding amounts are based on invoices issued in the range. Outstanding accounts for payments already recorded against those invoices. Paid is net cash by effective date, including repayments, up to report generation. Money uses decimal strings in each original currency. Recorded gross and platform figures require finance.gross.read and use the original revenue ledger. A null value means unavailable. Use the same date basis and currency to compare exported reports.",
    requestBodyOnly:
      "Lecturer IDs and finance report filters belong in the request body to keep them out of URLs and access logs.",
    parameters: {
      p_lecturer_id: {
        ...uuid,
        description:
          "Lecturer account ID from the financial analytics account picker. Retained eligible records can be reported after deactivation.",
      },
      p_from: { ...reportDate, description: "Inclusive report start date." },
      p_until: { ...reportDate, description: "Inclusive report end date." },
    },
    result: z.toJSONSchema(staffLecturerFinanceReportSchema),
    errors: {
      "400":
        "The lecturer or requested reporting dates are invalid (SQLSTATE 22023).",
      "403": lecturerFinanceForbidden,
    },
  },
  staff_lecturer_finance_assignments: {
    summary: "List confirmed courses in one lecturer's finance period",
    description:
      lecturerFinanceAccess +
      " Returns up to 60 named assignments with active sessions overlapping the inclusive range of up to 731 days in the viewer’s profile time zone. States reflect the assignment's active schedule at request time. Sessions count every active interval that overlaps the requested dates and teaching minutes are clipped to that range. The full confirmed fee is shown in its original currency for every listed assignment. fee_in_period identifies fees included in the monthly financial totals under the first active session rule. The first page carries complete counts and scheduled fees by currency for all matching assignments. Send the next cursor's timestamp and claim ID together to continue. The summary is null on later pages. The can_gross flag on each page reflects the current finance.gross.read permission for customer prices and platform shares. The customer price comes from the original revenue ledger. The platform share uses the latest accepted financial amendment or the original ledger if no amendment exists. The job ID is null when the viewer cannot read the linked order.",
    requestBodyOnly:
      "Lecturer IDs, report filters and assignment cursors belong in the request body to keep them out of URLs and access logs.",
    parameters: {
      p_lecturer_id: {
        ...uuid,
        description:
          "Lecturer account ID from the financial analytics account picker. Retained eligible records can be reported after deactivation.",
      },
      p_from: { ...reportDate, description: "Inclusive report start date." },
      p_until: { ...reportDate, description: "Inclusive report end date." },
      p_after_at: {
        type: ["string", "null"],
        format: "date-time",
        default: null,
        description:
          "Timestamp from next_cursor.at. Send it together with p_after_claim_id.",
      },
      p_after_claim_id: {
        type: ["string", "null"],
        format: "uuid",
        default: null,
        description:
          "Claim ID from next_cursor.claim_id. Send it together with p_after_at.",
      },
    },
    result: z.toJSONSchema(staffLecturerFinanceAssignmentPageSchema),
    errors: {
      "400":
        "The lecturer, reporting dates or paired cursor are invalid (SQLSTATE 22023).",
      "403": lecturerFinanceForbidden,
    },
  },
  finance_earnings: {
    summary:
      "Read own teaching earnings or the finance-wide earnings projection",
    description:
      "A current lecturer can read their own rows. With finance.manage, p_all=true includes every lecturer. The default reads the caller's own rows. Confirmed and cancelled allocations carry original-currency compensation, current billing stage, optional invoice and review details. The total incorporates applicable accepted amendments and reviewed exception or closing series amounts. Incomplete blocks indicate review and can lack a billable end date. Use finance_earnings_snapshot for a complete JSON response independent of the Data API table row cap. The invoice and review operations validate current eligibility separately.",
    parameters: {
      p_all: {
        default: false,
        description:
          "True requires finance.manage. False, null or omission limits the result to the current account.",
      },
    },
    result: describeRows(nativeRpc.finance_earnings.overloads[0].response, {
      currency,
      stage: {
        type: "string",
        enum: ["expected", "completed", "invoiced", "paid", "review"],
      },
      invoice_review_required: { type: "boolean" },
      invoice_review_reason: {
        type: ["string", "null"],
        enum: [...reviewReason, null],
      },
      invoice_review_status: reviewState,
    }),
    errors: {
      "403":
        "A current teaching or finance role is required. All-account reads require finance.manage (SQLSTATE 42501).",
    },
  },
  finance_earnings_snapshot: {
    summary:
      "Read the complete authorised earnings selection or one exact claim",
    description:
      "Returns the same original-currency earnings, eligibility and review fields as finance_earnings in a single JSON array. Omit p_claim_id for the complete selection in the existing order. A claim outside the requested scope produces an empty array. A current lecturer can read their own records. Finance-wide access requires finance.manage.",
    parameters: {
      p_all: {
        default: false,
        description:
          "True requires finance.manage. False, null or omission reads only the current account's earnings.",
      },
      p_claim_id: {
        default: null,
        description:
          "Optional exact assignment claim ID. Supply it in the JSON body.",
      },
    },
    requestBodyOnly:
      "Earnings selection and claim identifiers belong in the JSON request body.",
    result: z.toJSONSchema(financeEarningsSnapshotSchema),
    errors: {
      "403":
        "Current teaching or finance authority is required (SQLSTATE 42501).",
      "405": "Use POST with a JSON request body.",
    },
  },
  invoice_review_cases: {
    summary: "List the current finance desk's invoice review cases",
    description:
      "Requires finance.manage. Includes pending requests and requests with an unrevoked exceptional approval while no active invoice item exists for the claim. Rows give the reason, lecturer, assignment, original accepted total and currency, and latest scheduled end if present. Rows are ordered by request time and ID. The projection contains only case metadata.",
    result: describeRows(nativeRpc.invoice_review_cases.overloads[0].response, {
      currency,
      reason: { type: "string", enum: reviewReason },
    }),
    errors: {
      "403":
        "Current finance management permission is required (SQLSTATE 42501).",
    },
  },
  my_invoice_review_candidates: {
    summary: "List own assignments that need a separate invoice review",
    description:
      "Requires a current lecturer or senior lecturer role. Returns the caller's confirmed or cancelled allocations that lack an active invoice item and have a cancellation, released session or schedule mismatch. Superseded sessions are excluded. Latest review state, request date, note and scheduled end are nullable. Rows are newest first. Use request_invoice_review to open a case.",
    result: describeRows(
      nativeRpc.my_invoice_review_candidates.overloads[0].response,
      {
        claim_status: { type: "string", enum: ["confirmed", "cancelled"] },
        reason: { type: "string", enum: reviewReason },
        review_status: reviewState,
      },
    ),
    errors: {
      "403": "The caller must have a current teaching role (SQLSTATE 42501).",
    },
  },
  register_executed_contract: {
    summary: "Register an already executed personal contract PDF",
    description:
      "Requires contracts.manage. Registers a new numbered contract version for an active eligible account using that account's clean personal contract PDF and its stored hash. A master is the default. An addendum requires a PDF-backed prior contract for the same account. Pass a business-required client request ID and reuse it with the same registration data to return the original contract ID. Registration records externally executed terms and notifies the recipient.",
    required: ["p_client_id"],
    parameters: {
      p_user_id: {
        ...uuid,
        description:
          "Active lecturer, senior lecturer or administrator who owns the PDF.",
      },
      p_title: {
        ...text,
        description: "Between 1 and 200 characters after trimming.",
      },
      p_document_version_id: {
        ...uuid,
        description:
          "Version ID of the recipient's clean personal contract PDF.",
      },
      p_effective_from: { ...text, format: "date-time" },
      p_expires_at: {
        description:
          "Null or a timestamp strictly after the effective instant.",
      },
      p_kind: {
        type: "string",
        enum: ["master", "addendum"],
        default: "master",
      },
      p_parent_id: {
        description:
          "Required for an addendum. Omit or send null for a master.",
      },
      p_client_id: {
        ...uuid,
        description:
          "Stable non-null client request ID scoped to the registering account.",
      },
    },
    result: uuid,
    errors: {
      "400":
        "Invalid metadata, ineligible account, invalid parent or a changed retry using the same request ID (SQLSTATE 22023).",
      "403":
        "The caller lacks contract management authority or the recipient's exact clean PDF is unavailable (SQLSTATE 42501).",
    },
  },
  release_company_rejection: {
    summary: "Remove a company's block on a lecturer reclaiming the job",
    description:
      "Requires a current client membership for the job's single owning organisation. The referenced allocation must have a recorded company rejection. Clears unreleased rejections for the same lecturer and job so a new claim can go through the ordinary eligibility checks. The cancelled allocation and decision history are retained. Repeating the release succeeds without adding a second audit event.",
    parameters: { p_claim: uuid },
    errors: {
      "400":
        "The allocation has no recorded rejected decision (SQLSTATE 22023).",
      "403":
        "Current company authority for the allocation is required (SQLSTATE 42501).",
    },
  },
  resolve_company_invoice_rejection: {
    summary:
      "Complete finance review and release an invoiced company rejection",
    description:
      "Requires finance.manage, a pending company rejection and a confirmed allocation with future unreleased sessions. Every historical invoice must already be rejected or cancelled, its item inactive and any payment voided. An audited note accompanies the transactional allocation cancellation and final rejection. This workflow relies on the separately recorded invoice and payment decisions. A previously completed cancellation can be confirmed again without writing another resolution.",
    parameters: { p_claim: uuid, p_note: reviewNote },
    errors: {
      "400":
        "The review, audit note, future allocation or previous invoice and payment decisions do not satisfy the release conditions (SQLSTATE 22023).",
      "403":
        "Current finance management permission is required (SQLSTATE 42501).",
    },
  },
  resolve_invoice_review_request: {
    summary: "Close an invoice review request with an audit note",
    description:
      "Requires finance.manage. Locks and closes the request and records the reviewer and trimmed note. The case records a review decision. Invoice approval, payment and assignment transitions use separate operations. The original reviewer can retry with the same trimmed note. If a different note or reviewer reaches an already resolved request, reload the case before deciding how to proceed.",
    parameters: { p_request_id: uuid, p_note: reviewNote },
    errors: {
      "400":
        "The request or note is invalid, or the case no longer exists (SQLSTATE 22023).",
      "403":
        "Current finance management permission is required (SQLSTATE 42501).",
      "500":
        "An already resolved request conflicts with this reviewer or note (SQLSTATE 40001). Reload it before retrying.",
    },
  },
  review_invoice: {
    summary: "Approve, reject or cancel a submitted invoice record",
    description:
      "Requires finance.manage. Approval activates the invoice items. Rejection and cancellation deactivate them while retaining the submitted snapshot. A zero-balance series invoice becomes paid on approval. Active payment records prevent reclassification. A paid zero-balance series invoice can be rejected or cancelled if it has no active payment. Review records the reviewer, decision and note. Recording a payment uses the separate payment operation.",
    parameters: {
      p_invoice_id: uuid,
      p_status: { type: "string", enum: ["approved", "rejected", "cancelled"] },
      p_note: {
        ...text,
        maxLength: 2000,
        description: "Review note. An empty string is accepted.",
      },
    },
    errors: {
      "400":
        "The invoice, decision or note is invalid, funds were paid, or the invoice items cannot be activated for the current allocations (SQLSTATE 22023).",
      "403":
        "Current finance management permission is required (SQLSTATE 42501).",
      "409":
        "An active invoice item already covers the assignment, or the series or exception approval no longer authorizes activation.",
    },
  },
  set_contract_status: {
    summary: "Activate or expire a recorded contract version",
    description:
      "Requires contracts.manage. Expiring a version records a revocation instant. Activating clears that marker if the contractual expiry has not passed. An expired agreement whose recorded expiry is in the past needs a new executed version. Each update is audited. The stored contract PDF and receipt history are retained.",
    parameters: {
      p_contract_id: uuid,
      p_status: { type: "string", enum: ["active", "expired"] },
    },
    errors: {
      "400":
        "The contract or status is invalid, or the expiry prevents activation (SQLSTATE 22023).",
      "403":
        "Current contract management permission is required (SQLSTATE 42501).",
    },
  },
  set_invoice_labels: {
    summary: "Replace the organisational labels of an invoice",
    description:
      "Requires an active invoice owner or finance.manage. The server trims, deduplicates and sorts the supplied labels and audits an actual change. Pass an empty array to clear them. Repeating the same normalized labels succeeds without adding another audit event. Labels are kept separately from the invoice's financial and PDF snapshot.",
    parameters: {
      p_invoice_id: uuid,
      p_labels: {
        type: "array",
        maxItems: 10,
        items: {
          ...text,
          description:
            "Between 1 and 50 characters after trimming, without control characters.",
        },
        examples: [["Awaiting reconciliation", "Fictional workshop"]],
      },
    },
    errors: {
      "400":
        "The array or its labels violate the count, length or character rules (SQLSTATE 22023).",
      "403":
        "The invoice is unavailable to the current owner or finance manager (SQLSTATE 42501).",
    },
  },
  set_job_commission: {
    summary: "Set original-currency gross pricing on an unaccepted offer",
    description:
      "Requires finance.gross.read or Management authority for an own offer with an explicit platform share. The offer must be draft or published, belong to an organisation and have no assignment history. Gross amounts have two decimal places in the offer's currency. Equal unit and total amounts are required for a fixed total. An explicit platform percentage fixes the fee for every position and replaces a prior daily amount. A gross-only change retains an existing daily amount. Other offers use the applicable role or individual rates when the percentage is omitted. A changed price advances the offer terms version.",
    parameters: {
      p_job_id: uuid,
      p_gross_amount: {
        ...grossAmount,
        description: "Gross amount for the existing rate unit.",
      },
      p_gross_total_amount: {
        ...grossAmount,
        description: "Gross amount for the entire offer.",
      },
      p_platform_percent: {
        type: ["number", "null"],
        minimum: 0,
        maximum: 100,
        multipleOf: 0.01,
        default: null,
        description:
          "Platform share from 0 to 100. Finance administrators can omit or use null to apply role or individual rates.",
      },
    },
    errors: {
      "400":
        "The amounts, applicability to the job or platform percentage are invalid (SQLSTATE 22023).",
      "403": "Current gross finance permission is required (SQLSTATE 42501).",
    },
  },
  set_job_commission_fixed_total: {
    summary: "Set the exact platform amount for an unaccepted offer",
    description:
      "The platform share is a fixed amount in the offer currency and the lecturer receives the remaining gross total. Requires current gross finance or scoped pricing authority. Confirmed assignments retain their accepted pricing.",
    parameters: {
      p_job_id: uuid,
      p_gross_amount: grossAmount,
      p_gross_total_amount: grossAmount,
      p_platform_share_fixed_total: {
        type: "number",
        minimum: 0,
        maximum: 9999999999.99,
        multipleOf: 0.01,
      },
    },
    errors: {
      "400": "The reviewed amounts or offer state are invalid.",
      "403": "Current pricing authority is required for this offer.",
    },
  },
  set_job_commission_daily: {
    summary:
      "Set the exact platform amount per teaching day on an unaccepted offer",
    description:
      "Uses the authorised draft or published offer's current schedule, time zone and currency. Sessions on the same local date count once. The server checks that the daily total fits the gross price and uses the existing version and audit workflow. Requires finance.gross.read or scoped Management pricing access to the matching company offer.",
    parameters: {
      p_job_id: uuid,
      p_gross_amount: grossAmount,
      p_gross_total_amount: grossAmount,
      p_platform_share_per_teaching_day: {
        type: "number",
        minimum: 0,
        maximum: 9999999999.99,
        multipleOf: 0.01,
      },
    },
    errors: {
      "400": "The reviewed amounts, teaching days or offer state are invalid.",
      "403": "Current pricing authority is required for this offer.",
    },
  },
};
