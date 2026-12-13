import { useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Field, Loading, Notice } from "../../components/common";
import { Button } from "../../components/ui/button";
import { Dialog } from "../../components/ui/dialog";
import { useOnline } from "../../lib/online";
import { useAuth } from "../auth/auth-context";
import { checkedMutationSession } from "../auth/mutation-session";
import { downloadFileSelection } from "../files/file-batch-download";
import { readPortalDocument } from "./api";
import {
  changeCourseMaterialMetadata,
  readCourseShareRights,
  removeCourseMaterialShare,
  type CourseMaterial,
  type CourseMaterialSession,
} from "./material-library-api";

export type CourseMaterialSelectionRow = {
  id: string;
  name: string;
  courseId: string;
  courseTitle?: string;
  canDownload: boolean;
  canRemove: boolean | null;
  material?: CourseMaterial;
};

type Action = "archive" | "tag" | "remove";

type Review = {
  action: Action;
  items: CourseMaterialSelectionRow[];
  skipped: number;
};

export function CourseMaterialBulkActions({
  actor,
  academy,
  selected,
  selectionBusy,
  restore = false,
  loadMetadata,
  clearSucceeded,
}: {
  actor: string;
  academy: boolean;
  selected: ReadonlyMap<string, CourseMaterialSelectionRow>;
  selectionBusy: boolean;
  restore?: boolean;
  loadMetadata?: (
    identity: CourseMaterialSession,
    signal: AbortSignal,
  ) => Promise<CourseMaterial[]>;
  clearSucceeded: (
    ids: readonly string[],
    courseIds: readonly string[],
  ) => Promise<unknown>;
}) {
  const { t } = useTranslation("learning");
  const { session } = useAuth();
  const online = useOnline();
  const controller = useRef<AbortController | null>(null);
  useEffect(() => () => controller.current?.abort(), []);
  const [action, setAction] = useState<Action>();
  const [review, setReview] = useState<Review>();
  const [tag, setTag] = useState("");
  const [busy, setBusy] = useState(false);
  const [outcome, setOutcome] = useState<{ success: number; failed: number }>();
  const [error, setError] = useState(false);
  const tagId = useId();
  const rows = [...selected.values()];
  const downloads = rows.filter(({ canDownload }) => canDownload);
  const editable =
    Boolean(loadMetadata) ||
    rows.some(({ material }) => material?.can_edit_metadata);
  const removable = rows.some(({ canRemove }) => canRemove !== false);
  const tagReady = tag.trim().length > 0 && !tag.includes(",");
  const disabled = !online || !session || selectionBusy || busy;
  const labels = {
    archive: restore
      ? t("materialLibraryRestore")
      : t("materialLibraryArchiveAction"),
    remove: t("materialBulkRemove"),
    tag: t("materialBulkTag"),
  };

  function start() {
    controller.current?.abort();
    const operation = new AbortController();
    controller.current = operation;
    setError(false);
    setOutcome(undefined);
    return operation.signal;
  }

  async function assertSession(
    identity: CourseMaterialSession,
    signal: AbortSignal,
  ) {
    signal.throwIfAborted();
    await checkedMutationSession(identity.actor, identity.session);
    signal.throwIfAborted();
  }

  async function prepare(next: Action) {
    const signal = start();
    setAction(next);
    setReview(undefined);
    setTag("");
    try {
      const identity = { actor, session };
      let items: CourseMaterialSelectionRow[];
      if (next === "remove") {
        const rights = new Map<string, boolean>();
        const courses = new Set(
          rows
            .filter(({ canRemove }) => canRemove === null)
            .map(({ courseId }) => courseId),
        );
        const courseIds = [...courses];
        for (let offset = 0; offset < courseIds.length; offset += 4) {
          const projections = await Promise.all(
            courseIds
              .slice(offset, offset + 4)
              .map((courseId) =>
                readCourseShareRights(courseId, identity, signal),
              ),
          );
          for (const shares of projections)
            for (const share of shares) rights.set(share.id, share.can_remove);
        }
        items = rows.filter(
          ({ id, canRemove }) => canRemove === true || rights.get(id) === true,
        );
      } else {
        const metadata = loadMetadata
          ? new Map(
              (await loadMetadata(identity, signal)).map((item) => [
                item.id,
                item,
              ]),
            )
          : undefined;
        items = rows.flatMap((row) => {
          const material = metadata?.get(row.id) ?? row.material;
          if (!material?.can_edit_metadata) return [];
          if (
            next === "archive" &&
            Boolean(material.metadata?.library_archived) !== restore
          )
            return [];
          return [{ ...row, material }];
        });
      }
      await assertSession(identity, signal);
      setReview({ action: next, items, skipped: rows.length - items.length });
    } catch {
      if (!signal.aborted) setError(true);
    }
  }

  async function apply() {
    if (!review || !review.items.length || busy) return;
    const signal = start();
    const identity = { actor, session };
    setBusy(true);
    let failed = 0;
    const successes: CourseMaterialSelectionRow[] = [];
    try {
      for (const row of review.items) {
        try {
          signal.throwIfAborted();
          if (review.action === "remove") {
            await removeCourseMaterialShare(
              row.courseId,
              row.id,
              academy,
              identity,
            );
          } else {
            if (!row.material)
              throw new Error("course_material_edit_unavailable");
            await changeCourseMaterialMetadata(
              row.material,
              review.action === "archive"
                ? { archived: !restore }
                : { tag: tag.trim() },
              identity,
            );
          }
          successes.push(row);
        } catch {
          if (signal.aborted) return;
          failed++;
        }
      }
      await assertSession(identity, signal);
      setAction(undefined);
      setReview(undefined);
      setOutcome({ success: successes.length, failed });
      if (successes.length)
        await clearSucceeded(
          successes.map(({ id }) => id),
          [...new Set(successes.map(({ courseId }) => courseId))],
        );
    } catch {
      if (!signal.aborted) setError(true);
    } finally {
      if (!signal.aborted) setBusy(false);
    }
  }

  async function download() {
    const signal = start();
    const identity = { actor, session };
    setBusy(true);
    try {
      await downloadFileSelection(
        downloads.map(({ id, name }) => ({
          name,
          read: (itemSignal) =>
            readPortalDocument(
              { kind: "resource", id },
              itemSignal,
              actor,
              identity.session ?? undefined,
            ),
        })),
        signal,
        () => assertSession(identity, signal),
      );
    } catch {
      if (!signal.aborted) setError(true);
    } finally {
      if (!signal.aborted) setBusy(false);
    }
  }

  return (
    <>
      {selected.size > 0 && (
        <div className="form-actions">
          {downloads.length > 0 && (
            <Button
              type="button"
              variant="secondary"
              disabled={disabled}
              onClick={() => void download()}
            >
              {t("files:batchDownload")}
            </Button>
          )}
          {editable && (
            <>
              <Button
                type="button"
                variant="secondary"
                disabled={disabled}
                onClick={() => void prepare("archive")}
              >
                {labels.archive}
              </Button>
              <Button
                type="button"
                variant="secondary"
                disabled={disabled}
                onClick={() => void prepare("tag")}
              >
                {labels.tag}
              </Button>
            </>
          )}
          {removable && (
            <Button
              type="button"
              variant="secondary"
              disabled={disabled}
              onClick={() => void prepare("remove")}
            >
              {labels.remove}
            </Button>
          )}
        </div>
      )}
      {downloads.length > 0 && downloads.length < selected.size && (
        <p className="text-sm text-muted-foreground">
          {t("materialBulkDownloadRestricted", { count: downloads.length })}
        </p>
      )}
      {!action && error && (
        <Notice kind="error">{t("materialBulkFailed")}</Notice>
      )}
      {outcome && (
        <Notice kind={outcome.failed ? "error" : "success"}>
          {t("materialBulkResult", outcome)}
        </Notice>
      )}
      <Dialog
        wide
        open={Boolean(action)}
        title={action ? labels[action] : ""}
        description={
          action === "remove"
            ? t("materialBulkRemoveHelp")
            : action === "archive" && !restore
              ? t("materialLibraryStatusHelp")
              : ""
        }
        closeDisabled={busy}
        onOpenChange={(open) => {
          if (!open && !busy) {
            controller.current?.abort();
            setAction(undefined);
            setReview(undefined);
            setError(false);
          }
        }}
      >
        {error ? (
          <Notice kind="error">{t("materialBulkFailed")}</Notice>
        ) : !review ? (
          <Loading />
        ) : (
          <>
            {review.skipped > 0 && (
              <p>{t("materialBulkSkipped", { count: review.skipped })}</p>
            )}
            {review.items.length > 0 ? (
              <>
                <ul className="max-h-48 space-y-1 overflow-y-auto [overflow-wrap:anywhere]">
                  {review.items.map(({ id, name, courseTitle }) => (
                    <li key={id}>
                      {name}
                      {courseTitle && ` · ${courseTitle}`}
                    </li>
                  ))}
                </ul>
                {action === "tag" && (
                  <Field id={tagId} label={t("materialBulkTagName")}>
                    <input
                      id={tagId}
                      value={tag}
                      maxLength={40}
                      onChange={(event) => setTag(event.target.value)}
                    />
                  </Field>
                )}
                <Button
                  type="button"
                  variant={action === "remove" ? "danger" : "default"}
                  disabled={disabled || (action === "tag" && !tagReady)}
                  onClick={() => void apply()}
                >
                  {t("materialBulkApply", { count: review.items.length })}
                </Button>
              </>
            ) : (
              <p>{t("materialBulkNoEligible")}</p>
            )}
          </>
        )}
      </Dialog>
    </>
  );
}
