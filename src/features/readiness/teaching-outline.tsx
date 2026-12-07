/** Upload an exact private course outline and refresh readiness only after its receipt. */
import { useId, useRef, useState } from "react";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { FileDown } from "lucide-react";
import { Field, Notice } from "../../components/common";
import { Button } from "../../components/ui/button";
import { saveBlob } from "../../lib/blob-download";
import { useOnline } from "../../lib/online";
import { acceptedFiles, uploadDocument } from "../files/api";
import { readPortalDocument } from "../learning/api";
import { refreshReadiness, saveCourseTeachingOutline } from "./api";
import type { CourseReadiness, TeachingOutline } from "./schema";

type UploadCandidate = { file: File; key: string; version?: string };

/** A manager can read an outline, while only its assigned author chooses an upload. */
function OutlineRow({
  outline,
  run,
  actor,
  showName,
}: {
  outline: TeachingOutline;
  run: string;
  actor: string;
  showName: boolean;
}) {
  const { t } = useTranslation("readiness");
  const input = useId();
  const chooser = useRef<HTMLInputElement>(null);
  const client = useQueryClient();
  const online = useOnline();
  const [selected, setSelected] = useState<UploadCandidate>();
  const [downloadFailed, setDownloadFailed] = useState(false);
  const [downloading, setDownloading] = useState(false);

  const save = useMutation({
    mutationFn: async (candidate: UploadCandidate) => {
      let version = candidate.version;
      if (!version) {
        const document = await uploadDocument(candidate.file, {
          scope: "personal",
          kind: "material",
          clientId: candidate.key,
          expectedActor: actor,
        });
        if (document.status !== "clean" || !document.current_version_id)
          throw new Error("outline_unconfirmed");
        version = document.current_version_id;
        // A confirmed scan does not have to run again if attaching the version fails.
        setSelected({ ...candidate, version });
      }
      return saveCourseTeachingOutline(run, version, outline.revision);
    },
    onSuccess: async () => {
      // Reset the native file chooser only after the server confirms the link.
      setSelected(undefined);
      if (chooser.current) chooser.current.value = "";
      await refreshReadiness(client);
    },
  });
  const stale =
    save.error &&
    typeof save.error === "object" &&
    "code" in save.error &&
    save.error.code === "PT409";
  const document = outline.document;

  return (
    <li>
      <div className="readiness-outline-file">
        {showName && <strong>{outline.display_name}</strong>}
        {document ? (
          <Button
            type="button"
            variant="secondary"
            disabled={!online || downloading}
            onClick={async () => {
              setDownloading(true);
              setDownloadFailed(false);
              try {
                const bytes = await readPortalDocument(
                  {
                    kind: "teaching_outline",
                    id: run,
                    version_id: document.version_id,
                  },
                  undefined,
                  actor,
                );
                saveBlob(
                  bytes,
                  document.name.replace(/[\\/]/g, "-").slice(0, 160),
                );
              } catch {
                setDownloadFailed(true);
              } finally {
                setDownloading(false);
              }
            }}
          >
            <FileDown size={16} aria-hidden="true" />
            <span>{document.name}</span>
          </Button>
        ) : (
          showName && <span className="muted">{t("missing")}</span>
        )}
        {downloadFailed && (
          <Notice kind="error">{t("outlineDownloadError")}</Notice>
        )}
      </div>
      {outline.can_upload && outline.lecturer_id === actor && (
        <form
          className="readiness-outline-form"
          onSubmit={(event) => {
            event.preventDefault();
            if (selected && online && !save.isPending) save.mutate(selected);
          }}
        >
          <Field
            id={input}
            label={t(document ? "outlineReplace" : "outlineSelect")}
          >
            <input
              ref={chooser}
              type="file"
              accept={acceptedFiles}
              disabled={!online || save.isPending}
              onChange={(event) => {
                const file = event.currentTarget.files?.[0];
                save.reset();
                setSelected(
                  file ? { file, key: crypto.randomUUID() } : undefined,
                );
              }}
            />
          </Field>
          <Button
            type="submit"
            disabled={!selected || !online || save.isPending}
          >
            {t(save.isPending ? "outlineSaving" : "outlineUpload")}
          </Button>
          {save.isError && (
            <Notice kind="error">
              {t(stale ? "stale" : "outlineUploadError")}
            </Notice>
          )}
          {stale && (
            <Button
              type="button"
              variant="secondary"
              onClick={() => void refreshReadiness(client)}
            >
              {t("refresh")}
            </Button>
          )}
          {save.isSuccess && <Notice>{t("saved")}</Notice>}
        </form>
      )}
    </li>
  );
}

export function TeachingOutlinePreparation({
  course,
  actor,
}: {
  course: Pick<CourseReadiness, "id" | "can_manage" | "teaching_outlines">;
  actor: string;
}) {
  const { t } = useTranslation("readiness");
  if (!course.teaching_outlines?.length) return null;
  return (
    <div className="readiness-outline">
      {course.teaching_outlines.some((item) => item.can_upload) && (
        <p className="muted">{t("outlineHelp")}</p>
      )}
      <ul className="readiness-preparation">
        {course.teaching_outlines.map((outline) => (
          <OutlineRow
            key={outline.lecturer_id}
            outline={outline}
            run={course.id}
            actor={actor}
            showName={course.can_manage}
          />
        ))}
      </ul>
    </div>
  );
}
