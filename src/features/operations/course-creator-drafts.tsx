/**
 * Private persisted course creation. The caller supplies complete form snapshots
 * so incomplete input can be saved without creating a template or a course.
 */
import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Button } from "../../components/ui/button";
import { Dialog } from "../../components/ui/dialog";
import { ErrorState, Loading, Notice } from "../../components/common";
import { dateTime } from "../../lib/dates";
import { useOnline } from "../../lib/online";
import {
  actOnCourseCreatorDraft,
  courseCreatorDraftsQuery,
  draftKey,
  type CourseCreatorDraft,
  type CourseCreatorDraftSaver,
  type CourseCreatorSnapshot,
} from "./course-creator-drafts-api";
import "./course-creator-drafts-i18n";

/** Render revision feedback and debounce complete immutable form snapshots. */
export function DraftSaveBar<Snapshot>({
  snapshot,
  saver,
  busy,
  onReload,
  onPendingChange,
  onUnconfirmedSnapshot,
  recovered = false,
}: {
  snapshot: Snapshot;
  saver: {
    status: CourseCreatorDraftSaver["status"];
    write: (candidate: Snapshot) => Promise<unknown>;
  };
  busy: boolean;
  onReload: () => void | Promise<void>;
  onPendingChange?: (pending: boolean) => void;
  onUnconfirmedSnapshot?: (snapshot: Snapshot | null) => void;
  recovered?: boolean;
}) {
  const { t } = useTranslation("courseCreator");
  const online = useOnline();
  const { status, write } = saver;
  const latest = useRef(snapshot);
  const [acknowledged, setAcknowledged] = useState(() =>
    recovered ? null : JSON.stringify(snapshot),
  );
  const [writing, setWriting] = useState(false);
  const [failedSnapshot, setFailedSnapshot] = useState<string | null>(null);
  const [reloading, setReloading] = useState(false);
  const [reloadFailed, setReloadFailed] = useState(false);
  const serialized = JSON.stringify(snapshot);
  // The previous snapshot may still commit even if the form now matches its
  // last acknowledged contents. Keep the close guard until the reversion saves.
  const pending =
    writing || failedSnapshot !== null || acknowledged !== serialized;
  const conflict = status === "conflict";
  const visibleStatus = !online
    ? "offline"
    : pending && (status === "saved" || status === "unchanged")
      ? "unsaved"
      : status;

  const persist = useCallback(
    (candidate: Snapshot) => {
      const key = JSON.stringify(candidate);
      setWriting(true);
      void write(candidate)
        .then(
          () => {
            setAcknowledged(key);
            setFailedSnapshot(null);
          },
          () => setFailedSnapshot(key),
        )
        .finally(() => setWriting(false));
    },
    [write],
  );

  // Keep the open form and its input available if the revision cannot be read.
  async function reload() {
    setReloadFailed(false);
    setReloading(true);
    try {
      await onReload();
    } catch {
      setReloadFailed(true);
    } finally {
      setReloading(false);
    }
  }

  useLayoutEffect(() => {
    onPendingChange?.(pending);
  }, [onPendingChange, pending]);
  useLayoutEffect(() => () => onPendingChange?.(false), [onPendingChange]);
  useLayoutEffect(() => {
    onUnconfirmedSnapshot?.(pending ? snapshot : null);
  }, [onUnconfirmedSnapshot, pending, snapshot]);
  useEffect(() => {
    if (!pending) return;
    function warn(event: BeforeUnloadEvent) {
      event.preventDefault();
      event.returnValue = "";
    }
    window.addEventListener("beforeunload", warn);
    return () => window.removeEventListener("beforeunload", warn);
  }, [pending]);

  useEffect(() => {
    latest.current = snapshot;
  }, [snapshot]);
  useEffect(() => {
    if (
      !online ||
      !pending ||
      busy ||
      conflict ||
      writing ||
      serialized === failedSnapshot
    )
      return;
    const timer = window.setTimeout(() => persist(latest.current), 650);
    return () => window.clearTimeout(timer);
  }, [
    busy,
    conflict,
    failedSnapshot,
    online,
    pending,
    persist,
    serialized,
    writing,
  ]);

  return (
    <div className="form-actions course-draft-save-status">
      <span className="muted" role="status">
        {t(reloading ? "reloadingDraft" : visibleStatus)}
      </span>
      {conflict && reloadFailed && (
        <Notice kind="error">{t("reloadDraftFailed")}</Notice>
      )}
      {status === "conflict" ? (
        <Button
          type="button"
          variant="secondary"
          disabled={!online || busy || reloading}
          onClick={() => void reload()}
        >
          {t("reloadDraft")}
        </Button>
      ) : failedSnapshot !== null ? (
        <Button
          type="button"
          variant="secondary"
          disabled={!online || busy || writing || status === "saving"}
          onClick={() => persist(snapshot)}
        >
          {t("retryAutosave")}
        </Button>
      ) : null}
    </div>
  );
}

/** Present the common draft controls with the course creator's exact snapshot type. */
export function CourseCreatorDraftSaveBar(props: {
  snapshot: CourseCreatorSnapshot;
  saver: CourseCreatorDraftSaver;
  busy: boolean;
  onReload: () => void | Promise<void>;
  onPendingChange?: (pending: boolean) => void;
  onUnconfirmedSnapshot?: (snapshot: CourseCreatorSnapshot | null) => void;
  recovered?: boolean;
}) {
  return <DraftSaveBar {...props} />;
}

/** Recover, duplicate or discard an owned draft without exposing any other manager's work. */
export function CourseCreatorDraftLibrary({
  actor,
  onStart,
  courseOnly = false,
  hideWhenEmpty = false,
  unfinished = false,
  onOpen,
  onContinue,
}: {
  actor: string;
  onStart?: () => void;
  courseOnly?: boolean;
  hideWhenEmpty?: boolean;
  unfinished?: boolean;
  onOpen: (id: string) => void;
  onContinue: (draft: CourseCreatorDraft) => void;
}) {
  const { t, i18n } = useTranslation("courseCreator");
  const cache = useQueryClient();
  const online = useOnline();
  const [open, setOpen] = useState(false);
  const [pending, setPending] = useState(false);
  const [confirm, setConfirm] = useState<CourseCreatorDraft>();
  const [failed, setFailed] = useState(false);
  const copyRequest = useRef<{ source: string; id: string } | undefined>(
    undefined,
  );
  const index = useQuery({
    ...courseCreatorDraftsQuery(actor),
    enabled: (open || hideWhenEmpty) && online,
  });

  async function change(
    action: "duplicate" | "discard",
    draft: CourseCreatorDraft,
  ) {
    if (!online || pending) return;
    setFailed(false);
    setPending(true);
    try {
      if (action === "duplicate" && copyRequest.current?.source !== draft.id) {
        copyRequest.current = { source: draft.id, id: crypto.randomUUID() };
      }
      const receipt = await actOnCourseCreatorDraft(
        action,
        draft.id,
        draft.revision,
        action === "duplicate" ? { new_id: copyRequest.current!.id } : {},
      );
      setConfirm(undefined);
      if (action === "duplicate") {
        copyRequest.current = undefined;
        onOpen(receipt.id);
      }
    } catch {
      setFailed(true);
    } finally {
      setPending(false);
      void cache.invalidateQueries({ queryKey: draftKey(actor) });
    }
  }

  // Created courses already have a catalogue card. Keep pending autosaves
  // separate so completing a creator draft never lists the course twice.
  const entries = unfinished
    ? index.data?.filter((item) => item.state === "editing")
    : index.data;
  if (hideWhenEmpty && !index.isError && !entries?.length) return null;

  return (
    <details
      className={
        courseOnly ? "panel academy-draft" : "operations-schedule-planner"
      }
      open={unfinished}
      onToggle={(event) => setOpen(event.currentTarget.open)}
    >
      <summary>{t(courseOnly ? "courseLibrary" : "library")}</summary>
      {open && (
        <div className="course-planner-fields">
          {onStart && (
            <div className="form-actions">
              <Button disabled={!online} type="button" onClick={onStart}>
                {t(courseOnly ? "startCourse" : "start")}
              </Button>
            </div>
          )}
          {!online ? (
            <Notice>{t("offline")}</Notice>
          ) : index.isPending ? (
            <Loading />
          ) : index.isError ? (
            <ErrorState retry={() => void index.refetch()} />
          ) : !entries?.length ? (
            <p className="muted">{t("empty")}</p>
          ) : (
            <ul className="session-list">
              {entries.map((draft) => (
                <li key={draft.id}>
                  <div>
                    <strong>{draft.title || t("untitled")}</strong>
                    <p className="muted">
                      {dateTime(
                        draft.updated_at,
                        i18n.language,
                        Intl.DateTimeFormat().resolvedOptions().timeZone,
                      )}
                    </p>
                  </div>
                  <div className="form-actions">
                    {draft.state === "editing" ? (
                      <>
                        <Button
                          type="button"
                          variant="secondary"
                          disabled={pending}
                          onClick={() => onOpen(draft.id)}
                        >
                          {t("resume")}
                        </Button>
                        {!draft.from_enquiry && (
                          <Button
                            type="button"
                            variant="ghost"
                            disabled={pending}
                            onClick={() => void change("duplicate", draft)}
                          >
                            {t("duplicate")}
                          </Button>
                        )}
                        <Button
                          type="button"
                          variant="ghost"
                          disabled={pending}
                          onClick={() => setConfirm(draft)}
                        >
                          {t("discard")}
                        </Button>
                      </>
                    ) : (
                      <Button
                        type="button"
                        variant="secondary"
                        onClick={() => onContinue(draft)}
                      >
                        {t(
                          draft.next_action === "offer"
                            ? "continueOffer"
                            : "openCourse",
                        )}
                      </Button>
                    )}
                  </div>
                </li>
              ))}
            </ul>
          )}
          {failed && !confirm && <Notice kind="error">{t("error")}</Notice>}
        </div>
      )}
      <Dialog
        open={Boolean(confirm)}
        onOpenChange={(next) => !next && !pending && setConfirm(undefined)}
        closeDisabled={pending}
        title={t("discard")}
        description={t("discardDescription")}
      >
        {failed && <Notice kind="error">{t("error")}</Notice>}
        <div className="form-actions">
          <Button
            type="button"
            variant="ghost"
            disabled={pending}
            onClick={() => setConfirm(undefined)}
          >
            {t("cancel")}
          </Button>
          <Button
            type="button"
            variant="danger"
            disabled={pending || !online}
            onClick={() => confirm && void change("discard", confirm)}
          >
            {t("discard")}
          </Button>
        </div>
      </Dialog>
    </details>
  );
}
