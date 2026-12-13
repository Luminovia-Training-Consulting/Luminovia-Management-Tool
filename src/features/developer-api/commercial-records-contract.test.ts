// @vitest-environment node
/** Validate finance and legal-history shapes exported to both API views. */
import { describe, expect, it } from "vitest";
import { z } from "zod";
import { portalOpenApi } from "./contract";

const backend = "https://portal.example.invalid";
const pub = (download: boolean) => portalOpenApi(backend, download).paths;
const responses = (download: boolean, name: string) =>
  (
    pub(download)[`/rest/v1/rpc/${name}`].post as {
      responses: Record<
        string,
        {
          content: {
            "application/json": {
              schema: Parameters<typeof z.fromJSONSchema>[0];
            };
          };
        }
      >;
    }
  ).responses;
const example = "62861e9a-912d-4a5e-bb72-3909568180ce";
const time = "2026-11-22T09:30:00+10:00";
const response = (
  name:
    | "contract_records"
    | "invoice_record"
    | "invoice_records"
    | "invoice_payments"
    | "invoice_history"
    | "invoice_history_overview"
    | "finance_earnings_snapshot"
    | "finance_earnings_export",
) =>
  z.fromJSONSchema(
    responses(true, name)["200"].content["application/json"].schema,
  );

describe("restricted contract and finance record schemas", () => {
  it("retains historic drafts with explicit null document fields", () => {
    const record = {
      id: example,
      user_id: example,
      user_name: "Fictional lecturer",
      title: "",
      kind: "master",
      parent_contract_id: null,
      status: "draft",
      effective_from: time,
      expires_at: null,
      version: 1,
      document_version_id: null,
      document_id: null,
      sha256: null,
      acknowledged_at: null,
      created_at: time,
    };
    expect(response("contract_records").safeParse([record]).success).toBe(true);
    expect(
      response("contract_records").safeParse([{ ...record, status: "signed" }])
        .success,
    ).toBe(false);
    expect(
      response("contract_records").safeParse([
        { ...record, sha256: "bad digest" },
      ]).success,
    ).toBe(false);
  });

  it("requires the amount and original currency without expanding invoice metadata", () => {
    const record = {
      id: example,
      user_id: example,
      user_name: "Fictional lecturer",
      number: "FICT-1",
      issued_on: "2026-11-01",
      due_on: "2026-12-01",
      currency: "AUD",
      total_amount: 100,
      paid_amount: 50,
      status: "approved",
      document_id: example,
      document_version_id: example,
      claim_ids: [example],
      created_at: time,
      note: "",
      paid_at: time,
      labels: [],
    };
    expect(response("invoice_records").safeParse([record]).success).toBe(true);
    const credited = {
      ...record,
      total_amount: 0,
      paid_amount: 0,
      status: "paid",
    };
    for (const endpoint of ["invoice_records", "invoice_record"] as const) {
      expect(response(endpoint).safeParse([credited]).success).toBe(true);
      expect(
        response(endpoint).safeParse([{ ...credited, total_amount: -1 }])
          .success,
      ).toBe(false);
    }
    expect(
      response("invoice_history").safeParse({
        items: [credited],
        next_cursor: {
          rank: 4,
          due: record.due_on,
          id: record.id,
          created_at: time,
        },
      }).success,
    ).toBe(true);
    expect(
      response("invoice_history").safeParse({
        items: Array.from({ length: 81 }, () => record),
        next_cursor: null,
      }).success,
    ).toBe(false);
    expect(
      response("invoice_records").safeParse([{ ...record, currency: "USD" }])
        .success,
    ).toBe(true);
    expect(
      response("invoice_records").safeParse([{ ...record, currency: "CHF" }])
        .success,
    ).toBe(true);
    expect(
      response("invoice_records").safeParse([{ ...record, currency: "JPY" }])
        .success,
    ).toBe(false);
    expect(
      response("invoice_records").safeParse([{ ...record, paid_amount: -1 }])
        .success,
    ).toBe(false);
    expect(
      response("invoice_records").safeParse([
        { ...record, secret_document_url: "fictional" },
      ]).success,
    ).toBe(false);
  });

  it("preserves legacy invoice reads and describes complete page cursors", () => {
    const { requestBody } = pub(true)["/rest/v1/rpc/invoice_records"].post as {
      requestBody: {
        required: boolean;
        content: Record<
          string,
          { schema: Parameters<typeof z.fromJSONSchema>[0] }
        >;
      };
    };
    expect(requestBody.required).toBe(false);
    const request = z.fromJSONSchema(
      requestBody.content["application/json"].schema,
    );
    for (const payload of [
      {},
      { p_all: true },
      { p_all: false, p_page_limit: 250 },
      { p_all: true, p_page_limit: 1, p_before_at: null, p_before_id: null },
      {
        p_all: false,
        p_page_limit: 250,
        p_before_at: time,
        p_before_id: example,
      },
    ])
      expect(request.safeParse(payload).success).toBe(true);
    for (const payload of [
      { p_page_limit: 250 },
      { p_all: false, p_page_limit: 251 },
      { p_all: false, p_page_limit: 10, p_before_at: time },
      { p_all: false, p_page_limit: 10, p_before_id: example },
      { p_all: false, p_before_at: time, p_before_id: example },
    ])
      expect(request.safeParse(payload).success).toBe(false);
  });

  it("describes a compact currency overview independently of filtered pages", () => {
    const totals = {
      currency: "AUD",
      invoiced: "100.01",
      paid: "23.45",
      outstanding: "76.56",
    };
    const recent = { ...totals, month: "2026-11" };
    const schema = response("invoice_history_overview");
    expect(
      schema.safeParse({
        labels: ["Fictional"],
        totals: [totals],
        months: [recent],
      }).success,
    ).toBe(true);
    expect(
      schema.safeParse({
        labels: [],
        totals: [{ ...totals, paid: 23.45 }],
        months: [],
      }).success,
    ).toBe(false);
  });

  it("documents a compact complete original-currency earnings export", () => {
    const row = {
      title: "Fictional assignment",
      lecturer_name: "Fictional lecturer",
      customer_name: "Fictional customer",
      starts_at: null,
      total_amount: "120.09",
      currency: "CHF",
      stage: "review",
    };
    const schema = response("finance_earnings_export");
    expect(
      schema.safeParse(Array.from({ length: 1201 }, () => row)).success,
    ).toBe(true);
    expect(schema.safeParse([{ ...row, total_amount: 120.09 }]).success).toBe(
      false,
    );
    expect(
      schema.safeParse([{ ...row, invoice_review_note: "Private review" }])
        .success,
    ).toBe(false);
  });

  it("documents optional exact selection and retained review rows in the earnings snapshot", () => {
    const row = {
      title: "Fictional assignment",
      lecturer_name: "Fictional lecturer",
      customer_name: "Fictional customer",
      starts_at: null,
      ends_at: null,
      amount: 120.09,
      total_amount: 120.09,
      rate_unit: "fixed_total",
      currency: "CHF",
      stage: "review",
      claim_id: example,
      job_id: example,
      lecturer_id: example,
      invoice_id: null,
      invoice_eligible_at: null,
      invoice_review_required: true,
      invoice_review_reason: "cancelled",
      invoice_review_status: null,
      invoice_review_note: null,
    };
    const schema = response("finance_earnings_snapshot");
    expect(
      schema.safeParse(Array.from({ length: 1201 }, () => row)).success,
    ).toBe(true);
    expect(schema.safeParse([]).success).toBe(true);
    expect(schema.safeParse([{ ...row, ordinality: 1 }]).success).toBe(false);
    expect(
      pub(true)["/rest/v1/rpc/finance_earnings_snapshot"],
    ).not.toHaveProperty("get");
  });

  it("keeps voided payments in the history and documents a bodyless reversal", () => {
    const row = {
      id: example,
      amount: 50,
      currency: "EUR",
      paid_at: time,
      reference: "Fictional ledger",
      recorded_by_name: "Administrator",
      created_at: time,
      voided_at: time,
      void_reason: "Duplicate entry",
    };
    expect(response("invoice_payments").safeParse([row]).success).toBe(true);
    expect(
      response("invoice_payments").safeParse([{ ...row, voided_at: undefined }])
        .success,
    ).toBe(false);
    const path = "/rest/v1/rpc/void_invoice_payment";
    expect(pub(true)[path]).toEqual(pub(false)[path]);
    expect(responses(true, "void_invoice_payment")).toHaveProperty("204");
    expect(responses(true, "void_invoice_payment")).not.toHaveProperty("200");
  });
});
