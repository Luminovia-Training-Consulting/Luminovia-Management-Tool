/** Publish format-validated H5P packages and launch them on a separate cookie-free site. */
import "./h5p-playback-i18n";
import { useEffect, useId, useRef, useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { LessonViewer } from "./lesson-viewer";
import { useTranslation } from "react-i18next";
import type { Session } from "@supabase/supabase-js";
import { ErrorState, Field, Loading, Notice } from "../../components/common";
import { Button } from "../../components/ui/button";
import { Dialog } from "../../components/ui/dialog";
import { requireOnline, useOnline } from "../../lib/online";
import { db } from "../../lib/supabase";
import { withTransferDeadline } from "../../lib/transfer-timeout";
import { useAuth } from "../auth/auth-context";
import { checkedMutationSession } from "../auth/mutation-session";
import { downloadCourseArchive, uploadCourseArchive } from "../files/api";
import { saveCourseH5pProgress } from "./api";
import {
  h5pCatalogue,
  type CourseH5pPackage,
  type H5pProgress,
} from "./h5p-playback-schema";
import type { H5pPlayback } from "./h5p-runtime-package";
import "./i18n";

type Launch = {
  id: string;
  title: string;
  practice: boolean;
  session: string;
  authSession: Session;
  url: URL;
  assets: H5pPlayback["assets"];
};

function runtimeHost() {
  const host = String(
    import.meta.env.VITE_H5P_CONTENT_HOST ?? "",
  ).toLowerCase();
  if (!/^[a-z0-9][a-z0-9-]*(?:\.[a-z0-9-]+){2,}(?::[1-9]\d{0,4})?$/.test(host))
    return null;
  let origin: URL;
  try {
    origin = new URL("https://" + host);
  } catch {
    return null;
  }
  const site = location.hostname.toLowerCase();
  const siteSuffix = site.split(".").slice(-2).join(".");
  const contentSuffix = origin.hostname.split(".").slice(-2).join(".");
  if (siteSuffix === contentSuffix) return null;
  return origin.host;
}

async function courseH5pAction(
  course: string,
  version: string,
  action: "publish" | "withdraw",
  payload: Record<string, unknown>,
) {
  requireOnline();
  const { data, error } = await db().rpc("course_h5p_action", {
    p_run_id: course,
    p_version_id: version,
    p_action: action,
    p_payload: payload,
  });
  if (error || data !== true) throw error ?? new Error("h5p_action_failed");
}

function RuntimeFrame({
  launch,
  onProgress,
}: {
  launch: Launch;
  onProgress?: (result: H5pProgress) => void;
}) {
  const { t } = useTranslation("learning");
  const frame = useRef<HTMLIFrameElement>(null);
  const transferred = useRef(false);
  const [failed, setFailed] = useState(false);
  const [active, setActive] = useState(false);
  const progressHandler = useRef(onProgress);
  useEffect(() => {
    progressHandler.current = onProgress;
  }, [onProgress]);

  useEffect(() => {
    const error = window.setTimeout(() => setFailed(true), 30_000);
    const onMessage = (event: MessageEvent) => {
      const target = frame.current?.contentWindow;
      if (
        !target ||
        event.origin !== launch.url.origin ||
        event.source !== target ||
        event.data?.session !== launch.session
      )
        return;
      const data = event.data;
      if (data.type === "h5p-ready" && !transferred.current) {
        try {
          target.postMessage(
            { type: "h5p-open", session: launch.session, files: launch.assets },
            launch.url.origin,
            launch.assets.map(({ bytes }) => bytes),
          );
          transferred.current = true;
        } catch {
          clearTimeout(error);
          setFailed(true);
        }
      }
      if (data.type === "h5p-error" || data.type === "h5p-started") {
        clearTimeout(error);
        setFailed(data.type === "h5p-error");
        setActive(data.type === "h5p-started");
      }
      if (
        data.type === "h5p-progress" &&
        transferred.current &&
        typeof data.completed === "boolean" &&
        (data.score === null ||
          (typeof data.score === "number" &&
            Number.isFinite(data.score) &&
            data.score >= 0 &&
            data.score <= 1)) &&
        (data.completed || data.score !== null)
      )
        progressHandler.current?.({
          completed: data.completed,
          score: data.score,
        });
    };
    addEventListener("message", onMessage);
    return () => {
      clearTimeout(error);
      removeEventListener("message", onMessage);
    };
  }, [launch]);

  return failed ? (
    <Notice kind="error">{t("h5pRuntimeFailed")}</Notice>
  ) : (
    <>
      {!active && <Loading />}
      <LessonViewer>
        <iframe
          ref={frame}
          src={launch.url.href}
          title={launch.title}
          sandbox="allow-scripts allow-same-origin"
          referrerPolicy="no-referrer"
        />
      </LessonViewer>
    </>
  );
}

export function CourseH5pPlayback({
  actor,
  course,
  allowAssessment = true,
  existingOnly = false,
}: {
  actor: string;
  course: string;
  allowAssessment?: boolean;
  existingOnly?: boolean;
}) {
  const { t } = useTranslation("learning");
  const formId = useId();
  const { session: initiatingSession } = useAuth();
  const host = runtimeHost();
  const online = useOnline();
  const cache = useQueryClient();
  const key = ["course-h5p-packages", actor, course];
  const [reviewed, setReviewed] = useState<{
    file: File;
    metadata: Pick<H5pPlayback, "title" | "sha256">;
    clientId: string;
  } | null>(null);
  const [opened, setOpened] = useState<{
    id: string;
    session: string;
  } | null>(null);
  const [withdraw, setWithdraw] = useState<CourseH5pPackage | null>(null);
  const [fileKey, setFileKey] = useState(0);
  const [practice, setPractice] = useState(false);
  const packages = useQuery({
    queryKey: key,
    enabled: online,
    retry: false,
    gcTime: 0,
    queryFn: async ({ signal }) => {
      const { data, error } = await db()
        .rpc("course_h5p_packages", { p_run_id: course }, { get: true })
        .abortSignal(signal);
      if (error) throw error;
      return h5pCatalogue.parse(data);
    },
  });
  const review = useMutation({
    mutationFn: async (file: File) => ({
      file,
      metadata: await (
        await import("./h5p-runtime-package")
      ).reviewH5pPackage(file),
      clientId: crypto.randomUUID(),
    }),
    onSuccess: setReviewed,
  });
  const publish = useMutation({
    mutationFn: async (selection: NonNullable<typeof reviewed>) => {
      const version = await uploadCourseArchive(
        "h5p",
        selection.file,
        course,
        selection.clientId,
      );
      await courseH5pAction(course, version, "publish", {
        title: selection.metadata.title,
        sha256: selection.metadata.sha256,
        ...(practice || !allowAssessment ? { practice: true } : {}),
      });
    },
    onSuccess: async () => {
      setReviewed(null);
      setFileKey((value) => value + 1);
      await cache.invalidateQueries({ queryKey: key });
    },
  });
  const remove = useMutation({
    mutationFn: (item: CourseH5pPackage) =>
      courseH5pAction(course, item.id, "withdraw", {}),
    onSuccess: async () => {
      setWithdraw(null);
      setOpened(null);
      await cache.invalidateQueries({ queryKey: key });
    },
  });
  const item =
    online && packages.isSuccess
      ? packages.data.packages.find(({ id }) => id === opened?.id)
      : undefined;
  // A transferred buffer can only be used by its original frame.
  if (opened && !item) setOpened(null);
  const open = useQuery({
    queryKey: ["course-h5p-launch", actor, course, opened?.session],
    enabled: Boolean(host && item && opened),
    retry: false,
    gcTime: 0,
    staleTime: Infinity,
    queryFn: async ({ signal }): Promise<Launch> => {
      if (!host || !item || !opened) throw new Error("h5p_runtime_unavailable");
      const { session: expected } = await checkedMutationSession(
        actor,
        initiatingSession,
      );
      const [blob, parser] = await Promise.all([
        withTransferDeadline(signal, 30_000, (downloadSignal) =>
          downloadCourseArchive("h5p", course, item.id, downloadSignal),
        ),
        import("./h5p-runtime-package"),
      ]);
      const prepared = await parser.readH5pPlayback(blob, signal);
      if (item.sha256 !== prepared.sha256 || item.title !== prepared.title)
        throw new Error("h5p_version_changed");
      const { session: authSession } = await checkedMutationSession(
        actor,
        expected,
      );
      signal.throwIfAborted();
      const session = opened.session;
      const url = new URL(`https://${session}.${host}/h5p/`);
      url.searchParams.set("session", session);
      return {
        id: item.id,
        title: item.title,
        practice: item.practice === true,
        session,
        authSession,
        url,
        assets: prepared.assets,
      };
    },
  });
  const launch = item && open.data;
  const progress = useMutation({
    mutationFn: ({
      id,
      authSession,
      data,
    }: {
      id: string;
      authSession: Session;
      data: H5pProgress;
    }) => saveCourseH5pProgress(actor, authSession, course, id, data),
    onSuccess: () => cache.invalidateQueries({ queryKey: key }),
  });

  // Existing course publications remain usable and withdrawable under the
  // current role. Only Academy offers review and publication of new packages.
  if (existingOnly && (!online || !packages.data?.packages.length)) return null;
  return (
    <section className="panel learning-panel" aria-label={t("h5pRuntime")}>
      <h2>{t("h5pRuntime")}</h2>
      {!host && <p>{t("h5pRuntimeUnconfigured")}</p>}
      {!online ? (
        <p role="status">{t("workspaceOffline")}</p>
      ) : packages.isPending ? (
        <Loading />
      ) : packages.isError ? (
        <ErrorState retry={() => void packages.refetch()} />
      ) : (
        <>
          {!existingOnly && packages.data.can_publish && (
            <details>
              <summary>{t("h5pRuntimePublish")}</summary>
              <Field id={formId} label={t("h5pRuntimeFile")}>
                <input
                  key={fileKey}
                  id={formId}
                  type="file"
                  accept=".h5p"
                  disabled={review.isPending || publish.isPending}
                  onChange={(event) => {
                    const file = event.currentTarget.files?.[0];
                    setReviewed(null);
                    review.reset();
                    publish.reset();
                    if (file) review.mutate(file);
                  }}
                />
              </Field>
              {reviewed && (
                <>
                  <p className="preserve-text">{reviewed.metadata.title}</p>
                  {allowAssessment && (
                    <label className="checkbox-label">
                      <input
                        type="checkbox"
                        checked={practice}
                        disabled={publish.isPending}
                        onChange={(event) =>
                          setPractice(event.currentTarget.checked)
                        }
                      />
                      {t("h5pRuntimePractice")}
                    </label>
                  )}
                  <Button
                    type="button"
                    disabled={!host || publish.isPending}
                    onClick={() => publish.mutate(reviewed)}
                  >
                    {t("h5pRuntimePublish")}
                  </Button>
                </>
              )}
            </details>
          )}
          {!packages.data.packages.length && <p>{t("h5pRuntimeEmpty")}</p>}
          <ul className="learning-resources">
            {packages.data.packages.map((item) => (
              <li key={item.id}>
                <strong>{item.title}</strong>
                {item.progress?.completed && <p>{t("h5pRuntimeCompleted")}</p>}
                {item.progress?.score != null && (
                  <p>
                    {t("score", {
                      score: Math.round(item.progress.score * 100),
                    })}
                  </p>
                )}
                <div className="form-actions">
                  <Button
                    type="button"
                    variant="secondary"
                    disabled={!host || open.isLoading}
                    onClick={() =>
                      setOpened({ id: item.id, session: crypto.randomUUID() })
                    }
                  >
                    {t("h5pRuntimeOpen")}
                  </Button>
                  {packages.data.can_publish && (
                    <Button
                      type="button"
                      variant="ghost"
                      onClick={() => setWithdraw(item)}
                    >
                      {t("h5pRuntimeWithdraw")}
                    </Button>
                  )}
                </div>
              </li>
            ))}
          </ul>
          {open.isLoading && <Loading />}
          {launch && (
            <>
              <Button
                type="button"
                variant="secondary"
                onClick={() => setOpened(null)}
              >
                {t("h5pRuntimeClose")}
              </Button>
              <RuntimeFrame
                key={launch.session}
                launch={launch}
                onProgress={
                  packages.data.can_complete
                    ? (data) => {
                        if (!launch.practice || data.completed)
                          progress.mutate({
                            id: launch.id,
                            authSession: launch.authSession,
                            data: launch.practice
                              ? { completed: true, score: null }
                              : data,
                          });
                      }
                    : undefined
                }
              />
            </>
          )}
        </>
      )}
      {(review.isError ||
        publish.isError ||
        open.isError ||
        progress.isError) && (
        <Notice kind="error">{t("h5pRuntimeFailed")}</Notice>
      )}
      <Dialog
        open={withdraw !== null}
        onOpenChange={(visible) => {
          if (!visible) setWithdraw(null);
        }}
        title={t("h5pRuntimeWithdraw")}
        description={withdraw?.title ?? ""}
      >
        {remove.isError && (
          <Notice kind="error">{t("h5pRuntimeFailed")}</Notice>
        )}
        <div className="form-actions">
          <Button
            type="button"
            variant="danger"
            disabled={!withdraw || remove.isPending}
            onClick={() => {
              if (withdraw) remove.mutate(withdraw);
            }}
          >
            {t("h5pRuntimeWithdraw")}
          </Button>
        </div>
      </Dialog>
    </section>
  );
}
