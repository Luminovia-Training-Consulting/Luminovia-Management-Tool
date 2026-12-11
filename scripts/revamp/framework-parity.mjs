// Compare the staged Rust framework deadlines against the retained TypeScript
// worksheet, including invalid input that still returns order information.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { pathToFileURL } from "node:url";

const [binary, source] = process.argv.slice(2);
const legacy = await import(pathToFileURL(source).href);
const encode = (value) => Buffer.from(value, "utf8").toString("hex");
const cases = [];
function add(first, last, receipt, invoice) {
  const d = legacy.frameworkPaymentDates(first, last, receipt, invoice);
  cases.push({
    input: ["framework", first, last, receipt, invoice]
      .map((item, index) => (index ? encode(item) : item))
      .join("\t"),
    output: [
      String(d.validOrder),
      d.final,
      d.interim,
      d.customer,
      d.shortNotice,
    ]
      .map((value) => value ?? "-")
      .join("\t"),
  });
}
for (const state of [
  ["2026-10-14", "2026-10-29", "", ""],
  ["2026-10-14", "2026-10-30", "", ""],
  ["2026-10-14", "2026-11-04", "2026-12-20", "2024-01-30"],
  ["2026-11-04", "2026-11-03", "2026-11-05", "2026-02-29"],
  ["", "2026-11-03", "9999-12-31", "0000-01-01"],
  ["\u{10000}", "\uE000", "2024-02-29", "2024-01-31"],
  ["\uE000", "\u{10000}", "9999-12-17", "0001-01-31"],
])
  add(...state);
const date = (year, month, day) =>
  String(year).padStart(4, "0") +
  "-" +
  String(month).padStart(2, "0") +
  "-" +
  String(day).padStart(2, "0");
const years = [
  1, 4, 99, 100, 400, 1582, 1700, 1800, 1900, 1996, 1999, 2000, 2001, 2024,
  2025, 2026, 2100, 2400, 9998, 9999,
];
for (const year of years) {
  for (let month = 1; month <= 12; month++) {
    for (let day = 0; day <= 32; day++) {
      const first = date(year, month, day);
      const last = date(year, month, 20);
      add(first, last, first, last);
      add(last, first, last, first);
    }
  }
}
const input = cases.map((entry) => entry.input).join("\n") + "\n";
const observed = execFileSync(binary, [], {
  input,
  encoding: "utf8",
  maxBuffer: 8 * 1024 * 1024,
})
  .trimEnd()
  .split(/\r?\n/);
assert.equal(observed.length, cases.length);
for (let index = 0; index < cases.length; index++) {
  assert.equal(observed[index], cases[index].output, cases[index].input);
}
console.log(`${cases.length} matched legacy framework payment date results.`);
