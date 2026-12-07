import { useId } from "react";
import { Star } from "lucide-react";
import "./star-rating.css";

const stars = [1, 2, 3, 4, 5] as const;

export function StarRating({
  score,
  legend,
  label,
  disabled,
  onChange,
}: {
  score: number | null;
  legend: string;
  label: (value: number) => string;
  disabled: boolean;
  onChange: (value: number) => void;
}) {
  const id = useId();
  return (
    <fieldset className="person-rating-fieldset" disabled={disabled}>
      <legend>{legend}</legend>
      <div className="person-rating-stars">
        {stars.map((value) => (
          <label className="person-rating-star" key={value}>
            <input
              className="sr-only"
              type="radio"
              name={id}
              value={value}
              checked={score === value}
              aria-label={label(value)}
              required
              onChange={() => onChange(value)}
            />
            <Star
              size={16}
              fill={(score ?? 0) >= value ? "currentColor" : "none"}
              aria-hidden="true"
            />
            <span aria-hidden="true">{value}</span>
          </label>
        ))}
      </div>
    </fieldset>
  );
}
