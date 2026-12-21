/** View and change a versioned record from its owning portal screen. */
import { useTransferDownload } from "../../components/use-transfer-download";
import { TransferDiagnostic } from "../../components/transfer-diagnostic";
import type { Session } from "@supabase/supabase-js";
import { useId, useRef, useState } from "react";
import {
  type QueryKey,
  useMutation,
  useQuery,
  useQueryClient,
} from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Link } from "react-router-dom";
import { Braces, PencilLine } from "lucide-react";
import { z, ZodError } from "zod";
import { Field, Notice } from "../../components/common";
import { Button } from "../../components/ui/button";
import { Dialog } from "../../components/ui/dialog";
import { useOnline } from "../../lib/online";
import { AssignmentAmendments } from "../changes/changes";
import { refreshJobState } from "../jobs/lifecycle-api";
import {
  applyPlanningRecord,
  readPlanningRecord,
  type PlanningRecord,
} from "./api";
import {
  editableJobValues,
  readRecordPackage,
  type JsonRecordKind,
  type JsonRecordPackage,
} from "./contracts";
import {
  downloadPlanningGuide,
  downloadPlanningJson,
  downloadPlanningSchema,
  planningExample,
  printPlanningJson,
  readPlanningFile,
} from "./files";
import { AssignmentEditFields } from "./assignment-fields";
import "./i18n";
import "./planning.css";

type RecordToolProps = {
  session: Session;
  kind: JsonRecordKind;
  id?: string;
  showForm?: boolean;
  showNewAssignmentLink?: boolean;
  canManagePlatform?: boolean;
  label?: string;
};

/** Construct an edit file from the exact revision and only current permitted fields. */
function recordPackage(record: PlanningRecord): JsonRecordPackage {
  return record.kind === "job"
    ? {
        format: "luminovia.record.change",
        version: 1,
        kind: "job",
        target: { id: record.data.job_id, revision: record.data.version },
        changes: editableJobValues(record.data),
      }
    : {
        format: "luminovia.record.change",
        version: 1,
        kind: record.kind,
        target: { id: record.data.id, revision: record.data.revision },
        changes: z
          .record(z.string(), z.json())
          .parse(
            Object.fromEntries(
              Object.entries(record.data.values).filter(([name]) =>
                record.data.editable.includes(name),
              ),
            ),
          ),
      };
}

/** Preserve a request UUID after a response loss, while changed input is a new intent. */
function retryKey(
  memo: { current?: { payload: string; id: string } },
  payload: unknown,
) {
  const serialized = JSON.stringify(payload);
  if (memo.current?.payload !== serialized)
    memo.current = { payload: serialized, id: crypto.randomUUID() };
  return memo.current.id;
}

/** Present specific native authorization or stale-version failures without echoing private data. */
function planningError(error: unknown) {
  if (error instanceof ZodError) return "invalid";
  if (error instanceof SyntaxError) return "invalid";
  if (error instanceof Error && error.message === "record_identity")
    return "invalidIdentity";
  if (error instanceof Error && error.message === "record_size")
    return "fileSize";
  if (error instanceof Error && error.message === "calendar_range_invalid")
    return "rangeInvalid";
  if (error instanceof Error && error.message === "calendar_no_commands")
    return "noCalendarCommands";
  if (error instanceof Error && error.message === "calendar_too_many_commands")
    return "tooManyCalendarCommands";
  if (typeof error === "object" && error && "code" in error) {
    if (error.code === "22023") return "invalid";
    if (error.code === "42501" || error.code === "PGRST116")
      return "unavailable";
    if (error.code === "40001" || error.code === "PT409") return "stale";
  }
  return "failed";
}

/** Parse small, human-editable control files without loading settings from another target. */
/** Show field paths in validation errors without copying the input values. */
export function PlanningError({
  error,
  stage,
}: {
  error: unknown;
  stage: "read" | "preview" | "apply" | "export";
}) {
  const { t } = useTranslation("jsonPlanning");
  if (!error) return null;
  const code = planningError(error);
  return (
    <Notice kind="error">
      {t(code)}
      <TransferDiagnostic error={error} stage={stage} />
    </Notice>
  );
}

export function RecordPlanningTool(props: RecordToolProps) {
  return (
    <RecordDialog
      key={`${props.session.user.id}/${props.kind}/${props.id}`}
      {...props}
    />
  );
}

function RecordDialog({
  session,
  kind,
  id,
  showForm,
  showNewAssignmentLink,
  canManagePlatform,
  label,
}: RecordToolProps) {
  const { t, i18n } = useTranslation("jsonPlanning");
  const prefix = useId();
  const client = useQueryClient();
  const online = useOnline();
  const [open, setOpen] = useState(false);
  const [lookup, setLookup] = useState("");
  const [text, setText] = useState("");
  // Only the latest editor action may replace a draft after an async read.
  const draftVersion = useRef(0);
  const delivery = useTransferDownload();
  const [localError, setLocalError] = useState<unknown>();
  const [historyOpen, setHistoryOpen] = useState(false);
  const request = useRef<{ payload: string; id: string } | undefined>(
    undefined,
  );
  const [trigger, setTrigger] = useState<HTMLButtonElement | null>(null);
  const actor = session.user.id;
  const target = id ?? z.uuid().safeParse(lookup.trim()).data;
  const key = ["json-planning", actor, kind, target] as const;
  const snapshot = useQuery({
    queryKey: key,
    queryFn: () => readPlanningRecord(session, kind, target!),
    enabled: open && online && Boolean(target),
    gcTime: 0,
    retry: false,
  });
  const current = snapshot.isSuccess ? recordPackage(snapshot.data) : null;
  const mutation = useMutation({
    mutationFn: (envelope: JsonRecordPackage) =>
      applyPlanningRecord(session, envelope, retryKey(request, envelope)),
    retry: false,
    gcTime: 0,
    onSuccess: async () => {
      setText("");
      const affectedActorQuery = (queryKey: QueryKey) =>
        queryKey.includes(actor) &&
        (queryKey.length !== key.length ||
          key.some((part, index) => part !== queryKey[index]));
      // Only the exact version needs to finish loading before another edit.
      // Refresh connected lists once in the background.
      if (kind === "job") void refreshJobState(client, affectedActorQuery);
      else
        void client.invalidateQueries({
          predicate: ({ queryKey }) => affectedActorQuery(queryKey),
        });
      await client.invalidateQueries({ queryKey: key, exact: true });
    },
  });
  const pending = mutation.isPending;
  function changeOpen(next: boolean) {
    if (pending) return;
    draftVersion.current++;
    if (next) {
      setLookup("");
      setText("");
      setLocalError(undefined);
      setHistoryOpen(false);
      mutation.reset();
    }
    setOpen(next);
  }
  function apply(input: unknown) {
    draftVersion.current++;
    setLocalError(undefined);
    try {
      const parsed = readRecordPackage(input);
      if (!id && lookup.trim() && !target) throw new Error("record_identity");
      if (parsed.kind !== kind || (target && parsed.target.id !== target))
        throw new Error("record_identity");
      mutation.mutate(parsed as JsonRecordPackage);
    } catch (error) {
      setLocalError(error);
    }
  }

  return (
    <>
      <Button
        ref={setTrigger}
        aria-haspopup="dialog"
        type="button"
        variant={showForm ? "default" : "secondary"}
        onClick={() => changeOpen(true)}
      >
        {showForm ? (
          <PencilLine size={16} aria-hidden="true" />
        ) : (
          <Braces size={16} aria-hidden="true" />
        )}
        {label ??
          t(showForm ? "editJob" : kind === "company_lms" ? "lmsJson" : "json")}
      </Button>
      <Dialog
        open={open}
        onOpenChange={changeOpen}
        returnFocusTo={trigger}
        closeDisabled={pending}
        title={showForm ? (label ?? t("editJob")) : t("recordTitle")}
        description={t(showForm ? "jobHelp" : "recordHelp")}
        wide
      >
        <div className="json-planning">
          {snapshot.isLoading && <p role="status">{t("loading")}</p>}
          {delivery.notice}
          <PlanningError
            stage={localError ? "preview" : mutation.error ? "apply" : "read"}
            error={localError ?? mutation.error ?? snapshot.error}
          />
          {showForm &&
            (snapshot.isError || planningError(mutation.error) === "stale") && (
              <Button
                type="button"
                variant="secondary"
                disabled={!online || pending || snapshot.isFetching}
                onClick={() => {
                  setLocalError(undefined);
                  mutation.reset();
                  void snapshot.refetch();
                }}
              >
                {t("reload")}
              </Button>
            )}
          {mutation.isSuccess && (
            <Notice>
              {t("saved")}
              {!id && "job_id" in mutation.data && (
                <>
                  {" "}
                  <Link to={`/jobs/${mutation.data.job_id}`}>
                    {t("openJob")}
                  </Link>
                </>
              )}
            </Notice>
          )}
          {showForm &&
            snapshot.data?.kind === "job" &&
            current &&
            (Object.keys(current.changes).length ? (
              <AssignmentEditFields
                key={snapshot.data.data.version}
                snapshot={snapshot.data.data}
                disabled={pending || !online}
                onApply={(changes, reason) =>
                  apply({ ...current, changes, reason })
                }
              />
            ) : (
              <Notice>{t("noFields")}</Notice>
            ))}
          {snapshot.data?.kind === "job" &&
            snapshot.data.data.assignment_id && (
              <details
                onToggle={(event) => setHistoryOpen(event.currentTarget.open)}
              >
                <summary>{t("history")}</summary>
                {historyOpen && (
                  <AssignmentAmendments
                    actor={actor}
                    claimId={snapshot.data.data.assignment_id}
                    hideCreate
                  />
                )}
              </details>
            )}
          {!showForm && (
            <>
              {!id && (
                <Field
                  id={`${prefix}-lookup`}
                  label={t("target")}
                  hint={t("lookupHint")}
                >
                  <input
                    value={lookup}
                    onChange={(event) => {
                      draftVersion.current++;
                      setLookup(event.target.value);
                    }}
                    disabled={pending}
                  />
                </Field>
              )}
              {current && (
                <dl className="json-planning-target">
                  <div>
                    <dt>{t("target")}</dt>
                    <dd>
                      <code>{current.target.id}</code>
                    </dd>
                  </div>
                  <div>
                    <dt>{t("revision")}</dt>
                    <dd>
                      <code>{current.target.revision}</code>
                    </dd>
                  </div>
                </dl>
              )}
              <div className="json-planning-actions">
                <Button
                  type="button"
                  variant="secondary"
                  disabled={!current || pending}
                  onClick={() =>
                    current &&
                    delivery.run(() =>
                      downloadPlanningJson(
                        current,
                        `luminovia-${kind}-${current.target.id}.json`,
                      ),
                    )
                  }
                >
                  {t("download")}
                </Button>
                <Button
                  type="button"
                  variant="secondary"
                  onClick={() =>
                    delivery.run(() =>
                      downloadPlanningJson(
                        planningExample(kind),
                        `luminovia-${kind}-beispiel.json`,
                      ),
                    )
                  }
                >
                  {t("example")}
                </Button>
                <Button
                  type="button"
                  variant="secondary"
                  onClick={() =>
                    delivery.run(() => downloadPlanningSchema(kind))
                  }
                >
                  {t("schema")}
                </Button>
                <Button
                  type="button"
                  variant="ghost"
                  onClick={() =>
                    delivery.run(() =>
                      downloadPlanningGuide(kind, i18n.language),
                    )
                  }
                >
                  {t("guide")}
                </Button>
              </div>
              <Field id={`${prefix}-file`} label={t("choose")}>
                <input
                  type="file"
                  accept=".json,application/json"
                  disabled={pending}
                  onChange={async (event) => {
                    const file = event.target.files?.[0];
                    event.target.value = "";
                    if (!file) return;
                    const version = ++draftVersion.current;
                    try {
                      const value = await readPlanningFile(file);
                      if (version !== draftVersion.current) return;
                      setText(value);
                      setLocalError(undefined);
                    } catch (error) {
                      if (version === draftVersion.current)
                        setLocalError(error);
                    }
                  }}
                />
              </Field>
              <Field id={`${prefix}-json`} label={t("editor")}>
                <textarea
                  rows={9}
                  spellCheck={false}
                  value={text}
                  onChange={(event) => {
                    draftVersion.current++;
                    setText(event.target.value);
                  }}
                  disabled={pending}
                />
              </Field>
              <div className="json-planning-actions">
                <Button
                  type="button"
                  disabled={!text.trim() || !online || pending}
                  onClick={() => {
                    try {
                      apply(JSON.parse(text));
                    } catch (error) {
                      setLocalError(error);
                    }
                  }}
                >
                  {t("apply")}
                </Button>
                <Button
                  type="button"
                  variant="secondary"
                  disabled={
                    !target || !online || pending || snapshot.isFetching
                  }
                  onClick={async () => {
                    const version = ++draftVersion.current;
                    setLocalError(undefined);
                    mutation.reset();
                    const refreshed = await snapshot.refetch();
                    if (version === draftVersion.current && refreshed.isSuccess)
                      setText(printPlanningJson(recordPackage(refreshed.data)));
                  }}
                >
                  {t("reload")}
                </Button>
                {showNewAssignmentLink && (
                  <Button asChild variant="ghost">
                    <Link to="/courses?courseJson=import">
                      {t("newAssignment")}
                    </Link>
                  </Button>
                )}
                {canManagePlatform && (
                  <Button asChild variant="ghost">
                    <Link
                      to={`/admin/platform/json?${new URLSearchParams({ kind, ...(id ? { id } : {}) })}`}
                    >
                      {i18n.t("adminPlatformJson")}
                    </Link>
                  </Button>
                )}
              </div>
            </>
          )}
        </div>
      </Dialog>
    </>
  );
}
