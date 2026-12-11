import type { Session } from "@supabase/supabase-js";
import { useQueryClient } from "@tanstack/react-query";
import { useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Field, Notice } from "../../components/common";
import { Button } from "../../components/ui/button";
import { Dialog } from "../../components/ui/dialog";
import { useOnline } from "../../lib/online";
import { checkedMutationSession } from "../auth/mutation-session";
import {
  type BulkDocumentDeletionReview,
  executeBulkDocumentDeletion,
  reviewBulkDocumentDeletions,
} from "../deletions/bulk-document-deletion-api";
import { DeletionImpactList } from "../deletions/deletions";
import { downloadDocument, type PortalDocument } from "./api";
import { saveDocumentOrganisation } from "./discovery-api";
import type { useFileSelection } from "./use-file-selection";
import { downloadFileSelection } from "./file-batch-download";

type BatchAction = "batchArchive" | "batchDelete" | "batchTag";
type Selection = ReturnType<typeof useFileSelection<PortalDocument>>;

export function DocumentBulkActions({
  selection,
  session,
  canDelete,
}: {
  selection: Selection;
  session: Session;
  canDelete: boolean;
}) {
  const { t } = useTranslation("files");
  const { t: common } = useTranslation();
  const { t: deletion } = useTranslation("deletions");
  const id = useId();
  const client = useQueryClient();
  const online = useOnline();
  const request = useRef<AbortController | null>(null);
  const [dialog, setDialog] = useState<{
    action: BatchAction;
    files: PortalDocument[];
  }>();
  const [input, setInput] = useState("");
  const [review, setReview] = useState<BulkDocumentDeletionReview[]>();
  const [running, setRunning] = useState<"download" | "review" | "write">();
  const [result, setResult] = useState<{
    completed: number;
    failed: number;
    message?: string;
  }>();
  const files = Array.from(selection.selected.values());
  const unavailable = !online || selection.busy || Boolean(running);
  const archive = files.every((file) => file.owner_id === session.user.id);
  const tag = files.every((file) => file.personal_version !== undefined);
  const downloadable = files.every(
    (file) => file.status === "clean" && file.current_version_id,
  );
  const plans = review?.flatMap(({ plan }) =>
    plan?.can_confirm && !plan.blockers.length ? [plan] : [],
  );
  const canConfirmDelete =
    canDelete && plans?.length === dialog?.files.length && input === "DELETE";

  useEffect(() => () => request.current?.abort(), []);

  function start(mode: NonNullable<typeof running>) {
    const controller = new AbortController();
    request.current?.abort();
    request.current = controller;
    setRunning(mode);
    setResult(undefined);
    return controller;
  }

  function finish(controller: AbortController) {
    if (request.current === controller) {
      request.current = null;
      setRunning(undefined);
    }
  }

  async function download() {
    const controller = start("download");
    try {
      await downloadFileSelection(
        files.map((file) => ({
          name: file.original_name,
          read: (signal) =>
            downloadDocument(file.id, file.current_version_id, signal, session),
        })),
        controller.signal,
        async () => {
          await checkedMutationSession(session.user.id, session);
        },
      );
    } catch {
      if (!controller.signal.aborted)
        setResult({
          completed: 0,
          failed: 0,
          message: t("batchDownloadFailed"),
        });
    } finally {
      finish(controller);
    }
  }

  async function loadReview(snapshot: PortalDocument[]) {
    setReview(undefined);
    setInput("");
    const controller = start("review");
    try {
      const next = await reviewBulkDocumentDeletions(
        snapshot,
        session,
        controller.signal,
      );
      if (!controller.signal.aborted) setReview(next);
    } catch {
      if (!controller.signal.aborted)
        setResult({ completed: 0, failed: snapshot.length });
    } finally {
      finish(controller);
    }
  }

  function open(action: BatchAction) {
    setInput("");
    setResult(undefined);
    setDialog({ action, files });
    if (action === "batchDelete") void loadReview(files);
  }

  async function apply() {
    if (!dialog || unavailable) return;
    const { action, files: snapshot } = dialog;
    if (action === "batchDelete" && (!plans || !canConfirmDelete)) return;
    const label = input.trim();
    if (action === "batchTag" && !label) return;
    const controller = start("write");
    const { signal } = controller;
    const completed: string[] = [];
    let message: string | undefined;
    try {
      if (action === "batchDelete" && plans) {
        const outcome = await executeBulkDocumentDeletion(
          client,
          session,
          plans,
          signal,
        );
        completed.push(...outcome.completed);
        if (outcome.stopped) message = t("batchDeleteStopped");
      } else {
        let next = 0;
        const applyNext = async () => {
          while (next < snapshot.length && !signal.aborted) {
            const file = snapshot[next++];
            try {
              if (action === "batchArchive") {
                const checked = await checkedMutationSession(
                  session.user.id,
                  session,
                );
                signal.throwIfAborted();
                const { error } = await checked.client
                  .rpc("rename_document", {
                    p_id: file.id,
                    p_name: file.original_name,
                    p_delete: true,
                  })
                  .setHeader(
                    "Authorization",
                    `Bearer ${checked.session.access_token}`,
                  )
                  .abortSignal(signal);
                if (error) throw error;
              } else {
                const tags = file.personal_tags ?? [];
                const exists = tags.some(
                  (tag) => tag.toLowerCase() === label.toLowerCase(),
                );
                await saveDocumentOrganisation(
                  file,
                  exists ? tags : [...tags, label],
                  file.personal_folder ?? "",
                  { session, signal },
                );
              }
              completed.push(file.id);
            } catch {
              // Keep processing the remaining files while this session is authorized.
            }
          }
        };
        await Promise.all(
          Array.from({ length: Math.min(4, snapshot.length) }, applyNext),
        );
      }
    } catch {
      if (action === "batchDelete") message = t("batchDeleteStopped");
    } finally {
      if (!signal.aborted) {
        selection.remove(completed);
        setResult({
          completed: completed.length,
          failed: message ? 0 : snapshot.length - completed.length,
          message,
        });
        setDialog(undefined);
        const filters = [
          { queryKey: ["documents"] },
          { queryKey: ["document"] },
          { queryKey: ["archived-personal-materials"] },
        ];
        await Promise.all(
          filters.map((filter) => client.cancelQueries(filter)),
        );
        void Promise.all(
          filters.map((filter) => client.invalidateQueries(filter)),
        );
      }
      finish(controller);
    }
  }

  return (
    <>
      {selection.active && (
        <>
          <Button
            variant="secondary"
            disabled={unavailable || !downloadable}
            title={!downloadable ? t("batchDownloadUnavailable") : undefined}
            onClick={() => void download()}
          >
            {t("batchDownload")}
          </Button>
          <Button
            variant="secondary"
            disabled={unavailable || !archive}
            title={!archive ? t("batchArchiveUnavailable") : undefined}
            onClick={() => open("batchArchive")}
          >
            {t("batchArchive")}
          </Button>
          <Button
            variant="secondary"
            disabled={unavailable || !tag}
            title={!tag ? t("batchTagUnavailable") : undefined}
            onClick={() => open("batchTag")}
          >
            {t("batchTag")}
          </Button>
          {canDelete && (
            <Button
              variant="danger"
              disabled={unavailable}
              onClick={() => open("batchDelete")}
            >
              {t("batchDelete")}
            </Button>
          )}
        </>
      )}
      {running === "download" && (
        <Button variant="ghost" onClick={() => request.current?.abort()}>
          {t("batchCancelDownload")}
        </Button>
      )}
      {!dialog && result && (
        <div className="file-bulk-result" role="status">
          {result.completed > 0 && (
            <Notice kind="success">
              {t("batchDone", { count: result.completed })}
            </Notice>
          )}
          {result.failed > 0 && (
            <Notice kind="error">
              {t("batchFailed", { count: result.failed })}
            </Notice>
          )}
          {result.message && <Notice kind="error">{result.message}</Notice>}
        </div>
      )}
      {dialog && (
        <Dialog
          open
          wide
          title={t(dialog.action)}
          description={t(
            dialog.action === "batchArchive"
              ? "batchArchiveHint"
              : dialog.action === "batchTag"
                ? "batchTagHint"
                : "batchDeleteHint",
          )}
          closeDisabled={running === "write"}
          onOpenChange={(open) => {
            if (!open) {
              request.current?.abort();
              setDialog(undefined);
            }
          }}
        >
          <form
            className="file-bulk-form"
            onSubmit={(event) => {
              event.preventDefault();
              void apply();
            }}
          >
            <p>{t("batchSelected", { count: dialog.files.length })}</p>
            {dialog.action === "batchTag" && (
              <Field id={`${id}-tag`} label={t("batchTagLabel")}>
                <input
                  value={input}
                  onChange={(event) => setInput(event.target.value)}
                  maxLength={60}
                  required
                />
              </Field>
            )}
            {dialog.action === "batchDelete" && (
              <>
                {running === "review" && (
                  <p role="status">{t("batchReviewing")}</p>
                )}
                {review && (
                  <ul className="file-bulk-review">
                    {review.map(({ document, plan }) => (
                      <li key={document.id}>
                        <strong>{document.original_name}</strong>
                        {plan ? (
                          <DeletionImpactList
                            plan={plan}
                            close={() => setDialog(undefined)}
                          />
                        ) : (
                          <p>{t("batchReviewFailed")}</p>
                        )}
                      </li>
                    ))}
                  </ul>
                )}
                {review && plans?.length === dialog.files.length && (
                  <Field id={`${id}-confirm`} label={deletion("typeDelete")}>
                    <input
                      value={input}
                      onChange={(event) => setInput(event.target.value)}
                      autoComplete="off"
                    />
                  </Field>
                )}
                {running !== "review" &&
                  plans?.length !== dialog.files.length && (
                    <Notice kind="error">{t("batchReviewFailed")}</Notice>
                  )}
              </>
            )}
            {running === "write" && <p role="status">{t("batchApplying")}</p>}
            <div className="file-bulk-buttons">
              <Button
                variant="secondary"
                type="button"
                disabled={running === "write"}
                onClick={() => {
                  request.current?.abort();
                  setDialog(undefined);
                }}
              >
                {common("cancel")}
              </Button>
              <Button
                variant={dialog.action === "batchTag" ? "default" : "danger"}
                type="submit"
                disabled={
                  unavailable ||
                  (dialog.action === "batchTag" && !input.trim()) ||
                  (dialog.action === "batchDelete" && !canConfirmDelete)
                }
              >
                {t(dialog.action)}
              </Button>
            </div>
          </form>
        </Dialog>
      )}
    </>
  );
}
