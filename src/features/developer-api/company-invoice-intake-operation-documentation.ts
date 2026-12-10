/** Internal native invoice intake does not grant access to the finance register. */
import { z } from "zod";
import {
  intakeAgreementPageSchema,
  intakeCandidatesSchema,
  intakeListSchema,
  intakePageSchema,
  intakePayloadSchema,
  intakeRowSchema,
  intakeStatuses,
} from "../accounting/company-invoice-intake-schema.ts";

const uuid = { type: "string", format: "uuid" };
const envelope = z.toJSONSchema(intakePayloadSchema, { io: "input" });
const result = z.toJSONSchema(intakeRowSchema);

const reviewer =
  "Requires an active internal account with finance.gross.read, or the management role with both jobs.manage and organisations.manage.";

export const companyInvoiceIntakeOperationDocumentation = {
  company_invoice_intake_candidates: {
    summary: "List eligible agreements for a company invoice submission",
    description:
      "Requires the caller's current company membership in the named organisation. Returns the newest 200 eligible accepted agreements with their original currency and exact decimal-string charges. Approved invoices, pending submissions and incompatible staffing reservations exclude agreements from selection. Submission still checks every selected agreement.",
    parameters: { p_organisation_id: uuid },
    result: z.toJSONSchema(intakeCandidatesSchema),
    errors: {
      "403": "Current active membership in this company is required (42501).",
    },
  },
  company_invoice_intake_candidates_page: {
    summary: "Find and page eligible company invoice agreements",
    requestBodyOnly:
      "Keep company agreement searches and selected claims in the request body.",
    description:
      "Requires current active membership in the named company. Searches eligible agreement titles for literal text and returns at most 25 matches in newest-first cursor order. Use an empty search and null cursor values for the first unfiltered page. Continue with the same company, search and cursor returned by the prior result. Up to 50 selected claim IDs are rechecked independently of the search and returned only when still eligible for this company. Charges use their original currencies and exact decimal strings.",
    parameters: {
      p_organisation_id: uuid,
      p_search: { type: "string", maxLength: 100 },
      p_before_at: { type: ["string", "null"], format: "date-time" },
      p_before_id: { type: ["string", "null"], format: "uuid" },
      p_selected_ids: {
        type: "array",
        maxItems: 50,
        uniqueItems: true,
        items: uuid,
      },
    },
    result: z.toJSONSchema(intakeAgreementPageSchema),
    errors: {
      "400": "Invalid search, cursor or selection (22023).",
      "403": "Current active membership in this company is required (42501).",
    },
  },
  company_invoice_intakes: {
    summary: "List company invoice submissions and review decisions",
    description: `A current company member supplies its own organisation ID. A reviewer can omit that filter for the whole queue. ${reviewer} The original call returns up to 100 newest matching submissions. For a page of at most 25, send all four parameters. Use null for both cursor parameters on the first page. Use the returned next_cursor values with the same company and status for later pages. Evidence references authorize no download on their own. Rejection releases reserved agreements and the PDF reference from the shared review projection. Review explanations are visible to the company.`,
    parameters: {
      p_organisation_id: {
        type: ["string", "null"],
        format: "uuid",
        default: null,
        description:
          "Current members supply their company. Only authorized reviewers may omit the organisation filter.",
      },
      p_status: {
        type: ["string", "null"],
        enum: [...intakeStatuses, null],
        default: null,
        description: "Use null or omit for all visible review statuses.",
      },
      p_before_submitted_at: { type: ["string", "null"], format: "date-time" },
      p_before_id: { type: ["string", "null"], format: "uuid" },
    },
    result: {
      anyOf: [
        z.toJSONSchema(intakeListSchema),
        z.toJSONSchema(intakePageSchema),
      ],
    },
    errors: {
      "400": "Unknown review status or invalid page cursor (22023).",
      "403":
        "The requested queue is outside the current company or reviewer authority (42501).",
    },
  },
  submit_company_invoice_intake: {
    summary: "Submit an exact company invoice PDF for review",
    description:
      "Requires current membership in the selected company. Submit a previously issued invoice, one to 50 distinct eligible accepted claim IDs from that company in one currency, and the exact clean single PDF version owned and uploaded by the caller. A file reserved by another workflow is ineligible. An identical request under the same caller and request ID returns its current receipt. Pending submission reserves those agreements without changing recorded balances.",
    parameters: {
      p_organisation_id: uuid,
      p_request_id: {
        ...uuid,
        description: "Reuse for an identical submission under the same actor.",
      },
      p_payload: {
        ...envelope,
        properties: {
          ...envelope.properties,
          claim_ids: {
            ...z.toJSONSchema(intakePayloadSchema.shape.claim_ids, {
              io: "input",
            }),
            uniqueItems: true,
          },
        },
      },
    },
    result,
    errors: {
      "400":
        "Invalid dates, amount, currency, number, explanation or claim selection (22023).",
      "403":
        "Company membership, claim scope or PDF evidence is ineligible (42501).",
      "409":
        "The request ID, invoice number, reserved agreements or remaining eligible charge conflict (PT409).",
    },
  },
  review_company_invoice_intake: {
    summary: "Approve or reject one version of a submitted company invoice",
    description: `${reviewer} Recheck the exact PDF and agreed charges before deciding. Approval uses the existing accounting writer and stores the reviewed invoice once. Rejection releases the reserved agreements and the shared PDF reference without posting accounting entries. An exact actor-scoped retry returns the prior decision. Current review capability does not enable unrelated finance operations.`,
    parameters: {
      p_intake_id: uuid,
      p_expected_version: {
        type: "integer",
        minimum: 1,
        description: "Version of the pending row the reviewer checked.",
      },
      p_action: { type: "string", enum: ["approve", "reject"] },
      p_reason: {
        type: "string",
        maxLength: 1000,
        description:
          "Shown to the company. Use at least five characters for rejection or when the invoice differs from the accepted charge. Otherwise an empty string is allowed.",
      },
      p_request_id: {
        ...uuid,
        description:
          "Reuse only for the exact decision on the same row and version.",
      },
    },
    result,
    errors: {
      "400": "Invalid decision parameters or explanation (22023).",
      "403":
        "Current reviewer authority, submission scope or exact evidence is unavailable (42501).",
      "409":
        "The submission, destination company, billing state or request identity changed (PT409).",
    },
  },
};
