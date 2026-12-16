// @vitest-environment node
/** Verify dates at the invoice boundary without relying on the machine time zone. */
import { describe, expect, it } from "vitest";
import invoiceContract from "../../../backend/tests/fixtures/invoice-contract.json";
import {
  parseInvoiceAmountCents,
  resolveInvoiceDueDate,
} from "./invoice-submission";

describe("invoice payment term", () => {
  it.each([
    ["2024-01-30", "2024-02-29"],
    ["2025-01-30", "2025-03-01"],
    ["2026-03-15", "2026-04-14"],
    ["2026-12-20", "2027-01-19"],
  ])("adds 30 calendar days to %s", (issue, expected) => {
    expect(resolveInvoiceDueDate(issue, "")).toBe(expected);
  });

  it.each([
    ["2025-02-29", ""],
    ["2026-05-01", "2026-04-30"],
    ["2026-05-01", "2026-05-32"],
    ["2026-05-01T00:00:00Z", ""],
    ["0000-05-01", ""],
    ["9999-12-31", ""],
  ])("rejects invalid dates %s and %s", (issue, due) => {
    expect(resolveInvoiceDueDate(issue, due)).toBeNull();
  });

  it("keeps a valid agreed date, including payment due on issue", () => {
    expect(resolveInvoiceDueDate("2026-05-01", "2026-05-01")).toBe(
      "2026-05-01",
    );
    expect(resolveInvoiceDueDate("2026-05-01", "2026-07-01")).toBe(
      "2026-07-01",
    );
  });
});

it("parses invoice amounts consistently without accepting extra decimals or signed/grouped input", () => {
  expect(parseInvoiceAmountCents(" 12,34 ")).toBe(1234);
  expect(parseInvoiceAmountCents("9999999999.99")).toBe(999999999999);
  expect(parseInvoiceAmountCents("0")).toBe(0);
  for (const amount of ["", "5.001", "-20", "1,200.00", "10000000000"]) {
    expect(parseInvoiceAmountCents(amount)).toBeNull();
  }
});

describe("shared invoice contract", () => {
  it.each(invoiceContract.amounts)("$id", ({ input, expectedCents }) => {
    expect(parseInvoiceAmountCents(input)).toBe(expectedCents);
  });

  it.each(invoiceContract.dueDates)(
    "$id",
    ({ issueDate, dueDate, expectedDueDate }) => {
      expect(resolveInvoiceDueDate(issueDate, dueDate)).toBe(expectedDueDate);
    },
  );
});
