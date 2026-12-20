/** Inspect a selected SCORM archive in memory without exposing its contents as HTML or URLs. */
import "./scorm-package-i18n";
import { useEffect, useId, useRef, useState, type FormEvent } from "react";
import { useTranslation } from "react-i18next";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { Field, Notice } from "../../components/common";
import { Button } from "../../components/ui/button";
import { uploadCourseScormPackage } from "../files/api";
import { db } from "../../lib/supabase";
import { useOnline } from "../../lib/online";
import { changeCourseScormPackage, courseScormKey } from "./scorm-course-api";
import { scormRuntimeAddress } from "./scorm-runtime-address";
import type { ScormPackageReview as Review } from "./scorm-package";
import { ImportJsonButton } from "./import-json-button";

export function ScormPackageReview({
  actor,
  course,
  allowRuntime = true,
}: {
  actor: string;
  course: string;
  allowRuntime?: boolean;
}) {
  const { t, i18n } = useTranslation("learning");
  const id = useId();
  const online = useOnline();
  const cache = useQueryClient();
  const [chosen, setChosen] = useState<{ file: File; clientId: string }>();
  const file = chosen?.file;
  const [busy, setBusy] = useState(false);
  const [useRuntime, setUseRuntime] = useState(false);
  const runtimeAvailable =
    allowRuntime && scormRuntimeAddress("", new URL(location.href)) !== null;
  const [report, setReport] = useState<Review>();
  const [error, setError] = useState<string>();
  const active = useRef<AbortController>(null);
  // Leaving the course section drops both the selected file and its review.
  useEffect(() => () => active.current?.abort(), []);
  const publish = useMutation({
    mutationFn: async ({
      file,
      clientId,
      reviewed,
    }: {
      file: File;
      clientId: string;
      reviewed: Review;
    }) => {
      const bytes = await file.arrayBuffer();
      const actual =
        useRuntime && runtimeAvailable
          ? await (await import("./scorm-package")).reviewScormPackage(bytes)
          : (
              await (
                await import("./scorm-static-package")
              ).loadScormStaticPackage(bytes)
            ).report;
      if (actual.sha256 !== reviewed.sha256)
        throw new Error("scorm_publication_changed");
      const version = await uploadCourseScormPackage(file, course, clientId);
      const { data, error } = await db().auth.getSession();
      if (error || data.session?.user.id !== actor)
        throw new Error("account_changed");
      await changeCourseScormPackage(course, version, "publish", {
        title: reviewed.organisation,
        sha256: reviewed.sha256,
        lessons: reviewed.launches.map(({ id, title }) => ({ id, title })),
        ...(useRuntime && runtimeAvailable ? { playback: "runtime" } : {}),
      });
    },
    onSuccess: () =>
      cache.invalidateQueries({ queryKey: courseScormKey(actor, course) }),
  });

  async function inspect(event: FormEvent) {
    event.preventDefault();
    if (!file || busy) return;
    const controller = new AbortController();
    active.current = controller;
    setBusy(true);
    setError(undefined);
    setReport(undefined);
    try {
      const validator = await import("./scorm-package");
      controller.signal.throwIfAborted();
      if (!/\.zip$/i.test(file.name))
        throw new validator.ScormReviewError("invalid_archive");
      if (file.size < 4 || file.size > validator.scormPackageMaxBytes)
        throw new validator.ScormReviewError("file_size");
      const review = await validator.reviewScormPackage(
        await file.arrayBuffer(),
        controller.signal,
      );
      if (!controller.signal.aborted) setReport(review);
    } catch (cause) {
      if (!controller.signal.aborted)
        setError(
          cause instanceof Error &&
            /^(file_size|archive_limits|unsafe_paths|invalid_manifest|unsupported_manifest|missing_resources|unsupported_playback)$/.test(
              cause.message,
            )
            ? cause.message
            : "invalid_archive",
        );
    } finally {
      if (!controller.signal.aborted) setBusy(false);
    }
  }

  function cancelReview() {
    active.current?.abort();
    setBusy(false);
  }

  const number = new Intl.NumberFormat(i18n.language);
  return (
    <section
      className="panel learning-panel min-w-0 space-y-3"
      aria-labelledby={id + "-heading"}
    >
      <h2 id={id + "-heading"}>{t("scormReviewTitle")}</h2>
      <p>{t("scormReviewHint")}</p>
      <form onSubmit={inspect} className="space-y-2">
        <Field
          id={id + "-package"}
          label={t("scormReviewFile")}
          hint={t("scormReviewLimit")}
        >
          <input
            type="file"
            accept=".zip,application/zip"
            disabled={busy || publish.isPending}
            onChange={(event) => {
              const next = event.currentTarget.files?.[0];
              setChosen(
                next
                  ? { file: next, clientId: crypto.randomUUID() }
                  : undefined,
              );
              publish.reset();
              setUseRuntime(false);
              setError(undefined);
              setReport(undefined);
            }}
          />
        </Field>
        <div className="flex flex-wrap gap-2">
          <Button type="submit" disabled={!file || busy || publish.isPending}>
            {t("scormReviewInspect")}
          </Button>
          {busy && (
            <Button type="button" variant="secondary" onClick={cancelReview}>
              {t("submissionCancel")}
            </Button>
          )}
        </div>
      </form>
      {busy && <p role="status">{t("scormReviewBusy")}</p>}
      {error && (
        <Notice kind="error">
          {t("scormError_" + error, {
            defaultValue: t("scormError_invalid_archive"),
          })}
          {" · "}
          <code>SCORM_{error.toUpperCase()}</code>
        </Notice>
      )}
      {report && (
        <div className="space-y-2">
          <p role="status">
            {t("scormReviewReady", {
              files: number.format(report.files),
              size: number.format(report.expandedBytes),
            })}
          </p>
          <p>
            {t("scormReviewDigest")}{" "}
            <code className="[overflow-wrap:anywhere]">{report.sha256}</code>
          </p>
          <h3 className="[overflow-wrap:anywhere]">{report.organisation}</h3>
          <ImportJsonButton
            filename="scorm-review"
            disabled={busy || !online}
            preview
            blob={() =>
              new Blob(
                [
                  JSON.stringify(
                    { format: "luminovia.scorm.review", version: 1, ...report },
                    null,
                    2,
                  ),
                ],
                { type: "application/json" },
              )
            }
          />
          <small>
            {i18n.language.startsWith("de")
              ? "Prüfbericht ohne Paketdateien. Zum Import wird die ZIP-Datei benötigt."
              : "Review only. Import requires the original ZIP file."}
          </small>
          <ol className="list-decimal pl-6">
            {report.launches.map(({ id, path, title }) => (
              <li key={id} className="[overflow-wrap:anywhere]">
                <strong>{title}</strong> · <code>{path}</code>
              </li>
            ))}
          </ol>
          {chosen && (
            <>
              {runtimeAvailable && (
                <label className="checkbox-label">
                  <input
                    type="checkbox"
                    checked={useRuntime}
                    disabled={publish.isPending || publish.isSuccess}
                    onChange={(event) =>
                      setUseRuntime(event.currentTarget.checked)
                    }
                  />
                  {t("scormUseRuntime")}
                </label>
              )}
              <p>
                {t(useRuntime ? "scormRuntimePublishHelp" : "scormPublishHelp")}
              </p>
              <Button
                type="button"
                disabled={!online || publish.isPending || publish.isSuccess}
                onClick={() => publish.mutate({ ...chosen, reviewed: report })}
              >
                {t("scormPublish")}
              </Button>
            </>
          )}
          {publish.isPending && <p role="status">{t("scormPublishing")}</p>}
          {publish.isSuccess && <p role="status">{t("scormPublished")}</p>}
          {publish.isError && (
            <Notice kind="error">
              {t(
                publish.error instanceof Error &&
                  publish.error.message === "unsupported_playback"
                  ? "scormError_unsupported_playback"
                  : "scormSaveError",
              )}
            </Notice>
          )}
        </div>
      )}
    </section>
  );
}
