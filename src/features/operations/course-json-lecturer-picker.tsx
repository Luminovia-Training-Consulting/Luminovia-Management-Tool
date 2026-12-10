/** Pick an active instructor on each destination company's roster before building an import request. */
import { useState } from "react";
import { useQueries } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Field, Notice } from "../../components/common";
import { Button } from "../../components/ui/button";
import { companyLecturersQuery } from "./data";

export type CourseJsonLecturerAccount = {
  account_id: string;
  display_name: string;
};

/** A batch selection applies to every chosen destination. Each native write rechecks eligibility. */
export function CourseJsonLecturerPicker({
  id,
  actor,
  organisationIds,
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
  selected?: CourseJsonLecturerAccount;
  blocked?: boolean;
  disabled: boolean;
  hasSourceLecturer?: boolean;
  applyLabel?: string;
  onSelect: (account: CourseJsonLecturerAccount | undefined) => void;
}) {
  const { t } = useTranslation("courseJsonTransfer");
  const [picked, setPicked] = useState("");
  const rosters = useQueries({
    queries: organisationIds.map((organisation) => ({
      ...companyLecturersQuery(actor, organisation),
      enabled: !blocked && !disabled,
    })),
  });
  const pending = !blocked && rosters.some((roster) => roster.isPending);
  const failed = !blocked && rosters.some((roster) => roster.isError);
  const accounts =
    blocked || failed || pending
      ? []
      : (rosters[0]?.data?.members ?? [])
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
        <Field
          id={id}
          label={t(applyLabel ? "batchLecturerName" : "batchRowLecturer")}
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
                {t("batchLecturerUnavailable", { name: selected.display_name })}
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
      {blocked && <p>{t("batchLecturerChooseCompany")}</p>}
      {pending && !disabled && <p role="status">{t("batchLecturerLoading")}</p>}
      {failed && (
        <Notice kind="error">
          {t("batchLecturerLoadError")}{" "}
          <Button
            type="button"
            variant="secondary"
            disabled={disabled}
            onClick={() => {
              for (const roster of rosters.filter(({ isError }) => isError))
                void roster.refetch();
            }}
          >
            {t("batchRetryLecturerRoster")}
          </Button>
        </Notice>
      )}
      {!locked && !accounts.length && <p>{t("batchLecturerEmpty")}</p>}
    </div>
  );
}
