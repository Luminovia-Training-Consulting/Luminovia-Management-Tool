import { useTranslation } from "react-i18next";
import "./course-statistics-i18n";
import "./course-statistics.css";

const scoreFormat = {
  maximumFractionDigits: 2,
  roundingMode: "trunc",
} as const;

export function LecturerRating({
  average,
  count,
}: {
  average: number | null;
  count: number;
}) {
  const { t, i18n } = useTranslation("courseStatistics");
  const band =
    average === null
      ? "none"
      : average < 3
        ? "low"
        : average < 4
          ? "mid"
          : "high";
  const score =
    average === null
      ? null
      : new Intl.NumberFormat(i18n.language, scoreFormat).format(average);
  return (
    <div className="lecturer-rating">
      <span className="lecturer-rating-status" data-rating={band}>
        <span aria-hidden="true" />
        {t(`rating.${band}`)}
      </span>
      {score !== null && (
        <span className="muted">{t("ratingAverage", { score, count })}</span>
      )}
    </div>
  );
}
