/** Shared course files use the existing validated, versioned document pipeline. */
import { Link } from "react-router-dom";
import { lazy, Suspense, useRef, useState } from "react";
import type { Session } from "@supabase/supabase-js";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { permissionsQuery, userRolesQuery } from "../../lib/queries";
import { canOpenPortalMaterials } from "./portal-audience";
import { useTranslation } from "react-i18next";
import { Download, Eye } from "lucide-react";
import { Button } from "../../components/ui/button";
import { Dialog } from "../../components/ui/dialog";
import { ErrorState, Field, Loading, Notice } from "../../components/common";
import { useOnline } from "../../lib/online";
import { useAuth } from "../auth/auth-context";
import { checkedMutationSession } from "../auth/mutation-session";
import { sessionCacheBoundary } from "../auth/session-cache-boundary";
import { previewMimeFromName } from "../files/preview-formats";
import {
  acceptedFiles,
  saveDownload,
  uploadAcademyCourseMaterial,
  uploadDocument,
} from "../files/api";
import {
  FileSelectionCheckbox,
  FileSelectionToolbar,
} from "../files/file-selection";
import type { CourseMaterialSelectionRow } from "./course-material-bulk-actions";
import { useFileSelection } from "../files/use-file-selection";
import {
  courseAction,
  courseShareOptionsQuery,
  type CourseResource,
  type CourseWorkspace,
  courseWorkspaceKey,
  courseMaterialLibraryKey,
  downloadCourseDocument,
  publishCourseMaterial,
  readPortalDocument,
  removeAcademyCourseMaterial,
} from "./api";
import "./i18n";

const CourseMaterialBulkActions = lazy(() =>
  import("./course-material-bulk-actions").then(
    ({ CourseMaterialBulkActions }) => ({ default: CourseMaterialBulkActions }),
  ),
);
const FilePreviewDialog = lazy(() =>
  import("../files/file-preview").then(({ FilePreviewDialog }) => ({
    default: FilePreviewDialog,
  })),
);

/** A course resource ID identifies the immutable shared version checked by the gateway. */
function CourseResourcePreview({
  actor,
  id,
  name,
  mime,
  version,
}: {
  actor: string;
  id: string;
  name: string;
  mime: string;
  version?: number;
}) {
  const { t } = useTranslation("files");
  const online = useOnline();
  const [open, setOpen] = useState(false);
  return (
    <>
      <Button
        type="button"
        variant="secondary"
        aria-label={`${t("preview")}: ${name}`}
        disabled={!online}
        onClick={() => setOpen(true)}
      >
        <Eye size={16} aria-hidden="true" />
        {t("preview")}
      </Button>
      {open && (
        <Suspense fallback={<Loading />}>
          <FilePreviewDialog
            name={name}
            mime={mime}
            version={version}
            allowed={online}
            status={!online && <Notice>{t("translation:offline")}</Notice>}
            onClose={() => setOpen(false)}
            read={(signal) =>
              readPortalDocument({ kind: "resource", id }, signal, actor)
            }
          />
        </Suspense>
      )}
    </>
  );
}

/** Preserve the exact authorised byte gateway for resources and certificates. */
export function DownloadButton({
  kind,
  id,
  name,
  label,
  actor,
  version,
}: {
  kind: "resource" | "attendance" | "completion" | "document";
  id: string;
  name: string;
  label?: string;
  actor?: string;
  version?: number;
}) {
  const { t } = useTranslation("learning");
  const online = useOnline();
  const download = useMutation({
    mutationFn: () =>
      kind === "document"
        ? saveDownload(id, name)
        : downloadCourseDocument(kind, id, name),
  });
  const previewMime =
    kind === "resource" ? previewMimeFromName(name) : undefined;
  return (
    <>
      {actor && previewMime && (
        <CourseResourcePreview
          key={`${actor}:${id}:${version ?? ""}`}
          actor={actor}
          id={id}
          name={name}
          mime={previewMime}
          version={version}
        />
      )}
      <Button
        variant="secondary"
        aria-label={label}
        disabled={!online || download.isPending}
        onClick={() => download.mutate()}
      >
        <Download size={16} aria-hidden="true" />
        {t("download")}
      </Button>
      {download.isError && (
        <Notice kind="error">
          {t(
            download.error.message === "unsupported_glyph"
              ? "unsupportedGlyph"
              : "downloadError",
          )}
        </Notice>
      )}
    </>
  );
}

/** The upload and existing-version forms use the same publication choices. */
function ResourceShareFields({
  idPrefix,
  audience,
  category,
  onAudience,
  onCategory,
  disabled,
  standard,
}: {
  idPrefix: string;
  audience: string;
  category: string;
  onAudience: (value: string) => void;
  onCategory: (value: string) => void;
  disabled: boolean;
  standard: boolean;
}) {
  const { t } = useTranslation("learning");
  const audienceId = idPrefix + "-audience";
  const categoryId = idPrefix + "-category";
  return (
    <>
      <Field id={audienceId} label={t("audience")}>
        <select
          id={audienceId}
          value={audience}
          disabled={disabled}
          onChange={(event) => onAudience(event.target.value)}
        >
          {["all", "staff", "client", "participants"].map((value) => (
            <option key={value} value={value}>
              {t(value)}
            </option>
          ))}
        </select>
      </Field>
      {!standard && (
        <details className="course-resource-options">
          <summary>{t(`courseFileOptions_${category}`)}</summary>
          <Field id={categoryId} label={t("category")}>
            <select
              id={categoryId}
              value={category}
              disabled={disabled}
              onChange={(event) => onCategory(event.target.value)}
            >
              <option value="material">{t("material")}</option>
              <option value="report">{t("report")}</option>
            </select>
          </Field>
        </details>
      )}
    </>
  );
}

/** Publish only a server-confirmed clean version; failed sharing leaves a private personal upload. */
export function Resources({
  course,
  actor,
  readOnly = false,
  academy = false,
  academyCanUpload = false,
}: {
  course: CourseWorkspace;
  actor: string;
  readOnly?: boolean;
  academy?: boolean;
  academyCanUpload?: boolean;
}) {
  const { t } = useTranslation("learning");
  const online = useOnline();
  const { session: signedInSession } = useAuth();
  const client = useQueryClient();
  const roles = useQuery({ ...userRolesQuery(actor), enabled: !academy });
  const permissions = useQuery({
    ...permissionsQuery(actor),
    enabled: !academy,
  });
  const showLibrary =
    academy ||
    canOpenPortalMaterials(
      roles.isSuccess ? roles.data : undefined,
      permissions.isSuccess ? permissions.data : undefined,
    );
  const [file, setFile] = useState<{ bytes: File; uploadId: string } | null>(
    null,
  );
  const invalidFileSize = Boolean(
    file && (file.bytes.size < 1 || file.bytes.size > 10 * 1024 * 1024),
  );
  const [cleanVersion, setCleanVersion] = useState<string | null>(null);
  const uploadSession = useRef<Session | null>(null);
  const [removing, setRemoving] = useState<{ id: string; name: string } | null>(
    null,
  );
  const [fileInputKey, setFileInputKey] = useState(0);
  const [progress, setProgress] = useState(0);
  const [version, setVersion] = useState("");
  const [audience, setAudience] = useState("all");
  const [category, setCategory] = useState("material");
  const [reviewedAudience, setReviewedAudience] = useState("all");
  const [reviewedCategory, setReviewedCategory] = useState("material");
  const [reviewedOpen, setReviewedOpen] = useState(false);
  const canShareReviewed = !readOnly && course.access.manager;
  const reviewedOptions = useQuery({
    ...courseShareOptionsQuery(actor, course.id),
    enabled: canShareReviewed && reviewedOpen && online,
  });
  const versions = reviewedOptions.data ?? [];
  const currentVersion = versions.some((option) => option.id === version);
  const refresh = () =>
    Promise.all([
      client.invalidateQueries({
        queryKey: courseWorkspaceKey(actor, course.id),
      }),
      client.invalidateQueries({ queryKey: courseMaterialLibraryKey(actor) }),
    ]);
  const save = useMutation({
    mutationFn: async ({
      action,
      payload,
    }:
      | {
          action: "resource_share";
          payload: { version_id: string; audience: string; category: string };
        }
      | {
          action: "resource_remove" | "resource_acknowledge";
          payload: { id: string };
        }) => {
      if (action === "resource_share") {
        return publishCourseMaterial(
          actor,
          course.id,
          payload.version_id,
          payload.audience,
          payload.category,
          academy,
          signedInSession,
        );
      }
      if (academy && action === "resource_remove")
        return removeAcademyCourseMaterial(course.id, payload.id);
      return academy
        ? courseAction(course.id, action, payload, 0, true)
        : courseAction(course.id, action, payload);
    },
    onSuccess: async (_, { action }) => {
      await refresh();
      if (action === "resource_remove") setRemoving(null);
    },
  });
  const upload = useMutation({
    mutationFn: async () => {
      const { session } = await checkedMutationSession(
        actor,
        uploadSession.current ?? signedInSession,
      );
      uploadSession.current ??= session;
      let versionId = cleanVersion;
      if (!versionId) {
        if (!file || invalidFileSize) throw new Error("file_size");
        setProgress(0);
        const document = academyCanUpload
          ? await uploadAcademyCourseMaterial(
              file.bytes,
              course.id,
              file.uploadId,
              setProgress,
              actor,
              session,
            )
          : await uploadDocument(
              file.bytes,
              {
                scope: "personal",
                kind: "material",
                clientId: file.uploadId,
                expectedActor: actor,
                expectedSession: session,
              },
              setProgress,
            );
        if (document.status !== "clean" || !document.current_version_id)
          throw new Error("missing_clean_version");
        versionId = document.current_version_id;
        setCleanVersion(versionId);
      }
      return publishCourseMaterial(
        actor,
        course.id,
        versionId,
        audience,
        category,
        academyCanUpload,
        session,
      );
    },
    onSuccess: () => {
      setFile(null);
      setCleanVersion(null);
      uploadSession.current = null;
      setFileInputKey((value) => value + 1);
      void refresh();
    },
  });
  const standard = !course.lms_enabled && !academy;
  const canUpload =
    academyCanUpload ||
    (!readOnly &&
      (course.access.manager || course.access.teacher || course.access.client));
  const canAcknowledge = (academy || (!readOnly && canUpload)) && !standard;
  const canManageMaterials = !readOnly || academyCanUpload;
  const selectionScope = JSON.stringify([
    actor,
    sessionCacheBoundary(signedInSession?.access_token) ??
      signedInSession?.access_token,
    course.id,
    academy,
    canManageMaterials,
    course.access.staff,
  ]);
  function selectable(resource: CourseResource): CourseMaterialSelectionRow {
    return {
      id: resource.id,
      name: resource.name,
      courseId: course.id,
      canDownload: resource.can_download !== false,
      canRemove: canManageMaterials && resource.can_remove === true,
    };
  }
  const selectionRows = course.resources.map(selectable);
  const batch = useFileSelection(
    selectionScope,
    selectionRows,
    async (signal) => {
      const { readCourseShareRights } = await import("./material-library-api");
      const shares = await readCourseShareRights(
        course.id,
        { actor, session: signedInSession },
        signal,
      );
      return shares.map(selectable);
    },
  );
  return (
    <section className="panel learning-panel" aria-label={t("resources")}>
      <h2>{t("resources")}</h2>
      {showLibrary && (
        <Link to="/learning?view=materials">{t("materialLibrary")}</Link>
      )}
      {!course.resources.length && <p>{t("noResources")}</p>}
      {course.resources.length > 0 && (
        <FileSelectionToolbar
          selection={batch}
          total={course.resources.length}
          disabled={!online || !signedInSession}
        />
      )}
      {batch.opened && online && (
        <Suspense fallback={<Loading />}>
          <CourseMaterialBulkActions
            key={selectionScope}
            actor={actor}
            academy={academy}
            selected={batch.selected}
            selectionBusy={batch.busy}
            loadMetadata={
              canManageMaterials && course.access.staff
                ? async (identity, signal) => {
                    const { readAllCourseMaterials } =
                      await import("./material-library-api");
                    const catalogues = await Promise.all(
                      ["", "archived"].map((category) =>
                        readAllCourseMaterials(
                          { courseId: course.id, search: "", category },
                          identity,
                          signal,
                        ),
                      ),
                    );
                    return catalogues.flat();
                  }
                : undefined
            }
            clearSucceeded={async (ids) => {
              batch.remove(ids);
              await refresh();
            }}
          />
        </Suspense>
      )}
      <ul className="learning-resources">
        {course.resources.map((resource) => (
          <li key={resource.id}>
            <div className="course-resource-heading">
              <FileSelectionCheckbox
                checked={batch.selected.has(resource.id)}
                label={t("files:batchSelectFile", { name: resource.name })}
                onChange={() => batch.toggle(selectable(resource))}
                disabled={batch.busy || !online || !signedInSession}
              />
              <strong>{resource.name}</strong>
              <span className="badge">{t(resource.audience)}</span>
            </div>
            <small>
              {t("version", { version: resource.version })} ·{" "}
              {t(resource.category)} · {t(`owner_${resource.ownership_kind}`)}
            </small>
            <div className="form-actions">
              {resource.can_download !== false && (
                <DownloadButton
                  kind="resource"
                  id={resource.id}
                  name={resource.name}
                  actor={actor}
                  version={resource.version}
                />
              )}
              {canAcknowledge && resource.can_download !== false && (
                <Button
                  variant="ghost"
                  disabled={!online || save.isPending || resource.acknowledged}
                  onClick={() =>
                    save.mutate({
                      action: "resource_acknowledge",
                      payload: { id: resource.id },
                    })
                  }
                >
                  {t(resource.acknowledged ? "acknowledged" : "acknowledge")}
                </Button>
              )}
              {(!readOnly || academyCanUpload) && resource.can_remove && (
                <Button
                  type="button"
                  variant="ghost"
                  disabled={!online || save.isPending}
                  onClick={() => {
                    save.reset();
                    setRemoving({ id: resource.id, name: resource.name });
                  }}
                >
                  {t("unshare")}
                </Button>
              )}
            </div>
            {resource.can_download === false && (
              <small>{t("courseFileRestrictedDownload")}</small>
            )}
          </li>
        ))}
      </ul>
      {canUpload && (
        <form
          className="course-resource-upload"
          onSubmit={(event) => {
            event.preventDefault();
            if (
              online &&
              file &&
              !invalidFileSize &&
              !upload.isPending &&
              !save.isPending
            )
              upload.mutate();
          }}
        >
          <h3>{t("uploadCourseFile")}</h3>
          <Field
            id="course-file"
            label={t("chooseCourseFile")}
            hint={t("uploadCourseFileHelp")}
            error={invalidFileSize}
          >
            <input
              key={fileInputKey}
              id="course-file"
              type="file"
              accept={acceptedFiles}
              aria-invalid={invalidFileSize || undefined}
              required
              disabled={upload.isPending}
              onChange={(event) => {
                const bytes = event.currentTarget.files?.[0];
                upload.reset();
                uploadSession.current = null;
                setCleanVersion(null);
                setFile(
                  bytes ? { bytes, uploadId: crypto.randomUUID() } : null,
                );
              }}
            />
          </Field>
          {invalidFileSize && (
            <Notice kind="error">{t("courseFileSizeError")}</Notice>
          )}
          <ResourceShareFields
            standard={standard}
            idPrefix="upload-resource"
            audience={audience}
            category={category}
            onAudience={setAudience}
            onCategory={setCategory}
            disabled={upload.isPending || !!cleanVersion}
          />
          {upload.isPending && (
            <p role="status">
              {cleanVersion
                ? t("courseFileConfirmingShare")
                : t("uploadProgress", { progress })}
            </p>
          )}
          <Button
            type="submit"
            disabled={
              !online ||
              !file ||
              invalidFileSize ||
              upload.isPending ||
              save.isPending
            }
          >
            {t(cleanVersion ? "courseFileRetryShare" : "uploadAndShare")}
          </Button>
          {upload.isSuccess && <Notice>{t("courseFileShared")}</Notice>}
          {upload.isError && (
            <Notice kind="error">
              {t(
                upload.error instanceof Error &&
                  upload.error.message === "account_changed"
                  ? "courseFileAccountChanged"
                  : cleanVersion
                    ? "courseFileShareError"
                    : "courseFileUploadError",
              )}
            </Notice>
          )}
        </form>
      )}
      {canShareReviewed && (
        <details
          className="mt-4"
          onToggle={(event) => setReviewedOpen(event.currentTarget.open)}
        >
          <summary>{t("shareReviewedVersion")}</summary>
          {reviewedOpen &&
            (!online ? (
              <Notice>{t("translation:offline")}</Notice>
            ) : reviewedOptions.isError ? (
              <ErrorState retry={() => void reviewedOptions.refetch()} />
            ) : reviewedOptions.isPending || reviewedOptions.isFetching ? (
              <Loading />
            ) : !versions.length ? (
              <p className="muted">{t("noReviewedVersions")}</p>
            ) : (
              <form
                onSubmit={(event) => {
                  event.preventDefault();
                  if (
                    !online ||
                    save.isPending ||
                    upload.isPending ||
                    !currentVersion
                  )
                    return;
                  save.mutate({
                    action: "resource_share",
                    payload: {
                      version_id: version,
                      audience: reviewedAudience,
                      category: reviewedCategory,
                    },
                  });
                }}
              >
                <Field id="share-version" label={t("reviewedVersion")}>
                  <select
                    id="share-version"
                    value={version}
                    required
                    disabled={save.isPending}
                    onChange={(event) => setVersion(event.target.value)}
                  >
                    <option value="">{t("choose")}</option>
                    {versions.map((item) => (
                      <option key={item.id} value={item.id}>
                        {item.name} · {item.version}
                      </option>
                    ))}
                  </select>
                </Field>
                <ResourceShareFields
                  standard={standard}
                  idPrefix="resource"
                  audience={reviewedAudience}
                  category={reviewedCategory}
                  onAudience={setReviewedAudience}
                  onCategory={setReviewedCategory}
                  disabled={save.isPending}
                />
                <Button
                  type="submit"
                  disabled={
                    !online ||
                    save.isPending ||
                    upload.isPending ||
                    !currentVersion
                  }
                >
                  {t("share")}
                </Button>
              </form>
            ))}
        </details>
      )}
      {save.isError && !removing && (
        <Notice kind="error">{t("saveError")}</Notice>
      )}
      <Dialog
        open={removing !== null}
        onOpenChange={(open) => {
          if (!open && !save.isPending) {
            setRemoving(null);
            save.reset();
          }
        }}
        closeDisabled={save.isPending}
        title={t("removeResourceTitle", { name: removing?.name })}
        description={t("removeResourceHelp")}
      >
        {save.isError && <Notice kind="error">{t("saveError")}</Notice>}
        <div className="form-actions">
          <Button
            type="button"
            variant="secondary"
            disabled={save.isPending}
            onClick={() => {
              setRemoving(null);
              save.reset();
            }}
          >
            {t("translation:cancel")}
          </Button>
          <Button
            type="button"
            variant="danger"
            disabled={
              !online ||
              save.isPending ||
              !course.resources.some(
                (resource) =>
                  resource.id === removing?.id && resource.can_remove,
              )
            }
            onClick={() => {
              if (removing)
                save.mutate({
                  action: "resource_remove",
                  payload: { id: removing.id },
                });
            }}
          >
            {t("unshare")}
          </Button>
        </div>
      </Dialog>
    </section>
  );
}
