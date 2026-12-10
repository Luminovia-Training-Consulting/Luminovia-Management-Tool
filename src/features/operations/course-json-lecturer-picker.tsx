/** Review an active instructor against every destination before building a direct import request. */
import { useEffect, useState } from "react";
import { useQueries, useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Field, Notice } from "../../components/common";
import { Button } from "../../components/ui/button";
import {
  companyLecturersQuery,
  courseJsonMarketplaceLecturersQuery,
} from "./data";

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
  onSelect: (account: CourseJsonLecturerAccount | undefined) => void;
}) {
  const { t } = useTranslation("courseJsonTransfer");
  const [picked, setPicked] = useState("");
  const [searchText, setSearchText] = useState("");
  const [search, setSearch] = useState("");
  const hasMarketplace = marketplaceOrganisationIds.length > 0;
  // Keep the search responsive without dispatching a request for every keystroke.
  useEffect(() => {
    const timer = setTimeout(() => setSearch(searchText.trim()), 250);
    return () => clearTimeout(timer);
  }, [searchText]);
  const rosters = useQueries({
    queries: organisationIds.map((organisation) => ({
      ...companyLecturersQuery(actor, organisation),
      enabled: !blocked && !disabled,
    })),
  });
  const marketplace = useQuery({
    ...courseJsonMarketplaceLecturersQuery(
      actor,
      marketplaceOrganisationIds,
      search,
    ),
    enabled: hasMarketplace && !blocked && !disabled,
  });
  const sources = hasMarketplace ? [...rosters, marketplace] : rosters;
  const pending = !blocked && sources.some((source) => source.isPending);
  const failed = !blocked && sources.some((source) => source.isError);
  const candidates = hasMarketplace
    ? marketplace.data
    : rosters[0]?.data?.members;
  const accounts =
    blocked || failed || pending
      ? []
      : (candidates ?? [])
          .filter((account) =>
            rosters.every(({ data }) =>
              data?.members.some(({ id }) => id === account.id),
            ),
          )
          .map(({ id, display_name }) => ({ account_id: id, display_name }));
  const nameCounts = new Map<string, number>();
  for (const { display_name } of accounts)
    nameCounts.set(display_name, (nameCounts.get(display_name) ?? 0) + 1);
  const value = applyLabel ? picked : (selected?.account_id ?? "");
  const current = accounts.find(({ account_id }) => account_id === value);
  const locked = disabled || Boolean(blocked) || pending || failed;
  const unavailable = !applyLabel && selected && !current;

  function choose(accountId: string) {
    if (applyLabel) {
      setPicked(accountId);
      return;
    }
    const account = accounts.find(({ account_id }) => account_id === accountId);
    if (!accountId || account) onSelect(account);
  }

  return (
    <div className="section-stack">
      <div className="page-actions">
        {hasMarketplace && (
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
                !applyLabel && hasSourceLecturer
                  ? "batchLecturerFromFile"
                  : "batchChooseLecturer",
              )}
            </option>
            {unavailable && (
              <option value={selected.account_id} disabled>
                {hasMarketplace && search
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
        {applyLabel && (
          <Button
            type="button"
            variant="secondary"
            disabled={locked || !current}
            onClick={() => current && onSelect(current)}
          >
            {applyLabel}
          </Button>
        )}
      </div>
      {pending && !disabled && <p role="status">{t("batchLecturerLoading")}</p>}
      {failed && (
        <Notice kind="error">
          {t("batchLecturerLoadError")}{" "}
          <Button
            type="button"
            variant="secondary"
            disabled={disabled}
            onClick={() => {
              for (const source of sources.filter(({ isError }) => isError))
                void source.refetch();
            }}
          >
            {t("batchRetryLecturerRoster")}
          </Button>
        </Notice>
      )}
      {!locked && !accounts.length && (
        <p>
          {t(
            hasMarketplace
              ? "batchMarketplaceLecturerEmpty"
              : "batchLecturerEmpty",
          )}
        </p>
      )}
    </div>
  );
}
