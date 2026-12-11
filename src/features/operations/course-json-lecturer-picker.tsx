/** Review an active instructor against every destination before building a direct import request. */
import { useEffect, useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import type { Session } from "@supabase/supabase-js";
import { useTranslation } from "react-i18next";
import { Field, Notice } from "../../components/common";
import { Button } from "../../components/ui/button";
import { permissionsQuery } from "../../lib/queries";
import { checkedMutationSession } from "../auth/mutation-session";
import {
  courseJsonLecturerCandidateLimit,
  courseJsonLecturerCandidateScope,
  courseJsonLecturerCandidatesQuery,
} from "./course-json-lecturer-candidates";

export type CourseJsonLecturerAccount = {
  account_id: string;
  display_name: string;
};

/** A batch selection applies to every chosen destination. Each native write rechecks eligibility. */
export function CourseJsonLecturerPicker({
  id,
  actor,
  organisationIds,
  marketplaceOrganisationIds = [],
  selected,
  blocked,
  disabled,
  hasSourceLecturer = true,
  applyLabel,
  rosterSession,
  onSelect,
}: {
  id: string;
  actor: string;
  organisationIds: readonly string[];
  marketplaceOrganisationIds?: readonly string[];
  selected?: CourseJsonLecturerAccount;
  blocked?: "group" | "company";
  disabled: boolean;
  hasSourceLecturer?: boolean;
  applyLabel?: string;
  rosterSession?: Session;
  onSelect: (account: CourseJsonLecturerAccount | undefined) => void;
}) {
  const { t } = useTranslation("courseJsonTransfer");
  const client = useQueryClient();
  const [includeUnlinked, setIncludeUnlinked] = useState(false);
  const [picked, setPicked] = useState("");
  const [searchText, setSearchText] = useState("");
  const [settledSearch, setSettledSearch] = useState("");
  const search = searchText.trim();
  const typing = search !== settledSearch;
  const hasMarketplace = marketplaceOrganisationIds.length > 0;
  const hasRoster = organisationIds.length > 0;
  const hasDestinations = hasMarketplace || hasRoster;
  const permissions = useQuery({
    ...permissionsQuery(actor),
    enabled: Boolean(rosterSession && hasRoster && !blocked),
  });
  const canLink = Boolean(
    rosterSession &&
    hasRoster &&
    permissions.isSuccess &&
    permissions.data.includes("organisations.manage"),
  );
  const linking = canLink && includeUnlinked;
  const linkAccount = useMutation({
    mutationFn: async (account: CourseJsonLecturerAccount) => {
      if (!canLink || !rosterSession) throw new Error("account_changed");
      for (const organisation of new Set(organisationIds)) {
        const checked = await checkedMutationSession(actor, rosterSession);
        const { error } = await checked.client
          .rpc("set_company_lecturer", {
            p_organisation_id: organisation,
            p_lecturer_id: account.account_id,
            p_remove: false,
          })
          .setHeader("Authorization", `Bearer ${checked.session.access_token}`);
        if (error) throw error;
      }
      await checkedMutationSession(actor, rosterSession);
      return account;
    },
    onSuccess: (account) => {
      onSelect(account);
      setIncludeUnlinked(false);
    },
    onSettled: async () => {
      await Promise.all([
        client.invalidateQueries({ queryKey: ["company-lecturers", actor] }),
        ...organisationIds.map((id) =>
          client.invalidateQueries(
            courseJsonLecturerCandidateScope(actor, id, "roster"),
          ),
        ),
      ]);
    },
  });
  // Change the observed key immediately, but wait before starting the new read.
  useEffect(() => {
    if (!typing) return;
    const timer = setTimeout(() => setSettledSearch(search), 250);
    return () => clearTimeout(timer);
  }, [search, typing]);
  const candidates = useQuery({
    ...courseJsonLecturerCandidatesQuery(
      actor,
      linking ? [] : organisationIds,
      linking
        ? [...organisationIds, ...marketplaceOrganisationIds]
        : marketplaceOrganisationIds,
      search,
    ),
    enabled: hasDestinations && !blocked && !disabled && !typing,
  });
  const pending =
    hasDestinations && !blocked && (typing || candidates.isPending);
  const failed = !blocked && !typing && candidates.isError;
  const unavailableSources = Boolean(blocked) || failed || pending;
  const accounts = unavailableSources
    ? []
    : (candidates.data ?? []).map(({ id, display_name }) => ({
        account_id: id,
        display_name,
      }));
  const nameCounts = new Map<string, number>();
  for (const { display_name } of accounts)
    nameCounts.set(display_name, (nameCounts.get(display_name) ?? 0) + 1);
  const staged = Boolean(applyLabel || linking);
  const value = staged ? picked : (selected?.account_id ?? "");
  const current = accounts.find(({ account_id }) => account_id === value);
  const locked = disabled || unavailableSources || linkAccount.isPending;
  const unavailable = !staged && selected && !current;
  const resultsMayBePartial =
    Boolean(search) ||
    accounts.length === courseJsonLecturerCandidateLimit ||
    (hasMarketplace && hasRoster);

  function choose(accountId: string) {
    if (staged) {
      setPicked(accountId);
      return;
    }
    const account = accounts.find(({ account_id }) => account_id === accountId);
    if (!accountId || account) onSelect(account);
  }

  return (
    <div className="section-stack">
      {canLink && !blocked && (
        <label className="course-json-check">
          <input
            type="checkbox"
            checked={linking}
            disabled={disabled || linkAccount.isPending}
            onChange={(event) => {
              setPicked("");
              linkAccount.reset();
              setIncludeUnlinked(event.target.checked);
            }}
          />
          {t("batchLinkExistingAccount")}
        </label>
      )}
      {linking && (
        <p>
          {t("batchLinkAccountHint", { count: new Set(organisationIds).size })}
        </p>
      )}
      <div className="page-actions">
        {hasDestinations && (
          <Field id={`${id}-search`} label={t("batchLecturerSearch")}>
            <input
              type="search"
              value={searchText}
              maxLength={120}
              disabled={disabled || Boolean(blocked)}
              onChange={(event) => setSearchText(event.target.value)}
            />
          </Field>
        )}
        <Field
          id={id}
          label={t(applyLabel ? "batchLecturerName" : "batchRowLecturer")}
          hint={
            blocked &&
            t(
              blocked === "group"
                ? "batchLecturerChooseGroup"
                : "batchLecturerChooseCompany",
            )
          }
        >
          <select
            id={id}
            value={
              unavailable ? selected.account_id : (current?.account_id ?? "")
            }
            disabled={locked || (!accounts.length && !selected)}
            onChange={(event) => choose(event.target.value)}
          >
            <option value="">
              {t(
                !staged && hasSourceLecturer
                  ? "batchLecturerFromFile"
                  : "batchChooseLecturer",
              )}
            </option>
            {unavailable && (
              <option value={selected.account_id} disabled>
                {pending || failed || resultsMayBePartial
                  ? selected.display_name
                  : t("batchLecturerUnavailable", {
                      name: selected.display_name,
                    })}
              </option>
            )}
            {accounts.map(({ account_id, display_name }) => (
              <option key={account_id} value={account_id}>
                {nameCounts.get(display_name) === 1
                  ? display_name
                  : t("batchLecturerDuplicateName", {
                      name: display_name,
                      id: account_id.slice(-8),
                    })}
              </option>
            ))}
          </select>
        </Field>
        {staged && (
          <Button
            type="button"
            variant="secondary"
            disabled={locked || !current}
            onClick={() => {
              if (!current) return;
              if (linking) linkAccount.mutate(current);
              else onSelect(current);
            }}
          >
            {linking ? t("batchLinkAndApply") : applyLabel}
          </Button>
        )}
      </div>
      {pending && !disabled && <p role="status">{t("batchLecturerLoading")}</p>}
      {linkAccount.isError && (
        <Notice kind="error">{t("batchLinkAccountError")}</Notice>
      )}
      {failed && (
        <Notice kind="error">
          {t("batchLecturerLoadError")}{" "}
          <Button
            type="button"
            variant="secondary"
            disabled={disabled}
            onClick={() => void candidates.refetch()}
          >
            {t("batchRetryLecturerRoster")}
          </Button>
        </Notice>
      )}
      {!locked && !accounts.length && (
        <p>
          {t(
            hasMarketplace || search
              ? "batchMarketplaceLecturerEmpty"
              : "batchLecturerEmpty",
          )}
        </p>
      )}
    </div>
  );
}
