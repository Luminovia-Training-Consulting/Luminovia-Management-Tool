/** Direct account creation uses the privileged Edge facade after current role reservation. */
import { useState } from "react";
import { z } from "zod";
import { useRequestKey } from "../../lib/request-key";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Link } from "react-router-dom";
import { requireOnline, useOnline } from "../../lib/online";
import { Button } from "../../components/ui/button";
import { Field, Notice } from "../../components/common";
import { ParticipantPlacementFields } from "../operations/participant-placement-fields";
import { emptyParticipantPlacement } from "../operations/company-participant-schema";
import { accountRequest, type AccountRoleCapability } from "./api";
import {
  newAccountOrganisation,
  useAccountOrganisation,
} from "./account-organisation-model";
import { AccountOrganisationField } from "./account-organisation";
import "./i18n";

const accountCreationReceipt = z.object({
  status: z.literal("created"),
  creation_id: z.uuid(),
  user_id: z.uuid(),
  access_email: z.enum(["requested", "failed"]).optional(),
});

/** Explain actionable server responses without exposing internal failure details. */
function creationErrorKey(error: unknown) {
  switch (error instanceof Error ? error.message : null) {
    case "organisation_create_failed":
      return "newOrganisationError";
    case "creation_in_progress":
      return "creationInProgress";
    case "creation_unconfirmed":
      return "creationUnconfirmed";
    case "permission_required":
      return "creationPermissionRequired";
    case "invalid_request":
      return "creationInvalid";
    case "creation_disabled":
    case "service_unavailable":
      return "creationUnavailable";
    default:
      return "createError";
  }
}

/** Create one account through the caller-authorized facade; password input is transient and never retained after confirmation. */
export function CreateAccountForm({
  actor,
  roles,
  canLinkOrganisations,
  canCreateOrganisations = false,
  initialCompany,
  onBusyChange,
}: {
  actor: string;
  roles: AccountRoleCapability[];
  canLinkOrganisations: boolean;
  canCreateOrganisations?: boolean;
  initialCompany?: string;
  onBusyChange?: (busy: boolean) => void;
}) {
  const { t } = useTranslation("accounts");
  const common = useTranslation().t;
  const online = useOnline();
  const cache = useQueryClient();
  const available = roles.filter(
    (entry) =>
      entry.assignable &&
      entry.role !== "owner" &&
      (entry.role !== "client" || canLinkOrganisations),
  );
  const [email, setEmail] = useState("");
  const [name, setName] = useState("");
  const [password, setPassword] = useState("");
  const validInitialPassword =
    password.length >= 8 &&
    password.length <= 128 &&
    /[A-Z]/.test(password) &&
    /[a-z]/.test(password) &&
    /[0-9]/.test(password) &&
    /[!@#$%^&*()_+\-=[\]{}|;:,.<>?/]/.test(password);
  const [role, setRole] = useState(initialCompany ? "client" : "");
  const [organisation, setOrganisation] = useState(
    initialCompany?.toLowerCase() ?? "",
  );
  const [organisationName, setOrganisationName] = useState("");
  const {
    resolve: resolveOrganisation,
    createdName,
    organisations,
    valid: validOrganisationSelection,
  } = useAccountOrganisation(actor, role === "client" && canLinkOrganisations);
  const validOrganisation = validOrganisationSelection(
    organisation,
    organisationName,
    canCreateOrganisations,
  );
  const [placement, setPlacement] = useState(emptyParticipantPlacement);
  const request = useRequestKey();
  const create = useMutation({
    mutationFn: async () => {
      requireOnline();
      const values = {
        email: email.trim(),
        display_name: name.trim(),
        password,
        role,
        organisation_id:
          role === "client"
            ? await resolveOrganisation(
                organisation,
                organisationName,
                canCreateOrganisations,
              )
            : role === "participant"
              ? placement.organisation || null
              : null,
        ...(role === "participant" && placement.classId
          ? { class_id: placement.classId }
          : {}),
      };
      const receipt = accountCreationReceipt.safeParse(
        await accountRequest("users", "POST", {
          ...values,
          idempotency_key: request.forInput(JSON.stringify(values)),
        }),
      );
      if (!receipt.success) throw new Error("creation_unconfirmed");
      return receipt.data;
    },
    onMutate: () => onBusyChange?.(true),
    onSettled: () => onBusyChange?.(false),
    onError: (error) => {
      if (error instanceof Error && error.message === "creation_failed")
        request.clear();
    },
    onSuccess: async () => {
      setPassword("");
      request.clear();
      await cache.invalidateQueries({ queryKey: ["accounts", actor] });
      if (placement.organisation)
        void cache.invalidateQueries({
          queryKey: ["company-participants", actor, placement.organisation],
        });
    },
  });
  if (!available.length) return null;
  return (
    <form
      className="profile-form"
      onSubmit={(event) => {
        event.preventDefault();
        // Prevent a forged submit event from sending an invalid credential to the Edge handler.
        if (
          !online ||
          create.isPending ||
          !validInitialPassword ||
          !available.some((entry) => entry.role === role) ||
          (role === "client" && !validOrganisation)
        )
          return;
        create.mutate();
      }}
    >
      <Field id="create-account-name" label={common("displayName")}>
        <input
          id="create-account-name"
          required
          disabled={create.isPending}
          maxLength={120}
          value={name}
          onChange={(event) => {
            setName(event.target.value);
            create.reset();
          }}
        />
      </Field>
      <Field id="create-account-email" label={common("email")}>
        <input
          id="create-account-email"
          type="email"
          required
          disabled={create.isPending}
          maxLength={254}
          autoComplete="off"
          value={email}
          onChange={(event) => {
            setEmail(event.target.value);
            create.reset();
          }}
        />
      </Field>
      <Field id="create-account-role" label={t("role")}>
        <select
          id="create-account-role"
          required
          disabled={create.isPending}
          value={role}
          onChange={(event) => {
            setRole(event.target.value);
            setOrganisation("");
            setOrganisationName("");
            setPlacement(emptyParticipantPlacement);
            create.reset();
          }}
        >
          <option value="" disabled>
            {t("chooseRole")}
          </option>
          {available.map((entry) => (
            <option key={entry.role} value={entry.role}>
              {t(entry.role)}
            </option>
          ))}
        </select>
      </Field>
      {role === "client" && (
        <AccountOrganisationField
          organisations={organisations}
          selection={organisation}
          name={organisationName}
          canCreate={canCreateOrganisations}
          disabled={!online || create.isPending}
          change={(value) => {
            setOrganisation(value);
            if (value === newAccountOrganisation && !organisationName)
              setOrganisationName(name.trim());
            create.reset();
          }}
          changeName={(value) => {
            setOrganisationName(value);
            create.reset();
          }}
        />
      )}
      {role === "participant" && (
        <ParticipantPlacementFields
          actor={actor}
          value={placement}
          disabled={!online || create.isPending}
          change={(value) => {
            setPlacement(value);
            create.reset();
          }}
        />
      )}
      <Field id="create-account-password" label={t("initialPassword")}>
        <input
          id="create-account-password"
          type="password"
          required
          disabled={create.isPending}
          minLength={8}
          maxLength={128}
          autoComplete="new-password"
          value={password}
          onChange={(event) => {
            setPassword(event.target.value);
            create.reset();
          }}
        />
      </Field>
      <Button
        disabled={
          !online ||
          create.isPending ||
          !validInitialPassword ||
          !available.some((entry) => entry.role === role) ||
          (role === "client" && !validOrganisation)
        }
      >
        {t(create.isPending ? "creating" : "createTitle")}
      </Button>
      {createdName &&
        role === "client" &&
        organisation === newAccountOrganisation &&
        createdName === organisationName.trim() && (
          <Notice>{t("newOrganisationSaved", { name: createdName })}</Notice>
        )}
      {create.isError && (
        <Notice kind="error">{t(creationErrorKey(create.error))}</Notice>
      )}
      {create.data?.access_email === "failed" && (
        <Notice kind="error">{t("accessEmailFailed")}</Notice>
      )}
      {create.data?.access_email === "requested" && (
        <Notice>{t("accessEmailRequested")}</Notice>
      )}
      {create.data && (
        <Notice>
          {t("created")}{" "}
          <Link to={`/people/${create.data.user_id}`}>{t("openCreated")}</Link>
        </Notice>
      )}
    </form>
  );
}
