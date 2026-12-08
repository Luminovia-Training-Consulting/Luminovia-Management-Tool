import { useTranslation } from "react-i18next";
import { Button } from "../../components/ui/button";
import { Dialog } from "../../components/ui/dialog";
import "./course-creator-drafts-i18n";

/** Confirm dismissal without unmounting the editor while its save completes. */
export function CourseDraftCloseDialog({
  open,
  pending,
  offer = false,
  manualEdit = false,
  onResume,
  onClose,
}: {
  open: boolean;
  pending: boolean;
  offer?: boolean;
  manualEdit?: boolean;
  onResume: () => void;
  onClose: () => void;
}) {
  const { t } = useTranslation("courseCreator");
  return (
    <Dialog
      open={open}
      onOpenChange={(next) => {
        if (!next) onResume();
      }}
      title={t(
        manualEdit
          ? "discardCourseEditTitle"
          : offer
            ? "closeOfferDraftTitle"
            : "closeDraftTitle",
      )}
      description={t(
        manualEdit
          ? "discardCourseEditDescription"
          : pending
            ? "closeUnsavedDraft"
            : "closeSavedDraft",
      )}
    >
      <div className="form-actions">
        <Button type="button" variant="secondary" onClick={onResume}>
          {t("resume")}
        </Button>
        <Button
          type="button"
          variant={pending ? "danger" : "default"}
          onClick={onClose}
        >
          {t(
            manualEdit
              ? "discardUnsaved"
              : pending
                ? "closeAnyway"
                : offer
                  ? "closeOfferDraft"
                  : "closeDraft",
          )}
        </Button>
      </div>
    </Dialog>
  );
}
