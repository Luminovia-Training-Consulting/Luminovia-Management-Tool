import { Link } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { ArrowUpRight } from "lucide-react";
import { ProgressRing } from "../../components/progress-ring";
import type { CourseCardReadiness } from "./schema";
import { readinessRingTone } from "./readiness-ring";
import "./i18n";
import "./course-card-progress.css";

/** Link an authorised course card to the actions that account for its server score. */
export function CourseCardProgress({
  course,
}: {
  course: CourseCardReadiness;
}) {
  const { t } = useTranslation("readiness");
  const progress = t("progress", {
    complete: course.completed_count,
    total: course.applicable_count,
  });
  return (
    <Link
      className="course-preparation-entry"
      to={`/readiness/${course.id}`}
      aria-label={t("openProgress", {
        percent: course.percentage,
        progress: [t("title"), progress].join(" "),
        title: course.title,
      })}
    >
      <ProgressRing
        className={readinessRingTone(course.percentage)}
        value={course.percentage}
        label={t("checklist")}
        valueText={progress}
      />
      <span>
        <strong>{t("title")}</strong> <small>{progress}</small>
      </span>
      <ArrowUpRight size={16} aria-hidden="true" />
    </Link>
  );
}
