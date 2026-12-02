/**
 * Validated invitation form with reusable request identity. An uncertain network outcome is not
 * a sent invitation; status and permitted roles follow the server contract.
 */
import { useRequestKey } from "../../lib/request-key";
import { useForm, useWatch } from "react-hook-form";
import { z } from "zod";
import { zodResolver } from "@hookform/resolvers/zod";
import { useMutation, useQuery } from "@tanstack/react-query";
import { FunctionsHttpError } from "@supabase/supabase-js";
import { useTranslation } from "react-i18next";
import { ErrorState, Field, Loading, Notice } from "../../components/common";
import { Button } from "../../components/ui/button";
import { requireOnline, useOnline } from "../../lib/online";
import { db } from "../../lib/supabase";
import {
  accountRequest,
  accountRoleCatalogQuery,
  accountRoles,
} from "../accounts/api";
import {
  newAccountOrganisation,
  useAccountOrganisation,
} from "../accounts/account-organisation-model";
import { AccountOrganisationField } from "../accounts/account-organisation";
import { useAuth } from "../auth/auth-context";
import { commissionAccessQuery } from "../commercial/commission-api";
import "../accounts/i18n";

/** Validate form input locally; the server independently enforces permissions, references and business-state constraints. */
const schema = z.object({
  email: z.string().trim().email().max(254),
  display_name: z.string().trim().max(120),
  role: z
    .union([z.literal(""), z.enum(accountRoles)])
    .pipe(z.enum(accountRoles)),
  organisation_id: z.string(),
  organisation_name: z.string().trim().max(200),
});
/** Derive form values from the validation schema so runtime input checks and TypeScript agree. */
type FormValues = z.input<typeof schema>;
type Values = z.output<typeof schema>;
/** Confirmed status values supported by the durable invitation/reservation protocol. */
const serverStatuses = [
  "sent",
  "already_sent",
  "in_progress",
  "throttled",
  "idempotency_conflict",
  "failed",
] as const;
/** Known delivery/local failures; an uncertain response must not claim that mail was sent. */
type ResultStatus =
  | (typeof serverStatuses)[number]
  | "permission_required"
  | "disabled"
  | "origin_denied"
  | "unavailable";
/** Bound the invitation result to known statuses instead of trusting arbitrary response data. */
type Result = { status: ResultStatus };
/** Normalized business input used to recognize the same invitation on retry. */
const signature = (values: Partial<FormValues>) =>
  JSON.stringify([
    values.email?.trim().toLowerCase() ?? "",
    values.display_name?.trim() ?? "",
    values.role ?? "lecturer",
    values.organisation_id ?? "",
    values.organisation_name?.trim() ?? "",
  ]);

/** Accept only known invitation statuses from response data; unknown responses cannot become success. */
function resultFrom(value: unknown): Result {
  if (!value || typeof value !== "object") return { status: "unavailable" };
  const data = value as Record<string, unknown>;
  if (
    typeof data.status === "string" &&
    serverStatuses.some((status) => status === data.status)
  )
    return { status: data.status as ResultStatus };
  if (
    data.error === "permission_required" ||
    data.error === "authentication_required"
  )
    return { status: "permission_required" };
  if (data.error === "invitations_disabled") return { status: "disabled" };
  if (data.error === "origin_not_allowed") return { status: "origin_denied" };
  return { status: "unavailable" };
}

/**
 * Validate invitation/role input, retain retry identity and show only confirmed delivery state.
 * The parent requires users.manage/users.invite; Edge and PostgreSQL repeat permission checks.
 */
export function InviteForm({
  allRoles = false,
  embedded = false,
  canAssignRoles = false,
  canCreateOrganisations = false,
}: {
  allRoles?: boolean;
  embedded?: boolean;
  canAssignRoles?: boolean;
  canCreateOrganisations?: boolean;
}) {
  const { t } = useTranslation();
  const { session } = useAuth();
  const actor = session?.user.id ?? "";
  const catalog = useQuery({
    ...accountRoleCatalogQuery(actor),
    enabled: allRoles && Boolean(actor),
  });
  const availableRoles =
    catalog.data?.filter(
      (entry) => entry.assignable && entry.role !== "owner",
    ) ?? [];
  const accountText = useTranslation("accounts").t;
  const online = useOnline();
  const retry = useRequestKey();
  const {
    register,
    control,
    handleSubmit,
    setValue,
    formState: { errors },
  } = useForm<FormValues, undefined, Values>({
    resolver: zodResolver(schema),
    defaultValues: {
      email: "",
      display_name: "",
      role: allRoles ? "" : "lecturer",
      organisation_id: "",
      organisation_name: "",
    },
  });
  const watched = useWatch({ control });
  const canCheckCompanyAccess = allRoles && canAssignRoles && Boolean(actor);
  const clientAccess = useQuery({
    ...commissionAccessQuery(actor),
    enabled: canCheckCompanyAccess && watched.role === "client",
  });
  // Only a company invitation depends on the current membership capability.
  const checkingCompanyAccess =
    canCheckCompanyAccess &&
    (clientAccess.isPending || clientAccess.isFetching);
  const canLinkOrganisations =
    canCheckCompanyAccess &&
    clientAccess.isSuccess &&
    !checkingCompanyAccess &&
    clientAccess.data?.can_manage_client_memberships === true;
  const {
    resolve: resolveOrganisation,
    createdName,
    organisations,
    valid: validOrganisationSelection,
  } = useAccountOrganisation(
    actor,
    watched.role === "client" && canLinkOrganisations,
  );
  const current = signature(watched);
  function canInvite(values: Partial<FormValues>) {
    if (
      allRoles &&
      (!catalog.isSuccess ||
        !availableRoles.some(({ role }) => role === values.role))
    )
      return false;
    return (
      values.role !== "client" ||
      (canLinkOrganisations &&
        validOrganisationSelection(
          values.organisation_id ?? "",
          values.organisation_name ?? "",
          canCreateOrganisations,
        ))
    );
  }
  const invitation = useMutation({
    mutationFn: async (values: Values): Promise<Result> => {
      requireOnline();
      const normalized = {
        email: values.email.trim().toLowerCase(),
        display_name: values.display_name.trim(),
        role: values.role,
        organisation_id:
          values.role === "client"
            ? await resolveOrganisation(
                values.organisation_id,
                values.organisation_name,
                canCreateOrganisations,
              )
            : "",
      };
      const next = signature(normalized);
      // Preserve the same key after network/HTTP failures. Only editing the intended
      // recipient or display name starts another request; the DB also deduplicates email.
      const requestId = retry.forInput(next);
      if (allRoles) {
        return resultFrom(
          await accountRequest("invitations", "POST", {
            ...normalized,
            organisation_id: normalized.organisation_id || null,
            idempotency_key: requestId,
          }),
        );
      }
      const { data, error } = await db().functions.invoke("invite-lecturer", {
        body: {
          email: normalized.email,
          display_name: normalized.display_name,
          idempotency_key: requestId,
        },
      });
      if (error) {
        if (error instanceof FunctionsHttpError) {
          try {
            return resultFrom(await error.context.clone().json());
          } catch {
            return { status: "unavailable" };
          }
        }
        return { status: "unavailable" };
      }
      return resultFrom(data);
    },
  });
  const sameRequest =
    invitation.variables !== undefined &&
    signature(invitation.variables) === current;
  const result = sameRequest ? invitation.data : undefined;
  const sent = result?.status === "sent" || result?.status === "already_sent";
  const title = allRoles ? accountText("invite") : t("inviteTitle");
  return (
    <form
      className={embedded ? "admin-form" : "panel admin-form"}
      aria-label={embedded ? title : undefined}
      noValidate
      onSubmit={handleSubmit((values) => {
        if (!online || invitation.isPending || !canInvite(values) || sent)
          return;
        invitation.mutate(values);
      })}
    >
      {!embedded && <h2>{title}</h2>}
      <p>{allRoles ? accountText("inviteHint") : t("inviteHint")}</p>
      <div className="form-row">
        <Field
          id="invite-email"
          label={t("email")}
          error={Boolean(errors.email)}
        >
          <input
            id="invite-email"
            type="email"
            autoComplete="email"
            required
            maxLength={254}
            disabled={invitation.isPending}
            {...register("email")}
          />
        </Field>
        <Field
          id="invite-display-name"
          label={t("displayName")}
          error={Boolean(errors.display_name)}
          hint={t("inviteNameHint")}
        >
          <input
            id="invite-display-name"
            autoComplete="name"
            maxLength={120}
            disabled={invitation.isPending}
            {...register("display_name")}
          />
        </Field>
      </div>
      {allRoles && (
        <>
          <Field id="invite-role" label={accountText("role")}>
            <select
              id="invite-role"
              required
              {...register("role")}
              disabled={
                invitation.isPending || catalog.isPending || catalog.isError
              }
            >
              <option value="" disabled>
                {accountText("chooseRole")}
              </option>
              {availableRoles.map(({ role }) => (
                <option value={role} key={role}>
                  {accountText(role)}
                </option>
              ))}
            </select>
          </Field>
          {catalog.isError && (
            <ErrorState retry={() => void catalog.refetch()} />
          )}
          {watched.role === "client" &&
            !canLinkOrganisations &&
            (checkingCompanyAccess ? (
              <Loading />
            ) : canCheckCompanyAccess && clientAccess.isError ? (
              <ErrorState retry={() => void clientAccess.refetch()} />
            ) : (
              <Notice>{accountText("organisationAdmin")}</Notice>
            ))}
          {watched.role === "client" && canLinkOrganisations && (
            <AccountOrganisationField
              organisations={organisations}
              selection={watched.organisation_id ?? ""}
              name={watched.organisation_name ?? ""}
              canCreate={canCreateOrganisations}
              disabled={!online || invitation.isPending}
              change={(value) => {
                setValue("organisation_id", value);
                if (
                  value === newAccountOrganisation &&
                  !watched.organisation_name
                )
                  setValue(
                    "organisation_name",
                    watched.display_name?.trim() ?? "",
                  );
              }}
              changeName={(value) => setValue("organisation_name", value)}
            />
          )}
        </>
      )}
      <Button
        disabled={
          !online ||
          invitation.isPending ||
          Boolean(sent) ||
          !canInvite(watched)
        }
      >
        {t(invitation.isPending ? "inviteSending" : "inviteSend")}
      </Button>
      {Object.keys(errors).length > 0 && (
        <Notice kind="error">{t("invalidForm")}</Notice>
      )}
      {createdName &&
        watched.role === "client" &&
        watched.organisation_id === newAccountOrganisation &&
        createdName === watched.organisation_name?.trim() && (
          <Notice>
            {accountText("newOrganisationSaved", { name: createdName })}
          </Notice>
        )}
      {result && (
        <Notice kind={sent ? "success" : "error"}>
          {allRoles && sent
            ? accountText(
                result.status === "sent" ? "invited" : "alreadyInvited",
              )
            : t(`invite_${result.status}`)}
        </Notice>
      )}
      {sameRequest && invitation.isError && (
        <Notice kind="error">
          {invitation.error.message === "organisation_create_failed"
            ? accountText("newOrganisationError")
            : t(online ? "invite_unavailable" : "offline")}
        </Notice>
      )}
    </form>
  );
}
