/** Text for the finance-only cancellation and delivery worksheet. */
import i18n from "../../lib/i18n";

import { pairs } from "../../../frontend/shared/finance/settlement-text.ts";

for (const [language, index] of [
  ["de", 0],
  ["en", 1],
] as const) {
  i18n.addResourceBundle(
    language,
    "invoiceSettlement",
    Object.fromEntries(
      Object.entries(pairs).map(([key, pair]) => [key, pair[index]]),
    ),
    true,
    true,
  );
}
