/**
 * File centre with drop uploads, version-bound previews and history. Captured
 * dialogs recheck exact resource access independently of filtered result pages;
 * transferred upload bytes alone do not confirm server-side validation.
 */
import { documentIndex, versionHistory } from "./document-index";
import { DismissiblePanel } from "../../components/dismissible-panel";
import { isDatabasePermissionDenied } from "../../lib/database-errors";
import {
  type ReactNode,
  lazy,
  Suspense,
  memo,
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
} from "react";
import {
  focusManager,
  useMutation,
  useQuery,
  useQueryClient,
} from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { z } from "zod";
import { Link, useLocation, useNavigate } from "react-router-dom";
import {
  Ellipsis,
  FileDown,
  FileUp,
  FolderOpen,
  History,
  Image,
  Info,
  Tags,
  Trash2,
} from "lucide-react";
import { ArchivedPersonalMaterials } from "./archived-personal";
import { deletionAccessQuery } from "../deletions/api";
import { PermanentDeleteAction } from "../deletions/deletions";
import { useAuth } from "../auth/auth-context";
import { sessionCacheBoundary } from "../auth/session-cache-boundary";
import { hasTeachingRole } from "../auth/internal-capabilities";
import { canOpenPortalMaterials } from "../learning/portal-audience";
import { useInternalLmsAvailabilityQuery } from "../learning/platform-lms-access";
import { portalInternalEdition } from "../../lib/installation-brand";
import { db } from "../../lib/supabase";
import { permissionsQuery, userRolesQuery } from "../../lib/queries";
import { dateTime } from "../../lib/dates";
import { requireOnline, useOnline } from "../../lib/online";
import { Button } from "../../components/ui/button";
import { Dialog } from "../../components/ui/dialog";
import {
  ErrorState,
  Field,
  Loading,
  Notice,
  PageHeading,
} from "../../components/common";
import {
  acceptedFiles,
  documentQuery,
  documentsQuery,
  downloadDocument,
  downloadError,
  maximumFileSize,
  type PortalDocument,
  saveDownload,
  type UploadContext,
  uploadDocument,
} from "./api";
import "./i18n";
import "./files.css";
import { DocumentExplorer, DocumentOrganiser } from "./discovery";
import { readAllDocuments, type DocumentFilters } from "./discovery-api";
import { FileSelectionCheckbox, FileSelectionToolbar } from "./file-selection";
import { JobPicker } from "../jobs/picker";
import { useFileSelection } from "./use-file-selection";
import { previewFormat } from "./preview-formats";

const DocumentBulkActions = lazy(() =>
  import("./document-bulk-actions").then(({ DocumentBulkActions }) => ({
    default: DocumentBulkActions,
  })),
);
const FilePreviewDialog = lazy(() =>
  import("./file-preview").then(({ FilePreviewDialog }) => ({
    default: FilePreviewDialog,
  })),
);

/** Map upload failures to the known translated UI keys. */
function fileError(error: unknown) {
  const code = error instanceof Error ? error.message : "";
  return [
    "file_size",
    "unsupported_type",
    "scan_rejected",
    "scanner_unavailable",
    "source_mismatch",
  ].includes(code)
    ? code
    : "error";
}

/** Keep file selection and retry identity together; clear the draft only after successful upload and file validation. */
export function FileUpload({
  context,
  sourceSha256,
  onDone,
}: {
  context: UploadContext;
  sourceSha256?: string;
  onDone?: (document: PortalDocument) => void;
}) {
  const { t } = useTranslation("files");
  const { session } = useAuth();
  const online = useOnline();
  const client = useQueryClient();
  const inputId = useId();
  const input = useRef<HTMLInputElement>(null);
  const chooseButton = useRef<HTMLButtonElement>(null);
  const clientId = useRef(crypto.randomUUID());
  const [file, setFile] = useState<File | null>(null);
  const [sourceScope, setSourceScope] = useState<"job_before" | "job_after">(
    "job_after",
  );
  const [progress, setProgress] = useState(0);
  const [drag, setDrag] = useState(false);
  const [error, setError] = useState("");
  const upload = useMutation({
    mutationFn: async () => {
      if (!file) throw new Error("file_size");
      requireOnline();
      const expectedSession = context.expectedSession ?? session;
      if (!expectedSession) throw new Error("authentication_required");
      const attempt = {
        ...context,
        ...(sourceSha256 && { scope: sourceScope }),
        clientId: clientId.current,
        expectedActor: context.expectedActor ?? expectedSession.user.id,
        expectedSession,
      };
      if (sourceSha256) {
        const bytes = await crypto.subtle.digest(
          "SHA-256",
          await file.arrayBuffer(),
        );
        const checksum = Array.from(new Uint8Array(bytes), (byte) =>
          byte.toString(16).padStart(2, "0"),
        ).join("");
        if (checksum !== sourceSha256) throw new Error("source_mismatch");
      }
      return await uploadDocument(file, attempt, setProgress);
    },
    onSuccess: async (document) => {
      // An initial in-flight list or version read can predate this committed
      // upload. Cancel it before refetching so its older snapshot cannot hide
      // the newly confirmed document or replacement.
      const keys = [["documents"], ["document"], ["document-versions"]];
      if (document.kind === "certificate") {
        keys.push(["qualification-certificates", document.owner_id]);
      }
      await Promise.all(
        keys.map((queryKey) => client.cancelQueries({ queryKey })),
      );
      await Promise.all(
        keys.map((queryKey) => client.invalidateQueries({ queryKey })),
      );
    },
  });
  const choose = (value: File | null) => {
    setError("");
    upload.reset();
    setProgress(0);
    if (input.current) input.current.value = "";
    if (!value) {
      setFile(null);
      return;
    }
    if (value.size < 1 || value.size > maximumFileSize) {
      setFile(null);
      setError("file_size");
      return;
    }
    setFile(value);
    clientId.current = crypto.randomUUID();
  };
  return (
    <div>
      {sourceSha256 && (
        <Field id={`${inputId}-scope`} label={t("scope")}>
          <select
            value={sourceScope}
            disabled={upload.isPending}
            onChange={(event) => {
              setSourceScope(
                event.currentTarget.value === "job_before"
                  ? "job_before"
                  : "job_after",
              );
              clientId.current = crypto.randomUUID();
            }}
          >
            <option value="job_after">{t("job_after")}</option>
            <option value="job_before">{t("job_before")}</option>
          </select>
        </Field>
      )}
      <div
        className={`file-drop ${drag ? "is-dragging" : ""}`}
        onDragOver={(e) => {
          e.preventDefault();
          if (online && !upload.isPending) setDrag(true);
        }}
        onDragLeave={() => setDrag(false)}
        onDrop={(e) => {
          e.preventDefault();
          setDrag(false);
          const dropped = e.dataTransfer.files[0];
          if (online && !upload.isPending && dropped) choose(dropped);
        }}
      >
        <FileUp size={28} aria-hidden="true" />
        <Button
          ref={chooseButton}
          type="button"
          variant="secondary"
          aria-describedby={`${inputId}-types`}
          disabled={!online || upload.isPending}
          onClick={() => input.current?.click()}
        >
          {t(file ? "chooseAnother" : "choose")}
        </Button>
        <input
          id={inputId}
          ref={input}
          hidden
          aria-label={t("choose")}
          type="file"
          accept={sourceSha256 ? "application/pdf,.pdf" : acceptedFiles}
          disabled={!online || upload.isPending}
          onChange={(e) => {
            const selected = e.target.files?.[0];
            if (selected) choose(selected);
          }}
        />
        <small id={`${inputId}-types`}>
          {t(sourceSha256 ? "sourceTypes" : "types")}
        </small>
      </div>
      <div className={file ? "selected-file" : undefined}>
        <span role="status">
          {file &&
            `${file.name} · ${(file.size / 1024).toLocaleString(undefined, {
              maximumFractionDigits: 1,
            })} KB`}
        </span>
        {file && (
          <Button
            type="button"
            variant="ghost"
            size="sm"
            disabled={upload.isPending}
            onClick={() => {
              choose(null);
              chooseButton.current?.focus();
            }}
          >
            {t("removeSelection")}
          </Button>
        )}
      </div>
      {upload.isPending && (
        <div role="status" className="upload-progress">
          <progress max={100} value={progress} aria-label={t("upload")} />
          <span>{t("uploading", { percent: progress })}</span>
        </div>
      )}
      <Button
        type="button"
        disabled={!file || !online || upload.isPending}
        onClick={() =>
          upload.mutate(undefined, {
            // Scope changes can unmount this form while the transfer finishes.
            // Only the still-mounted form may clear its draft or close its dialog.
            onSuccess: (document) => {
              setFile(null);
              clientId.current = crypto.randomUUID();
              if (input.current) input.current.value = "";
              onDone?.(document);
            },
          })
        }
      >
        <FileUp size={17} />
        {t(context.replaceId ? "replace" : "upload")}
      </Button>
      {upload.isSuccess && <Notice>{t("saved")}</Notice>}
      {(error || upload.isError) && (
        <Notice kind="error">{t(error || fileError(upload.error))}</Notice>
      )}
    </div>
  );
}

/** Load authorized history and offer downloads only for clean versions. */
function Versions({ file, actor }: { file: PortalDocument; actor: string }) {
  const { t, i18n } = useTranslation("files");
  const online = useOnline();
  const [failure, setFailure] = useState("");
  const [busy, setBusy] = useState(false);
  const versions = useQuery({
    queryKey: ["document-versions", file.id, actor],
    queryFn: async ({ signal }) => {
      const history = await versionHistory(file.id, signal);
      if (history !== undefined) return history;
      const { data, error } = await db()
        .from("document_versions")
        .select("id,version,status,created_at,original_name,sha256")
        .eq("document_id", file.id)
        .order("version", { ascending: false })
        .abortSignal(signal);
      if (error) throw error;
      return data as {
        id: string;
        version: number;
        status: string;
        created_at: string;
        original_name: string;
        sha256: string;
      }[];
    },
  });
  if (versions.isPending) return <Loading />;
  if (versions.isError)
    return <ErrorState retry={() => void versions.refetch()} />;
  return (
    <>
      <ul className="document-versions">
        {versions.data.map((v) => (
          <li key={v.id}>
            <div>
              <strong>
                {t("version", { number: v.version })} · {t(v.status)}
              </strong>
              <small>{dateTime(v.created_at, i18n.language, "UTC")} UTC</small>
              {v.sha256 && (
                <small className="file-hash">SHA-256 {v.sha256}</small>
              )}
            </div>
            <Button
              variant="ghost"
              size="icon"
              aria-label={`${t("download")} ${t("version", { number: v.version })}`}
              disabled={!online || busy || v.status !== "clean"}
              onClick={async () => {
                setFailure("");
                setBusy(true);
                try {
                  await saveDownload(file.id, v.original_name, v.id);
                } catch (error) {
                  setFailure(downloadError(error));
                } finally {
                  setBusy(false);
                }
              }}
            >
              <FileDown size={18} />
            </Button>
          </li>
        ))}
      </ul>
      {failure && <Notice kind="error">{t(failure)}</Notice>}
    </>
  );
}

/** A captured target has an independent query generation per successful list
 * epoch/focus. An older in-flight grant cannot satisfy the newer ACL check.
 */
function CapturedDocumentGuard({
  file,
  actor,
  epoch,
  onRevoked,
  children,
}: {
  file: PortalDocument;
  actor: string;
  epoch?: string;
  onRevoked: () => void;
  children: (
    authorised: boolean,
    status: ReactNode,
    exact: PortalDocument | null,
  ) => ReactNode;
}) {
  const { t } = useTranslation();
  const online = useOnline();
  const [focusEpoch, setFocusEpoch] = useState(0);
  useEffect(
    () =>
      focusManager.subscribe((focused) => {
        if (focused) setFocusEpoch((previous) => previous + 1);
      }),
    [],
  );
  const base = documentQuery(actor, file.id);
  const exact = useQuery({
    ...base,
    queryKey: [
      ...base.queryKey,
      "captured-dialog",
      epoch ?? "opening",
      String(focusEpoch),
    ],
    enabled: online,
    staleTime: 0,
    refetchOnMount: "always",
    refetchOnWindowFocus: false,
    refetchInterval: false,
  });
  const valid = Boolean(
    exact.data &&
    typeof exact.data === "object" &&
    exact.data.id === file.id &&
    exact.data.deleted_at === null,
  );
  const rejected =
    !exact.isFetching &&
    ((exact.isSuccess && !valid) || isDatabasePermissionDenied(exact.error));
  useEffect(() => {
    if (rejected) onRevoked();
  }, [rejected, onRevoked]);
  if (rejected) return null;
  const authorised = online && exact.isSuccess && !exact.isFetching && valid;
  return children(
    authorised,
    !online ? (
      <Notice>{t("offline")}</Notice>
    ) : exact.isError ? (
      <ErrorState retry={() => void exact.refetch()} />
    ) : !authorised ? (
      <Loading />
    ) : null,
    authorised ? exact.data! : null,
  );
}

/** Render only freshly authorized metadata; resolve the exact current version through RLS. */
export function DocumentDetails({
  file,
  actor,
}: {
  file: PortalDocument;
  actor: string;
}) {
  const { t, i18n } = useTranslation("files");
  const version = useQuery({
    queryKey: [
      "document-details-version",
      actor,
      file.id,
      file.current_version_id,
    ],
    queryFn: async ({ signal }) => {
      const indexed = await documentIndex(
        "versions",
        {
          document: file.id,
          version: file.current_version_id!,
        },
        signal,
      );
      if (indexed !== undefined) return indexed[0] ?? null;
      const { data, error } = await db()
        .from("document_versions")
        .select("version")
        .eq("document_id", file.id)
        .eq("id", file.current_version_id!)
        .abortSignal(signal)
        .maybeSingle();
      if (error) throw error;
      return data as { version: number } | null;
    },
    enabled: Boolean(file.current_version_id),
    staleTime: 0,
    refetchOnMount: "always",
    retry: false,
  });
  return (
    <dl className="document-details">
      <dt>{t("name")}</dt>
      <dd>{file.original_name}</dd>
      <dt>{t("detailsType")}</dt>
      <dd>{file.mime_type}</dd>
      <dt>{t("detailsSize")}</dt>
      <dd>
        {file.size_bytes.toLocaleString(i18n.language)} {t("detailsBytes")}
      </dd>
      <dt>{t("detailsVersion")}</dt>
      <dd>
        {!file.current_version_id
          ? "—"
          : version.isFetching
            ? t("detailsLoading")
            : version.isError || !version.data
              ? t("detailsUnavailable")
              : version.data.version}
      </dd>
      <dt>{t("detailsScan")}</dt>
      <dd>{t(file.status)}</dd>
      <dt>{t("scope")}</dt>
      <dd>{t(file.scope)}</dd>
      <dt>{t("kind")}</dt>
      <dd>{t(file.kind)}</dd>
      <dt>{t("uploaded")}</dt>
      <dd>{dateTime(file.created_at, i18n.language, "UTC")} UTC</dd>
    </dl>
  );
}

/** Keep captured dialogs independent of filtered lists while revalidating their exact targets. */
const DocumentList = memo(function DocumentList({
  files,
  pending = false,
  emptyMessage,
  verificationEpoch,
  renewalEpoch,
  managedJobId,
  jobAttachments = false,
  batch,
}: {
  files: PortalDocument[];
  pending?: boolean;
  emptyMessage?: string;
  verificationEpoch?: string;
  renewalEpoch?: string;
  managedJobId?: string;
  jobAttachments?: boolean;
  batch?: { key: string; filters: DocumentFilters; allLoaded: boolean };
}) {
  const { t, i18n } = useTranslation("files");
  const { session } = useAuth();
  const deletionAccess = useQuery(deletionAccessQuery(session!.user.id));
  const canDelete =
    !deletionAccess.isError &&
    Boolean(deletionAccess.data?.kinds.includes("document"));
  const client = useQueryClient();
  const online = useOnline();
  const [selected, setSelected] = useState<PortalDocument | null>(null);
  const [mode, setMode] = useState<
    | "preview"
    | "versions"
    | "details"
    | "rename"
    | "archive"
    | "removeJobAttachment"
    | "replace"
  >("preview");
  const [name, setName] = useState<{ id: string | null; value: string }>({
    id: null,
    value: "",
  });
  const [failure, setFailure] = useState("");
  const [busy, setBusy] = useState(false);
  const [organising, setOrganising] = useState<PortalDocument | null>(null);
  // Filter loading may remove the row DOM. Retain only one presentation ID;
  // the menu and its actions still require a current authorised list row.
  const [openMenuId, setOpenMenuId] = useState<string | null>(null);
  const [epochs, setEpochs] = useState<{
    current?: string;
    revision: number;
    observed: Record<string, number>;
  }>(() => ({
    current: verificationEpoch,
    revision: renewalEpoch === undefined ? 0 : 1,
    observed: renewalEpoch === undefined ? {} : { [renewalEpoch]: 1 },
  }));
  const newRenewal =
    renewalEpoch !== undefined && epochs.observed[renewalEpoch] === undefined;
  if (
    (verificationEpoch !== undefined && verificationEpoch !== epochs.current) ||
    newRenewal
  ) {
    const revision = newRenewal ? epochs.revision + 1 : epochs.revision;
    setEpochs({
      current: verificationEpoch ?? epochs.current,
      revision,
      observed: newRenewal
        ? { ...epochs.observed, [renewalEpoch]: revision }
        : epochs.observed,
    });
  }
  const currentEpoch = epochs.current;
  const currentRevision =
    renewalEpoch === undefined ? 0 : epochs.observed[renewalEpoch];
  const [revokedAt, setRevokedAt] = useState<Record<string, number>>({});
  // Returning to another already-observed filter cache is not a renewed grant.
  // Only a genuinely newer successful response may restore quarantined rows.
  const visibleFiles = useMemo(
    () =>
      files.filter(
        (file) =>
          !Object.hasOwn(revokedAt, file.id) ||
          currentRevision > revokedAt[file.id],
      ),
    [files, currentRevision, revokedAt],
  );
  const sessionScope =
    sessionCacheBoundary(session?.access_token) ?? session?.access_token;
  const batchScope = JSON.stringify([
    session?.user.id,
    sessionScope,
    batch?.key,
  ]);
  const selection = useFileSelection(
    batchScope,
    visibleFiles,
    async (signal) => {
      if (!session || !batch) return [];
      const all = await readAllDocuments(batch.filters, session, signal);
      return all.filter(
        ({ id }) =>
          !Object.hasOwn(revokedAt, id) || currentRevision > revokedAt[id],
      );
    },
  );
  const fileSize = useMemo(
    () => new Intl.NumberFormat(i18n.language, { maximumFractionDigits: 1 }),
    [i18n.language],
  );
  const discardTarget = (id: string) => {
    selection.remove([id]);
    setRevokedAt((previous) => ({ ...previous, [id]: epochs.revision }));
    setOpenMenuId((previous) => (previous === id ? null : previous));
    setSelected((previous) => (previous?.id === id ? null : previous));
    setOrganising((previous) => (previous?.id === id ? null : previous));
    setName((previous) =>
      previous.id === id ? { id: null, value: "" } : previous,
    );
  };
  const change = useMutation({
    mutationFn: async (input: {
      id: string;
      name: string;
      archive: boolean;
    }) => {
      requireOnline();
      const { error } = await db().rpc("rename_document", {
        p_id: input.id,
        p_name: input.name,
        p_delete: input.archive,
      });
      if (error) throw error;
    },
    onSuccess: async (_result, input) => {
      if (input.archive)
        setOpenMenuId((previous) => (previous === input.id ? null : previous));
      // Invalidation alone reuses an initial fetch that has no cached data.
      // Cancel pre-commit reads explicitly so their older snapshot cannot
      // restore an archived row or an earlier filename after this write.
      await Promise.all([
        client.cancelQueries({ queryKey: ["documents"] }),
        client.cancelQueries({ queryKey: ["document"] }),
      ]);
      await Promise.all([
        client.invalidateQueries({ queryKey: ["documents"] }),
        client.invalidateQueries({ queryKey: ["document"] }),
      ]);
      setSelected((previous) => (previous?.id === input.id ? null : previous));
    },
    onError: (error, input) => {
      if (isDatabasePermissionDenied(error)) discardTarget(input.id);
    },
  });
  const select = (file: PortalDocument, value: typeof mode) => {
    change.reset();
    setFailure("");
    setName({ id: file.id, value: file.original_name });
    setMode(value);
    setSelected(file);
  };
  async function downloadFile(file: PortalDocument) {
    setBusy(true);
    setFailure("");
    try {
      await saveDownload(file.id, file.original_name, file.current_version_id);
    } catch (error) {
      setFailure(downloadError(error));
    } finally {
      setBusy(false);
    }
  }
  const canRemoveJobFile = (file: PortalDocument) =>
    Boolean(
      managedJobId &&
      file.job_id === managedJobId &&
      (file.scope === "job_before" || file.scope === "job_after"),
    );
  const removingJobFile = mode === "removeJobAttachment";
  const archiving = mode === "archive" || removingJobFile;
  return (
    <>
      {batch && session && (
        <FileSelectionToolbar
          selection={selection}
          disabled={!online || pending || !visibleFiles.length}
          total={batch.allLoaded ? visibleFiles.length : undefined}
        >
          {selection.opened && online && (
            <Suspense fallback={<Loading />}>
              <DocumentBulkActions
                key={batchScope}
                selection={selection}
                session={session}
                canDelete={canDelete}
              />
            </Suspense>
          )}
        </FileSelectionToolbar>
      )}
      {/* Empty results do not cancel an already captured operation. The
          explorer owns the access-error boundary and unmounts us on denial. */}
      {!visibleFiles.length && !pending && (
        <div className="empty-state">
          <FolderOpen size={32} />
          <p>{emptyMessage ?? t("empty")}</p>
        </div>
      )}
      <ul
        className="document-list"
        data-selectable={Boolean(batch) || undefined}
      >
        {visibleFiles.map((file) => (
          <li
            key={file.id}
            data-selected={selection.selected.has(file.id) || undefined}
            tabIndex={verificationEpoch === undefined ? undefined : -1}
            data-document-row={
              verificationEpoch === undefined ? undefined : file.id
            }
          >
            {batch && (
              <FileSelectionCheckbox
                checked={selection.selected.has(file.id)}
                label={t("batchSelectFile", { name: file.original_name })}
                onChange={() => selection.toggle(file)}
                disabled={selection.busy}
              />
            )}
            <div className="file-icon">
              <FolderOpen size={23} />
            </div>
            <div className="file-info">
              {jobAttachments && file.status === "clean" ? (
                <button
                  type="button"
                  className="job-attachment-name"
                  aria-label={`${t("download")}: ${file.original_name}`}
                  disabled={!online || busy}
                  onClick={() => void downloadFile(file)}
                >
                  {file.original_name}
                </button>
              ) : (
                <strong>{file.original_name}</strong>
              )}
              <small>
                {t(file.kind)} · {t(file.scope)} ·{" "}
                {fileSize.format(file.size_bytes / 1024)} KB
              </small>
              <span className={`file-status status-${file.status}`}>
                {t(file.status)}
              </span>
              {file.personal_folder && (
                <small className="file-personal-folder">
                  {t("ownFolder")}: {file.personal_folder}
                </small>
              )}
              {Boolean(file.personal_tags?.length) && (
                <div className="file-personal-tags">
                  {file.personal_tags!.map((tag) => (
                    <span key={tag}>{tag}</span>
                  ))}
                </div>
              )}
            </div>
            <div className="file-actions">
              {file.personal_version !== undefined && (
                <Button
                  variant="ghost"
                  size="icon"
                  aria-label={`${t("organise")}: ${file.original_name}`}
                  disabled={!online}
                  onClick={() => setOrganising(file)}
                >
                  <Tags size={18} />
                </Button>
              )}
              {!jobAttachments && (
                <Button
                  variant="ghost"
                  size="icon"
                  aria-label={`${t("download")}: ${file.original_name}`}
                  disabled={!online || busy || file.status !== "clean"}
                  onClick={() => void downloadFile(file)}
                >
                  <FileDown size={18} />
                </Button>
              )}
              {previewFormat(file.mime_type) && (
                <Button
                  variant="ghost"
                  size="icon"
                  aria-label={`${t("preview")}: ${file.original_name}`}
                  disabled={
                    !online ||
                    file.status !== "clean" ||
                    !file.current_version_id
                  }
                  onClick={() => select(file, "preview")}
                >
                  <Image size={18} />
                </Button>
              )}
              <Button
                variant="ghost"
                size="icon"
                aria-label={`${t("details")}: ${file.original_name}`}
                disabled={!online}
                onClick={() => select(file, "details")}
              >
                <Info size={18} />
              </Button>
              <Button
                variant="ghost"
                size="icon"
                aria-label={`${t("versions")}: ${file.original_name}`}
                onClick={() => select(file, "versions")}
              >
                <History size={18} />
              </Button>
              {canRemoveJobFile(file) && (
                <Button
                  type="button"
                  variant="ghost"
                  size="icon"
                  aria-label={t("jobRemoveNamed", { name: file.original_name })}
                  title={t("jobRemove")}
                  disabled={!online}
                  onClick={() => select(file, "removeJobAttachment")}
                >
                  <Trash2 size={18} />
                </Button>
              )}
              {(file.owner_id === session!.user.id || canDelete) && (
                <DismissiblePanel
                  open={openMenuId === file.id}
                  onDismiss={() =>
                    setOpenMenuId((previous) =>
                      previous === file.id ? null : previous,
                    )
                  }
                >
                  <summary
                    aria-label={t("moreActionsForFile", {
                      name: file.original_name,
                    })}
                    title={t("moreActions")}
                    onClick={(event) => {
                      // Summary activation also covers Enter/Space. Keeping
                      // the native toggle out of state avoids queued events
                      // from a detached row closing a newer document's menu.
                      event.preventDefault();
                      setOpenMenuId((previous) =>
                        previous === file.id ? null : file.id,
                      );
                    }}
                  >
                    <Ellipsis size={20} aria-hidden="true" />
                  </summary>
                  <div className="file-more">
                    {file.owner_id === session!.user.id && (
                      <>
                        <Button
                          variant="ghost"
                          onClick={() => select(file, "rename")}
                        >
                          {t("rename")}
                        </Button>
                        <Button
                          variant="ghost"
                          onClick={() => select(file, "replace")}
                        >
                          {t("replace")}
                        </Button>
                        {!canRemoveJobFile(file) && (
                          <Button
                            variant="danger"
                            onClick={() => select(file, "archive")}
                          >
                            <Trash2 size={14} />
                            {t("archive")}
                          </Button>
                        )}
                      </>
                    )}
                    <PermanentDeleteAction
                      kind="document"
                      id={file.id}
                      label={file.original_name}
                    />
                  </div>
                </DismissiblePanel>
              )}
            </div>
          </li>
        ))}
      </ul>
      {failure && <Notice kind="error">{t(failure)}</Notice>}
      {organising && (
        <CapturedDocumentGuard
          key={`organisation:${organising.id}:${organising.personal_version}`}
          file={organising}
          actor={session!.user.id}
          epoch={currentEpoch}
          onRevoked={() => discardTarget(organising.id)}
        >
          {(authorised, accessStatus) => (
            <DocumentOrganiser
              file={organising}
              onClose={() =>
                setOrganising((current) =>
                  current?.id === organising.id ? null : current,
                )
              }
              authorised={authorised}
              accessStatus={accessStatus}
              onDenied={() => discardTarget(organising.id)}
            />
          )}
        </CapturedDocumentGuard>
      )}
      {selected && (
        <CapturedDocumentGuard
          key={`selected:${selected.id}:${mode}`}
          file={selected}
          actor={session!.user.id}
          epoch={currentEpoch}
          onRevoked={() => discardTarget(selected.id)}
        >
          {(authorised, accessStatus, exact) =>
            mode === "preview" ? (
              <Suspense fallback={<Loading />}>
                <FilePreviewDialog
                  key={`${selected.id}:${selected.current_version_id}`}
                  name={selected.original_name}
                  mime={selected.mime_type}
                  size={selected.size_bytes}
                  allowed={authorised}
                  status={accessStatus}
                  onClose={() =>
                    setSelected((current) =>
                      current?.id === selected.id ? null : current,
                    )
                  }
                  read={(signal) =>
                    downloadDocument(
                      selected.id,
                      selected.current_version_id,
                      signal,
                    )
                  }
                />
              </Suspense>
            ) : (
              <Dialog
                wide={mode === "versions" || mode === "details"}
                open
                onOpenChange={(open) => {
                  if (!open)
                    setSelected((current) =>
                      current?.id === selected.id ? null : current,
                    );
                }}
                title={
                  archiving
                    ? t(removingJobFile ? "jobRemoveTitle" : "archiveTitle")
                    : mode === "rename"
                      ? t("rename")
                      : mode === "replace"
                        ? t("replace")
                        : mode === "details"
                          ? t("details")
                          : t("versions")
                }
                description={
                  archiving
                    ? t(
                        removingJobFile
                          ? "jobRemoveDescription"
                          : "archiveDescription",
                        {
                          name: selected.original_name,
                        },
                      )
                    : mode === "details"
                      ? ""
                      : selected.original_name
                }
              >
                {accessStatus}
                <fieldset
                  disabled={
                    !authorised ||
                    (removingJobFile && !(exact && canRemoveJobFile(exact)))
                  }
                  style={{ border: 0, padding: 0, margin: 0 }}
                >
                  {mode === "details" ? (
                    exact && (
                      <DocumentDetails file={exact} actor={session!.user.id} />
                    )
                  ) : mode === "versions" ? (
                    authorised && (
                      <Versions file={selected} actor={session!.user.id} />
                    )
                  ) : mode === "replace" ? (
                    <FileUpload
                      context={{
                        scope: selected.scope,
                        roomId: selected.room_id ?? undefined,
                        jobId: selected.job_id ?? undefined,
                        kind: selected.kind,
                        replaceId: selected.id,
                        ownerId: selected.owner_id,
                      }}
                      onDone={() =>
                        setSelected((current) =>
                          current?.id === selected.id ? null : current,
                        )
                      }
                    />
                  ) : (
                    <form
                      onSubmit={(e) => {
                        e.preventDefault();
                        if (
                          authorised &&
                          !change.isPending &&
                          (!removingJobFile ||
                            (exact && canRemoveJobFile(exact)))
                        )
                          change.mutate({
                            id: selected.id,
                            name: removingJobFile
                              ? exact!.original_name
                              : name.value,
                            archive: archiving,
                          });
                      }}
                    >
                      {mode === "rename" && (
                        <Field id="document-name" label={t("name")}>
                          <input
                            id="document-name"
                            value={name.value}
                            maxLength={200}
                            onChange={(e) =>
                              setName({
                                id: selected.id,
                                value: e.target.value,
                              })
                            }
                            required
                          />
                        </Field>
                      )}
                      <Button
                        disabled={!online || change.isPending}
                        variant={archiving ? "danger" : "default"}
                      >
                        {t(
                          removingJobFile
                            ? "jobRemove"
                            : archiving
                              ? "archive"
                              : "rename",
                        )}
                      </Button>
                      {change.isError &&
                        change.variables?.id === selected.id && (
                          <Notice kind="error">{t("error")}</Notice>
                        )}
                    </form>
                  )}
                </fieldset>
              </Dialog>
            )
          }
        </CapturedDocumentGuard>
      )}
    </>
  );
});

/** Bind files to a specific business context using the shared upload/list contract. */
export function SubjectDocuments({
  ownerId,
  kind,
}: {
  ownerId: string;
  kind?: string;
}) {
  const { session } = useAuth();
  const client = useQueryClient();
  const options = documentsQuery(session!.user.id, ownerId, kind);
  const files = useQuery(options);
  const epoch = `${JSON.stringify(options.queryKey)}:${client.getQueryState(options.queryKey)?.dataUpdateCount}`;
  if (files.isPending) return <Loading />;
  if (files.isError) return <ErrorState />;
  return (
    <DocumentList
      files={files.data}
      verificationEpoch={epoch}
      renewalEpoch={
        files.isFetchedAfterMount && !files.isFetching ? epoch : undefined
      }
    />
  );
}

/** Separate pre-/post-claim job materials and expose administrative uploads only as the applicable UI action. */
export function JobDocuments({
  jobId,
  canManage,
}: {
  jobId: string;
  canManage: boolean;
}) {
  const { t } = useTranslation("files");
  const { hash } = useLocation();
  const section = useRef<HTMLElement>(null);
  useEffect(() => {
    if (hash === "#job-documents") {
      section.current?.focus({ preventScroll: true });
      section.current?.scrollIntoView({ block: "start" });
    }
  }, [hash, jobId]);
  const { session } = useAuth();
  const client = useQueryClient();
  const options = documentsQuery(session!.user.id, undefined, undefined, jobId);
  const files = useQuery(options);
  const epoch = `${JSON.stringify(options.queryKey)}:${client.getQueryState(options.queryKey)?.dataUpdateCount}`;
  const [scope, setScope] = useState<UploadContext["scope"]>("job_before");
  return (
    <section
      id="job-documents"
      ref={section}
      tabIndex={-1}
      aria-labelledby="job-documents-heading"
      className="panel job-documents"
    >
      <h2 id="job-documents-heading">{t("jobTitle")}</h2>
      {canManage && (
        <details>
          <summary>{t("jobAdd")}</summary>
          <Field id="job-file-visibility" label={t("scope")}>
            <select
              id="job-file-visibility"
              value={scope}
              onChange={(e) =>
                setScope(e.target.value as UploadContext["scope"])
              }
            >
              <option value="job_before">{t("job_before")}</option>
              <option value="job_after">{t("job_after")}</option>
            </select>
          </Field>
          <FileUpload key={scope} context={{ scope, jobId }} />
        </details>
      )}
      {files.isPending ? (
        <Loading />
      ) : files.isError ? (
        <ErrorState retry={() => void files.refetch()} />
      ) : (
        <DocumentList
          files={files.data}
          jobAttachments
          managedJobId={canManage ? jobId : undefined}
          verificationEpoch={epoch}
          renewalEpoch={
            files.isFetchedAfterMount && !files.isFetching ? epoch : undefined
          }
        />
      )}
    </section>
  );
}

/** Resolve a dashboard file link by ID under the current actor's document policy. */
function LinkedDocument({
  actor,
  id: linkedId,
  listPath,
}: {
  actor: string;
  id: string;
  listPath: string;
}) {
  const { t } = useTranslation("files");
  const valid = z.uuid().safeParse(linkedId).success;
  const id = valid ? linkedId.toLowerCase() : linkedId;
  const online = useOnline();
  const document = useQuery({
    ...documentQuery(actor, id),
    enabled: valid && online,
    staleTime: 0,
    refetchOnMount: "always",
  });
  const file = document.data;
  return (
    <>
      <Link className="text-link" to={listPath}>
        {t("allFiles")}
      </Link>
      {!valid ? (
        <Notice>{t("documentUnavailable")}</Notice>
      ) : !online ? (
        <Notice>{t("translation:offline")}</Notice>
      ) : document.isFetching && !document.isSuccess ? (
        <Loading />
      ) : document.isError && !isDatabasePermissionDenied(document.error) ? (
        <ErrorState retry={() => void document.refetch()} />
      ) : !document.isSuccess ||
        !file ||
        file.id !== id ||
        file.deleted_at !== null ? (
        <Notice>{t("documentUnavailable")}</Notice>
      ) : document.isFetching ? (
        <Loading />
      ) : (
        <DocumentList files={[file]} />
      )}
    </>
  );
}

/** Both entry points browse the same server-authorised catalogue for this account. */
export function FilesPage({
  entry = "personal",
}: { entry?: "personal" | "operations" } = {}) {
  const { t } = useTranslation("files");
  const { session } = useAuth();
  const { pathname, hash, search, state } = useLocation();
  const navigate = useNavigate();
  const query = new URLSearchParams(search);
  const legacyDocument = query.get("document");
  const legacySearch = query.get("q")?.slice(0, 160) ?? null;
  // Recognise old bookmarks, then replace their history entry with the private form.
  const documentId =
    new URLSearchParams(hash.slice(1)).get("document") ?? legacyDocument;
  useEffect(() => {
    const params = new URLSearchParams(search);
    if (!params.has("q") && !params.has("document")) return;
    params.delete("q");
    params.delete("document");
    const fragment = new URLSearchParams(hash.slice(1));
    const migrateDocument =
      legacyDocument !== null && !fragment.has("document");
    if (migrateDocument) {
      fragment.set(
        "document",
        z.uuid().safeParse(legacyDocument).success
          ? legacyDocument.toLowerCase()
          : "",
      );
    }
    void navigate(
      {
        pathname,
        search: params.toString(),
        hash: migrateDocument ? fragment.toString() : hash,
      },
      { replace: true, state, preventScrollReset: true },
    );
  }, [hash, legacyDocument, navigate, pathname, search, state]);
  const permissions = useQuery(permissionsQuery(session!.user.id));
  const roles = useQuery(userRolesQuery(session!.user.id));
  const teaching = roles.isSuccess && hasTeachingRole(roles.data);
  const permitsCourseMaterials =
    entry === "operations" &&
    canOpenPortalMaterials(
      roles.isSuccess ? roles.data : undefined,
      permissions.isSuccess ? permissions.data : undefined,
    );
  const lmsAvailability = useInternalLmsAvailabilityQuery(
    permitsCourseMaterials,
  );
  const canBrowseCourseMaterials =
    permitsCourseMaterials &&
    (!portalInternalEdition || lmsAvailability.data === true);
  const canViewContracts = Boolean(
    permissions.data?.includes("contracts.read") ||
    permissions.data?.includes("contracts.manage") ||
    roles.data?.some((role) =>
      ["admin", "management", "lecturer", "senior_lecturer"].includes(role),
    ),
  );
  const [open, setOpen] = useState(false);
  const [kind, setKind] = useState("material");
  const allowedKinds = [
    "material",
    "cv",
    "certificate",
    "contract",
    ...(teaching ? ["invoice"] : []),
  ];
  const uploadKind = allowedKinds.includes(kind) ? kind : "";
  const [scope, setScope] = useState<UploadContext["scope"]>("personal");
  const [job, setJob] = useState("");
  return (
    <>
      <PageHeading
        title={t(entry === "operations" ? "translation:adminFiles" : "title")}
        description={t(
          entry === "operations"
            ? "translation:adminDestination_files"
            : "description",
        )}
        action={
          <div className="files-header-actions">
            {canBrowseCourseMaterials && (
              <Button asChild variant="secondary">
                <Link to="/learning?view=materials">
                  {t("courseMaterials")}
                </Link>
              </Button>
            )}
            {canViewContracts && (
              <Button asChild variant="secondary">
                <Link to="/profile/contracts">{t("contractsReference")}</Link>
              </Button>
            )}
            <Button onClick={() => setOpen(true)}>
              <FileUp size={18} />
              {t("upload")}
            </Button>
          </div>
        }
      />
      <section className="panel">
        {documentId !== null ? (
          <LinkedDocument
            actor={session!.user.id}
            id={documentId}
            listPath={pathname}
          />
        ) : (
          <DocumentExplorer
            key={session!.user.id}
            actor={session!.user.id}
            legacySearch={legacySearch}
            archiveAction={
              <ArchivedPersonalMaterials actor={session!.user.id} />
            }
          >
            {(rows, pending, epoch, renewalEpoch, emptyMessage, batch) => (
              <DocumentList
                files={rows}
                pending={pending}
                emptyMessage={emptyMessage}
                verificationEpoch={epoch}
                renewalEpoch={renewalEpoch}
                batch={batch}
              />
            )}
          </DocumentExplorer>
        )}
      </section>
      <Dialog
        open={open}
        onOpenChange={setOpen}
        title={t("upload")}
        description={t("types")}
      >
        <Field id="upload-scope" label={t("scope")}>
          <select
            id="upload-scope"
            value={scope}
            onChange={(e) => setScope(e.target.value as UploadContext["scope"])}
          >
            <option value="personal">{t("personal")}</option>
            {permissions.data?.includes("jobs.manage") && (
              <>
                <option value="job_before">{t("job_before")}</option>
                <option value="job_after">{t("job_after")}</option>
              </>
            )}
          </select>
        </Field>
        {scope === "personal" ? (
          <Field id="upload-kind" label={t("kind")}>
            <select
              id="upload-kind"
              value={uploadKind}
              onChange={(e) => setKind(e.target.value)}
            >
              {!uploadKind && (
                <option value="" disabled>
                  —
                </option>
              )}
              {allowedKinds.map((k) => (
                <option key={k} value={k}>
                  {t(k)}
                </option>
              ))}
            </select>
          </Field>
        ) : null}
        {scope === "personal" ? (
          uploadKind && (
            <FileUpload
              key={`${scope}:${uploadKind}`}
              context={{ scope, kind: uploadKind }}
              onDone={() => setOpen(false)}
            />
          )
        ) : permissions.data?.includes("jobs.manage") ? (
          <JobPicker
            key={`${session!.user.id}:${scope}`}
            actor={session!.user.id}
            purpose="job_attachment"
            value={job}
            onChange={setJob}
          >
            {(selected) =>
              selected && (
                <FileUpload
                  key={`${scope}:${selected.id}`}
                  context={{ scope, kind: "material", jobId: selected.id }}
                  onDone={() => setOpen(false)}
                />
              )
            }
          </JobPicker>
        ) : (
          <Notice kind="error">{t("jobPicker:denied")}</Notice>
        )}
      </Dialog>
    </>
  );
}
