/** Manage versioned cross-feature plans with a database rehearsal and explicit apply. */
import { useTransferDownload } from "../../components/use-transfer-download";
import { TransferDiagnostic } from "../../components/transfer-diagnostic";
import { useId, useRef, useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Link, useSearchParams } from "react-router-dom";
import { Download, Play } from "lucide-react";
import { z, ZodError } from "zod";
import {
  ErrorState,
  Field,
  Loading,
  Notice,
  PageHeading,
} from "../../components/common";
import { Button } from "../../components/ui/button";
import { saveBlob, saveJson } from "../../lib/blob-download";
import { useOnline } from "../../lib/online";
import { permissionsQuery, userRolesQuery } from "../../lib/queries";
import { financeWorkspaceAccess } from "../../app/finance-access";
import { useAuth } from "../auth/auth-context";
import { hasCourseJsonTransferRole } from "../auth/internal-capabilities";
import { checkedMutationSession } from "../auth/mutation-session";
import { refreshAfterDeletion, resumeDeletion } from "../deletions/api";
import { useInternalLmsAvailability } from "../learning/platform-lms-access";
import { executePlatformPlan } from "./api";
import {
  platformDocumentSchema,
  platformPlanSchema,
  type PlatformAction,
  type PlatformPlan,
  type PlatformPlanResult,
} from "./contracts";
import {
  editableResultPlan,
  linkedPlanExample,
  platformResources,
  publishAssignmentExample,
  resourcePlan,
} from "./resources";
import { PlatformTargetPicker } from "./target-picker";
import "./i18n";
import "./platform-json.css";

const maximumPlanBytes = 512 * 1024;
const formatJson = (value: unknown) => JSON.stringify(value, null, 2) + "\n";
const deletionOperation = z.object({
  operation_id: z.uuid(),
  status: z.enum(["pending", "failed", "completed"]),
  kind: z.string(),
  id: z.uuid(),
});

function operationLabel(kind: string, language: string) {
  return (
    platformResources.find((resource) => resource.kind === kind)?.label[
      language.startsWith("de") ? 0 : 1
    ] ?? kind
  );
}

/** These resource types need current LMS access in the native plan dispatcher. */
function isLmsResource(kind: string) {
  return [
    "company_lms",
    "company_class",
    "learning_program",
    "course_exam_configuration",
    "course_quiz_draft",
    "course_curriculum_draft",
  ].includes(kind);
}

/** Do not echo native exception messages or authored/private input in the editor. */
function PlanError({
  error,
  stage,
}: {
  error: unknown;
  stage: "read" | "preview" | "apply" | "export";
}) {
  const { t } = useTranslation("platformJson");
  if (!error) return null;
  let label = "failed";
  let detail: string | undefined;
  if (error instanceof SyntaxError || error instanceof ZodError)
    label = "invalid";
  else if (error instanceof Error && error.message === "size")
    label = "fileSize";
  else if (typeof error === "object" && "code" in error) {
    if (error.code === "42501")
      label =
        "message" in error && error.message === "platform_lms_off"
          ? "lmsDisabled"
          : "denial";
    if (error.code === "40001" || error.code === "PT409") label = "conflict";
    if (error.code === "22023") label = "invalid";
    if ("details" in error && typeof error.details === "string")
      detail = /^platform-operation:([A-Za-z][A-Za-z0-9_-]{0,63})$/.exec(
        error.details,
      )?.[1];
  }
  return (
    <Notice kind="error">
      {t(label)} {detail && <code>{detail}</code>}
      <TransferDiagnostic error={error} stage={stage} />
    </Notice>
  );
}

function ResultList({
  result,
  isDeletion,
  onLoad,
  busy,
}: {
  result: PlatformPlanResult;
  isDeletion: boolean;
  onLoad: (plan: PlatformPlan) => void;
  busy: boolean;
}) {
  const { t, i18n } = useTranslation("platformJson");
  const delivery = useTransferDownload();
  const download = (value: unknown, name: string) =>
    delivery.run(() => saveJson(value, name));
  const editable = editableResultPlan(result);
  return (
    <section
      className="panel platform-json-results"
      aria-labelledby="platform-json-result"
    >
      {delivery.notice}
      <h2 id="platform-json-result">{t("outputs")}</h2>
      <div className="page-actions">
        <Button
          type="button"
          variant="secondary"
          onClick={() => download(result, "luminovia-plattform-ergebnis.json")}
        >
          <Download size={16} aria-hidden="true" />
          {t("export")}
        </Button>
        {editable && (
          <>
            <Button
              type="button"
              variant="secondary"
              disabled={busy}
              onClick={() => onLoad(editable)}
            >
              {t("loadEdit")}
            </Button>
            <Button
              type="button"
              variant="ghost"
              onClick={() =>
                download(editable, "luminovia-bearbeitungsplan.json")
              }
            >
              {t("editPlan")}
            </Button>
          </>
        )}
      </div>
      <ul className="platform-json-output">
        {result.results.map((entry) => (
          <li key={entry.key}>
            <div>
              <strong>{operationLabel(entry.kind, i18n.language)}</strong> ·{" "}
              {t(entry.action)} · <code>{entry.key}</code>
            </div>
            {(entry.id || entry.revision) && (
              <dl>
                {entry.id && (
                  <div>
                    <dt>{t("recordId")}</dt>
                    <dd>
                      <code>{entry.id}</code>
                    </dd>
                  </div>
                )}
                {entry.revision && (
                  <div>
                    <dt>{t("version")}</dt>
                    <dd>
                      <code>{entry.revision}</code>
                    </dd>
                  </div>
                )}
              </dl>
            )}
            {isDeletion &&
              !result.applied &&
              (entry.values?.counts || entry.values?.blockers) && (
                <details open>
                  <summary>{t("deleteLabel")}</summary>
                  <pre>
                    {formatJson({
                      counts: entry.values?.counts,
                      blockers: entry.values?.blockers,
                    })}
                  </pre>
                </details>
              )}
            {entry.values && (
              <details>
                <summary>{t("values")}</summary>
                <pre>{formatJson(entry.values)}</pre>
              </details>
            )}
          </li>
        ))}
      </ul>
    </section>
  );
}

/** Mount the workspace for the Internal management roles; each operation has its own server ACL. */
export function PlatformJsonPage() {
  const { t } = useTranslation("platformJson");
  const { session } = useAuth();
  const roles = useQuery({
    ...userRolesQuery(session?.user.id ?? ""),
    enabled: Boolean(session),
  });
  const allowed = Boolean(session && hasCourseJsonTransferRole(roles.data));
  const permissions = useQuery({
    ...permissionsQuery(session?.user.id ?? ""),
    enabled: allowed,
  });
  if (roles.isPending) return <Loading />;
  if (roles.isError) return <ErrorState retry={() => void roles.refetch()} />;
  if (!session || !allowed)
    return (
      <>
        <PageHeading title={t("title")} />
        <Notice kind="error">{t("noAccess")}</Notice>
      </>
    );
  const finance = financeWorkspaceAccess(roles.data, permissions.data).staff;
  return (
    <PlanWorkspace
      key={session.user.id}
      session={session}
      courseAccess={permissions.data?.includes("courses.manage") === true}
      financeAccess={finance.exports}
      logAccess={Boolean(
        permissions.data?.some(
          (permission) =>
            permission === "audit.read" || permission === "audit.activity.read",
        ),
      )}
    />
  );
}

function PlanWorkspace({
  session,
  courseAccess,
  financeAccess,
  logAccess,
}: {
  session: NonNullable<ReturnType<typeof useAuth>["session"]>;
  courseAccess: boolean;
  financeAccess: boolean;
  logAccess: boolean;
}) {
  const { t, i18n } = useTranslation("platformJson");
  const prefix = useId();
  const online = useOnline();
  const lmsAvailable = useInternalLmsAvailability() !== false;
  const resources = lmsAvailable
    ? platformResources
    : platformResources.filter(({ kind }) => !isLmsResource(kind));
  const client = useQueryClient();
  const [params] = useSearchParams();
  const initialResource = resources.find(
    (resource) => resource.kind === params.get("kind"),
  );
  const [kind, setKind] = useState(initialResource?.kind ?? "company");
  const [chosenAction, setAction] = useState<PlatformAction>("read");
  const [chosenTarget, setTarget] = useState(
    () => z.uuid().safeParse(params.get("id")).data ?? "",
  );
  const [source, setSource] = useState(() =>
    formatJson(
      initialResource
        ? resourcePlan(initialResource, "read", chosenTarget || undefined)
        : linkedPlanExample,
    ),
  );
  const delivery = useTransferDownload();
  const download = (value: unknown, name: string) =>
    delivery.run(() => saveJson(value, name));
  const [error, setError] = useState<unknown>();
  const [confirmation, setConfirmation] = useState("");
  const [reviewedPlan, setPreview] = useState<{
    document: PlatformPlan;
    result: PlatformPlanResult;
    requestId: string;
  }>();
  const [planReceipt, setReceipt] = useState<PlatformPlanResult>();
  const [operation, setOperation] =
    useState<z.infer<typeof deletionOperation>>();
  const request = useRef<{ document: string; id: string } | undefined>(
    undefined,
  );
  const selected =
    resources.find((resource) => resource.kind === kind) ?? resources[0];
  const action = selected.actions.includes(chosenAction)
    ? chosenAction
    : selected.actions[0];
  const target = kind === selected.kind ? chosenTarget : "";
  const selectedId = target.trim() || undefined;
  const planAvailable = (operations: readonly { kind: string }[]) =>
    lmsAvailable || operations.every(({ kind }) => !isLmsResource(kind));
  const preview =
    reviewedPlan && planAvailable(reviewedPlan.document.operations)
      ? reviewedPlan
      : undefined;
  const receipt =
    planReceipt && planAvailable(planReceipt.results) ? planReceipt : undefined;
  const selectedRevision = preview?.result.results.find(
    (entry) =>
      entry.action === "read" &&
      entry.kind === selected.kind &&
      (selectedId ? entry.id === selectedId : Boolean(selected.singleton)),
  )?.revision;
  const deleteCommand = preview?.document.operations[0]?.action === "delete";
  const deleteResult = deleteCommand ? preview?.result.results[0] : undefined;
  const canDelete = Boolean(
    deleteResult?.revision &&
    deleteResult.values?.can_confirm &&
    confirmation === "DELETE",
  );
  const writable = preview?.document.operations.some(
    ({ action }) => action !== "read",
  );
  const resume = useMutation({
    mutationFn: async (target: z.infer<typeof deletionOperation>) => {
      await checkedMutationSession(session.user.id, session);
      const result = await resumeDeletion(target);
      await checkedMutationSession(session.user.id, session);
      return result;
    },
    retry: false,
    onSuccess: async (result) => {
      setOperation(result);
      if (result.status === "completed") await refreshAfterDeletion(client);
    },
  });
  const execute = useMutation({
    mutationFn: ({
      document,
      apply,
      requestId,
    }: {
      document: PlatformPlan;
      apply: boolean;
      requestId: string;
    }) => executePlatformPlan(session, document, requestId, apply),
    retry: false,
    onSuccess: async (result, command) => {
      if (!command.apply) {
        setPreview({
          document: command.document,
          result,
          requestId: command.requestId,
        });
        return;
      }
      setReceipt(result);
      const deletion = result.results.find(
        (entry) => entry.action === "delete",
      );
      if (deletion) {
        const queued = deletionOperation.safeParse(deletion.values);
        if (queued.success) {
          setOperation(queued.data);
          if (queued.data.status === "pending") resume.mutate(queued.data);
        }
      }
      await client.invalidateQueries({
        predicate: ({ queryKey }) => queryKey.includes(session.user.id),
      });
    },
  });
  const busy = execute.isPending || resume.isPending;
  const fileVersion = useRef(0);
  function changeSource(text: string) {
    fileVersion.current++;
    setSource(text);
    setError(undefined);
    setPreview(undefined);
    setReceipt(undefined);
    setConfirmation("");
    setOperation(undefined);
    execute.reset();
    resume.reset();
  }
  function previewPlan() {
    fileVersion.current++;
    setError(undefined);
    setPreview(undefined);
    setReceipt(undefined);
    setConfirmation("");
    try {
      if (new TextEncoder().encode(source).length > maximumPlanBytes)
        throw new Error("size");
      const document = platformPlanSchema.parse(JSON.parse(source));
      if (!planAvailable(document.operations)) {
        setError({ code: "42501", message: "platform_lms_off" });
        return;
      }
      const first = document.operations[0];
      if (
        first.action === "delete" &&
        first.values?.confirmation === "DELETE" &&
        Object.keys(first.values).length === 1
      )
        delete first.values;
      const canonical = JSON.stringify(document);
      if (request.current?.document !== canonical)
        request.current = { document: canonical, id: crypto.randomUUID() };
      execute.mutate({ document, apply: false, requestId: request.current.id });
    } catch (error) {
      setError(error);
    }
  }
  function applyPlan() {
    if (!preview || !writable) return;
    if (deleteCommand && !canDelete) return;
    const document: PlatformPlan = deleteCommand
      ? {
          ...preview.document,
          operations: [
            {
              ...preview.document.operations[0],
              revision: deleteResult!.revision,
              values: { confirmation: "DELETE" },
            },
          ],
        }
      : preview.document;
    execute.mutate({ document, apply: true, requestId: preview.requestId });
  }

  return (
    <>
      <PageHeading
        title={t("title")}
        description={t("description")}
        tone="violet"
        action={
          <Button asChild variant="secondary">
            <Link to="/api/docs">{t("apiCatalogue")}</Link>
          </Button>
        }
      />
      {!online && <Notice>{t("offline")}</Notice>}
      <nav className="platform-json-context" aria-label={t("relatedAreas")}>
        {courseAccess && (
          <Button asChild variant="secondary">
            <Link to="/courses?courseJson=import">{t("courseExchange")}</Link>
          </Button>
        )}
        <Button asChild variant="secondary">
          <Link to="/calendar">{t("calendar")}</Link>
        </Button>
        {financeAccess && (
          <Button asChild variant="secondary">
            <Link to="/admin/finance/exports">{t("financeExports")}</Link>
          </Button>
        )}
        {logAccess && (
          <Button asChild variant="secondary">
            <Link to="/admin/audit">{t("auditExport")}</Link>
          </Button>
        )}
        <Button asChild variant="secondary">
          <Link to="/chats">{t("chats")}</Link>
        </Button>
      </nav>
      <div className="platform-json-workspace">
        <section
          className="panel platform-json-column"
          aria-labelledby="platform-json-templates"
        >
          <h2 id="platform-json-templates">{t("templates")}</h2>
          <Field id={`${prefix}-resource`} label={t("resource")}>
            <select
              value={selected.kind}
              disabled={busy}
              onChange={(event) => {
                const resource = resources.find(
                  (choice) => choice.kind === event.target.value,
                );
                if (resource) {
                  setKind(resource.kind);
                  setAction(resource.actions[0]);
                  setTarget("");
                }
              }}
            >
              {(["courses", "directory", "calendar", "platform"] as const).map(
                (section) => (
                  <optgroup key={section} label={t(section)}>
                    {resources
                      .filter((resource) => resource.section === section)
                      .map((resource) => (
                        <option value={resource.kind} key={resource.kind}>
                          {operationLabel(resource.kind, i18n.language)}
                        </option>
                      ))}
                  </optgroup>
                ),
              )}
            </select>
          </Field>
          <Field id={`${prefix}-action`} label={t("action")}>
            <select
              value={action}
              disabled={busy}
              onChange={(event) => {
                const action = selected.actions.find(
                  (choice) => choice === event.target.value,
                );
                if (action) setAction(action);
              }}
            >
              {selected.actions.map((choice) => (
                <option key={choice} value={choice}>
                  {t(choice)}
                </option>
              ))}
            </select>
          </Field>
          {action !== "create" && selected.targetKind && (
            <PlatformTargetPicker
              key={selected.targetKind}
              session={session}
              kind={selected.targetKind}
              selected={target}
              disabled={busy || !online}
              onSelect={setTarget}
            />
          )}
          {action !== "create" &&
            (!selected.singleton || selected.kind === "chat_retention") && (
              <Field
                id={`${prefix}-target`}
                label={t("recordId")}
                hint={t("idHint")}
              >
                <input
                  spellCheck={false}
                  autoComplete="off"
                  disabled={busy}
                  value={target}
                  onChange={(event) => setTarget(event.target.value)}
                />
              </Field>
            )}
          <div className="page-actions">
            {(selectedId || selected.singleton) &&
              action !== "create" &&
              action !== "read" && (
                <Button
                  type="button"
                  variant="ghost"
                  disabled={busy}
                  onClick={() =>
                    changeSource(
                      formatJson(resourcePlan(selected, "read", selectedId)),
                    )
                  }
                >
                  {t("loadReadPlan")}
                </Button>
              )}
            <Button
              type="button"
              variant="secondary"
              disabled={busy}
              onClick={() =>
                changeSource(
                  formatJson(
                    resourcePlan(
                      selected,
                      action,
                      selectedId,
                      selectedRevision,
                    ),
                  ),
                )
              }
            >
              {t("useTemplate")}
            </Button>
            <Button
              type="button"
              variant="ghost"
              disabled={busy}
              onClick={() =>
                download(
                  resourcePlan(selected, action, selectedId, selectedRevision),
                  `luminovia-${selected.kind}-${action}.json`,
                )
              }
            >
              {t("downloadTemplate")}
            </Button>
            <Button
              type="button"
              variant="ghost"
              onClick={() =>
                download(
                  platformDocumentSchema(platformResources),
                  "luminovia-plattform-v1.schema.json",
                )
              }
            >
              {t("schema")}
            </Button>
            <Button
              type="button"
              variant="ghost"
              onClick={() =>
                download(linkedPlanExample, "luminovia-plattform-beispiel.json")
              }
            >
              {t("related")}
            </Button>
            <Button
              type="button"
              variant="ghost"
              onClick={() =>
                download(
                  publishAssignmentExample,
                  "luminovia-auftrag-veroeffentlichen.beispiel.json",
                )
              }
            >
              {t("publishExample")}
            </Button>
            <Button
              type="button"
              variant="ghost"
              onClick={() =>
                download(
                  resources.map((resource) => ({
                    kind: resource.kind,
                    label: operationLabel(resource.kind, i18n.language),
                    section: resource.section,
                    actions: resource.actions,
                    templates: Object.fromEntries(
                      resource.actions.map((choice) => [
                        choice,
                        resourcePlan(resource, choice),
                      ]),
                    ),
                  })),
                  "luminovia-json-aktionskatalog.json",
                )
              }
            >
              {t("downloadCatalogue")}
            </Button>
          </div>
        </section>
        <section
          className="panel platform-json-plan"
          aria-labelledby="platform-json-plan"
        >
          <h2 id="platform-json-plan">{t("editor")}</h2>
          <Field id={`${prefix}-file`} label={t("upload")}>
            <input
              type="file"
              accept=".json,application/json"
              disabled={busy}
              onChange={(event) => {
                const file = event.target.files?.[0];
                event.target.value = "";
                if (!file) return;
                changeSource(source);
                const version = fileVersion.current;
                if (!file.size || file.size > maximumPlanBytes) {
                  setError(new Error("size"));
                  return;
                }
                void file.text().then(
                  (text) => {
                    if (fileVersion.current === version) changeSource(text);
                  },
                  (cause) => {
                    if (fileVersion.current === version) setError(cause);
                  },
                );
              }}
            />
          </Field>
          <Field id={`${prefix}-source`} label={t("editor")} hint={t("revise")}>
            <textarea
              spellCheck={false}
              value={source}
              disabled={busy}
              onChange={(event) => changeSource(event.target.value)}
            />
          </Field>
          {delivery.notice}
          <PlanError
            error={error ?? execute.error}
            stage={
              error ? "preview" : execute.variables?.apply ? "apply" : "preview"
            }
          />
          {receipt && <Notice>{t("applied")}</Notice>}
          {!receipt && preview && (
            <Notice>{t(writable ? "previewed" : "readOnly")}</Notice>
          )}
          {deleteResult && !receipt && (
            <div className="platform-json-column">
              {deleteResult.values?.can_confirm ? (
                <>
                  <p>{t("deletionInfo")}</p>
                  <Field
                    id={`${prefix}-delete`}
                    label={t("deleteConfirmation")}
                  >
                    <input
                      autoComplete="off"
                      value={confirmation}
                      disabled={busy}
                      onChange={(event) => setConfirmation(event.target.value)}
                    />
                  </Field>
                </>
              ) : (
                <Notice kind="error">{t("blocked")}</Notice>
              )}
            </div>
          )}
          {operation && (
            <Notice>
              {t(
                operation.status === "completed"
                  ? "deletionComplete"
                  : "deletionPending",
              )}{" "}
              <Link to="/admin/deletions">{t("deletionWorkspace")}</Link>
            </Notice>
          )}
          <div className="page-actions">
            <Button
              type="button"
              disabled={!online || busy || !source.trim()}
              onClick={previewPlan}
            >
              <Play size={16} aria-hidden="true" />
              {t(
                execute.isPending && !execute.variables?.apply
                  ? "previewing"
                  : "preview",
              )}
            </Button>
            {preview && writable && !receipt && (
              <Button
                type="button"
                variant={deleteCommand ? "danger" : "secondary"}
                onClick={applyPlan}
                disabled={!online || busy || (deleteCommand && !canDelete)}
              >
                {t(
                  execute.isPending && execute.variables?.apply
                    ? "applying"
                    : "apply",
                )}
              </Button>
            )}
            <Button
              type="button"
              variant="ghost"
              disabled={!source.trim()}
              onClick={() => {
                delivery.run(() =>
                  saveBlob(
                    new Blob([source], { type: "application/json" }),
                    "luminovia-plattform-plan.json",
                  ),
                );
              }}
            >
              <Download size={16} aria-hidden="true" />
              {t("downloadPlan")}
            </Button>
          </div>
        </section>
      </div>
      {(receipt ?? preview?.result) && (
        <ResultList
          result={(receipt ?? preview?.result)!}
          isDeletion={Boolean(deleteCommand)}
          busy={busy}
          onLoad={(plan) => changeSource(formatJson(plan))}
        />
      )}
    </>
  );
}
