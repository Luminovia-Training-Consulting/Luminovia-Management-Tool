/** Keep long authored descriptions readable and their full text available in place. */
import { useId, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "./ui/button";
import "./description-text.css";

export function DescriptionText({ text }: { text: string }) {
  const { t } = useTranslation();
  const id = useId();
  const [expanded, setExpanded] = useState(false);
  const description = text.trim();
  // Bound work before splitting into lines. A large single paragraph can
  // otherwise allocate a separate array element for every code point.
  const clipped = description.match(/^[\s\S]{0,420}/u)?.[0] ?? "";
  const lead = clipped.split("\n", 4).join("\n");
  const long = lead.length < description.length;
  const partialWord =
    lead === clipped && long && !/\s/u.test(description[clipped.length]);
  const preview = partialWord ? lead.replace(/\s+\S*$/u, "") || lead : lead;

  return (
    <div className="description-text">
      {long && (
        <Button
          type="button"
          variant="ghost"
          aria-expanded={expanded}
          aria-controls={id}
          onClick={() => setExpanded(!expanded)}
        >
          {t(expanded ? "collapseDescription" : "expandDescription")}
        </Button>
      )}
      <p className="preserve-text" id={id}>
        {long && !expanded ? `${preview.trimEnd()}…` : text}
      </p>
    </div>
  );
}
