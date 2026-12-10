/** Manage one account's restricted machine credentials without caching or persisting their secret. */
import { useEffect, useId, useRef, useState, type FormEvent } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Button } from "../../components/ui/button";
import { ErrorState, Field, Loading, Notice } from "../../components/common";
import { dateTime } from "../../lib/dates";
import { useOnline } from "../../lib/online";
import {
  accountApiAccessQuery,
  accountApiScopes,
  issueAccountApiToken,
  revokeAccountApiToken,
  saveAccountApiScopes,
  type AccountApiScope,
} from "./account-api-access-api";
import "./i18n";

const scopeLabel = {
  "planning.read": "apiPlanningRead",
  "planning.write": "apiPlanningWrite",
} as const;

const host = import.meta.env.VITE_SUPABASE_URL || "/backend";
const gatewayPath = `${host.replace(/\/+$/, "")}/functions/v1/portal-api/v1`;

/** Compare scopes independently of the order returned by the database. */
function sameScopes(left: AccountApiScope[], right: AccountApiScope[]) {
  return (
    left.length === right.length && left.every((scope) => right.includes(scope))
  );
}

/** Map known database outcomes to messages without displaying raw service errors. */
function actionError(error: unknown) {
  if (typeof error !== "object" || !error || !("code" in error))
    return "apiActionUnconfirmed";
  switch (error.code) {
    case "40001":
      return "apiGrantChanged";
    case "42501":
      return "apiPermissionChanged";
    case "22023":
      return "apiInputInvalid";
    case "54000":
      return "apiTokenLimit";
    default:
      return "apiActionUnconfirmed";
  }
}

/** Read and change one target. The parent keeps the account dialog open during a write. */
export function AccountApiAccessPanel({
  actorId,
  userId,
  onBusyChange,
}: {
  actorId: string;
  userId: string;
  onBusyChange: (busy: boolean) => void;
}) {
  const { t, i18n } = useTranslation("accounts");
  const fieldId = useId();
  const cache = useQueryClient();
  const online = useOnline();
  const query = accountApiAccessQuery(actorId, userId);
  const access = useQuery({ ...query, enabled: online });
  const [scopeDraft, setScopeDraft] = useState<{
    before: AccountApiScope[];
    selected: AccountApiScope[];
  }>();
  const [tokenScopes, setTokenScopes] = useState<AccountApiScope[]>([]);
  const [label, setLabel] = useState("");
  const [days, setDays] = useState("30");
  const [credential, setCredential] = useState("");
  const [copyState, setCopyState] = useState<"copied" | "failed">();
  const [revokeId, setRevokeId] = useState<string>();
  const [busy, setBusy] = useState(false);
  const [status, setStatus] = useState<{
    key: ReturnType<typeof actionError> | "apiGrantSaved" | "apiTokenRevoked";
    kind: "success" | "error";
  }>();
  const writing = useRef(false);
  const revealedTitle = useRef<HTMLHeadingElement>(null);
  useEffect(() => {
    if (credential) revealedTitle.current?.focus();
  }, [credential]);
  const saved = access.isSuccess ? access.data : undefined;
  const savedScopes = saved?.scopes ?? [];
  const reviewedScopes = scopeDraft?.before ?? savedScopes;
  const chosenScopes = scopeDraft?.selected ?? savedScopes;
  const grantChanged = !sameScopes(reviewedScopes, savedScopes);
  const scopesDirty = !sameScopes(chosenScopes, savedScopes);
  const issueScopes = savedScopes.filter((scope) =>
    tokenScopes.includes(scope),
  );
  const canWrite = online && access.isSuccess && !access.isFetching && !busy;
  const validLabel = label.trim() && Array.from(label.trim()).length <= 120;
  const zone = Intl.DateTimeFormat().resolvedOptions().timeZone || "UTC";
  const language = i18n.resolvedLanguage ?? i18n.language;

  /** A dispatched write may succeed even if its response is lost, so refresh metadata after either outcome. */
  async function change(action: () => Promise<void>) {
    if (!canWrite || writing.current || credential) return;
    writing.current = true;
    setBusy(true);
    onBusyChange(true);
    setStatus(undefined);
    try {
      await action();
    } catch (error) {
      setStatus({ kind: "error", key: actionError(error) });
    } finally {
      await cache.invalidateQueries({ queryKey: query.queryKey });
      writing.current = false;
      setBusy(false);
      onBusyChange(false);
    }
  }

  /** Save the reviewed allowlist; the server compares the same snapshot inside its transaction. */
  function saveScopes(scopes: AccountApiScope[]) {
    if (grantChanged || sameScopes(scopes, savedScopes)) return;
    void change(async () => {
      const updated = await saveAccountApiScopes(
        userId,
        scopes,
        reviewedScopes,
      );
      cache.setQueryData(query.queryKey, updated);
      setScopeDraft(undefined);
      setTokenScopes((current) =>
        current.filter((scope) => updated.scopes.includes(scope)),
      );
      setStatus({ kind: "success", key: "apiGrantSaved" });
    });
  }

  /** Keep only the one-time credential in this mounted panel. Refreshing the list cannot erase it. */
  function issue(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const validity = Number(days);
    if (
      !saved?.eligible ||
      !validLabel ||
      !issueScopes.length ||
      !Number.isInteger(validity) ||
      validity < 1 ||
      validity > 90
    )
      return;
    void change(async () => {
      const result = await issueAccountApiToken(
        userId,
        label.trim(),
        issueScopes,
        validity,
      );
      setCopyState(undefined);
      setCredential(result.credential);
      setLabel("");
      setTokenScopes([]);
    });
  }

  /** Copy only on request. The selectable credential remains available if clipboard access fails. */
  async function copyCredential() {
    try {
      await navigator.clipboard.writeText(credential);
      setCopyState("copied");
    } catch {
      setCopyState("failed");
    }
  }

  return (
    <div className="section-stack account-api-access">
      <header>
        <p>{t("apiIntro")}</p>
        <details>
          <summary>{t("apiConnection")}</summary>
          <p>{t("apiConnectionHint")}</p>
          <ul className="account-api-endpoints">
            <li>
              <code>GET {gatewayPath}/token_planning_targets</code>
            </li>
            <li>
              <code>PATCH {gatewayPath}/token_planning_plan</code>
            </li>
          </ul>
          <a className="text-link" href="/api/openapi.json">
            {t("apiOpenApi")}
          </a>
        </details>
      </header>
      {credential && (
        <section
          className="panel account-api-credential"
          aria-labelledby={`${fieldId}-secret`}
        >
          <h3 id={`${fieldId}-secret`} tabIndex={-1} ref={revealedTitle}>
            {t("apiCredential")}
          </h3>
          <p>{t("apiCredentialHint")}</p>
          <code>{credential}</code>
          <div className="form-actions">
            <Button type="button" onClick={() => void copyCredential()}>
              {t("apiCopy")}
            </Button>
            <Button
              type="button"
              variant="secondary"
              onClick={() => {
                setCredential("");
                setCopyState(undefined);
              }}
            >
              {t("apiDismiss")}
            </Button>
          </div>
          {copyState && (
            <Notice kind={copyState === "failed" ? "error" : "success"}>
              {t(copyState === "copied" ? "apiCopied" : "apiCopyFailed")}
            </Notice>
          )}
        </section>
      )}
      {status && !(grantChanged && status.key === "apiGrantChanged") && (
        <Notice kind={status.kind}>{t(status.key)}</Notice>
      )}
      {busy && <p role="status">{t("apiUpdating")}</p>}
      {!online && <Notice kind="error">{t("apiOffline")}</Notice>}
      {online && access.isPending && <Loading />}
      {online && access.isError && (
        <ErrorState retry={() => void access.refetch()} />
      )}
      {online && saved && (
        <>
          {grantChanged && (
            <Notice kind="error">
              <span>{t("apiGrantChanged")}</span>
              <Button
                type="button"
                variant="secondary"
                onClick={() => {
                  setScopeDraft(undefined);
                  setStatus(undefined);
                }}
              >
                {t("apiResetGrantDraft")}
              </Button>
            </Notice>
          )}
          {!saved.eligible && (
            <div>
              <p>{t("apiIneligible")}</p>
              {savedScopes.length > 0 && (
                <Button
                  type="button"
                  variant="secondary"
                  disabled={!canWrite || Boolean(credential) || grantChanged}
                  onClick={() => saveScopes([])}
                >
                  {t("apiClearGrant")}
                </Button>
              )}
            </div>
          )}
          {saved.eligible && (
            <section className="panel" aria-labelledby={`${fieldId}-grants`}>
              <h3 id={`${fieldId}-grants`}>{t("apiGrantTitle")}</h3>
              <p>{t("apiGrantHint")}</p>
              <form
                onSubmit={(event) => {
                  event.preventDefault();
                  saveScopes(chosenScopes);
                }}
              >
                <fieldset
                  className="account-api-scopes"
                  disabled={!canWrite || Boolean(credential)}
                >
                  <legend>{t("apiGrantLegend")}</legend>
                  {accountApiScopes.map((scope) => (
                    <label className="account-api-scope" key={scope}>
                      <input
                        type="checkbox"
                        checked={chosenScopes.includes(scope)}
                        onChange={(event) => {
                          const selected = event.target.checked
                            ? [...chosenScopes, scope]
                            : chosenScopes.filter((entry) => entry !== scope);
                          setScopeDraft({ before: reviewedScopes, selected });
                          setStatus(undefined);
                        }}
                      />
                      {t(scopeLabel[scope])}
                    </label>
                  ))}
                </fieldset>
                <div className="form-actions">
                  <Button
                    type="submit"
                    disabled={
                      grantChanged ||
                      !scopesDirty ||
                      !canWrite ||
                      Boolean(credential)
                    }
                  >
                    {t("apiSaveGrant")}
                  </Button>
                </div>
              </form>
            </section>
          )}
          {saved.eligible && savedScopes.length > 0 && (
            <section className="panel" aria-labelledby={`${fieldId}-issue`}>
              <h3 id={`${fieldId}-issue`}>{t("apiIssueTitle")}</h3>
              <form onSubmit={issue}>
                <fieldset
                  className="account-api-issue"
                  disabled={
                    !canWrite ||
                    Boolean(credential) ||
                    scopesDirty ||
                    grantChanged
                  }
                >
                  <div className="account-api-fields">
                    <Field
                      id={`${fieldId}-label`}
                      label={t("apiLabel")}
                      hint={t("apiLabelHint")}
                    >
                      <input
                        type="text"
                        maxLength={240}
                        required
                        value={label}
                        onChange={(event) => setLabel(event.target.value)}
                      />
                    </Field>
                    <Field
                      id={`${fieldId}-days`}
                      label={t("apiValidity")}
                      hint={t("apiValidityHint")}
                    >
                      <input
                        type="number"
                        min="1"
                        max="90"
                        required
                        value={days}
                        onChange={(event) => setDays(event.target.value)}
                      />
                    </Field>
                  </div>
                  <fieldset className="account-api-scopes">
                    <legend>{t("apiTokenScopes")}</legend>
                    {savedScopes.map((scope) => (
                      <label className="account-api-scope" key={scope}>
                        <input
                          type="checkbox"
                          checked={issueScopes.includes(scope)}
                          onChange={(event) => {
                            const checked = event.target.checked;
                            setTokenScopes((current) =>
                              checked
                                ? [...current, scope]
                                : current.filter((entry) => entry !== scope),
                            );
                          }}
                        />
                        {t(scopeLabel[scope])}
                      </label>
                    ))}
                  </fieldset>
                  <div className="form-actions">
                    <Button
                      type="submit"
                      disabled={!validLabel || !issueScopes.length}
                    >
                      {t("apiIssueToken")}
                    </Button>
                  </div>
                </fieldset>
              </form>
            </section>
          )}
          <section className="panel" aria-labelledby={`${fieldId}-tokens`}>
            <h3 id={`${fieldId}-tokens`}>{t("apiTokensTitle")}</h3>
            {saved.tokens.length === 0 && <p>{t("apiNoTokens")}</p>}
            {saved.tokens.length > 0 && (
              <ul className="account-api-tokens">
                {saved.tokens.map((token) => (
                  <li key={token.id}>
                    <div className="account-api-token-title">
                      <strong>{token.label}</strong>
                      <span className="badge">
                        {t(
                          token.revoked_at
                            ? "apiRevoked"
                            : Date.parse(token.expires_at) <=
                                access.dataUpdatedAt
                              ? "apiExpired"
                              : saved.eligible
                                ? "apiActive"
                                : "apiBlocked",
                        )}
                      </span>
                    </div>
                    <p>
                      {token.scopes
                        .map((scope) => t(scopeLabel[scope]))
                        .join(" · ")}
                    </p>
                    <dl className="account-api-token-dates">
                      <div>
                        <dt>{t("apiCreatedAt")}</dt>
                        <dd>
                          <time dateTime={token.created_at}>
                            {dateTime(token.created_at, language, zone)}
                          </time>
                        </dd>
                      </div>
                      <div>
                        <dt>{t("apiExpiresAt")}</dt>
                        <dd>
                          <time dateTime={token.expires_at}>
                            {dateTime(token.expires_at, language, zone)}
                          </time>
                        </dd>
                      </div>
                      <div>
                        <dt>{t("apiLastUsedAt")}</dt>
                        <dd>
                          {token.last_used_at ? (
                            <time dateTime={token.last_used_at}>
                              {dateTime(token.last_used_at, language, zone)}
                            </time>
                          ) : (
                            t("apiNeverUsed")
                          )}
                        </dd>
                      </div>
                      {token.revoked_at && (
                        <div>
                          <dt>{t("apiRevokedAt")}</dt>
                          <dd>
                            <time dateTime={token.revoked_at}>
                              {dateTime(token.revoked_at, language, zone)}
                            </time>
                          </dd>
                        </div>
                      )}
                    </dl>
                    {!token.revoked_at &&
                      (revokeId === token.id ? (
                        <div>
                          <p>{t("apiRevokeHint", { label: token.label })}</p>
                          <div className="form-actions">
                            <Button
                              type="button"
                              variant="danger"
                              disabled={!canWrite || Boolean(credential)}
                              onClick={() =>
                                void change(async () => {
                                  const updated = await revokeAccountApiToken(
                                    userId,
                                    token.id,
                                  );
                                  cache.setQueryData(
                                    query.queryKey,
                                    (current) =>
                                      current && {
                                        ...current,
                                        tokens: current.tokens.map((entry) =>
                                          entry.id === updated.id
                                            ? updated
                                            : entry,
                                        ),
                                      },
                                  );
                                  setRevokeId(undefined);
                                  setStatus({
                                    kind: "success",
                                    key: "apiTokenRevoked",
                                  });
                                })
                              }
                            >
                              {t("apiConfirmRevoke")}
                            </Button>
                            <Button
                              type="button"
                              variant="secondary"
                              disabled={busy}
                              onClick={() => setRevokeId(undefined)}
                            >
                              {t("apiCancelRevoke")}
                            </Button>
                          </div>
                        </div>
                      ) : (
                        <Button
                          type="button"
                          variant="secondary"
                          disabled={!canWrite || Boolean(credential)}
                          onClick={() => setRevokeId(token.id)}
                        >
                          {t("apiRevoke")}
                        </Button>
                      ))}
                  </li>
                ))}
              </ul>
            )}
          </section>
        </>
      )}
    </div>
  );
}
