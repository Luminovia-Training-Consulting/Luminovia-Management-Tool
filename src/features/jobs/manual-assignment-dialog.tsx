/** Staff allocate one complete teaching block through an online authoritative transaction. */
import { useEffect, useState } from "react";
import type { ManualAssignmentProps } from "./manual-assignment";
import { useRequestKey } from "../../lib/request-key";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { useAuth } from "../auth/auth-context";
import { db } from "../../lib/supabase";
import { requireOnline, useOnline } from "../../lib/online";
import { money } from "../../lib/dates";
import { Button } from "../../components/ui/button";
import { Dialog } from "../../components/ui/dialog";
import { ErrorState, Field, Loading, Notice } from "../../components/common";
import { jobDetailQuery } from "./discovery-api";
import { lifecycleQuery, refreshJobState } from "./lifecycle-api";
import "./matching-preferences-i18n";

const matchingLabels = {
  subject: "subjectMatch",
  format: "formatMatch",
  weekdays: "weekdaysMatch",
  hours: "hoursMatch",
  urgent: "urgentMatch",
} as const;

interface Candidate {
  id: string;
  name: string;
  eligibility: string;
  terms_version: number;
  match_reasons?: (keyof typeof matchingLabels)[];
  quote: { amount: number; total_amount: number; currency: string } | null;
}

/** Freeze the exact command and request identity until PostgreSQL returns a receipt. */
type AssignmentAttempt = {
  operation:
    | "manual_assign_job"
    | "manual_assign_job_with_exception"
    | "replace_job_lecturer";
  input: {
    p_lecturer_id: string;
    p_terms_version: number;
    p_expected_job_version: number;
    p_request_id: string;
  } & ({ p_job_id: string } | { p_claim_id: string; p_reason: string });
};

export default function ManualAssignmentDialog({
  jobId,
  version,
  published,
  replacement,
  triggerLabel,
}: ManualAssignmentProps & { triggerLabel: string }) {
  const { i18n } = useTranslation(),
    de = i18n.language.startsWith("de"),
    actor = useAuth().session!.user.id,
    client = useQueryClient(),
    online = useOnline();
  const matchingText = useTranslation("teachingMatching").t;
  const [trigger, setTrigger] = useState<HTMLButtonElement | null>(null);
  const [open, setOpen] = useState(published || Boolean(replacement)),
    [search, setSearch] = useState(""),
    [settledSearch, setSettledSearch] = useState(""),
    [selected, setSelected] = useState<Pick<
      Candidate,
      "id" | "terms_version"
    > | null>(null),
    [reasonText, setReasonText] = useState(""),
    [exceptionAccepted, setExceptionAccepted] = useState(false),
    [reviewedVersion, setReviewedVersion] = useState(version);
  const request = useRequestKey();
  const formId = replacement?.claimId ?? jobId;
  const searchTerm = search.trim();
  const typing = settledSearch !== searchTerm;
  useEffect(() => {
    if (!open || !online || !typing) return;
    const timer = window.setTimeout(() => setSettledSearch(searchTerm), 250);
    return () => window.clearTimeout(timer);
  }, [open, online, typing, searchTerm]);
  // Change the observed key immediately to cancel obsolete searches. Fetch the
  // new key only after the input has settled so typing cannot queue RPC calls.
  const query = useQuery({
    queryKey: [
      "manual-assignment-candidates",
      actor,
      jobId,
      replacement?.claimId,
      searchTerm,
    ],
    enabled: open && online && !typing,
    retry: false,
    queryFn: async ({ signal }) => {
      const read = replacement
        ? db().rpc("job_replacement_candidates", {
            p_claim_id: replacement.claimId,
            p_search: searchTerm,
          })
        : db().rpc("manual_assignment_candidates", {
            p_job_id: jobId,
            p_search: searchTerm,
          });
      const { data, error } = await read.abortSignal(signal);
      if (error) throw error;
      return data as Candidate[];
    },
  });
  const candidate = query.isSuccess
    ? query.data.find((p) => p.id === selected?.id)
    : undefined;
  // A candidate refresh can change a personal fee without changing the job
  // revision. Keep both reviews bound to what the operator actually accepted.
  const termsChanged = Boolean(
    candidate && candidate.terms_version !== selected?.terms_version,
  );
  const needsException =
    !replacement && candidate?.eligibility === "exception_available";
  const jobChanged = reviewedVersion !== version;
  const canAssign =
    !typing &&
    !jobChanged &&
    !termsChanged &&
    (candidate?.eligibility === "eligible" ||
      (needsException && exceptionAccepted));
  const save = useMutation({
    mutationFn: async ({ operation, input }: AssignmentAttempt) => {
      requireOnline();
      const { data, error } = await db().rpc(operation, input);
      if (error) throw error;
      return data as { status: string; claim_id?: string };
    },
    onSuccess: async (receipt) => {
      if (receipt.status !== "confirmed") {
        // A refusal is already definitive. Do not delay its reason on slower
        // projections or refresh unrelated finance reports after a failed write.
        void query.refetch();
        if (
          [
            "terms_changed",
            "filled",
            "already_assigned",
            "unavailable",
          ].includes(receipt.status)
        ) {
          void client.invalidateQueries({
            queryKey: lifecycleQuery(actor, jobId).queryKey,
            exact: true,
          });
          void client.invalidateQueries({
            queryKey: jobDetailQuery(actor, jobId).queryKey,
            exact: true,
          });
        }
        return;
      }

      setOpen(false);
      setSelected(null);
      setReasonText("");
      setExceptionAccepted(false);
      request.clear();
      await refreshJobState(
        client,
        ([family, account, job]) =>
          family === "manual-assignment-candidates" &&
          account === actor &&
          job === jobId,
      );
    },
  });
  const uncertain = save.isError ? save.variables : undefined;
  const locked = save.isPending || Boolean(uncertain);
  const reason = reasonText.trim();
  const submitDisabled =
    !online ||
    locked ||
    query.isFetching ||
    !canAssign ||
    (Boolean(replacement) && reason.length < 5);

  function submit() {
    if (!candidate || submitDisabled) return;
    const operation = replacement
      ? "replace_job_lecturer"
      : needsException
        ? "manual_assign_job_with_exception"
        : "manual_assign_job";
    const input = {
      p_lecturer_id: candidate.id,
      p_terms_version: candidate.terms_version,
      p_expected_job_version: reviewedVersion,
      ...(replacement
        ? { p_claim_id: replacement.claimId, p_reason: reason }
        : { p_job_id: jobId }),
    };
    save.mutate({
      operation,
      input: {
        ...input,
        p_request_id: request.forInput(JSON.stringify([operation, input])),
      },
    });
  }

  function reviewCandidate(person: Candidate | undefined) {
    setSelected(
      person ? { id: person.id, terms_version: person.terms_version } : null,
    );
    setExceptionAccepted(false);
    save.reset();
  }
  const statusLabel = (value: string) =>
    ({
      eligible: de ? "Verfügbar" : "Available",
      conflict: de ? "Terminüberschneidung" : "Schedule overlap",
      not_eligible: de
        ? "Für diesen Auftrag nicht zuweisbar"
        : "Cannot be assigned to this job",
      prerequisite_missing: de
        ? "Passender Vertrag fehlt"
        : "Applicable agreement missing",
      exception_available: de
        ? "Vertragsausnahme möglich"
        : "Agreement exception available",
      filled: de ? "Auftrag bereits besetzt" : "Assignment already filled",
      unavailable: de ? "Nicht verfügbar" : "Unavailable",
      terms_changed: de
        ? "Der Auftrag wurde geändert. Öffne die Zuweisung erneut."
        : "The assignment changed. Reopen the form.",
      already_assigned: de ? "Bereits zugewiesen" : "Already assigned",
      quote_unavailable: de
        ? "Honorar konnte nicht ermittelt werden"
        : "Compensation could not be determined",
    })[value] ?? (de ? "Nicht zuweisbar" : "Cannot be assigned");
  const refusal =
    save.isSuccess && save.data.status !== "confirmed"
      ? save.data.status
      : jobChanged && !locked
        ? "terms_changed"
        : null;
  return (
    <>
      <Button
        ref={setTrigger}
        variant="secondary"
        onClick={() => {
          if (!uncertain) {
            save.reset();
            setReviewedVersion(version);
            setExceptionAccepted(false);
          }
          setOpen(true);
        }}
        disabled={
          !online ||
          save.isPending ||
          (!uncertain && !replacement && !published)
        }
      >
        {triggerLabel}
      </Button>
      <Dialog
        open={open}
        closeDisabled={save.isPending}
        onOpenChange={setOpen}
        returnFocusTo={trigger}
        title={
          replacement
            ? de
              ? `${replacement.lecturer} ersetzen`
              : `Replace ${replacement.lecturer}`
            : de
              ? "Dozent:in verbindlich zuweisen"
              : "Confirm lecturer assignment"
        }
        description={
          replacement
            ? de
              ? "Der Wechsel umfasst alle Termine. Nach erfolgreicher Prüfung werden beide Dozent:innen im Portal benachrichtigt."
              : "The replacement covers every session. Both lecturers receive a portal notification after the change succeeds."
            : de
              ? "Die Zuweisung umfasst alle Termine. Verfügbarkeit, Vertrag und Honorar werden vor der Bestätigung online geprüft."
              : "The assignment includes every session. Availability, agreement and compensation are checked online before confirmation."
        }
      >
        <Field
          id={`assign-search-${formId}`}
          label={de ? "Dozent:innen suchen" : "Find lecturers"}
        >
          <input
            id={`assign-search-${formId}`}
            type="search"
            value={search}
            maxLength={200}
            disabled={locked}
            onChange={(event) => {
              const next = event.target.value;
              setSearch(next);
              if (next.trim() !== searchTerm) reviewCandidate(undefined);
            }}
          />
        </Field>
        {!online ? (
          <Notice>
            {de
              ? "Die Zuweisung ist nur online möglich."
              : "Assignments require an online connection."}
          </Notice>
        ) : typing || query.isPending ? (
          <Loading />
        ) : query.isError ? (
          <ErrorState retry={() => void query.refetch()} />
        ) : !query.data.length ? (
          <Notice>
            {de
              ? "Keine passenden Dozent:innen gefunden."
              : "No matching lecturers found."}
          </Notice>
        ) : (
          <Field
            id={`assign-user-${formId}`}
            label={de ? "Dozent:in" : "Lecturer"}
          >
            <select
              id={`assign-user-${formId}`}
              value={selected?.id ?? ""}
              disabled={locked}
              onChange={(e) => {
                reviewCandidate(
                  query.data.find(({ id }) => id === e.target.value),
                );
              }}
            >
              <option value="">
                {de ? "Bitte auswählen" : "Choose a lecturer"}
              </option>
              {query.data.map((person) => (
                <option
                  key={person.id}
                  value={person.id}
                  disabled={
                    person.eligibility !== "eligible" &&
                    (Boolean(replacement) ||
                      person.eligibility !== "exception_available")
                  }
                >
                  {person.name} · {statusLabel(person.eligibility)}
                </option>
              ))}
            </select>
          </Field>
        )}
        {!!candidate?.match_reasons?.length && (
          <ul className="session-list">
            {candidate.match_reasons.map((entry) => (
              <li key={entry}>{matchingText(matchingLabels[entry])}</li>
            ))}
          </ul>
        )}
        {!uncertain && candidate?.quote && (
          <p>
            {de
              ? "Honorar für den gesamten Auftrag: "
              : "Compensation for the complete assignment: "}
            {money(
              candidate.quote.total_amount,
              candidate.quote.currency,
              i18n.language,
            )}
          </p>
        )}
        {!locked && !jobChanged && candidate && termsChanged && (
          <Notice kind="error">
            <p>
              {de
                ? "Die Konditionen wurden aktualisiert. Prüfe den neuen Stand, bevor du zuweist."
                : "The terms were updated. Review the current terms before assigning."}
            </p>
            <Button
              type="button"
              variant="secondary"
              disabled={query.isFetching}
              onClick={() => reviewCandidate(candidate)}
            >
              {de ? "Aktuelle Konditionen geprüft" : "Reviewed current terms"}
            </Button>
          </Notice>
        )}
        {needsException && (
          <label className="checkbox-label">
            <input
              type="checkbox"
              checked={exceptionAccepted}
              disabled={locked}
              onChange={(event) =>
                setExceptionAccepted(event.currentTarget.checked)
              }
            />
            {de
              ? "Für diesen Auftrag eine Vertragsausnahme bestätigen"
              : "Confirm an agreement exception for this assignment"}
          </label>
        )}
        {replacement && (
          <Field
            id={`replacement-reason-${formId}`}
            label={de ? "Grund für den Wechsel" : "Reason for replacement"}
          >
            <textarea
              id={`replacement-reason-${formId}`}
              value={reasonText}
              maxLength={1000}
              disabled={locked}
              onChange={(event) => setReasonText(event.target.value)}
            />
          </Field>
        )}
        <Button disabled={submitDisabled} onClick={submit}>
          {replacement
            ? de
              ? "Dozentenwechsel bestätigen"
              : "Confirm replacement"
            : de
              ? "Gesamten Auftrag zuweisen"
              : "Assign complete block"}
        </Button>
        {uncertain && (
          <Notice kind="error">
            <p>
              {de
                ? "Die Bestätigung konnte nicht abgerufen werden. Prüfe dieselbe Zuweisung erneut."
                : "Confirmation could not be retrieved. Retry the same assignment."}
            </p>
            <Button
              type="button"
              variant="secondary"
              disabled={!online}
              onClick={() => save.mutate(uncertain)}
            >
              {de
                ? "Dieselbe Zuweisung erneut prüfen"
                : "Retry the same assignment"}
            </Button>
          </Notice>
        )}
        {refusal && <Notice kind="error">{statusLabel(refusal)}</Notice>}
      </Dialog>
    </>
  );
}
