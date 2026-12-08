import { useTranslation } from "react-i18next";
import { Notice } from "../../components/common";
import { Button } from "../../components/ui/button";
import { Dialog } from "../../components/ui/dialog";
import "./lifecycle-i18n";

/** Confirm publication of the exact offer and revision its caller reviewed. */
export function PublicationReviewDialog({
  title,
  online,
  pending,
  stale,
  failed,
  refreshing = false,
  opener,
  close,
  confirm,
}: {
  title: string | null;
  online: boolean;
  pending: boolean;
  stale: boolean;
  failed: boolean;
  refreshing?: boolean;
  opener?: HTMLElement | null;
  close: () => void;
  confirm: () => void;
}) {
  const { t } = useTranslation("jobLifecycle");
  return (
    <Dialog
      open={title !== null}
      onOpenChange={(open) => {
        if (!open) close();
      }}
      returnFocusTo={opener}
      closeDisabled={pending}
      title={t("reviewPublication")}
      description={t("reviewPublicationHint")}
    >
      <p>
        <strong>{title}</strong>
      </p>
      {stale && <Notice kind="error">{t("stale")}</Notice>}
      {failed && !stale && <Notice kind="error">{t("failed")}</Notice>}
      <Button
        type="button"
        disabled={title === null || stale || !online || pending || refreshing}
        onClick={confirm}
      >
        {t("published")}
      </Button>
    </Dialog>
  );
}
