/** Staff manage one company's current employee memberships without editing entire accounts here. */
import { useId, useState } from "react";
import {
  useInfiniteQuery,
  useMutation,
  useQueryClient,
} from "@tanstack/react-query";
import { Plus } from "lucide-react";
import { Link } from "react-router-dom";
import { useTranslation } from "react-i18next";
import {
  ErrorState,
  Loading,
  NextPageError,
  Notice,
} from "../../components/common";
import { Button } from "../../components/ui/button";
import { Dialog } from "../../components/ui/dialog";
import { isDatabasePermissionDenied } from "../../lib/database-errors";
import { requireOnline, useOnline } from "../../lib/online";
import { accountRequest } from "../accounts/api";
import {
  companyEmployeeAccountsQuery,
  companyEmployeesKey,
  type CompanyEmployee,
} from "./company-employees-api";
import "./company-employees-i18n";
import "./company-employees.css";

/** Open existing account administration for creation and global settings. Revoke only the selected binding. */
export function CompanyEmployees({
  actor,
  company,
  companyName,
  archived,
}: {
  actor: string;
  company: string;
  companyName: string;
  archived: boolean;
}) {
  const { t } = useTranslation("companyEmployees");
  const { t: common } = useTranslation();
  const heading = useId();
  const [headingFocus, setHeadingFocus] = useState<HTMLHeadingElement | null>(
    null,
  );
  const online = useOnline();
  const cache = useQueryClient();
  const [picked, setPicked] = useState<CompanyEmployee>();
  const [removed, setRemoved] = useState(false);
  const roster = useInfiniteQuery({
    ...companyEmployeeAccountsQuery(actor, company),
    enabled: online,
  });
  const remove = useMutation({
    mutationFn: async (target: CompanyEmployee) => {
      requireOnline();
      return accountRequest(
        `users/${target.id}/organisations/${company}`,
        "DELETE",
      );
    },
    onSuccess: async () => {
      setRemoved(true);
      setPicked(undefined);
      await Promise.all([
        cache.invalidateQueries({
          queryKey: companyEmployeesKey(actor, company),
        }),
        cache.invalidateQueries({ queryKey: ["account-memberships", actor] }),
      ]);
    },
  });
  const entries = roster.data?.pages.flatMap((page) => page.items) ?? [];
  const pending = roster.isPending || !roster.isFetchedAfterMount;
  if (isDatabasePermissionDenied(roster.error)) return null;
  return (
    <section
      className="company-detail-group company-employees"
      aria-labelledby={heading}
    >
      <header className="section-heading">
        <h3 id={heading} ref={setHeadingFocus} tabIndex={-1}>
          {t("title")}
        </h3>
        {!archived && online && (
          <Button asChild variant="secondary">
            <Link to={`/admin/accounts?company=${company}`}>
              <Plus size={16} aria-hidden="true" /> {t("add")}
            </Link>
          </Button>
        )}
      </header>
      <p className="muted">{t("intro")}</p>
      {!online ? (
        <Notice>{t("offline")}</Notice>
      ) : roster.isError && !roster.isFetchNextPageError ? (
        <ErrorState retry={() => void roster.refetch()} />
      ) : pending ? (
        <Loading />
      ) : entries.length ? (
        <ul className="company-employee-list">
          {entries.map((person) => (
            <li key={person.id} className="panel company-employee">
              <div>
                <strong>{person.display_name}</strong>
                {person.email && <p className="muted">{person.email}</p>}
              </div>
              <span
                className="badge"
                data-tone={person.active ? "mint" : "amber"}
              >
                {t(person.active ? "active" : "suspended")}
              </span>
              {person.can_manage && (
                <div className="company-employee-actions">
                  <Button asChild variant="secondary">
                    <Link
                      to={`/admin/accounts?user=${person.id}`}
                      aria-label={t("settingsFor", {
                        name: person.display_name,
                      })}
                    >
                      {t("settings")}
                    </Link>
                  </Button>
                  <Button
                    type="button"
                    variant="ghost"
                    onClick={() => {
                      remove.reset();
                      setRemoved(false);
                      setPicked(person);
                    }}
                    aria-label={t("removeFor", { name: person.display_name })}
                  >
                    {t("remove")}
                  </Button>
                </div>
              )}
            </li>
          ))}
        </ul>
      ) : (
        <p>{t("empty")}</p>
      )}
      {online && roster.isFetchNextPageError && (
        <NextPageError retry={() => void roster.fetchNextPage()} />
      )}
      {online && roster.hasNextPage && !roster.isFetchNextPageError && (
        <Button
          type="button"
          variant="secondary"
          disabled={roster.isFetchingNextPage}
          onClick={() => void roster.fetchNextPage()}
        >
          {t("more")}
        </Button>
      )}
      {remove.isSuccess && <Notice>{t("removed")}</Notice>}
      <Dialog
        open={Boolean(picked)}
        onOpenChange={(open) => {
          if (!open) setPicked(undefined);
        }}
        title={t("remove")}
        closeDisabled={remove.isPending}
        returnFocusTo={removed ? headingFocus : undefined}
        description={
          picked
            ? t("confirm", { name: picked.display_name, company: companyName })
            : ""
        }
      >
        {picked && (
          <>
            {remove.isError && <Notice kind="error">{t("failed")}</Notice>}
            <div className="dialog-actions">
              <Button
                type="button"
                variant="secondary"
                disabled={remove.isPending}
                onClick={() => setPicked(undefined)}
              >
                {common("cancel")}
              </Button>
              <Button
                type="button"
                variant="danger"
                disabled={!online || remove.isPending}
                onClick={() => remove.mutate(picked)}
              >
                {t("remove")}
              </Button>
            </div>
          </>
        )}
      </Dialog>
    </section>
  );
}
