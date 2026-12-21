/** Labels for the portal's reviewed JSON transfer and scoped downloads in both languages. */
import i18n from "../../lib/i18n";

import { labels } from "../../../frontend/shared/courses/labels.ts";
for (const [index, locale] of ["de", "en"].entries())
  i18n.addResourceBundle(
    locale,
    "courseJsonTransfer",
    Object.fromEntries(
      Object.entries(labels).map(([key, text]) => [key, text[index]]),
    ),
    true,
    true,
  );
