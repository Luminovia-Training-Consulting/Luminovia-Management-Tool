/**
 * Account directory and controlled role/activation changes. Load current permissions before
 * using the accounts API; a visible role selector or submitted user ID grants no authority.
 */
import { Link, useSearchParams } from "react-router-dom";
import { type ReactNode, useEffect, useId, useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { z } from "zod";
import { useAuth } from "../auth/auth-context";
import { PermanentDeleteAction } from "../deletions/deletions";
import {
  newAccountOrganisation,
  validAccountOrganisation,
} from "./account-organisation-model";
import { ParticipantPlacementFields } from "../operations/participant-placement-fields";
import { emptyParticipantPlacement } from "../operations/company-participant-schema";
import { LecturerCompensation } from "../commercial/lecturer-compensation";
import { ManagedExpertise } from "../admin/people";
import { MailDeliveryRecovery } from "../admin/mail-delivery-recovery";
import { InviteForm } from "../admin/invite";
import { commissionAccessQuery } from "../commercial/commission-api";
import { db } from "../../lib/supabase";
import { permissionsQuery, userRolesQuery } from "../../lib/queries";
import { requireOnline, useOnline } from "../../lib/online";
import { Button } from "../../components/ui/button";
import { Dialog } from "../../components/ui/dialog";
import {
  ErrorState,
  Field,
  Loading,
  Notice,
  PageHeading,
} from "../../components/common";
import {
  accountListQuery,
  accountMemberships,
  type AccountPerson,
  accountRequest,
  type AccountRole,
  accountOrganisationsQuery,
  accountRoleCatalogQuery,
} from "./api";
import { TakeoverExemption } from "./takeover-exemption";
import { ManagedProfileEditor } from "./managed-profile-editor";
import { useManagedProfileBusy } from "./managed-profile-api";
import { PersonContractAction } from "./person-contract-action";
import { AccountActivationAction } from "./account-activation-action";
import { AccountApiAccessPanel } from "./account-api-access";
import { ResendSetup } from "../people/resend-setup";
import "./i18n";
import "./accounts.css";

const ownEditableRoles: readonly AccountRole[] = [
  "admin",
  "management",
  "lecturer",
  "participant",
  "client",
];

/** Keep profile, expertise and API access within the selected account. */
function AccountProfileDialog({
  person,
  actorId,
  canVerify,
  canManageContracts,
  canManageExemptions,
  canManageApiAccess,
  companySettings,
  accessAction,
  close,
}: {
  person: AccountPerson;
  actorId: string;
  canVerify: boolean;
  canManageContracts: boolean;
  canManageExemptions: boolean;
  canManageApiAccess: boolean;
  companySettings?: ReactNode;
  accessAction?: ReactNode;
  close: () => void;
}) {
  const { t } = useTranslation("accounts");
  const [view, setView] = useState<"profile" | "expertise" | "api">("profile");
  const [apiBusy, setApiBusy] = useState(false);
  const [openedExpertise, setOpenedExpertise] = useState(false);
  const profileBusy = useManagedProfileBusy(actorId, person.id);
  const own = person.id === actorId;
  const canChangeActivation = !own && person.can_change_active;
  const showExpertise = canVerify && view === "expertise";
  const showApi = canManageApiAccess && view === "api";
  const detailsBusy = profileBusy || (showApi && apiBusy);
  return (
    <Dialog
      open
      closeDisabled={detailsBusy}
      onOpenChange={(open) => {
        if (!open) close();
      }}
      title={t("accountDetails")}
      wide={showApi}
      description={
        person.display_name
          ? `${person.display_name} · ${person.email}`
          : person.email
      }
    >
      {(canVerify || canManageApiAccess) && (
        <div
          className="page-actions"
          role="group"
          aria-label={t("accountDetails")}
        >
          <Button
            type="button"
            variant="navigation"
            disabled={detailsBusy}
            aria-pressed={!showExpertise && !showApi}
            onClick={() => setView("profile")}
          >
            {t("profileTab")}
          </Button>
          {canVerify && (
            <Button
              type="button"
              variant="navigation"
              disabled={detailsBusy}
              aria-pressed={showExpertise}
              onClick={() => {
                setOpenedExpertise(true);
                setView("expertise");
              }}
            >
              {t("expertiseTab")}
            </Button>
          )}
          {canManageApiAccess && (
            <Button
              type="button"
              variant="navigation"
              disabled={detailsBusy}
              aria-pressed={showApi}
              onClick={() => setView("api")}
            >
              {t("apiAccessTab")}
            </Button>
          )}
        </div>
      )}
      {!showApi &&
        (canManageContracts || accessAction || canChangeActivation) && (
          <fieldset
            className="page-actions account-profile-actions"
            disabled={profileBusy}
          >
            {accessAction}
            {person.can_resend_setup && (
              <ResendSetup key={person.id} account={person} />
            )}
            {canChangeActivation && (
              <AccountActivationAction
                actor={actorId}
                id={person.id}
                name={person.display_name || person.email}
                active={person.active}
              />
            )}
            {canManageContracts && (
              <PersonContractAction
                actor={actorId}
                id={person.id}
                name={person.display_name || person.email}
              />
            )}
          </fieldset>
        )}
      <div hidden={showExpertise || showApi}>
        {!own && person.can_change_active ? (
          <ManagedProfileEditor actor={actorId} id={person.id} close={close} />
        ) : (
          <Button asChild variant="secondary">
            <Link to={own ? "/profile" : `/people/${person.id}`}>
              {t(own ? "ownProfileExpertise" : "viewProfile")}
            </Link>
          </Button>
        )}
      </div>
      {!showExpertise &&
        !showApi &&
        canManageExemptions &&
        person.active &&
        person.roles.some(
          (role) => role === "lecturer" || role === "senior_lecturer",
        ) && <TakeoverExemption kind="lecturer" id={person.id} />}
      {!showApi && companySettings}
      {showApi && (
        <AccountApiAccessPanel
          actorId={actorId}
          userId={person.id}
          onBusyChange={setApiBusy}
        />
      )}
      {canVerify && openedExpertise && (
        <div hidden={!showExpertise}>
          {!own && <LecturerCompensation userId={person.id} />}
          <ManagedExpertise actorId={actorId} accountId={person.id} />
        </div>
      )}
    </Dialog>
  );
}

/** Keep search/page drafts and confirmed account changes scoped to the current actor. */
function AccountsDirectory({
  actorId,
  canAssign,
  canVerify,
  canManageContracts,
  canManageCompanies,
  canRecoverInvitations,
  canManageExemptions,
  canManageApiAccess,
}: {
  actorId: string;
  canAssign: boolean;
  canVerify: boolean;
  canManageContracts: boolean;
  canManageCompanies: boolean;
  canRecoverInvitations: boolean;
  canManageExemptions: boolean;
  canManageApiAccess: boolean;
}) {
  const { t } = useTranslation("accounts");
  const common = useTranslation().t;
  const online = useOnline();
  const cache = useQueryClient();
  const [params, setParams] = useSearchParams();
  const [search, setSearch] = useState((params.get("q") ?? "").slice(0, 120));
  const [appliedSearch, setAppliedSearch] = useState(search.trim());
  const [selectedProfile, setOpenAccount] = useState<AccountPerson | null>(
    null,
  );
  const [showFailures, setShowFailures] = useState(false);
  const [ownApiOpen, setOwnApiOpen] = useState(false);
  const [ownApiBusy, setOwnApiBusy] = useState(false);
  const requestedUser = z
    .uuid()
    .safeParse(params.get("user"))
    .data?.toLowerCase();
  const requestedCompany = params.get("company");
  const initialCompany =
    requestedCompany === "new"
      ? newAccountOrganisation
      : requestedCompany &&
          validAccountOrganisation(requestedCompany, "", false)
        ? requestedCompany
        : undefined;
  const [createOpen, setCreateOpen] = useState(false);
  const [createBusy, setCreateBusy] = useState(false);
  const [companyEntry, setCompanyEntry] = useState(initialCompany);

  const [offset, setOffset] = useState(0);
  const [selected, setSelected] = useState<AccountPerson | null>(null);
  const [roles, setRoles] = useState<AccountRole[]>([]);
  const [organisation, setOrganisation] = useState("");
  const [organisationSearch, setOrganisationSearch] = useState("");
  const [placement, setPlacement] = useState(emptyParticipantPlacement);
  const [confirm, setConfirm] = useState(false);
  const filter = search.trim();
  const searchPending = filter !== appliedSearch;
  useEffect(() => {
    if (!searchPending) return;
    const timer = setTimeout(() => {
      setAppliedSearch(filter);
      setOffset(0);
    }, 250);
    return () => clearTimeout(timer);
  }, [filter, searchPending]);
  const accounts = useQuery(
    accountListQuery(
      actorId,
      requestedUser ?? appliedSearch,
      requestedUser ? 0 : offset,
    ),
  );
  const accountPage =
    accounts.isError || (requestedUser && accounts.isPlaceholderData)
      ? undefined
      : accounts.data;
  const openAccount = requestedUser
    ? accountPage?.items.find(({ id }) => id === requestedUser)
    : selectedProfile
      ? (accountPage?.items.find(({ id }) => id === selectedProfile.id) ??
        selectedProfile)
      : null;
  function closeAccountDetails() {
    setOpenAccount(null);
    if (requestedUser) {
      const next = new URLSearchParams(params);
      next.delete("user");
      setParams(next, { replace: true });
    }
  }
  const paginationPending = searchPending || accounts.isPlaceholderData;
  const clientAccess = useQuery({
    ...commissionAccessQuery(actorId),
    enabled: canAssign,
  });
  const canLinkOrganisations = Boolean(
    clientAccess.data?.can_manage_client_memberships,
  );
  const companyEntryAllowed = Boolean(
    companyEntry &&
    canAssign &&
    canLinkOrganisations &&
    (companyEntry !== newAccountOrganisation || canManageCompanies),
  );
  function closeCreateAccount() {
    setCreateOpen(false);
    setCompanyEntry(undefined);
    if (params.has("company")) {
      const next = new URLSearchParams(params);
      next.delete("company");
      setParams(next, { replace: true });
    }
  }
  const catalog = useQuery({
    ...accountRoleCatalogQuery(actorId),
    enabled: canAssign,
  });
  const assignableRoles =
    catalog.data?.filter((entry) => entry.assignable) ?? [];
  const roleOptionId = useId();
  function accessAction(person: AccountPerson) {
    if (
      !canAssign ||
      !(person.id === actorId
        ? person.roles.includes("admin")
        : person.can_assign_roles)
    )
      return null;
    return (
      <Button
        variant="secondary"
        disabled={!catalog.isSuccess || !online || link.isPending}
        onClick={() => {
          closeAccountDetails();
          setSelected(person);
          setRoles(person.roles);
          setOrganisation("");
          setOrganisationSearch("");
          setPlacement(emptyParticipantPlacement);
          change.reset();
          roleRefresh.reset();
          link.reset();
        }}
      >
        {t(person.id === actorId ? "ownRoles" : "roles")}
      </Button>
    );
  }
  const ownRoles = selected?.id === actorId;
  const editingCompany = roles.includes("client");
  const addingCompanyRole =
    editingCompany && !selected?.roles.includes("client");
  const relinquishingAdmin =
    ownRoles && selected.roles.includes("admin") && !roles.includes("admin");
  const companyChange =
    editingCompany && organisation ? { organisation_id: organisation } : {};
  const profileCompany =
    openAccount?.active &&
    openAccount.roles.includes("client") &&
    (openAccount.can_assign_roles || openAccount.id === actorId)
      ? openAccount
      : null;
  const membershipTarget = profileCompany ?? (editingCompany ? selected : null);
  const organisations = useQuery({
    ...accountOrganisationsQuery(actorId),
    enabled: canLinkOrganisations && membershipTarget !== null,
  });
  const membership = useQuery({
    queryKey: ["account-memberships", actorId, membershipTarget?.id],
    enabled: canLinkOrganisations && membershipTarget !== null,
    queryFn: () => accountMemberships(membershipTarget!.id),
  });
  const change = useMutation({
    mutationFn: async () => {
      requireOnline();
      if (!selected) throw new Error("account_required");
      if (ownRoles) {
        const { data, error } = await db().rpc("set_account_roles_checked", {
          p_user_id: actorId,
          p_roles: roles,
          p_expected_roles: selected.roles,
          ...(companyChange.organisation_id
            ? { p_organisation_id: companyChange.organisation_id }
            : {}),
        });
        if (error) throw error;
        return data;
      }
      return await accountRequest(`users/${selected.id}/roles`, "PUT", {
        roles,
        expected_roles: selected.roles,
        ...companyChange,
        ...(roles.includes("participant") && placement.organisation
          ? {
              participant_placement: {
                organisation_id: placement.organisation,
                class_id: placement.classId || null,
              },
            }
          : {}),
      });
    },
    onSuccess: async () => {
      setConfirm(false);
      setSelected(null);
      await cache.invalidateQueries();
    },
  });
  const roleRefresh = useMutation({
    mutationFn: async (target: AccountPerson) => {
      requireOnline();
      const page = await cache.fetchQuery({
        ...accountListQuery(actorId, target.id, 0),
        staleTime: 0,
      });
      const latest = page.items.find(({ id }) => id === target.id);
      if (
        !latest ||
        !(latest.id === actorId
          ? latest.roles.includes("admin")
          : latest.can_assign_roles)
      )
        throw new Error("permission_required");
      return latest;
    },
    onSuccess: (latest, previous) => {
      setRoles((draft) => {
        const added = draft.filter((role) => !previous.roles.includes(role));
        const removed = previous.roles.filter((role) => !draft.includes(role));
        return [
          ...latest.roles.filter((role) => !removed.includes(role)),
          ...added.filter((role) => !latest.roles.includes(role)),
        ];
      });
      setSelected(latest);
      setConfirm(false);
      change.reset();
    },
  });
  const link = useMutation({
    mutationFn: async ({
      orgId,
      remove,
    }: {
      orgId: string;
      remove: boolean;
    }) => {
      requireOnline();
      if (!membershipTarget || !canLinkOrganisations)
        throw new Error("permission_required");
      return await accountRequest(
        `users/${membershipTarget.id}/organisations/${orgId}`,
        remove ? "DELETE" : "PUT",
      );
    },
    onSuccess: async (_receipt, { remove }) => {
      if (!remove && profileCompany) setOrganisation("");
      await cache.invalidateQueries({
        queryKey: ["account-memberships", actorId],
      });
    },
  });
  const ownChangeError =
    ownRoles &&
    change.error &&
    typeof change.error === "object" &&
    "message" in change.error
      ? change.error.message
      : undefined;
  const rolesConflict =
    change.error?.message === "account_access_conflict" ||
    (change.error && "code" in change.error && change.error.code === "PT409");
  const rolesBusy = change.isPending || roleRefresh.isPending;
  const changeErrorLabel = rolesConflict
    ? "rolesConflict"
    : ownChangeError === "Last active administrator protected"
      ? "lastAdminProtected"
      : ownChangeError ===
          "Complete or transfer active teaching assignments first"
        ? "activeTeachingProtected"
        : "error";

  const companyMembershipSettings = canLinkOrganisations &&
    membershipTarget && (
      <section>
        <h3>{t("organisation")}</h3>
        <p>{t("organisationHint")}</p>
        {!profileCompany && addingCompanyRole && (
          <Notice>{t("conversionOrganisation")}</Notice>
        )}
        {organisations.isPending || membership.isPending ? (
          <Loading />
        ) : organisations.isError || membership.isError ? (
          <ErrorState
            retry={() => {
              void organisations.refetch();
              void membership.refetch();
            }}
          />
        ) : (
          <>
            {membership.data.length === 0 && (
              <p>{t("noOrganisationMemberships")}</p>
            )}
            <ul>
              {membership.data.map((member) => (
                <li key={member.organisation_id}>
                  {organisations.data.find(
                    (org) => org.id === member.organisation_id,
                  )?.name ?? member.organisation_id}{" "}
                  <Button
                    variant="ghost"
                    disabled={!online || link.isPending}
                    onClick={() =>
                      link.mutate({
                        orgId: member.organisation_id,
                        remove: true,
                      })
                    }
                  >
                    {t("clientUnlink")}
                  </Button>
                </li>
              ))}
            </ul>
            {profileCompany && (
              <Field
                id="account-organisation-search"
                label={t("searchOrganisations")}
              >
                <input
                  type="search"
                  id="account-organisation-search"
                  value={organisationSearch}
                  onChange={(event) =>
                    setOrganisationSearch(event.target.value)
                  }
                />
              </Field>
            )}
            <Field id="account-organisation" label={t("organisation")}>
              <select
                id="account-organisation"
                value={organisation}
                onChange={(event) => setOrganisation(event.target.value)}
              >
                <option value="">{t("choose")}</option>
                {organisations.data
                  .filter(
                    (org) =>
                      !profileCompany ||
                      org.id === organisation ||
                      org.name
                        .toLocaleLowerCase()
                        .includes(
                          organisationSearch.trim().toLocaleLowerCase(),
                        ),
                  )
                  .map((org) => (
                    <option key={org.id} value={org.id}>
                      {org.name}
                    </option>
                  ))}
              </select>
            </Field>
            <Button
              variant="secondary"
              disabled={
                !online ||
                !organisation ||
                link.isPending ||
                !membershipTarget.roles.includes("client") ||
                membership.data.some(
                  (member) => member.organisation_id === organisation,
                )
              }
              onClick={() =>
                link.mutate({ orgId: organisation, remove: false })
              }
            >
              {t("clientLink")}
            </Button>
          </>
        )}
        {link.isSuccess && <Notice>{t("clientLinked")}</Notice>}
        {link.isError && <Notice kind="error">{t("error")}</Notice>}
      </section>
    );

  const editableRoles = ownRoles
    ? assignableRoles.filter(({ role }) => ownEditableRoles.includes(role))
    : assignableRoles;
  const fixedRoles = roles.filter(
    (role) => !editableRoles.some((entry) => entry.role === role),
  );

  return (
    <div className="section-stack account-directory">
      <section className="panel">
        <div className="account-directory-toolbar">
          <Field id="account-search" label={t("search")} hint={t("searchHint")}>
            <input
              id="account-search"
              type="search"
              maxLength={120}
              value={search}
              disabled={Boolean(requestedUser)}
              onChange={(event) => setSearch(event.target.value)}
            />
          </Field>
          {requestedUser && (
            <Button variant="secondary" onClick={closeAccountDetails}>
              {t("backToAccountSearch")}
            </Button>
          )}
          {canManageApiAccess && (
            <Button variant="secondary" onClick={() => setOwnApiOpen(true)}>
              {t("apiOwnAccess")}
            </Button>
          )}
          {canRecoverInvitations && (
            <Button
              variant="secondary"
              aria-expanded={showFailures}
              onClick={() => setShowFailures(!showFailures)}
            >
              {t("retryInvitations")}
            </Button>
          )}
          {canAssign && (
            <Button disabled={!online} onClick={() => setCreateOpen(true)}>
              {t("createTitle")}
            </Button>
          )}
        </div>
        {canRecoverInvitations && showFailures && (
          <MailDeliveryRecovery
            actor={actorId}
            readOnly={false}
            academy={false}
            invitationsOnly
          />
        )}
        <p className="account-directory-count">
          {accountPage && t("count", { count: accountPage.total })}
        </p>
      </section>
      <section
        className="panel"
        aria-busy={searchPending || accounts.isFetching}
      >
        {accounts.isPending && <Loading />}
        {accounts.isError && (
          <ErrorState retry={() => void accounts.refetch()} />
        )}
        {accountPage?.items.length === 0 && (
          <p className="empty-state">{t("searchEmpty")}</p>
        )}
        <ul className="account-list">
          {accountPage?.items.map((person) => (
            <li key={person.id}>
              <div>
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  className="account-name-button"
                  onClick={() => {
                    setOrganisation("");
                    setOrganisationSearch("");
                    link.reset();
                    setOpenAccount(person);
                  }}
                >
                  <strong>{person.display_name || person.email}</strong>
                </Button>
                <small>{person.email}</small>
                <small className="public-user-id">
                  {t("userId")}: <code>{person.luminovia_user_id}</code>
                </small>
                <span className="badge">
                  {t(person.active ? "active" : "inactive")}
                </span>
                <p>{person.roles.map((role) => t(role)).join(" · ")}</p>
              </div>
              <div className="account-list-actions">
                {person.id === actorId && (
                  <Button asChild variant="secondary">
                    <Link to="/profile/contracts">{t("ownContracts")}</Link>
                  </Button>
                )}
                {canManageCompanies && person.roles.includes("client") && (
                  <Button asChild variant="secondary">
                    <Link to="/admin/clients">{t("manageCompany")}</Link>
                  </Button>
                )}
                {accessAction(person)}
                {!paginationPending && person.can_resend_setup && (
                  <ResendSetup account={person} />
                )}
                {person.id !== actorId && person.can_change_active && (
                  <PermanentDeleteAction
                    kind="account"
                    id={person.id}
                    label={person.display_name || person.email}
                  />
                )}
              </div>
            </li>
          ))}
        </ul>
        <div className="form-actions">
          <Button
            variant="secondary"
            disabled={
              Boolean(requestedUser) ||
              !accountPage ||
              paginationPending ||
              offset === 0
            }
            onClick={() => setOffset(Math.max(0, offset - 25))}
          >
            {t("previous")}
          </Button>
          <Button
            variant="secondary"
            disabled={
              Boolean(requestedUser) ||
              !accountPage ||
              paginationPending ||
              offset + 25 >= accountPage.total
            }
            onClick={() => setOffset(offset + 25)}
          >
            {t("next")}
          </Button>
        </div>
        {change.isSuccess && <Notice>{t("saved")}</Notice>}
      </section>
      {catalog.isError && canAssign && (
        <ErrorState retry={() => void catalog.refetch()} />
      )}
      <Dialog
        open={canAssign && (createOpen || companyEntryAllowed)}
        wide
        closeDisabled={createBusy}
        onOpenChange={(open) => {
          if (!open) closeCreateAccount();
        }}
        title={t("createTitle")}
        description={t("inviteHint")}
      >
        <InviteForm
          key={companyEntryAllowed ? companyEntry : "invitation"}
          canAssignRoles={canAssign}
          canCreateOrganisations={canManageCompanies}
          initialCompany={companyEntryAllowed ? companyEntry : undefined}
          onBusyChange={setCreateBusy}
        />
      </Dialog>
      {canManageApiAccess && ownApiOpen && (
        <Dialog
          open
          closeDisabled={ownApiBusy}
          onOpenChange={setOwnApiOpen}
          title={t("apiOwnAccess")}
          description={t("apiConnectionHint")}
          wide
        >
          <AccountApiAccessPanel
            actorId={actorId}
            userId={actorId}
            onBusyChange={setOwnApiBusy}
          />
        </Dialog>
      )}
      {openAccount && (
        <AccountProfileDialog
          key={openAccount.id}
          person={openAccount}
          actorId={actorId}
          canManageExemptions={canManageExemptions}
          canManageApiAccess={canManageApiAccess}
          canVerify={
            canVerify &&
            openAccount.roles.some(
              (role) => role === "lecturer" || role === "senior_lecturer",
            )
          }
          canManageContracts={
            canManageContracts &&
            openAccount.roles.some(
              (role) =>
                role === "lecturer" ||
                role === "senior_lecturer" ||
                (role === "admin" && openAccount.can_assign_roles),
            )
          }
          companySettings={
            profileCompany ? companyMembershipSettings : undefined
          }
          accessAction={accessAction(openAccount)}
          close={() => {
            if (!link.isPending) closeAccountDetails();
          }}
        />
      )}
      <Dialog
        open={selected !== null}
        wide
        closeDisabled={rolesBusy || link.isPending}
        onOpenChange={(value) => {
          if (!value && !rolesBusy && !link.isPending) setSelected(null);
        }}
        title={t(ownRoles ? "ownRoles" : "roles")}
        description={selected?.display_name || selected?.email || ""}
      >
        <p>{t(ownRoles ? "ownRoleHint" : "roleHint")}</p>
        <fieldset className="account-roles">
          <legend>{t("role")}</legend>
          {editableRoles.map(({ role }) => {
            const id = `${roleOptionId}-${role}`;
            return (
              <label key={role} className="account-role-option">
                <input
                  type="checkbox"
                  checked={roles.includes(role)}
                  disabled={rolesBusy || link.isPending}
                  aria-labelledby={id}
                  aria-describedby={`${id}-scope`}
                  onChange={(event) => {
                    if (role === "participant" && !event.target.checked)
                      setPlacement(emptyParticipantPlacement);
                    setRoles((current) =>
                      event.target.checked
                        ? [...current, role]
                        : current.filter((item) => item !== role),
                    );
                  }}
                />
                <span>
                  <strong id={id}>{t(role)}</strong>
                  <small id={`${id}-scope`}>{t(`roleScope.${role}`)}</small>
                </span>
              </label>
            );
          })}
        </fieldset>
        {fixedRoles.length > 0 && (
          <p>
            {t("fixedRoles", {
              roles: fixedRoles.map((role) => t(role)).join(", "),
            })}
          </p>
        )}
        {!ownRoles && roles.includes("participant") && (
          <div className="profile-form">
            <ParticipantPlacementFields
              actor={actorId}
              value={placement}
              disabled={!online || confirm || rolesBusy || link.isPending}
              change={setPlacement}
            />
          </div>
        )}
        {editingCompany && !canLinkOrganisations && (
          <Notice>{t("organisationAdmin")}</Notice>
        )}
        {editingCompany && companyMembershipSettings}
        <Button
          disabled={
            !online ||
            !roles.length ||
            rolesBusy ||
            Boolean(rolesConflict) ||
            link.isPending ||
            (addingCompanyRole && (!canLinkOrganisations || !organisation))
          }
          onClick={() => setConfirm(true)}
        >
          {t("save")}
        </Button>
        {change.isError && !confirm && (
          <Notice kind="error">{t(changeErrorLabel)}</Notice>
        )}
        {rolesConflict && !confirm && selected && (
          <Button
            type="button"
            variant="secondary"
            disabled={!online || rolesBusy}
            onClick={() => roleRefresh.mutate(selected)}
          >
            {t("rolesReload")}
          </Button>
        )}
        {!rolesConflict && roleRefresh.isSuccess && (
          <Notice>{t("rolesReloaded")}</Notice>
        )}
        {roleRefresh.isError && !confirm && (
          <Notice kind="error">{t("rolesReloadFailed")}</Notice>
        )}
        {!ownRoles &&
          selected?.roles.some((role) =>
            ["lecturer", "senior_lecturer"].includes(role),
          ) && <LecturerCompensation userId={selected.id} />}
      </Dialog>
      <Dialog
        open={confirm && selected !== null}
        closeDisabled={rolesBusy}
        onOpenChange={(open) => {
          if (!open && !rolesBusy) setConfirm(false);
        }}
        title={t("confirm", {
          name: selected?.display_name || selected?.email,
        })}
        description={t("confirmHint")}
      >
        <p>{roles.map((role) => t(role)).join(" · ")}</p>
        {relinquishingAdmin && <Notice>{t("relinquishAdmin")}</Notice>}
        {companyChange.organisation_id && (
          <p>
            {t("organisation")} ·{" "}
            {organisations.data?.find(
              (item) => item.id === companyChange.organisation_id,
            )?.name ?? companyChange.organisation_id}
          </p>
        )}
        {change.isError && <Notice kind="error">{t(changeErrorLabel)}</Notice>}
        {roleRefresh.isError && (
          <Notice kind="error">{t("rolesReloadFailed")}</Notice>
        )}
        <div className="form-actions">
          <Button
            variant="secondary"
            disabled={rolesBusy}
            onClick={() => setConfirm(false)}
          >
            {common("cancel")}
          </Button>
          {rolesConflict && selected ? (
            <Button
              type="button"
              disabled={!online || rolesBusy}
              onClick={() => roleRefresh.mutate(selected)}
            >
              {t("rolesReload")}
            </Button>
          ) : (
            <Button
              disabled={!online || rolesBusy}
              onClick={() => change.mutate()}
            >
              {t("save")}
            </Button>
          )}
        </div>
      </Dialog>
    </div>
  );
}

/** Load current account capabilities before the directory and distinguish failed checks from missing permission. */
export function AccountsPage() {
  const { session } = useAuth();
  const { t } = useTranslation("accounts");
  const permissions = useQuery(permissionsQuery(session!.user.id));
  const roles = useQuery(userRolesQuery(session!.user.id));
  return (
    <>
      <PageHeading title={t("title")} description={t("hint")} />
      {permissions.isPending ? (
        <Loading />
      ) : permissions.isError ? (
        <ErrorState retry={() => void permissions.refetch()} />
      ) : !permissions.data.includes("users.manage") ? (
        <Notice>{t("denied")}</Notice>
      ) : (
        <AccountsDirectory
          key={session!.user.id}
          actorId={session!.user.id}
          canAssign={permissions.data.includes("users.roles.manage")}
          canManageExemptions={roles.data?.includes("admin") ?? false}
          canManageApiAccess={roles.isSuccess && roles.data.includes("admin")}
          canRecoverInvitations={
            permissions.data.includes("mail.settings.manage") &&
            permissions.data.includes("users.roles.manage")
          }
          canVerify={permissions.data.includes("qualifications.verify")}
          canManageContracts={permissions.data.includes("contracts.manage")}
          canManageCompanies={permissions.data.includes("organisations.manage")}
        />
      )}
    </>
  );
}
