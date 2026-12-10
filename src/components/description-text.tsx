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
  const lead = description.split("\n", 5).slice(0, 4).join("\n");
  const clipped = Array.from(lead).slice(0, 420).join("");
  const long = clipped.length < description.length;
  const preview =
    (clipped === lead ? clipped : clipped.replace(/\s+\S*$/u, "")) || clipped;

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
