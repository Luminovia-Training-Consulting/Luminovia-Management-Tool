/** Scope the shared class and participant workflows to a verified company choice. */
import { lazy, Suspense, useEffect, useId, useRef, useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import {
  Link,
  useLocation,
  useNavigate,
  useSearchParams,
} from "react-router-dom";
import { ErrorState, Field, Loading, Notice } from "../../components/common";
import { Button } from "../../components/ui/button";
import { useOnline } from "../../lib/online";
import { accountOrganisationsQuery } from "../accounts/api";
import {
  companyClassDirectoryQuery,
  unassignedClassFilter,
} from "./company-class-directory-api";
import { CompanyDispatchEditor } from "./company-dispatch-settings";
import { CompanyLmsActivation } from "./company-lms-activation";
import { companyLmsMemberContextQuery } from "./company-lms-member-context";
import { CompanyParticipantsPanel } from "./company-participants";
import {
  companyParticipantAccessQuery,
  companyParticipantsQuery,
  matchesCompanyParticipant,
  setCompanyParticipantClass,
} from "./company-participant-roster-api";
import "./company-lms-i18n";
import "./clients.css";

const InstructorRatings = lazy(() =>
  import("../learning/instructor-ratings").then((module) => ({
    default: module.InstructorRatings,
  })),
);

const rosterAnchor = "#company-class-roster";

/** Staff links carry an explicit company. Members recover their company from live access. */
function companyLmsLink(
  view: "classes" | "participants",
  company: string | undefined,
  classId?: string | null,
) {
  const params = new URLSearchParams({ view });
  if (company) params.set("company", company);
  if (classId) params.set("class", classId);
  return `/lms?${params}`;
}

/** Each switch remounts the tenant-bound form so a pending choice cannot move across companies. */
export function CompanyLmsDirectory({
  actor,
  view,
  manageOrganisations,
  canManageParticipants = true,
}: {
  actor: string;
  view: "classes" | "participants" | "ratings";
  manageOrganisations: boolean;
  canManageParticipants?: boolean;
}) {
  const { t } = useTranslation("companyLms");
  const online = useOnline();
  const field = useId();
  const [params, setParams] = useSearchParams();
  const { hash, pathname, search, state } = useLocation();
  const navigate = useNavigate();
  const classId = params.get("class");
  const memberContext = useQuery({
    ...companyLmsMemberContextQuery(actor),
    enabled: online && !manageOrganisations,
  });
  const staffCompanies = useQuery({
    ...accountOrganisationsQuery(actor),
    enabled: online && manageOrganisations,
  });
  const staffDirectory = staffCompanies.data ?? [];
  const memberCompany =
    memberContext.data?.state === "company"
      ? memberContext.data.company
      : undefined;
  const memberReady =
    !manageOrganisations &&
    online &&
    memberContext.isSuccess &&
    memberContext.isFetchedAfterMount;
  const legacyCompanyIds = params.getAll("company");
  const needsCanonicalUrl = memberReady && legacyCompanyIds.length > 0;
  const staleCompanyLink =
    needsCanonicalUrl &&
    legacyCompanyIds.some((id) => id !== memberCompany?.id);

  // The client's company comes exclusively from current server access. Resolve
  // old links before mounting any company/class widgets. A foreign company on a
  // bookmark also invalidates the dependent class and invitation context.
  useEffect(() => {
    if (!needsCanonicalUrl) return;
    const canonical = new URLSearchParams(search);
    canonical.delete("company");
    if (staleCompanyLink) {
      canonical.delete("class");
      canonical.delete("action");
    }
    void navigate(
      {
        pathname,
        search: canonical.toString(),
        hash: staleCompanyLink && hash === rosterAnchor ? "" : hash,
      },
      { replace: true, state, preventScrollReset: true },
    );
  }, [
    hash,
    navigate,
    needsCanonicalUrl,
    pathname,
    search,
    staleCompanyLink,
    state,
  ]);

  if (!online) return <Notice>{t("offline")}</Notice>;
  const directory = manageOrganisations ? staffCompanies : memberContext;
  if (directory.isError)
    return <ErrorState retry={() => void directory.refetch()} />;
  if (
    directory.isPending ||
    (!manageOrganisations && (!memberReady || needsCanonicalUrl))
  )
    return <Loading />;
  if (!manageOrganisations && !memberCompany)
    return (
      <Notice>
        {t(
          memberContext.data?.state === "ambiguous"
            ? "ambiguousCompany"
            : "noCompanies",
        )}
      </Notice>
    );
  if (manageOrganisations && !staffDirectory.length)
    return <Notice>{t("noCompanies")}</Notice>;
  const requested = params.get("company");
  const selected = manageOrganisations
    ? requested === null && staffDirectory.length === 1
      ? staffDirectory[0]
      : staffDirectory.find(({ id }) => id === requested)
    : memberCompany;
  const staffCompanyId = manageOrganisations ? selected?.id : undefined;

  function chooseOrganisation(value: string) {
    setParams((previous) => {
      const next = new URLSearchParams(previous);
      if (value) next.set("company", value);
      else next.delete("company");
      next.delete("class");
      next.delete("action");
      return next;
    });
  }
  function chooseClass(value: string) {
    setParams((previous) => {
      const next = new URLSearchParams(previous);
      if (value) next.set("class", value);
      else next.delete("class");
      next.delete("action");
      return next;
    });
  }
  return (
    <section
      className="panel section-stack"
      aria-labelledby={field + "-heading"}
    >
      <h2 id={field + "-heading"}>{t(view)}</h2>
      {manageOrganisations ? (
        <Field id={field} label={t("company")}>
          <select
            value={selected?.id ?? ""}
            onChange={(event) => chooseOrganisation(event.currentTarget.value)}
          >
            <option value="">{t("chooseCompany")}</option>
            {staffDirectory.map((company) => (
              <option key={company.id} value={company.id}>
                {company.name}
              </option>
            ))}
          </select>
        </Field>
      ) : (
        selected && (
          <p className="muted">
            {t("companyContext", { name: selected.name })}
          </p>
        )
      )}
      {selected ? (
        <div key={actor + selected.id} className="section-stack">
          <CompanyLmsActivation
            actor={actor}
            organisationId={selected.id}
            name={selected.name}
            statusOnly
          />
          {(view === "participants" ||
            (view === "classes" && canManageParticipants)) && (
            <nav
              aria-label={t("companyContext", { name: selected.name })}
              className="company-lms-links company-sections"
            >
              <span className="badge" aria-current="page">
                {t(view === "classes" ? "classesShort" : "participantsShort")}
              </span>
              <Button asChild variant="secondary">
                <Link
                  to={companyLmsLink(
                    view === "classes" ? "participants" : "classes",
                    staffCompanyId,
                    classId !== unassignedClassFilter ? classId : null,
                  )}
                >
                  {t(view === "classes" ? "openParticipants" : "openClasses")}
                </Link>
              </Button>
            </nav>
          )}
          {view === "ratings" ? (
            <Suspense fallback={<Loading />}>
              <InstructorRatings actor={actor} organisationId={selected.id} />
            </Suspense>
          ) : view === "participants" ? (
            <CompanyLmsParticipants
              actor={actor}
              organisation={selected.id}
              staffCompanyId={staffCompanyId}
              classId={classId}
              chooseClass={chooseClass}
              focusInvitation={params.get("action") === "invite"}
            />
          ) : (
            <>
              <CompanyDispatchEditor
                actor={actor}
                organisationId={selected.id}
                classesOnly
                rosterLink={
                  canManageParticipants
                    ? (entry) =>
                        companyLmsLink("classes", staffCompanyId, entry) +
                        rosterAnchor
                    : undefined
                }
              />
              {canManageParticipants && (
                <CompanyClassRoster
                  actor={actor}
                  organisation={selected.id}
                  staffCompanyId={staffCompanyId}
                  classId={classId}
                  chooseClass={chooseClass}
                  focusHeading={hash === rosterAnchor}
                />
              )}
            </>
          )}
        </div>
      ) : (
        <p className="muted">{t("companyPrompt")}</p>
      )}
    </section>
  );
}

function CompanyLmsParticipants({
  actor,
  organisation,
  staffCompanyId,
  classId,
  chooseClass,
  focusInvitation,
}: {
  actor: string;
  organisation: string;
  staffCompanyId?: string;
  classId: string | null;
  chooseClass: (classId: string) => void;
  focusInvitation: boolean;
}) {
  const { t } = useTranslation("companyLms");
  const directory = useQuery(companyClassDirectoryQuery(actor, organisation));
  const classScoped = classId && classId !== unassignedClassFilter;
  if (classScoped) {
    if (directory.isError)
      return <ErrorState retry={() => void directory.refetch()} />;
    if (directory.isPending) return <Loading />;
    if (!directory.data.classes.some((entry) => entry.id === classId))
      return (
        <Notice>
          {t("classUnavailable")}{" "}
          <Link
            className="text-link"
            to={companyLmsLink("participants", staffCompanyId)}
          >
            {t("openParticipants")}
          </Link>
        </Notice>
      );
  }
  return (
    <CompanyParticipantsPanel
      actor={actor}
      organisationId={organisation}
      initialClassId={classScoped ? classId : undefined}
      classFilter={{
        available: directory.data?.classes ?? [],
        value: classId ?? "",
        change: chooseClass,
      }}
      focusInvitation={focusInvitation}
      quickActions
    />
  );
}

/** Pair a selected class and a current member of the same organisation using the membership revision. */
function CompanyClassRoster({
  actor,
  organisation,
  staffCompanyId,
  classId,
  chooseClass,
  focusHeading,
}: {
  actor: string;
  organisation: string;
  staffCompanyId?: string;
  classId: string | null;
  chooseClass: (classId: string) => void;
  focusHeading: boolean;
}) {
  const { t } = useTranslation("companyLms");
  const id = useId();
  const heading = useRef<HTMLHeadingElement>(null);
  const [candidateSearch, setCandidateSearch] = useState("");
  const [candidate, chooseCandidate] = useState<{
    classId: string;
    id: string;
    version: number;
  }>();
  const cache = useQueryClient();
  const classes = useQuery(companyClassDirectoryQuery(actor, organisation));
  const access = useQuery(companyParticipantAccessQuery(actor, organisation));
  const active =
    classes.isSuccess &&
    classes.data.classes.find((entry) => entry.id === classId);
  const canFocus = Boolean(active && access.data?.standard_enabled);
  useEffect(() => {
    if (canFocus && focusHeading) heading.current?.focus();
  }, [canFocus, classId, focusHeading]);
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
      roster: string;
    }) =>
      setCompanyParticipantClass(
        organisation,
        edit.user,
        edit.target,
        edit.version,
      ),
    onSuccess: (_result, edit) => {
      chooseCandidate((current) =>
        current?.classId === edit.roster ? undefined : current,
      );
      setCandidateSearch("");
    },
    onSettled: async () => {
      await cache.invalidateQueries({ queryKey: rosterOptions.queryKey });
    },
  });
  const selected = roster.data?.find(
    (row) =>
      row.user_id === candidate?.id &&
      classId === candidate.classId &&
      row.version === candidate.version &&
      row.class_id !== classId,
  );
  const term = candidateSearch.trim().toLowerCase();
  const candidates =
    roster.data?.filter(
      (person) =>
        person.class_id !== classId && matchesCompanyParticipant(person, term),
    ) ?? [];
  const currentMutation = mutation.variables?.roster === classId;
  if (classes.isError)
    return <ErrorState retry={() => void classes.refetch()} />;
  if (access.isError) return <ErrorState retry={() => void access.refetch()} />;
  if (classes.isPending || access.isPending) return <Loading />;
  if (!access.data.standard_enabled || !classes.data.classes.length)
    return null;
  return (
    <section
      id="company-class-roster"
      className="section-stack company-class-roster"
      aria-labelledby={id + "-heading"}
    >
      <h3 ref={heading} id={id + "-heading"} tabIndex={-1}>
        {active ? t("rosterFor", { name: active.name }) : t("rosterTitle")}
      </h3>
      <Field id={id} label={t("classRoster")}>
        <select
          id={id}
          value={active ? active.id : ""}
          disabled={mutation.isPending}
          onChange={(event) => chooseClass(event.target.value)}
        >
          <option value="">{t("chooseClass")}</option>
          {classes.data.classes.map((entry) => (
            <option key={entry.id} value={entry.id}>
              {entry.name}
            </option>
          ))}
        </select>
      </Field>
      {classId && !active && <Notice>{t("classUnavailable")}</Notice>}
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
                        onClick={() => {
                          // This row may leave the roster after confirmation.
                          heading.current?.focus();
                          mutation.mutate({
                            user: person.user_id,
                            target: null,
                            version: person.version,
                            roster: active.id,
                          });
                        }}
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
                    target: active.id,
                    version: selected.version,
                    roster: active.id,
                  });
              }}
            >
              {roster.data.some((person) => person.class_id !== classId) && (
                <Field id={id + "-person-search"} label={t("searchCandidates")}>
                  <input
                    type="search"
                    value={candidateSearch}
                    disabled={mutation.isPending}
                    onChange={(event) => {
                      setCandidateSearch(event.currentTarget.value);
                      chooseCandidate(undefined);
                      mutation.reset();
                    }}
                  />
                </Field>
              )}
              <Field id={id + "-person"} label={t("addPerson")}>
                <select
                  id={id + "-person"}
                  value={selected?.user_id ?? ""}
                  disabled={mutation.isPending}
                  onChange={(event) => {
                    const person = candidates.find(
                      (row) => row.user_id === event.target.value,
                    );
                    chooseCandidate(
                      person
                        ? {
                            classId: active.id,
                            id: person.user_id,
                            version: person.version,
                          }
                        : undefined,
                    );
                    mutation.reset();
                  }}
                >
                  <option value="">{t("choosePerson")}</option>
                  {candidates.map((person) => (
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
              {term && candidates.length === 0 && (
                <p className="muted" role="status">
                  {t("emptyCandidates")}
                </p>
              )}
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
            <div className="company-lms-links">
              <Link
                className="text-link"
                to={companyLmsLink("participants", staffCompanyId, active.id)}
              >
                {t("manageClassParticipants")}
              </Link>
              <Link
                className="text-link"
                to={
                  companyLmsLink("participants", staffCompanyId, active.id) +
                  "&action=invite"
                }
              >
                {t("inviteToClass")}
              </Link>
            </div>
            {currentMutation && mutation.isSuccess && (
              <p role="status">{t("saved")}</p>
            )}
            {currentMutation && mutation.isError && (
              <Notice kind="error">{t("failed")}</Notice>
            )}
          </>
        ))}
    </section>
  );
}
