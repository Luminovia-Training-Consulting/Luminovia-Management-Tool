import { createHash } from "node:crypto";

// These exact released sources used the CLI's transaction handling. Keep their
// historical bytes and give the candidate and Academy replays the same envelope.
const releasedUnwrappedMigrations = new Map([
  [
    "20261123021230_job_material_archiving.sql",
    "6f818242ba0b1da6f4e001f1ca1b374940cc329c36be49564a6c0e9fe59fafd2",
  ],
  [
    "20261126205000_lms_portfolio_lifecycle.sql",
    "51ea63a26ae826ca177ed5a5c300730d11339ba8df7facf1be86429a9f7d8da5",
  ],
  [
    "20261202120839_delivery_details_for_standard_learners.sql",
    "1af2468506fe28aa26ad29b4dbac6f871fcfec71800fa01377e6201cf13be8a4",
  ],
  [
    "20261203143000_english_default_profile_locale.sql",
    "a95b69fbca6231edc433a727a25988a81d9e9e2728c22ef7b01ca041a0cef76d",
  ],
  [
    "20261203143100_exact_company_request_read.sql",
    "e7f7c2952b40bc2f9416aef07f60f4c75e24e427398a5798f5d477c4ac1e094b",
  ],
]);

/** Wrap only exact historical migrations that predate an explicit envelope. */
export function migrationTransaction(filename, source) {
  const expected = releasedUnwrappedMigrations.get(filename);
  if (
    expected &&
    createHash("sha256").update(source).digest("hex") === expected
  )
    return `BEGIN;\n${source}\nCOMMIT;\n`;
  return source;
}
