/** Room-scoped JSON download and explicit review of new message drafts. */
import { TransferDiagnostic } from "../../components/transfer-diagnostic";
import type { Session } from "@supabase/supabase-js";
import { Download, FileJson } from "lucide-react";
import {
  lazy,
  Suspense,
  useId,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { useTranslation } from "react-i18next";
import { z } from "zod";
import { Field, Notice } from "../../components/common";
import { Button } from "../../components/ui/button";
import { Dialog } from "../../components/ui/dialog";
import { isDatabasePermissionDenied } from "../../lib/database-errors";
import { requireOnline, useOnline } from "../../lib/online";
import { useRequestKey } from "../../lib/request-key";
import { useAuth } from "../auth/auth-context";
import { checkedMutationSession } from "../auth/mutation-session";
import { matchesNativeSession } from "../auth/session-cache-boundary";
import { saveChatJson, transferRpc } from "./transfer-api";
import { chatTranscript } from "./transfer-history-schema";
import "./i18n";
import "./transfer.css";

const maximumDraftBytes = 165000;
const ChatArchives = lazy(() => import("./transfer-archive"));
const chatDraftDocument = z.strictObject({
  format: z.literal("luminovia.chat.message-drafts"),
  version: z.literal(1),
  messages: z
    .array(
      z.strictObject({
        body: z
          .string()
          .refine(
            (value) => value.trim().length > 0 && [...value].length <= 8000,
          ),
      }),
    )
    .min(1)
    .max(5),
});
const chatDraftReceipt = z.strictObject({
  format: z.literal("luminovia.chat.message-drafts.receipt"),
  version: z.literal(1),
  applied: z.boolean(),
  count: z.number().int().min(1).max(5),
});

type DraftDocument = z.infer<typeof chatDraftDocument>;
type HistoryCursor = { at: string; id: string; page: number; session: Session };
type BoundDraft = { document: DraftDocument; session: Session };
type TransferError =
  "transferFailure" | "transferForbidden" | "transferProtected";

/** Translate fixed server decisions without rendering raw database assertions. */
function transferError(error: unknown): TransferError {
  if (isDatabasePermissionDenied(error)) return "transferForbidden";
  if (
    typeof error === "object" &&
    error !== null &&
    "code" in error &&
    error.code === "PT403"
  )
    return "transferProtected";
  return "transferFailure";
}

type ChatTransferProps = {
  actor: string;
  roomId: string;
  compact?: boolean;
  zone?: string;
  canImport?: boolean;
  onImport?: () => void;
};

/** Use the native session boundary as well as actor/room identity. A refresh
 * within the same native session keeps the staged draft and retry receipt. */
export function ChatTransfer(props: ChatTransferProps) {
  const { session } = useAuth();
  const [identity, setIdentity] = useState({ session, revision: 0 });
  if (
    session !== identity.session &&
    (!identity.session || !matchesNativeSession(identity.session, session))
  ) {
    setIdentity({ session, revision: identity.revision + 1 });
  }
  if (!session || session.user.id !== props.actor) return null;
  return (
    <ChatTransferDialog
      {...props}
      session={session}
      key={`${props.actor}:${props.roomId}:${identity.revision}`}
    />
  );
}

/** Keep private draft text and export continuation inside one session's dialog. */
function ChatTransferDialog({
  roomId,
  session,
  compact = false,
  zone = Intl.DateTimeFormat().resolvedOptions().timeZone || "UTC",
  canImport = false,
  onImport,
}: ChatTransferProps & { session: Session }) {
  const { t, i18n } = useTranslation("chat");
  const title = t(canImport ? "transferTitleWithImport" : "transferTitle");
  const online = useOnline();
  const fileId = useId();
  const archiveId = useId();
  const [open, setOpen] = useState(false);
  const [archivesOpen, setArchivesOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const [draft, setDraft] = useState<BoundDraft | null>(null);
  const [reviewed, setReviewed] = useState(false);
  const [continuation, setContinuation] = useState<HistoryCursor | null>(null);
  const [error, setError] = useState<
    TransferError | "transferInvalidDrafts" | null
  >(null);
  const [result, setResult] = useState<{
    kind: "export" | "import";
    count: number;
    partial?: boolean;
  } | null>(null);
  const inFlight = useRef<AbortController | null>(null);
  const request = useRequestKey();
  useLayoutEffect(() => () => inFlight.current?.abort(), [roomId]);

  /** A closed/transferred room cannot complete a browser download from an old request. */
  const [detail, setDetail] =
    useState<Parameters<typeof TransferDiagnostic>[0]>();
  async function run(
    action: (signal: AbortSignal) => Promise<void>,
    stage: "import" | "export" | "read" | "apply" = "read",
  ) {
    if (inFlight.current) return;
    const controller = new AbortController();
    inFlight.current = controller;
    setBusy(true);
    setError(null);
    setDetail(undefined);
    setResult(null);
    try {
      requireOnline();
      await action(controller.signal);
    } catch (failure) {
      if (!controller.signal.aborted) {
        setDetail({ error: failure, stage });
        if (failure instanceof Error && failure.message === "account_changed") {
          setDraft(null);
          setReviewed(false);
          setContinuation(null);
          request.clear();
          setError("transferForbidden");
        } else setError(transferError(failure));
      }
    } finally {
      inFlight.current = null;
      if (!controller.signal.aborted) setBusy(false);
    }
  }

  /** Ask the server for one fresh authorised transcript without reading UI cache. */
  async function download(signal: AbortSignal, before?: HistoryCursor) {
    const initial = before?.session ?? session;
    const data = await transferRpc(
      "export_chat_history",
      {
        p_room_id: roomId,
        ...(before && { p_before_at: before.at, p_before_id: before.id }),
      },
      initial,
      signal,
    );
    signal.throwIfAborted();
    const transcript = chatTranscript.parse(data);
    const page = before?.page ?? 1;
    saveChatJson(
      transcript,
      `luminovia-chat-${transcript.exported_at.slice(0, 10)}-${page}.json`,
    );
    setContinuation(
      transcript.next_before_at && transcript.next_before_id
        ? {
            at: transcript.next_before_at,
            id: transcript.next_before_id,
            page: page + 1,
            session: initial,
          }
        : null,
    );
    setResult({
      kind: "export",
      count: transcript.messages.length,
      partial: transcript.has_older_messages,
    });
  }

  /** Stage a bounded local draft file. A historical export cannot be posted as-is. */
  async function selectFile(file: File | undefined, signal: AbortSignal) {
    const initial = session;
    setReviewed(false);
    setDraft(null);
    if (!file) return;
    if (file.size > maximumDraftBytes) {
      setDetail({ error: new Error("size"), stage: "preview" });
      setError("transferInvalidDrafts");
      return;
    }
    let drafts;
    try {
      drafts = chatDraftDocument.parse(JSON.parse(await file.text()));
    } catch (failure) {
      if (!signal.aborted) setDetail({ error: failure, stage: "preview" });
      if (!signal.aborted) setError("transferInvalidDrafts");
      return;
    }
    await checkedMutationSession(initial.user.id, initial);
    signal.throwIfAborted();
    const selected = { document: drafts, session: initial };
    setDraft(selected);
    await sendDrafts(selected, false, signal);
  }

  /** Preview is a read. Only an explicit second action may post the reviewed text. */
  async function sendDrafts(
    selected: BoundDraft,
    apply: boolean,
    signal: AbortSignal,
  ) {
    const { document, session: initial } = selected;
    const data = await transferRpc(
      "import_chat_message_drafts",
      {
        p_room_id: roomId,
        p_document: document,
        p_request_id: request.forInput(JSON.stringify(document)),
        p_apply: apply,
      },
      initial,
      signal,
    );
    signal.throwIfAborted();
    const receipt = chatDraftReceipt.parse(data);
    if (receipt.applied !== apply || receipt.count !== document.messages.length)
      throw new Error("invalid_chat_transfer_receipt");
    setReviewed(!apply);
    if (apply) {
      request.clear();
      setDraft(null);
      setResult({ kind: "import", count: receipt.count });
      onImport?.();
    }
  }

  return (
    <>
      <Button
        type="button"
        variant={compact ? "ghost" : "secondary"}
        size={compact ? "icon" : "sm"}
        aria-label={title}
        title={compact ? title : undefined}
        onClick={() => setOpen(true)}
      >
        <FileJson size={compact ? 19 : 16} aria-hidden="true" />
        {!compact && title}
      </Button>
      <Dialog
        open={open}
        onOpenChange={(next) => {
          setOpen(next);
          if (!next) {
            setArchivesOpen(false);
            setDraft(null);
            setReviewed(false);
            setContinuation(null);
            setError(null);
            setResult(null);
          }
        }}
        title={title}
        description={t("transferDescription")}
        closeDisabled={busy}
        wide={archivesOpen}
      >
        <div className="chat-transfer-actions">
          <Button
            type="button"
            variant="secondary"
            disabled={!online || busy}
            onClick={() => void run(download, "export")}
          >
            <Download size={17} aria-hidden="true" /> {t("transferDownload")}
          </Button>
          <Button
            type="button"
            variant="secondary"
            aria-expanded={archivesOpen}
            aria-controls={archiveId}
            disabled={!online || busy}
            onClick={() => setArchivesOpen((current) => !current)}
          >
            <FileJson size={17} aria-hidden="true" /> {t("transferArchives")}
          </Button>
          {continuation && (
            <Button
              type="button"
              variant="secondary"
              disabled={!online || busy}
              onClick={() =>
                void run((signal) => download(signal, continuation), "export")
              }
            >
              <Download size={17} aria-hidden="true" />{" "}
              {t("transferDownloadOlder")}
            </Button>
          )}
          {result?.kind === "export" && (
            <Notice kind="success">
              {t(result.partial ? "transferPartial" : "transferDownloaded", {
                count: result.count,
              })}
            </Notice>
          )}
        </div>
        <div id={archiveId} hidden={!archivesOpen}>
          {open && online && archivesOpen && (
            <div className="chat-transfer-import">
              <Suspense fallback={<p role="status">{t("transferPending")}</p>}>
                <ChatArchives roomId={roomId} session={session} zone={zone} />
              </Suspense>
            </div>
          )}
        </div>
        {canImport && (
          <section className="chat-transfer-import">
            <h3>{t("transferImportTitle")}</h3>
            <p>{t("transferImportHint")}</p>
            <Button
              type="button"
              variant="ghost"
              size="sm"
              disabled={busy}
              onClick={() =>
                saveChatJson(
                  {
                    format: "luminovia.chat.message-drafts",
                    version: 1,
                    messages: [{ body: t("transferDraftSampleBody") }],
                  } satisfies DraftDocument,
                  "luminovia-chat-drafts.example.json",
                )
              }
            >
              <Download size={16} aria-hidden="true" />{" "}
              {t("transferDraftSample")}
            </Button>
            <Field id={fileId} label={t("transferDraftFile")}>
              <input
                id={fileId}
                type="file"
                accept=".json,application/json"
                disabled={!online || busy}
                onChange={(event) => {
                  const file = event.currentTarget.files?.[0];
                  event.currentTarget.value = "";
                  void run((signal) => selectFile(file, signal), "import");
                }}
              />
            </Field>
            {draft && (
              <>
                <Button
                  type="button"
                  variant="secondary"
                  disabled={busy || !online}
                  onClick={() =>
                    void run(async (signal) => {
                      await checkedMutationSession(
                        draft.session.user.id,
                        draft.session,
                      );
                      signal.throwIfAborted();
                      saveChatJson(
                        draft.document,
                        "luminovia-chat-drafts.json",
                        true,
                      );
                    }, "export")
                  }
                >
                  <Download size={16} aria-hidden="true" />
                  {i18n.language.startsWith("de")
                    ? "Entwürfe als JSON"
                    : "Export drafts as JSON"}
                </Button>
                <ol className="chat-transfer-drafts">
                  {draft.document.messages.map(({ body }, index) => (
                    <li key={index}>{body}</li>
                  ))}
                </ol>
                <Button
                  type="button"
                  disabled={!online || busy}
                  onClick={() =>
                    void run(
                      (signal) => sendDrafts(draft, reviewed, signal),
                      "apply",
                    )
                  }
                >
                  {t(reviewed ? "transferSendNow" : "transferReview", {
                    count: draft.document.messages.length,
                  })}
                </Button>
              </>
            )}
            {result?.kind === "import" && (
              <Notice kind="success">
                {t("transferSent", { count: result.count })}
              </Notice>
            )}
          </section>
        )}
        {busy && <p role="status">{t("transferPending")}</p>}
        {!online && (
          <p className="muted" role="status">
            {t("transferOffline")}
          </p>
        )}
        {error && (
          <Notice kind="error">
            {t(error)}
            {detail && <TransferDiagnostic {...detail} />}
          </Notice>
        )}
      </Dialog>
    </>
  );
}
