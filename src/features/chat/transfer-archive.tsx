/** Import and browse an encrypted, private, read-only snapshot of a chat. */
import { TransferDiagnostic } from "../../components/transfer-diagnostic";
import type { Session } from "@supabase/supabase-js";
import { Download } from "lucide-react";
import { useId, useLayoutEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Field, Notice } from "../../components/common";
import { Button } from "../../components/ui/button";
import { isDatabasePermissionDenied } from "../../lib/database-errors";
import { dateTime } from "../../lib/dates";
import { saveChatJson, transferRpc } from "./transfer-api";
import {
  archiveDeleted,
  archiveList,
  archivePage,
  archiveReceipt,
  chatArchive,
  importedArchive,
  maximumArchiveBytes,
  type ArchivePage,
  type ArchiveReceipt,
  type ImportedArchive,
} from "./transfer-archive-schema";
import "./transfer-archive-i18n";
import "./transfer-archive.css";

type ArchiveError =
  | "archiveInvalid"
  | "archiveLimit"
  | "archiveOutdated"
  | "archiveQuota"
  | "transferFailure"
  | "transferForbidden"
  | "transferProtected";

function restrictedError(failure: unknown): ArchiveError | undefined {
  if (failure instanceof Error && failure.message === "account_changed")
    return "transferForbidden";
  if (!failure || typeof failure !== "object" || !("code" in failure)) return;
  if (failure.code === "PT403") return "transferProtected";
  if (isDatabasePermissionDenied(failure)) return "transferForbidden";
}

function archiveError(failure: unknown): ArchiveError {
  const restricted = restrictedError(failure);
  if (restricted) return restricted;
  if (failure && typeof failure === "object" && "code" in failure) {
    if (failure.code === "54000") return "archiveLimit";
    if (failure.code === "PT429") return "archiveQuota";
    if (failure.code === "PT409") return "archiveOutdated";
    if (failure.code === "22023") return "archiveInvalid";
  }
  return "transferFailure";
}

type Staged = {
  archive: ImportedArchive;
  requestId: string;
  receipt: ArchiveReceipt;
};

type ArchiveSuccess =
  "archiveDownloaded" | "archiveSaved" | "archiveDuplicate" | "archiveRemoved";

/** Each archive operation reads server state and pins the same authenticated session. */
export default function ChatArchives({
  roomId,
  session,
  zone,
}: {
  roomId: string;
  session: Session;
  zone: string;
}) {
  const { t, i18n } = useTranslation("chat");
  const input = useId();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<ArchiveError | null>(null);
  const [success, setSuccess] = useState<ArchiveSuccess | null>(null);
  const [staged, setStaged] = useState<Staged | null>(null);
  const [list, setList] = useState<ArchivePage["archive"][] | null>(null);
  const [page, setPage] = useState<ArchivePage | null>(null);
  const [lookingAtOlder, setLookingAtOlder] = useState(false);
  const [confirmRemoval, setConfirmRemoval] = useState(false);
  const inFlight = useRef<AbortController | null>(null);
  const pageHeading = useRef<HTMLHeadingElement | null>(null);
  useLayoutEffect(() => () => inFlight.current?.abort(), [roomId]);
  useLayoutEffect(() => {
    if (page) pageHeading.current?.focus();
  }, [page]);

  const formatDate = (value: string) => dateTime(value, i18n.language, zone);
  const sourceLabel = (source: ArchiveReceipt["source"]) =>
    t(source === "portal" ? "archiveFromPortal" : "archiveFromLegacy");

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
    setSuccess(null);
    try {
      await action(controller.signal);
    } catch (failure) {
      if (controller.signal.aborted) return;
      setDetail({ error: failure, stage });
      if (restrictedError(failure)) {
        setStaged(null);
        setList(null);
        setPage(null);
        setConfirmRemoval(false);
      }
      setError(archiveError(failure));
    } finally {
      inFlight.current = null;
      if (!controller.signal.aborted) setBusy(false);
    }
  }

  async function download(signal: AbortSignal) {
    const archive = chatArchive.parse(
      await transferRpc(
        "export_chat_archive",
        { p_room_id: roomId },
        session,
        signal,
      ),
    );
    if (archive.room.id !== roomId) throw new Error("invalid_archive_room");
    signal.throwIfAborted();
    saveChatJson(
      archive,
      `luminovia-chat-archive-${archive.exported_at.slice(0, 10)}.json`,
      true,
    );
    setSuccess("archiveDownloaded");
  }

  async function importFile(
    archive: ImportedArchive,
    requestId: string,
    apply: boolean,
    signal: AbortSignal,
  ) {
    const receipt = archiveReceipt.parse(
      await transferRpc(
        "import_chat_archive",
        {
          p_room_id: roomId,
          p_archive: archive,
          p_request_id: requestId,
          p_apply: apply,
        },
        session,
        signal,
      ),
    );
    const expectedSource =
      archive.format === "luminovia.chat.archive" ? "portal" : "legacy";
    if (
      receipt.applied !== apply ||
      (apply && !receipt.archive_id) ||
      receipt.source !== expectedSource ||
      (receipt.duplicate
        ? receipt.message_count > archive.messages.length
        : receipt.message_count !== archive.messages.length)
    )
      throw new Error("invalid_archive_receipt");
    return receipt;
  }

  async function preview(file: File, signal: AbortSignal) {
    setStaged(null);
    if (file.size > maximumArchiveBytes) {
      setError("archiveLimit");
      return;
    }
    let archive: ImportedArchive;
    try {
      archive = importedArchive.parse(JSON.parse(await file.text()));
      if (
        archive.format === "luminovia.chat.archive"
          ? archive.room.id !== roomId
          : !archive.messages.length
      )
        throw new Error("invalid_archive_file");
    } catch (failure) {
      if (!signal.aborted) setDetail({ error: failure, stage: "preview" });
      if (!signal.aborted) setError("archiveInvalid");
      return;
    }
    signal.throwIfAborted();
    const requestId = crypto.randomUUID();
    const receipt = await importFile(archive, requestId, false, signal);
    setStaged({ archive, requestId, receipt });
  }

  async function save(signal: AbortSignal) {
    if (!staged) return;
    const { archive, requestId } = staged;
    const receipt = await importFile(archive, requestId, true, signal);
    setStaged(null);
    setSuccess(receipt.duplicate ? "archiveDuplicate" : "archiveSaved");
    setList(null);
  }

  async function loadList(signal: AbortSignal) {
    setPage(null);
    setList(null);
    setConfirmRemoval(false);
    const data = await transferRpc(
      "list_chat_archives",
      { p_room_id: roomId },
      session,
      signal,
    );
    setList(archiveList.parse(data).items);
  }

  async function open(id: string, before: number | null, signal: AbortSignal) {
    setConfirmRemoval(false);
    const data = await transferRpc(
      "read_chat_archive",
      { p_room_id: roomId, p_archive_id: id, p_before_position: before },
      session,
      signal,
    );
    const next = archivePage.parse(data);
    if (next.archive.id !== id) throw new Error("invalid_archive_id");
    setLookingAtOlder(before !== null);
    setPage(next);
  }

  async function remove(id: string, signal: AbortSignal) {
    const data = await transferRpc(
      "delete_chat_archive",
      { p_room_id: roomId, p_archive_id: id },
      session,
      signal,
    );
    archiveDeleted.parse(data);
    setPage(null);
    setConfirmRemoval(false);
    setList(
      (current) => current?.filter((archive) => archive.id !== id) ?? null,
    );
    setSuccess("archiveRemoved");
  }

  return (
    <div className="chat-archive">
      <Button
        type="button"
        variant="secondary"
        disabled={busy}
        onClick={() => void run(download, "export")}
      >
        <Download size={17} aria-hidden="true" /> {t("archiveDownload")}
      </Button>
      <Field id={input} label={t("archiveFile")} hint={t("archiveFileHelp")}>
        <input
          id={input}
          type="file"
          accept=".json,application/json"
          disabled={busy}
          onChange={(event) => {
            const file = event.currentTarget.files?.[0];
            event.currentTarget.value = "";
            if (file) void run((signal) => preview(file, signal));
          }}
        />
      </Field>
      {staged && (
        <div className="chat-archive-preview">
          <p>
            {sourceLabel(staged.receipt.source)} ·{" "}
            {formatDate(staged.receipt.source_exported_at)}
          </p>
          <p>{t("archiveCount", { count: staged.receipt.message_count })}</p>
          <Button
            type="button"
            disabled={busy}
            onClick={() => void run(save, "apply")}
          >
            {t("archiveSave")}
          </Button>
        </div>
      )}
      {page ? (
        <section
          className="chat-archive-view"
          aria-labelledby={`${input}-heading`}
        >
          <h3 ref={pageHeading} tabIndex={-1} id={`${input}-heading`}>
            {t("archiveHeading", {
              date: formatDate(page.archive.source_exported_at),
            })}
          </h3>
          <p className="muted">
            {sourceLabel(page.archive.source)} ·{" "}
            {t("archiveTimeZone", { zone })}
          </p>
          <ol className="chat-archive-messages">
            {[...page.messages]
              .sort((a, b) => a.position - b.position)
              .map((message) => (
                <li key={message.id}>
                  <div className="chat-archive-message-header">
                    <strong>
                      {message.sender_name
                        ? t("archiveSourceName", { name: message.sender_name })
                        : t("archiveUnknownName")}
                    </strong>
                    <time dateTime={message.created_at}>
                      {formatDate(message.created_at)}
                    </time>
                  </div>
                  <p className="chat-archive-message-text">{message.body}</p>
                  <ul className="chat-archive-message-metadata">
                    {message.edited_at && (
                      <li>
                        {t("archiveMessageEdited", {
                          date: formatDate(message.edited_at),
                        })}
                      </li>
                    )}
                    {message.reply_to_id && <li>{t("archiveReply")}</li>}
                    {message.attachment && (
                      <li>
                        {t("archiveAttachment", {
                          name: message.attachment.name,
                        })}
                      </li>
                    )}
                    {message.reactions.length > 0 && (
                      <li>
                        {t("archiveReactions")}:{" "}
                        {message.reactions
                          .map(({ emoji, count }) => `${emoji} ${count}`)
                          .join(" · ")}
                      </li>
                    )}
                  </ul>
                </li>
              ))}
          </ol>
          {!page.messages.length && (
            <p className="muted">{t("archiveCount", { count: 0 })}</p>
          )}
          <div className="chat-archive-actions">
            {page.next_before_position !== null && (
              <Button
                type="button"
                variant="secondary"
                disabled={busy}
                onClick={() =>
                  void run((signal) =>
                    open(page.archive.id, page.next_before_position, signal),
                  )
                }
              >
                {t("archiveOlder")}
              </Button>
            )}
            {lookingAtOlder && (
              <Button
                type="button"
                variant="secondary"
                disabled={busy}
                onClick={() =>
                  void run((signal) => open(page.archive.id, null, signal))
                }
              >
                {t("archiveNewest")}
              </Button>
            )}
            <Button
              type="button"
              variant="secondary"
              disabled={busy}
              onClick={() => void run(loadList)}
            >
              {t("archiveBack")}
            </Button>
            {!confirmRemoval && (
              <Button
                type="button"
                variant="ghost"
                disabled={busy}
                onClick={() => setConfirmRemoval(true)}
              >
                {t("archiveRemove")}
              </Button>
            )}
          </div>
          {confirmRemoval && (
            <div className="chat-archive-preview">
              <p>{t("archiveRemoveHelp")}</p>
              <div className="chat-archive-actions">
                <Button
                  type="button"
                  variant="secondary"
                  disabled={busy}
                  onClick={() => setConfirmRemoval(false)}
                >
                  {t("archiveCancelRemoval")}
                </Button>
                <Button
                  type="button"
                  variant="danger"
                  disabled={busy}
                  onClick={() =>
                    void run((signal) => remove(page.archive.id, signal))
                  }
                >
                  {t("archiveConfirmRemoval")}
                </Button>
              </div>
            </div>
          )}
        </section>
      ) : (
        <>
          <Button
            type="button"
            variant="secondary"
            disabled={busy}
            onClick={() => void run(loadList)}
          >
            {t("archiveList")}
          </Button>
          {list &&
            (list.length ? (
              <ul className="chat-archive-list">
                {list.map((archive) => (
                  <li key={archive.id}>
                    <Button
                      type="button"
                      variant="ghost"
                      disabled={busy}
                      onClick={() =>
                        void run((signal) => open(archive.id, null, signal))
                      }
                    >
                      {t("archiveOpen", {
                        date: formatDate(archive.source_exported_at),
                      })}
                    </Button>
                    <p className="muted">
                      {sourceLabel(archive.source)} ·{" "}
                      {t("archiveCount", { count: archive.message_count })} ·{" "}
                      {t("archiveSavedDate", {
                        date: formatDate(archive.imported_at),
                      })}
                    </p>
                  </li>
                ))}
              </ul>
            ) : (
              <p className="muted">{t("archiveEmpty")}</p>
            ))}
        </>
      )}
      {busy && <p role="status">{t("transferPending")}</p>}
      {success && <Notice kind="success">{t(success)}</Notice>}
      {error && (
        <Notice kind="error">
          {t(error)}
          {detail && <TransferDiagnostic {...detail} />}
        </Notice>
      )}
    </div>
  );
}
