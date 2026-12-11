// Compare the retained TypeScript invoice behavior with the isolated Rust probe.
// Run with the compiled invoice_contract_probe and the invoice-submission.ts path.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { pathToFileURL } from "node:url";

const [binary, source] = process.argv.slice(2);
const legacy = await import(pathToFileURL(source).href);
const encode = (value) => Buffer.from(value, "utf8").toString("hex");
const cases = [];
const amount = (input) =>
  cases.push({
    record: "amount\t" + encode(input),
    expected: legacy.parseInvoiceAmountCents(input),
  });
const date = (issue, due) =>
  cases.push({
    record: ["date", encode(issue), encode(due)].join("\t"),
    expected: legacy.resolveInvoiceDueDate(issue, due),
  });
const sample = [
  "",
  "0",
  "00",
  "12,34",
  "12.3",
  "10000000000",
  "9999999999.99",
  "1.200,00",
  "-1",
  "3.",
  "3,",
  "12\n",
  "\uFEFF12.00\uFEFF",
  "\u008512\u0085",
  "\u001c12",
  "\u00A012.34\u2029",
  "１２",
  "½",
  "🧪",
  "1.000",
  "1,2.3",
];
for (const value of sample) amount(value);
for (let i = 0; i < 8192; i++) {
  const dollars = (i * 1931911) % 10000000000;
  const fraction = String((i * 37) % 100).padStart(2, "0");
  amount(String(dollars).padStart(10, "0") + (i % 2 ? "." : ",") + fraction);
}
const years = [
  1, 4, 99, 100, 400, 1582, 1700, 1800, 1900, 1996, 1999, 2000, 2001, 2024,
  2025, 2026, 2100, 2400, 9998, 9999,
];
for (const year of years) {
  for (let month = 1; month <= 12; month++) {
    for (let day = 0; day <= 32; day++) {
      const issue = [
        String(year).padStart(4, "0"),
        String(month).padStart(2, "0"),
        String(day).padStart(2, "0"),
      ].join("-");
      date(issue, "");
      if (day > 0) date(issue, issue);
    }
  }
}
for (const [issue, due] of [
  ["0000-01-01", ""],
  ["2026-03-29", "2026-03-28"],
  ["2026-03-29", "2026-04-29"],
  ["2026–03–29", ""],
  ["2026-03-29T00:00:00Z", ""],
  ["2026-03-29", " "],
  ["2026-02-01", "2026-02-30"],
  ["2026-02-01\n", ""],
  ["2026-02-01", "2026-02-01\n"],
])
  date(issue, due);
const records = cases.map((entry) => entry.record).join("\n") + "\n";
const observed = execFileSync(binary, [], {
  input: records,
  encoding: "utf8",
  maxBuffer: 8 * 1024 * 1024,
})
  .trimEnd()
  .split(/\r?\n/);
assert.equal(observed.length, cases.length);
for (let i = 0; i < cases.length; i++) {
  assert.equal(
    observed[i],
    cases[i].expected === null ? "-" : String(cases[i].expected),
    cases[i].record,
  );
}
console.log(
  `${cases.length} matched legacy invoice amount and civil-date results.`,
);
