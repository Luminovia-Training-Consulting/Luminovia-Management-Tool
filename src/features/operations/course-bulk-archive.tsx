import { Check } from "lucide-react";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Notice } from "../../components/common";
import { Button } from "../../components/ui/button";
import { Dialog } from "../../components/ui/dialog";
import { dateTime } from "../../lib/dates";
import { useOnline } from "../../lib/online";
import type { useCourseBulkArchive } from "./use-course-bulk-archive";
import {
  courseBulkBatchLimit,
  type CourseBulkArchiveItem,
} from "./course-bulk-archive-schema";
import "./i18n";

type ArchiveControls = ReturnType<typeof useCourseBulkArchive>;

export function CourseBulkArchiveSelection({
  item,
  controls,
  tile = false,
  checkboxOnly = false,
}: {
  item: CourseBulkArchiveItem;
  controls: ArchiveControls;
  tile?: boolean;
  checkboxOnly?: boolean;
}) {
  const { t } = useTranslation("operations");
  const checked = controls.selected.has(item.id);
  return (
    <label className={tile ? "course-tile-selection" : "checkbox-label"}>
      <input
        type="checkbox"
        className={tile ? "sr-only" : undefined}
        checked={checked}
        aria-label={t("bulkSelectCourse", {
          title: item.title,
          company: item.organisation_name,
        })}
        onChange={(event) =>
          controls.setSelected(item, event.currentTarget.checked)
        }
      />
      {tile ? (
        <span aria-hidden="true" className="course-tile-check">
          <Check size={13} />
        </span>
      ) : (
        !checkboxOnly && t("bulkSelect")
      )}
    </label>
  );
}

/** Scope bulk selection to the displayed cards or the fully loaded filter. */
export function CourseBulkSelectionActions({
  controls,
  visible,
  matching,
}: {
  controls: ArchiveControls;
  visible: readonly CourseBulkArchiveItem[];
  matching: readonly CourseBulkArchiveItem[];
}) {
  const { t } = useTranslation("operations");
  const isExactSelection = (items: readonly CourseBulkArchiveItem[]) =>
    controls.selected.size === items.length &&
    items.every(({ id }) => controls.selected.has(id));
  return (
    <div className="page-actions">
      <Button
        type="button"
        variant="secondary"
        disabled={isExactSelection(visible)}
        onClick={() => controls.replaceSelection(visible)}
      >
        {t("bulkSelectVisible", { count: visible.length })}
      </Button>
      {matching.length > visible.length && (
        <Button
          type="button"
          variant="secondary"
          disabled={isExactSelection(matching)}
          onClick={() => controls.replaceSelection(matching)}
        >
          {t("bulkSelectMatching", { count: matching.length })}
        </Button>
      )}
    </div>
  );
}

export function CourseBulkArchiveActions({
  controls,
  selectionAction,
}: {
  controls: ArchiveControls;
  selectionAction?: ReactNode;
}) {
  const { t, i18n } = useTranslation("operations");
  const online = useOnline();
  const { selection, archiveBatch, preview, save } = controls;
  if (!selection.length) return null;
  const reviewLabel = (archive: boolean, count?: number) =>
    count === undefined
      ? t(archive ? "bulkArchiveReview" : "bulkRestoreReview")
      : t(archive ? "bulkArchiveBatchReview" : "bulkRestoreBatchReview", {
          count,
        });
  return (
    <>
      <div className="page-actions">
        <span aria-live="polite">
          {t("bulkCoursesSelected", { count: selection.length })}
        </span>
        {selection.length > courseBulkBatchLimit && (
          <small className="muted">
            {t("bulkBatchLimit", { count: courseBulkBatchLimit })}
          </small>
        )}
        {[true, false].map((archive) => (
          <Button
            key={String(archive)}
            type="button"
            variant="secondary"
            disabled={
              !online ||
              archiveBatch.length < 2 ||
              archiveBatch.some((item) => Boolean(item.archived_at) === archive)
            }
            onClick={() => controls.review(archive)}
          >
            {reviewLabel(
              archive,
              archiveBatch.length < selection.length
                ? archiveBatch.length
                : undefined,
            )}
          </Button>
        ))}
        {selectionAction}
        <Button variant="ghost" type="button" onClick={controls.clear}>
          {t("bulkClearSelection")}
        </Button>
      </div>
      <Dialog
        open={Boolean(preview)}
        title={reviewLabel(
          preview?.archive ?? true,
          preview?.hasRemaining ? preview.items.length : undefined,
        )}
        description={t("bulkReviewHelp")}
        closeDisabled={save.isPending}
        onOpenChange={(open) => {
          if (!open && !save.isPending) controls.close();
        }}
      >
        {preview && (
          <>
            <ul>
              {preview.items.map((item) => (
                <li key={item.id}>
                  {item.title} · {item.organisation_name}
                  {item.starts_at && (
                    <>
                      {" "}
                      ·{" "}
                      {dateTime(item.starts_at, i18n.language, item.time_zone)}
                    </>
                  )}
                </li>
              ))}
            </ul>
            {save.isError && (
              <Notice kind="error">{t("bulkArchiveFailed")}</Notice>
            )}
            <Button
              disabled={!online || save.isPending || save.isError}
              onClick={() => save.mutate(preview)}
            >
              {t("bulkArchiveConfirm")}
            </Button>
          </>
        )}
      </Dialog>
    </>
  );
}
