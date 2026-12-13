/** Send an exact archived SCO to an isolated origin without transferring a portal credential. */
import "./scorm-package-i18n";
import { useCallback, useEffect, useId, useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { LessonViewer } from "./lesson-viewer";
import { useTranslation } from "react-i18next";
import type { z } from "zod";
import { Field, Loading, Notice } from "../../components/common";
import { db } from "../../lib/supabase";
import { useAuth } from "../auth/auth-context";
import { downloadCourseScormPackage } from "../files/api";
import { saveCourseScormRuntime } from "./api";
import type { CourseScormPackage } from "./scorm-course-schema";
import { scormRuntimeAddress } from "./scorm-runtime-address";
import { lessonRuntimeState, scormCommitPayload } from "./scorm-runtime-schema";

type Payload = z.infer<typeof scormCommitPayload>;

function scormTotalTime(centiseconds: number) {
  const hours = String(Math.floor(centiseconds / 360000)).padStart(4, "0");
  const minutes = String(Math.floor((centiseconds % 360000) / 6000)).padStart(
    2,
    "0",
  );
  const seconds = String(Math.floor((centiseconds % 6000) / 100)).padStart(
    2,
    "0",
  );
  return (
    hours +
    ":" +
    minutes +
    ":" +
    seconds +
    "." +
    String(centiseconds % 100).padStart(2, "0")
  );
}

type Props = {
  actor: string;
  course: string;
  summary: CourseScormPackage;
  onSavingChange?: (saving: boolean) => void;
};

type ReviewedPackage = {
  files: Map<string, Blob>;
  launches: { id: string; path: string }[];
};

function selectLaunch(lesson: CourseScormPackage["lessons"][number]) {
  const launchId = crypto.randomUUID();
  return {
    lesson,
    launchId,
    runtime: scormRuntimeAddress(launchId, new URL(location.href)),
  };
}

export function ActiveScormPlayer({
  actor,
  course,
  summary,
  onSavingChange,
}: Props) {
  const { t } = useTranslation("learning");
  const activeActor = useAuth().session?.user.id;
  const id = useId();
  const [saving, setSaving] = useState(false);
  const reportSaving = useCallback(
    (pending: boolean) => {
      setSaving(pending);
      onSavingChange?.(pending);
    },
    [onSavingChange],
  );
  const [selection, setSelection] = useState(() =>
    selectLaunch(
      summary.lessons.find((item) => !summary.completed.includes(item.id)) ??
        summary.lessons[0],
    ),
  );
  const { lesson, launchId, runtime } = selection;
  // Only this open player retains the reviewed immutable bytes. Each lesson still
  // performs a fresh server authorization before exposing any content to its frame.
  const archive = useQuery({
    queryKey: [
      "active-scorm-package",
      id,
      activeActor,
      course,
      summary.id,
      summary.sha256,
    ],
    gcTime: 0,
    retry: false,
    staleTime: Infinity,
    enabled: Boolean(runtime && activeActor === actor),
    queryFn: async ({ signal }): Promise<ReviewedPackage> => {
      const [file, parser] = await Promise.all([
        downloadCourseScormPackage(course, summary.id, signal),
        import("./scorm-package"),
      ]);
      const files = new Map<string, Blob>();
      const report = await parser.reviewScormPackage(
        await file.arrayBuffer(),
        signal,
        undefined,
        (path, bytes) => files.set(path, new Blob([bytes])),
      );
      if (
        report.sha256 !== summary.sha256 ||
        report.organisation !== summary.title ||
        report.launches.length !== summary.lessons.length ||
        report.launches.some(
          (page, index) =>
            page.id !== summary.lessons[index].id ||
            page.title !== summary.lessons[index].title,
        )
      )
        throw new Error("SCORM publication changed");
      return { files, launches: report.launches };
    },
  });
  if (activeActor !== actor) return null;

  return (
    <div className="space-y-3">
      <Field id={id} label={t("scormChooseLesson")}>
        <select
          value={lesson.id}
          disabled={saving}
          onChange={(event) => {
            if (saving) return;
            const next = summary.lessons.find(
              ({ id }) => id === event.currentTarget.value,
            );
            if (!next || next.id === lesson.id) return;
            if (archive.isError) void archive.refetch();
            setSelection(selectLaunch(next));
          }}
        >
          {summary.lessons.map(({ id, title }) => (
            <option key={id} value={id}>
              {title}
            </option>
          ))}
        </select>
      </Field>
      <ScormLaunch
        key={launchId}
        actor={actor}
        course={course}
        version={summary.id}
        selection={selection}
        archive={archive.data}
        archiveError={archive.isError}
        onSavingChange={reportSaving}
      />
    </div>
  );
}

function ScormLaunch({
  actor,
  course,
  version,
  selection: { lesson, launchId, runtime },
  archive,
  archiveError,
  onSavingChange,
}: Omit<Props, "summary" | "onSavingChange"> & {
  version: string;
  selection: ReturnType<typeof selectLaunch>;
  archive: ReviewedPackage | undefined;
  archiveError: boolean;
  onSavingChange: (saving: boolean) => void;
}) {
  const { t } = useTranslation("learning");
  const { session } = useAuth();
  const [launchSession] = useState(() => session);
  const [status, setStatus] = useState<
    "loading" | "playing" | "saving" | "saved" | "error"
  >("loading");
  const frame = useRef<HTMLIFrameElement>(null);
  const [assetFormat, setAssetFormat] = useState<"blob" | "bytes">();
  const item = lesson.id;
  const context = { p_run_id: course, p_version_id: version, p_item_id: item };
  const launch = useQuery({
    queryKey: ["active-scorm-lesson", actor, course, version, item, launchId],
    gcTime: 0,
    retry: false,
    staleTime: Infinity,
    enabled: Boolean(runtime),
    queryFn: async ({ signal }) => {
      const state = await db()
        .rpc("read_course_scorm_runtime", context, { get: true })
        .abortSignal(signal);
      if (state.error) throw state.error;
      return lessonRuntimeState.parse(state.data);
    },
  });
  const path = archive?.launches.find(({ id }) => id === item)?.path;

  useEffect(() => {
    if (!runtime) return;
    const address = runtime.origin;
    const detect = (event: MessageEvent) => {
      if (
        event.origin === address &&
        event.source === frame.current?.contentWindow &&
        event.data?.launch === launchId &&
        event.data.type === "scorm:ready"
      ) {
        window.clearTimeout(timeout);
        setAssetFormat(
          (current) =>
            current ?? (event.data.assetFormat === "blob" ? "blob" : "bytes"),
        );
      }
    };
    window.addEventListener("message", detect);
    const timeout = window.setTimeout(() => setStatus("error"), 12000);
    return () => {
      window.removeEventListener("message", detect);
      window.clearTimeout(timeout);
    };
  }, [launchId, runtime]);

  useEffect(() => {
    if (!runtime || !launch.data || !assetFormat || !archive || !path) return;
    const receiver = frame.current?.contentWindow;
    if (!receiver) return;
    const state = launch.data;
    const { files } = archive;
    const origin = runtime.origin;
    const abort = new AbortController();
    let revision = state.revision;
    let pending: Payload | null = null;
    let saving = false;
    async function save() {
      if (saving || !state.can_write) return;
      saving = true;
      onSavingChange(true);
      setStatus("saving");
      try {
        while (pending && !abort.signal.aborted) {
          const cmi = pending;
          pending = null;
          if (launchSession?.user.id !== actor)
            throw new Error("SCORM learner changed");
          revision = await saveCourseScormRuntime(
            launchSession,
            {
              p_run_id: course,
              p_version_id: version,
              p_item_id: item,
              p_session_id: launchId,
              p_expected_revision: revision,
              p_cmi: cmi,
            },
            abort.signal,
          );
        }
        if (!abort.signal.aborted) setStatus("saved");
      } catch {
        if (!abort.signal.aborted) setStatus("error");
      } finally {
        saving = false;
        if (!abort.signal.aborted) onSavingChange(false);
      }
    }
    const receive = (event: MessageEvent) => {
      if (
        event.origin !== origin ||
        event.source !== receiver ||
        event.data?.launch !== launchId
      )
        return;
      if (event.data.type === "scorm:error") setStatus("error");
      if (event.data.type === "scorm:commit" && state.can_write) {
        const parsed = scormCommitPayload.safeParse(event.data.cmi);
        if (parsed.success) {
          pending = parsed.data;
          void save();
        }
      }
    };
    const sendAssets = async () => {
      const transferable: ArrayBuffer[] = [];
      const assets =
        assetFormat === "blob"
          ? [...files]
          : await Promise.all(
              [...files].map(async ([name, blob]) => {
                const buffer = await blob.arrayBuffer();
                transferable.push(buffer);
                return [name, new Uint8Array(buffer)] as const;
              }),
            );
      if (abort.signal.aborted) return;
      window.addEventListener("message", receive);
      receiver.postMessage(
        {
          type: "scorm:launch",
          launch: launchId,
          files: assets,
          path,
          cmi: state.cmi,
          title: lesson.title,
          adapter: {
            studentId: state.student_id,
            studentName: "Learner",
            preview: !state.can_write,
            totalTime: scormTotalTime(state.total_elapsed_cs),
            hasPreviousState: state.revision > 0,
            launchData: "",
            masteryScore: null,
          },
        },
        origin,
        transferable,
      );
      setStatus("playing");
    };
    void sendAssets().catch(() => {
      if (!abort.signal.aborted) setStatus("error");
    });
    return () => {
      window.removeEventListener("message", receive);
      abort.abort();
      if (saving) onSavingChange(false);
    };
  }, [
    actor,
    archive,
    assetFormat,
    course,
    item,
    launch.data,
    launchId,
    launchSession,
    lesson.title,
    onSavingChange,
    path,
    runtime,
    version,
  ]);

  if (!runtime)
    return <Notice kind="error">{t("scormRuntimeUnavailable")}</Notice>;
  const hasError =
    archiveError || launch.isError || (archive && !path) || status === "error";
  return (
    <>
      {hasError ? <Notice kind="error">{t("scormRuntimeError")}</Notice> : null}
      {!hasError && status === "loading" && <Loading />}
      {status === "saving" && <p role="status">{t("scormRuntimeSaving")}</p>}
      {status === "saved" && <p role="status">{t("scormRuntimeSaved")}</p>}
      <LessonViewer>
        <iframe
          title={lesson.title}
          ref={frame}
          src={runtime.href}
          sandbox="allow-scripts allow-same-origin"
          referrerPolicy="no-referrer"
          onLoad={() =>
            frame.current?.contentWindow?.postMessage(
              {
                type: "scorm:hello",
                launch: launchId,
              },
              runtime.origin,
            )
          }
        />
      </LessonViewer>
    </>
  );
}
