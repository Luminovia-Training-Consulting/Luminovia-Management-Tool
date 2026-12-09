/** Customer request brief editor, explicit validated-version sharing and immutable history. */
import { useRef, useState } from "react";
import type { Session } from "@supabase/supabase-js";
import {
  useInfiniteQuery,
  useMutation,
  useQuery,
  useQueryClient,
} from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Button } from "../../components/ui/button";
import {
  ErrorState,
  Field,
  Loading,
  NextPageError,
  Notice,
} from "../../components/common";
import { dateTime } from "../../lib/dates";
import { saveJson } from "../../lib/blob-download";
import { requireOnline, useOnline } from "../../lib/online";
import { canRetryNextPage } from "../../lib/paged-read";
import { useAuth } from "../auth/auth-context";
import { checkedMutationSession } from "../auth/mutation-session";
import { matchesNativeSession } from "../auth/session-cache-boundary";
import {
  acceptedFiles,
  type PortalDocument,
  uploadDocument,
} from "../files/api";
import { downloadPortalDocument } from "../learning/api";
import type { ClientRequest } from "./commission-api";
import {
  cleanRequestBrief,
  initialRequestBrief,
  type RequestBrief,
  requestBriefKey,
  requestBriefQuery,
  type RequestBriefView,
  requestHistory,
  saveRequestBrief,
  validRequestBrief,
} from "./request-brief-api";
import "./request-brief-i18n";
import "../files/i18n";

/** Shared DE/EN fields for initial submission and pre-publication revisions. */
export function RequestBriefFields({
  value,
  onChange,
  disabled = false,
  prefix = "request-brief",
}: {
  value: RequestBrief;
  onChange: (value: RequestBrief) => void;
  disabled?: boolean;
  prefix?: string;
}) {
  const { t } = useTranslation("requestBrief");
  return (
    <fieldset className="platform-sessions">
      <legend>{t("title")}</legend>
      <div className="form-row">
        <Field id={`${prefix}-units`} label={t("units")}>
          <input
            id={`${prefix}-units`}
            type="number"
            min={1}
            max={9999}
            step={1}
            value={
              Number.isFinite(value.teaching_units) ? value.teaching_units : ""
            }
            disabled={disabled}
            onChange={(e) =>
              onChange({ ...value, teaching_units: e.target.valueAsNumber })
            }
          />
        </Field>
        <Field id={`${prefix}-minutes`} label={t("unitMinutes")}>
          <select
            id={`${prefix}-minutes`}
            value={value.unit_minutes}
            disabled={disabled}
            onChange={(e) =>
              onChange({
                ...value,
                unit_minutes: Number(e.target.value) as 45 | 60,
              })
            }
          >
            {[45, 60].map((n) => (
              <option key={n} value={n}>
                {t("minutes", { count: n })}
              </option>
            ))}
          </select>
        </Field>
      </div>
      <p className="muted">{t("timeHint")}</p>
      <p>
        {t("total", {
          minutes: Number.isFinite(value.teaching_units)
            ? value.teaching_units * value.unit_minutes
            : 0,
        })}
      </p>
      <Field id={`${prefix}-requirements`} label={t("requirements")}>
        <textarea
          id={`${prefix}-requirements`}
          rows={4}
          value={value.required_documents.join("\n")}
          disabled={disabled}
          onChange={(e) =>
            onChange({
              ...value,
              required_documents: e.target.value.split("\n"),
            })
          }
        />
      </Field>
      <Field id={`${prefix}-instructions`} label={t("instructions")}>
        <textarea
          id={`${prefix}-instructions`}
          rows={3}
          maxLength={4000}
          value={value.instructions}
          disabled={disabled}
          onChange={(e) => onChange({ ...value, instructions: e.target.value })}
        />
      </Field>
    </fieldset>
  );
}

/** Displays all retained history through bounded cursor pages without author identity or object paths. */
function History({
  request,
  actor,
  zone,
}: {
  request: string;
  actor: string;
  zone: string;
}) {
  const { t, i18n } = useTranslation("requestBrief");
  const history = useInfiniteQuery({
    queryKey: ["client-request-history", actor, request],
    initialPageParam: null as number | null,
    queryFn: ({ pageParam, signal }) =>
      requestHistory(request, pageParam, signal),
    getNextPageParam: (page) =>
      page.length === 25 ? page.at(-1)!.id : undefined,
  });
  const nextPageFailed = canRetryNextPage(history);
  if (history.isPending) return <Loading />;
  if (history.isError && !nextPageFailed)
    return <ErrorState retry={() => void history.refetch()} />;
  return (
    <section>
      <h4>{t("history")}</h4>
      <ol className="platform-session-list">
        {history.data?.pages.flat().map((row) => (
          <li key={row.id}>
            <div>
              <strong>{t(row.event)}</strong>
              <small>
                {dateTime(row.created_at, i18n.language, zone)} ·{" "}
                {t("revision", { version: row.snapshot.brief_version })}
              </small>
              <p>{row.snapshot.payload.title}</p>
              {row.snapshot.brief && (
                <>
                  <p>
                    {t("total", {
                      minutes:
                        row.snapshot.brief.teaching_units *
                        row.snapshot.brief.unit_minutes,
                    })}{" "}
                    ({row.snapshot.brief.teaching_units} ×{" "}
                    {row.snapshot.brief.unit_minutes})
                  </p>
                  <ul>
                    {row.snapshot.brief.required_documents.map(
                      (label, index) => (
                        <li key={index}>{label}</li>
                      ),
                    )}
                  </ul>
                  <p className="preserve-text">
                    {row.snapshot.brief.instructions}
                  </p>
                </>
              )}
            </div>
          </li>
        ))}
      </ol>
      {nextPageFailed ? (
        <NextPageError
          disabled={history.isFetching}
          retry={() => void history.fetchNextPage({ cancelRefetch: false })}
        />
      ) : (
        history.hasNextPage && (
          <Button
            variant="secondary"
            disabled={history.isFetching}
            onClick={() => void history.fetchNextPage({ cancelRefetch: false })}
          >
            {t("more")}
          </Button>
        )
      )}
    </section>
  );
}

/** Keeps draft and expected version together until server confirmation or explicit reload. */
function BriefEditor({
  actor,
  request,
  view,
  onSaved,
  onReload,
}: {
  actor: string;
  request: ClientRequest;
  view: RequestBriefView;
  onSaved: () => Promise<void>;
  onReload: () => void;
}) {
  const { t, i18n } = useTranslation("requestBrief"),
    common = useTranslation().t;
  const online = useOnline();
  const { session } = useAuth();
  const [draft, setDraft] = useState<RequestBrief>(
    () => view.brief ?? initialRequestBrief(),
  );
  const [editing, setEditing] = useState(!view.brief),
    [file, setFile] = useState<File | null>(null),
    [category, setCategory] = useState<"material" | "report">("material"),
    [saved, setSaved] = useState(false);
  const uploaded = useRef<{
    file: File;
    document: PortalDocument;
    session: Session;
  } | null>(null);
  const save = useMutation({
    mutationFn: async (next: RequestBrief) => {
      requireOnline();
      const clean = cleanRequestBrief(next);
      if (!validRequestBrief(clean, request.sessions))
        throw new Error("invalid_brief");
      await saveRequestBrief(request.id, clean, view.version, actor, session);
    },
    onSuccess: async () => {
      setSaved(true);
      setEditing(false);
      await onSaved();
    },
  });
  const upload = useMutation({
    mutationFn: async () => {
      requireOnline();
      if (!file) throw new Error("invalid_brief");
      const { session: uploadSession } = await checkedMutationSession(
        actor,
        session,
      );
      const document =
        uploaded.current?.file === file &&
        matchesNativeSession(uploaded.current.session, uploadSession)
          ? uploaded.current.document
          : await uploadDocument(file, {
              scope: "personal",
              kind: "material",
              expectedActor: actor,
              expectedSession: uploadSession,
            });
      // Discovery rows may legitimately lack a version. Sharing requires the
      // exact clean upload version; never turn null into a request attachment.
      const versionId = document.current_version_id;
      if (!versionId) throw new Error("unconfirmed_file_version");
      uploaded.current = { file, document, session: uploadSession };
      const next = {
        ...draft,
        documents: draft.documents.some((item) => item.version_id === versionId)
          ? draft.documents
          : [...draft.documents, { version_id: versionId, category }],
      };
      setDraft(next);
      if (!validRequestBrief(cleanRequestBrief(next), request.sessions))
        throw new Error("invalid_brief");
      await saveRequestBrief(
        request.id,
        cleanRequestBrief(next),
        view.version,
        actor,
        uploadSession,
      );
    },
    onSuccess: async () => {
      setFile(null);
      uploaded.current = null;
      setSaved(true);
      await onSaved();
    },
  });
  const download = useMutation({
    mutationFn: async (item: RequestBriefView["documents"][number]) =>
      downloadPortalDocument(
        {
          kind: "request_resource",
          request_id: request.id,
          id: item.version_id,
        },
        item.name,
      ),
  });
  // Verify exact request access again before exporting the company's displayed
  // request snapshot. Fetch the associated brief from the same signed-in actor.
  const exportRequest = useMutation({
    retry: false,
    gcTime: 0,
    networkMode: "always",
    mutationFn: async () => {
      requireOnline();
      const verified = await checkedMutationSession(actor, session);
      const response = await verified.client
        .rpc("client_request_brief", { p_request_id: request.id })
        .setHeader("Authorization", `Bearer ${verified.session.access_token}`);
      if (response.error || !response.data)
        throw response.error ?? new Error("unconfirmed");
      const fresh = response.data as RequestBriefView;
      await checkedMutationSession(actor, verified.session);
      saveJson(
        {
          format: "luminovia.company-request.view",
          version: 1,
          request: {
            id: request.id,
            title: request.title,
            description: request.description,
            status: request.status,
            organisation_name: request.organisation_name,
            time_zone: request.time_zone,
            delivery_type: request.delivery_type,
            location: request.location,
            sessions: request.sessions.map(({ starts_at, ends_at }) => ({
              starts_at,
              ends_at,
            })),
            budget: {
              amount: request.gross_amount,
              total_amount: request.gross_total_amount,
              currency: request.currency,
              rate_unit: request.rate_unit,
            },
            ...(fresh.brief
              ? {
                  brief: {
                    teaching_units: fresh.brief.teaching_units,
                    unit_minutes: fresh.brief.unit_minutes,
                    instructions: fresh.brief.instructions,
                    required_documents: fresh.brief.required_documents,
                  },
                }
              : {}),
            ...(fresh.portable_offer
              ? {
                  proposed_offer: {
                    terms: fresh.portable_offer.terms,
                    claim_deadline: fresh.portable_offer.claim_deadline,
                    requires_contract: fresh.portable_offer.requires_contract,
                  },
                }
              : {}),
          },
        },
        `luminovia-anfrage-${request.id}.json`,
      );
    },
  });
  const editable =
    view.editable && request.status === "submitted" && !request.job_id;
  const busy = save.isPending || upload.isPending;
  const failure = save.error ?? upload.error ?? download.error;
  return (
    <div data-request-brief={request.id}>
      <Button
        type="button"
        variant="secondary"
        disabled={!online || exportRequest.isPending}
        onClick={() => exportRequest.mutate()}
      >
        {t("exportRequest")}
      </Button>
      {exportRequest.isError && (
        <Notice kind="error">{t("exportRequestFailure")}</Notice>
      )}
      {view.portable_offer && (
        <section className="section-stack" aria-label={t("importedProposal")}>
          <h4>{t("importedProposal")}</h4>
          <p className="muted">{t("importedProposalReview")}</p>
          {view.portable_offer.terms && (
            <p className="preserve-text">{view.portable_offer.terms}</p>
          )}
          {view.portable_offer.claim_deadline && (
            <p>
              {t("proposedDeadline", {
                date: dateTime(
                  view.portable_offer.claim_deadline,
                  i18n.language,
                  request.time_zone,
                ),
              })}
            </p>
          )}
          {view.portable_offer.requires_contract !== undefined && (
            <p>
              {t(
                view.portable_offer.requires_contract
                  ? "proposedContractRequired"
                  : "proposedContractOptional",
              )}
            </p>
          )}
        </section>
      )}
      {view.brief ? (
        <>
          <p>
            <strong>
              {t("total", {
                minutes: view.brief.teaching_units * view.brief.unit_minutes,
              })}
            </strong>{" "}
            ({view.brief.teaching_units} × {view.brief.unit_minutes})
          </p>
          <ul>
            {view.brief.required_documents.map((label, index) => (
              <li key={index}>{label}</li>
            ))}
          </ul>
          <p className="preserve-text">{view.brief.instructions}</p>
        </>
      ) : (
        <p>{t("missing")}</p>
      )}
      {editable ? (
        <>
          <Button
            variant="secondary"
            disabled={busy}
            onClick={() => setEditing(!editing)}
          >
            {editing ? common("cancel") : t("edit")}
          </Button>
          {editing && (
            <form
              onSubmit={(e) => {
                e.preventDefault();
                save.mutate(draft);
              }}
            >
              <RequestBriefFields
                value={draft}
                onChange={setDraft}
                disabled={busy}
                prefix={`brief-${request.id}`}
              />
              <Button disabled={!online || busy}>{t("save")}</Button>
            </form>
          )}
        </>
      ) : (
        <p className="muted">{t("locked")}</p>
      )}
      <h4>{t("files")}</h4>
      <p className="muted">{t("fileHint")}</p>
      <ul>
        {view.documents.map((item) => (
          <li key={item.version_id}>
            <span>
              {item.name} · {t(item.category)}
            </span>
            <div className="form-actions">
              <Button
                variant="secondary"
                disabled={!online || download.isPending}
                onClick={() => download.mutate(item)}
              >
                {t("download")}
              </Button>
              {editable && (
                <Button
                  variant="ghost"
                  disabled={!online || busy}
                  onClick={() => {
                    const next = {
                      ...draft,
                      documents: draft.documents.filter(
                        (d) => d.version_id !== item.version_id,
                      ),
                    };
                    setDraft(next);
                    save.mutate(next);
                  }}
                >
                  {t("remove")}
                </Button>
              )}
            </div>
          </li>
        ))}
      </ul>
      {editable && (
        <form
          onSubmit={(e) => {
            e.preventDefault();
            upload.mutate();
          }}
        >
          <Field id={`file-${request.id}`} label={t("file")}>
            <input
              id={`file-${request.id}`}
              type="file"
              accept={acceptedFiles}
              disabled={busy}
              onChange={(e) => setFile(e.target.files?.[0] ?? null)}
            />
          </Field>
          <Field id={`category-${request.id}`} label={t("category")}>
            <select
              id={`category-${request.id}`}
              value={category}
              disabled={busy}
              onChange={(e) =>
                setCategory(e.target.value as "material" | "report")
              }
            >
              <option value="material">{t("material")}</option>
              <option value="report">{t("report")}</option>
            </select>
          </Field>
          <Button
            disabled={!online || busy || !file || draft.documents.length >= 20}
          >
            {t("upload")}
          </Button>
        </form>
      )}
      {saved && <Notice kind="success">{t("saved")}</Notice>}
      {failure && (
        <Notice kind="error">
          {failure instanceof Error && failure.message === "invalid_brief"
            ? t("invalid")
            : failure instanceof Error &&
                failure.message === "unconfirmed_file_version"
              ? common("files:error")
              : t("failed")}
        </Notice>
      )}
      <Button variant="ghost" disabled={busy} onClick={onReload}>
        {t("reload")}
      </Button>
      <p className="muted">{t("repeatHint")}</p>
      <History request={request.id} actor={actor} zone={request.time_zone} />
    </div>
  );
}

/** Loads details on demand so a large request list does not issue one RPC per card. */
export function RequestBriefPanel({
  actor,
  request,
}: {
  actor: string;
  request: ClientRequest;
}) {
  const { t } = useTranslation("requestBrief");
  const [open, setOpen] = useState(false),
    [refresh, setRefresh] = useState(0);
  const client = useQueryClient();
  const query = useQuery({
    ...requestBriefQuery(actor, request.id),
    enabled: open,
  });
  const saved = async () => {
    await Promise.all([
      client.invalidateQueries({
        queryKey: requestBriefKey(actor, request.id),
      }),
      client.invalidateQueries({
        queryKey: ["client-request-history", actor, request.id],
      }),
    ]);
  };
  return (
    <section>
      <Button
        variant="secondary"
        aria-expanded={open}
        onClick={() => setOpen(!open)}
      >
        {t("title")}
      </Button>
      {open &&
        (query.isPending ? (
          <Loading />
        ) : query.isError ? (
          <ErrorState retry={() => void query.refetch()} />
        ) : (
          <BriefEditor
            key={`${actor}-${request.id}-${query.data.version}-${refresh}`}
            actor={actor}
            request={request}
            view={query.data}
            onSaved={saved}
            onReload={() => {
              void query.refetch().then(() => setRefresh((n) => n + 1));
            }}
          />
        ))}
    </section>
  );
}
