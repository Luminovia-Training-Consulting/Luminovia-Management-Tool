/** Select an active platform teaching account independently of the course destination. */
import { useEffect, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Field, Notice } from "../../components/common";
import { Button } from "../../components/ui/button";
import { courseJsonLecturerCandidatesQuery } from "./course-json-lecturer-candidates";

export type CourseJsonLecturerAccount = {
  account_id: string;
  display_name: string;
};

export function CourseJsonLecturerPicker({
  id,
  actor,
  selected,
  blocked,
  disabled,
  hasSourceLecturer = true,
  applyLabel,
  onSelect,
}: {
  id: string;
  actor: string;
  selected?: CourseJsonLecturerAccount;
  blocked?: boolean;
  disabled: boolean;
  hasSourceLecturer?: boolean;
  applyLabel?: string;
  onSelect: (account: CourseJsonLecturerAccount | undefined) => void;
}) {
  const { t } = useTranslation("courseJsonTransfer");
  const [picked, setPicked] = useState("");
  const [searchText, setSearchText] = useState("");
  const [settledSearch, setSettledSearch] = useState("");
  const search = searchText.trim();
  const typing = search !== settledSearch;
  useEffect(() => {
    if (!typing) return;
    const timer = setTimeout(() => setSettledSearch(search), 250);
    return () => clearTimeout(timer);
  }, [search, typing]);
  const candidates = useQuery({
    ...courseJsonLecturerCandidatesQuery(actor, [], [], search),
    enabled: !blocked && !disabled && !typing,
  });
  const pending = !blocked && (typing || candidates.isPending);
  const failed = !blocked && !typing && candidates.isError;
  const locked = Boolean(disabled || blocked || failed || pending);
  const accounts = locked ? [] : (candidates.data ?? []);
  const nameCounts = new Map<string, number>();
  for (const { display_name } of accounts)
    nameCounts.set(display_name, (nameCounts.get(display_name) ?? 0) + 1);
  const value = applyLabel ? picked : (selected?.account_id ?? "");
  const current = accounts.find(({ id }) => id === value);
  const retained = !applyLabel && selected && !current;

  function choose(accountId: string) {
    if (applyLabel) {
      setPicked(accountId);
      return;
    }
    const account = accounts.find(({ id }) => id === accountId);
    if (!accountId || account)
      onSelect(
        account && {
          account_id: account.id,
          display_name: account.display_name,
        },
      );
  }

  return (
    <div className="section-stack">
      <div className="page-actions">
        <Field id={`${id}-search`} label={t("batchLecturerSearch")}>
          <input
            type="search"
            value={searchText}
            maxLength={120}
            disabled={disabled || blocked}
            onChange={(event) => setSearchText(event.target.value)}
          />
        </Field>
        <Field
          id={id}
          label={t(applyLabel ? "batchLecturerName" : "batchRowLecturer")}
          hint={
            blocked
              ? t("batchLecturerChooseGroup")
              : t("batchPlatformLecturerHint")
          }
        >
          <select
            id={id}
            value={retained ? selected.account_id : (current?.id ?? "")}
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
            {retained && (
              <option value={selected.account_id} disabled>
                {selected.display_name}
              </option>
            )}
            {accounts.map(({ id, display_name }) => (
              <option key={id} value={id}>
                {nameCounts.get(display_name) === 1
                  ? display_name
                  : t("batchLecturerDuplicateName", {
                      name: display_name,
                      id: id.slice(-8),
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
            onClick={() =>
              current &&
              onSelect({
                account_id: current.id,
                display_name: current.display_name,
              })
            }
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
            onClick={() => void candidates.refetch()}
          >
            {t("batchRetryLecturerRoster")}
          </Button>
        </Notice>
      )}
      {!locked && !accounts.length && (
        <p>{t("batchMarketplaceLecturerEmpty")}</p>
      )}
    </div>
  );
}
