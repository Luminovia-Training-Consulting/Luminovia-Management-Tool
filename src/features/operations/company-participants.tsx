/** Per-company participant invites, opaque User-ID link requests and membership removal. */
import { useRef, useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { accountRequest } from "../accounts/api";
import { Button } from "../../components/ui/button";
import { Dialog } from "../../components/ui/dialog";
import { ErrorState, Field, Loading, Notice } from "../../components/common";
import { useOnline } from "../../lib/online";
import { useRequestKey } from "../../lib/request-key";
import { db } from "../../lib/supabase";
import { CompanyParticipantDetails } from "./company-participant-detail";
import { CompanyParticipantHistory } from "./company-participant-history";
import { ParticipantClassPicker } from "./participant-placement-fields";
import type { CompanyParticipant } from "./company-participant-schema";
import {
  companyParticipantAccessQuery,
  companyParticipantsQuery,
} from "./company-participant-roster-api";
import "./i18n";

/** Give the caller only the participant directory and invitation controls for one selected company. */
export function CompanyParticipantsPanel({
  actor,
  organisationId,
  initialClassId,
  quickActions = false,
}: {
  actor: string;
  organisationId: string;
  initialClassId?: string;
  quickActions?: boolean;
}) {
  const { t } = useTranslation("operations");
  const online = useOnline();
  const cache = useQueryClient();
  const [participantSearch, setParticipantSearch] = useState("");
  const searchInput = useRef<HTMLInputElement>(null);
  const inviteName = useRef<HTMLInputElement>(null);
  const [userId, setUserId] = useState("");
  const [email, setEmail] = useState("");
  const [displayName, setDisplayName] = useState("");
  const [classId, setClassId] = useState(initialClassId ?? "");
  const invitationKey = useRequestKey();
  const [historyOpen, setHistoryOpen] = useState(false);
  const [detailsTarget, setDetailsTarget] = useState<{
    userId: string;
    trigger: HTMLButtonElement;
    assigning?: boolean;
  } | null>(null);
  const [removeTarget, setRemoveTarget] = useState<CompanyParticipant | null>(
    null,
  );
  const [notice, setNotice] = useState<
    "requested" | "invited" | "removed" | "failed" | null
  >(null);
  const refreshHistory = () =>
    cache.invalidateQueries({
      queryKey: ["company-participant-history", actor, organisationId],
    });
  const access = useQuery({
    ...companyParticipantAccessQuery(actor, organisationId),
    enabled: online && Boolean(organisationId),
  });
  const participants = useQuery({
    ...companyParticipantsQuery(actor, organisationId),
    enabled: online && access.data?.standard_enabled === true,
  });
  const requestLink = useMutation({
    mutationFn: async (value: string) => {
      if (!online) throw new Error("offline");
      const { error } = await db().rpc("request_company_participant_link", {
        p_organisation_id: organisationId,
        p_luminovia_user_id: value.trim(),
        p_request_id: crypto.randomUUID(),
      });
      if (error) throw error;
    },
    onSuccess: () => {
      setUserId("");
      setNotice("requested");
      void refreshHistory();
    },
    onError: () => setNotice("failed"),
  });
  const invite = useMutation({
    mutationFn: async () => {
      if (!online) throw new Error("offline");
      const invitation = {
        email: email.trim(),
        display_name: displayName.trim(),
        organisation_id: organisationId,
        ...(classId ? { class_id: classId } : {}),
      };
      return await accountRequest<{ status: "requested" }>(
        "company-participant-invitations",
        "POST",
        {
          ...invitation,
          idempotency_key: invitationKey.forInput(JSON.stringify(invitation)),
        },
      );
    },
    onSuccess: () => {
      setEmail("");
      setDisplayName("");
      setClassId(initialClassId ?? "");
      invitationKey.clear();
      setNotice("invited");
      void refreshHistory();
    },
    onError: () => setNotice("failed"),
  });
  const remove = useMutation({
    mutationFn: async (participant: CompanyParticipant) => {
      if (!online) throw new Error("offline");
      const { error } = await db().rpc("remove_company_participant", {
        p_organisation_id: organisationId,
        p_user_id: participant.user_id,
        p_expected_version: participant.version,
        p_request_id: crypto.randomUUID(),
      });
      if (error) throw error;
      return participant.user_id;
    },
    onSuccess: async () => {
      setRemoveTarget(null);
      setNotice("removed");
      await Promise.all([
        cache.invalidateQueries({
          queryKey: ["company-participants", actor, organisationId],
        }),
        refreshHistory(),
      ]);
    },
    onError: () => setNotice("failed"),
  });

  if (!online) return null;
  if (access.isPending) return <Loading />;
  if (access.isError) return <ErrorState retry={() => void access.refetch()} />;
  if (!access.data?.standard_enabled) return null;
  if (participants.isPending) return <Loading />;
  if (participants.isError)
    return <ErrorState retry={() => void participants.refetch()} />;
  const selected = participants.data.find(
    (row) => row.user_id === detailsTarget?.userId,
  );
  const term = participantSearch.trim().toLowerCase();
  const visibleParticipants = term
    ? participants.data.filter((row) =>
        [
          row.display_name,
          row.luminovia_user_id,
          row.company_reference,
          row.class_name,
        ].some((value) => value?.toLowerCase().includes(term)),
      )
    : participants.data;

  return (
    <section
      className="panel company-participants"
      aria-labelledby={`participants-${organisationId}`}
    >
      <h2 id={`participants-${organisationId}`}>{t("participants")}</h2>
      <p className="muted">{t("participantsHelp")}</p>
      <div className="company-lms-links">
        {quickActions && (
          <Button
            type="button"
            onClick={() => inviteName.current?.focus()}
            disabled={invite.isPending}
          >
            {t("participantNew")}
          </Button>
        )}
        <Button
          type="button"
          variant="secondary"
          onClick={() => setHistoryOpen(true)}
        >
          {t("participantHistory")}
        </Button>
      </div>
      {notice && (
        <Notice kind={notice === "failed" ? "error" : "success"}>
          {t(
            notice === "requested"
              ? "participantLinkRequested"
              : notice === "invited"
                ? "participantInviteRequested"
                : notice === "removed"
                  ? "participantRemoved"
                  : "participantOperationFailed",
          )}
        </Notice>
      )}
      <div className="company-participant-list">
        {!!participants.data.length && (
          <div className="company-participant-search">
            <Field
              id={`participant-search-${organisationId}`}
              label={t("participantSearch")}
            >
              <input
                ref={searchInput}
                type="search"
                value={participantSearch}
                onChange={(event) => setParticipantSearch(event.target.value)}
              />
            </Field>
            {participantSearch && (
              <Button
                type="button"
                variant="secondary"
                onClick={() => {
                  setParticipantSearch("");
                  searchInput.current?.focus();
                }}
              >
                {t("participantSearchClear")}
              </Button>
            )}
          </div>
        )}
        {visibleParticipants.length ? (
          visibleParticipants.map((participant) => (
            <article
              className="company-participant-row"
              aria-label={participant.display_name}
              key={participant.user_id}
            >
              <div>
                <strong>{participant.display_name}</strong>
                <small className="muted">{participant.luminovia_user_id}</small>
                {participant.company_reference && (
                  <p className="muted">
                    {t("participantCompanyReference")} ·{" "}
                    {participant.company_reference}
                  </p>
                )}
                {participant.class_name && (
                  <p className="muted">
                    {t("participantClass")} · {participant.class_name}
                  </p>
                )}
              </div>
              <div className="company-participant-row-actions">
                {quickActions && (
                  <Button
                    type="button"
                    variant="secondary"
                    aria-label={t("participantAssignFor", {
                      name: participant.display_name,
                    })}
                    onClick={(event) => {
                      setDetailsTarget({
                        userId: participant.user_id,
                        trigger: event.currentTarget,
                        assigning: true,
                      });
                    }}
                  >
                    {t("participantAssignCourses")}
                  </Button>
                )}
                <Button
                  type="button"
                  variant="secondary"
                  onClick={(event) => {
                    setDetailsTarget({
                      userId: participant.user_id,
                      trigger: event.currentTarget,
                    });
                  }}
                >
                  {t("participantOpenDetails")}
                </Button>
                <Button
                  type="button"
                  variant="ghost"
                  disabled={!online || remove.isPending}
                  onClick={() => setRemoveTarget(participant)}
                >
                  {t("removeParticipant")}
                </Button>
              </div>
            </article>
          ))
        ) : (
          <p className="muted" role="status">
            {t(
              participants.data.length
                ? "placementNoResults"
                : "participantListEmpty",
            )}
          </p>
        )}
      </div>
      <div className="company-participant-invitations">
        <form
          className="participant-link-form"
          onSubmit={(event) => {
            event.preventDefault();
            if (!online || requestLink.isPending || userId.trim().length < 1)
              return;
            setNotice(null);
            requestLink.mutate(userId);
          }}
        >
          <h3>{t("participantManageLink")}</h3>
          <Field
            id={`participant-user-id-${organisationId}`}
            label={t("participantUserId")}
          >
            <input
              id={`participant-user-id-${organisationId}`}
              value={userId}
              maxLength={32}
              autoComplete="off"
              disabled={!online || requestLink.isPending}
              onChange={(event) => setUserId(event.currentTarget.value)}
            />
          </Field>
          <Button
            type="submit"
            variant="secondary"
            disabled={
              !online || requestLink.isPending || userId.trim().length < 1
            }
          >
            {t("requestParticipantLink")}
          </Button>
        </form>
        <form
          className="participant-invite-form"
          onSubmit={(event) => {
            event.preventDefault();
            if (!online || invite.isPending) return;
            setNotice(null);
            invite.mutate();
          }}
        >
          <h3>{t("participantManageInvite")}</h3>
          <Field
            id={`participant-invite-name-${organisationId}`}
            label={t("participantInviteName")}
          >
            <input
              id={`participant-invite-name-${organisationId}`}
              ref={inviteName}
              value={displayName}
              maxLength={120}
              autoComplete="off"
              disabled={!online || invite.isPending}
              onChange={(event) => setDisplayName(event.currentTarget.value)}
              required
            />
          </Field>
          <Field
            id={`participant-invite-email-${organisationId}`}
            label={t("participantInviteEmail")}
          >
            <input
              id={`participant-invite-email-${organisationId}`}
              type="email"
              value={email}
              maxLength={254}
              autoComplete="off"
              disabled={!online || invite.isPending}
              onChange={(event) => setEmail(event.currentTarget.value)}
              required
            />
          </Field>
          <ParticipantClassPicker
            actor={actor}
            organisationId={organisationId}
            value={classId}
            disabled={!online || invite.isPending}
            change={setClassId}
          />
          <Button type="submit" disabled={!online || invite.isPending}>
            {t("inviteParticipant")}
          </Button>
        </form>
      </div>
      {selected && (
        <CompanyParticipantDetails
          key={`${actor}:${organisationId}:${selected.user_id}`}
          actor={actor}
          organisationId={organisationId}
          participant={selected}
          startWithCourseAssignment={detailsTarget?.assigning}
          returnFocusTo={detailsTarget?.trigger}
          onClose={() => setDetailsTarget(null)}
        />
      )}
      {historyOpen && (
        <CompanyParticipantHistory
          key={`${actor}:${organisationId}`}
          actor={actor}
          organisationId={organisationId}
          onClose={() => setHistoryOpen(false)}
        />
      )}
      <Dialog
        open={removeTarget !== null}
        onOpenChange={(open) => {
          if (!open && !remove.isPending) setRemoveTarget(null);
        }}
        title={t("removeParticipant")}
        description={t("removeParticipantConfirm")}
      >
        <div className="form-actions">
          <Button
            type="button"
            variant="secondary"
            disabled={remove.isPending}
            onClick={() => setRemoveTarget(null)}
          >
            {t("cancel")}
          </Button>
          <Button
            type="button"
            disabled={!online || remove.isPending || !removeTarget}
            onClick={() => removeTarget && remove.mutate(removeTarget)}
          >
            {remove.isPending ? t("saving") : t("removeParticipant")}
          </Button>
        </div>
      </Dialog>
    </section>
  );
}
