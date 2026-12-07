import { useId, useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Link, useSearchParams } from "react-router-dom";
import { ErrorState, Field, Loading, Notice } from "../../components/common";
import { Button } from "../../components/ui/button";
import { useOnline } from "../../lib/online";
import { accountMemberships, accountOrganisationsQuery } from "../accounts/api";
import { clientOrganisationsQuery } from "../commercial/commission-api";
import { companyClassDirectoryQuery } from "./company-class-directory-api";
import { CompanyDispatchEditor } from "./company-dispatch-settings";
import { CompanyParticipantsPanel } from "./company-participants";
import {
  companyParticipantAccessQuery,
  companyParticipantsQuery,
  setCompanyParticipantClass,
} from "./company-participant-roster-api";
import "./company-lms-i18n";

/** Each switch remounts the tenant-bound form so a pending choice cannot move across companies. */
export function CompanyLmsDirectory({
  actor,
  view,
  manageOrganisations,
  canManageParticipants = true,
}: {
  actor: string;
  view: "classes" | "participants";
  manageOrganisations: boolean;
  canManageParticipants?: boolean;
}) {
  const { t } = useTranslation("companyLms");
  const online = useOnline();
  const field = useId();
  const [params, setParams] = useSearchParams();
  const memberships = useQuery({
    queryKey: ["profile-company-memberships", actor],
    queryFn: () => accountMemberships(actor),
    enabled: online && !manageOrganisations,
    staleTime: 0,
    refetchOnMount: "always",
  });
  const memberCompanies = useQuery({
    ...clientOrganisationsQuery(
      actor,
      memberships.data?.map(({ organisation_id }) => organisation_id) ?? [],
    ),
    enabled: online && !manageOrganisations && memberships.isSuccess,
  });
  const staffCompanies = useQuery({
    ...accountOrganisationsQuery(actor),
    enabled: online && manageOrganisations,
  });
  const directory = manageOrganisations ? staffCompanies : memberCompanies;
  if (!online) return <Notice>{t("offline")}</Notice>;
  if (!manageOrganisations && memberships.isError)
    return <ErrorState retry={() => void memberships.refetch()} />;
  if (directory.isError)
    return <ErrorState retry={() => void directory.refetch()} />;
  if (
    directory.isPending ||
    (!manageOrganisations &&
      (!memberships.isFetchedAfterMount || memberships.isPending))
  )
    return <Loading />;
  const organisations = directory.data;
  if (!organisations.length) return null;
  const requested = params.get("company");
  const selected =
    requested === null && organisations.length === 1
      ? organisations[0]
      : organisations.find(({ id }) => id === requested);
  function chooseOrganisation(value: string) {
    setParams((previous) => {
      const next = new URLSearchParams(previous);
      if (value) next.set("company", value);
      else next.delete("company");
      next.delete("class");
      return next;
    });
  }
  return (
    <section
      className="panel section-stack"
      aria-labelledby={field + "-heading"}
    >
      <h2 id={field + "-heading"}>{t(view)}</h2>
      <Field id={field} label={t("company")}>
        <select
          id={field}
          value={selected?.id ?? ""}
          onChange={(event) => chooseOrganisation(event.target.value)}
        >
          <option value="">{t("chooseCompany")}</option>
          {organisations.map((company) => (
            <option key={company.id} value={company.id}>
              {company.name}
            </option>
          ))}
        </select>
      </Field>
      {selected &&
        (view === "participants" ? (
          <CompanyLmsParticipants
            key={actor + selected.id + (params.get("class") ?? "")}
            actor={actor}
            organisation={selected.id}
            classId={params.get("class")}
          />
        ) : (
          <div key={actor + selected.id} className="section-stack">
            {canManageParticipants && (
              <CompanyClassRoster actor={actor} organisation={selected.id} />
            )}
            <CompanyDispatchEditor
              actor={actor}
              organisationId={selected.id}
              classesOnly
            />
          </div>
        ))}
    </section>
  );
}

function CompanyLmsParticipants({
  actor,
  organisation,
  classId,
}: {
  actor: string;
  organisation: string;
  classId: string | null;
}) {
  const { t } = useTranslation("companyLms");
  const directory = useQuery({
    ...companyClassDirectoryQuery(actor, organisation),
    enabled: Boolean(classId),
  });
  if (classId) {
    if (directory.isError)
      return <ErrorState retry={() => void directory.refetch()} />;
    if (directory.isPending) return <Loading />;
    if (!directory.data.classes.some((entry) => entry.id === classId))
      return <Notice>{t("classUnavailable")}</Notice>;
  }
  return (
    <CompanyParticipantsPanel
      actor={actor}
      organisationId={organisation}
      initialClassId={classId ?? undefined}
    />
  );
}

/** Pair a selected class and a current member of the same organisation using the membership revision. */
function CompanyClassRoster({
  actor,
  organisation,
}: {
  actor: string;
  organisation: string;
}) {
  const { t } = useTranslation("companyLms");
  const id = useId();
  const [classId, chooseClass] = useState("");
  const [candidate, chooseCandidate] = useState<{
    id: string;
    version: number;
  }>();
  const cache = useQueryClient();
  const classes = useQuery(companyClassDirectoryQuery(actor, organisation));
  const access = useQuery(companyParticipantAccessQuery(actor, organisation));
  const active =
    classes.isSuccess &&
    classes.data.classes.find((entry) => entry.id === classId);
  const rosterOptions = companyParticipantsQuery(actor, organisation);
  const roster = useQuery({
    ...rosterOptions,
    enabled: Boolean(active && access.data?.standard_enabled),
  });
  const mutation = useMutation({
    mutationFn: (edit: {
      user: string;
      target: string | null;
      version: number;
    }) =>
      setCompanyParticipantClass(
        organisation,
        edit.user,
        edit.target,
        edit.version,
      ),
    onSuccess: () => chooseCandidate(undefined),
    onSettled: async () => {
      await cache.invalidateQueries({ queryKey: rosterOptions.queryKey });
    },
  });
  const selected = roster.data?.find(
    (row) =>
      row.user_id === candidate?.id &&
      row.version === candidate.version &&
      row.class_id !== classId,
  );
  if (classes.isError)
    return <ErrorState retry={() => void classes.refetch()} />;
  if (access.isError) return <ErrorState retry={() => void access.refetch()} />;
  if (classes.isPending || access.isPending) return <Loading />;
  if (!access.data.standard_enabled || !classes.data.classes.length)
    return null;
  return (
    <div className="section-stack">
      <Field id={id} label={t("classRoster")}>
        <select
          id={id}
          value={active ? classId : ""}
          disabled={mutation.isPending}
          onChange={(event) => {
            chooseClass(event.target.value);
            chooseCandidate(undefined);
            mutation.reset();
          }}
        >
          <option value="">{t("chooseClass")}</option>
          {classes.data.classes.map((entry) => (
            <option key={entry.id} value={entry.id}>
              {entry.name}
            </option>
          ))}
        </select>
      </Field>
      {active &&
        (roster.isError ? (
          <ErrorState retry={() => void roster.refetch()} />
        ) : roster.isPending ? (
          <Loading />
        ) : (
          <>
            {roster.data.some((person) => person.class_id === classId) ? (
              <ul className="section-stack">
                {roster.data
                  .filter((person) => person.class_id === classId)
                  .map((person) => (
                    <li className="section-heading" key={person.user_id}>
                      <strong>{person.display_name}</strong>
                      <Button
                        type="button"
                        variant="ghost"
                        disabled={mutation.isPending}
                        aria-label={t("removeName", {
                          name: person.display_name,
                        })}
                        onClick={() =>
                          mutation.mutate({
                            user: person.user_id,
                            target: null,
                            version: person.version,
                          })
                        }
                      >
                        {t("remove")}
                      </Button>
                    </li>
                  ))}
              </ul>
            ) : (
              <p>{t("emptyClass")}</p>
            )}
            <form
              className="form"
              onSubmit={(event) => {
                event.preventDefault();
                if (selected && !mutation.isPending)
                  mutation.mutate({
                    user: selected.user_id,
                    target: classId,
                    version: selected.version,
                  });
              }}
            >
              <Field id={id + "-person"} label={t("addPerson")}>
                <select
                  id={id + "-person"}
                  value={selected?.user_id ?? ""}
                  disabled={mutation.isPending}
                  onChange={(event) => {
                    const person = roster.data.find(
                      (row) => row.user_id === event.target.value,
                    );
                    chooseCandidate(
                      person
                        ? { id: person.user_id, version: person.version }
                        : undefined,
                    );
                    mutation.reset();
                  }}
                >
                  <option value="">{t("choosePerson")}</option>
                  {roster.data
                    .filter((person) => person.class_id !== classId)
                    .map((person) => (
                      <option value={person.user_id} key={person.user_id}>
                        {[
                          person.display_name,
                          person.luminovia_user_id,
                          person.class_name,
                        ]
                          .filter(Boolean)
                          .join(" · ")}
                      </option>
                    ))}
                </select>
              </Field>
              {selected?.class_name && (
                <p>
                  {t("changeClass", {
                    from: selected.class_name,
                    to: active.name,
                  })}
                </p>
              )}
              <div className="form-actions">
                <Button
                  type="submit"
                  disabled={!selected || mutation.isPending}
                >
                  {t("assign")}
                </Button>
              </div>
            </form>
            <Link
              className="text-link"
              to={`/lms?view=participants&company=${organisation}&class=${active.id}`}
            >
              {t("inviteToClass")}
            </Link>
            {mutation.isSuccess && <p role="status">{t("saved")}</p>}
            {mutation.isError && <Notice kind="error">{t("failed")}</Notice>}
          </>
        ))}
    </div>
  );
}
