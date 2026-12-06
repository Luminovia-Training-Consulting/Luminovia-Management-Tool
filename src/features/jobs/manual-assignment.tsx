/** Staff allocate one complete teaching block through an online authoritative transaction. */
import { useState } from "react";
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
import { refreshJobState } from "./lifecycle-api";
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

export function ManualAssignment({
  jobId,
  version,
  published,
  replacement,
}: {
  jobId: string;
  version: number;
  published: boolean;
  replacement?: { claimId: string; lecturer: string };
}) {
  const { i18n } = useTranslation(),
    de = i18n.language.startsWith("de"),
    actor = useAuth().session!.user.id,
    client = useQueryClient(),
    online = useOnline();
  const matchingText = useTranslation("teachingMatching").t;
  const [open, setOpen] = useState(false),
    [search, setSearch] = useState(""),
    [selected, setSelected] = useState<Pick<
      Candidate,
      "id" | "terms_version"
    > | null>(null),
    [reasonText, setReasonText] = useState(""),
    [exceptionAccepted, setExceptionAccepted] = useState(false),
    [reviewedVersion, setReviewedVersion] = useState(version);
  const request = useRequestKey();
  const formId = replacement?.claimId ?? jobId;
  const query = useQuery({
    queryKey: [
      "manual-assignment-candidates",
      actor,
      jobId,
      replacement?.claimId,
      search,
    ],
    enabled: open,
    retry: false,
    queryFn: async () => {
      const { data, error } = replacement
        ? await db().rpc("job_replacement_candidates", {
            p_claim_id: replacement.claimId,
            p_search: search,
          })
        : await db().rpc("manual_assignment_candidates", {
            p_job_id: jobId,
            p_search: search,
          });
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
  const canAssign =
    !termsChanged &&
    (candidate?.eligibility === "eligible" ||
      (needsException && exceptionAccepted));
  const save = useMutation({
    mutationFn: async () => {
      requireOnline();
      if (!candidate || !canAssign) throw Error("Choose an available lecturer");
      const input = {
        p_lecturer_id: candidate.id,
        p_terms_version: candidate.terms_version,
        p_expected_job_version: reviewedVersion,
        p_request_id: request.forInput(
          JSON.stringify([
            candidate.id,
            candidate.terms_version,
            reviewedVersion,
            reasonText.trim(),
            needsException && exceptionAccepted,
          ]),
        ),
      };
      const { data, error } = replacement
        ? await db().rpc("replace_job_lecturer", {
            ...input,
            p_claim_id: replacement.claimId,
            p_reason: reasonText.trim(),
          })
        : needsException
          ? await db().rpc("manual_assign_job_with_exception", {
              ...input,
              p_job_id: jobId,
            })
          : await db().rpc("manual_assign_job", { ...input, p_job_id: jobId });
      if (error) throw error;
      return data as { status: string; claim_id?: string };
    },
    onSuccess: async (receipt) => {
      await refreshJobState(client);
      await client.invalidateQueries({
        queryKey: ["manual-assignment-candidates"],
      });
      if (receipt.status === "confirmed") {
        setOpen(false);
        setSelected(null);
        setReasonText("");
        setExceptionAccepted(false);
        request.clear();
      }
    },
  });
  function reviewCandidate(person: Candidate | undefined) {
    setSelected(
      person ? { id: person.id, terms_version: person.terms_version } : null,
    );
    setExceptionAccepted(false);
    save.reset();
  }
  const reason = (value: string) =>
    ({
      eligible: de ? "Verfügbar" : "Available",
      conflict: de ? "Terminüberschneidung" : "Schedule overlap",
      not_eligible: de
        ? "Voraussetzungen nicht erfüllt"
        : "Requirements not met",
      prerequisite_missing: de
        ? "Lebenslauf oder passender Vertrag fehlt"
        : "CV or applicable agreement missing",
      exception_available: de
        ? "Voraussetzungen fehlen · Ausnahme möglich"
        : "Prerequisites missing · exception available",
      unavailable: de ? "Nicht verfügbar" : "Unavailable",
      terms_changed: de
        ? "Der Auftrag wurde geändert. Öffne die Zuweisung erneut."
        : "The assignment changed. Reopen the form.",
      already_assigned: de ? "Bereits zugewiesen" : "Already assigned",
      quote_unavailable: de
        ? "Honorar passt nicht zu Budget oder Währung"
        : "Compensation does not match budget or currency",
    })[value] ?? (de ? "Nicht zuweisbar" : "Cannot be assigned");
  return (
    <>
      <Button
        variant="secondary"
        onClick={() => {
          save.reset();
          setReviewedVersion(version);
          setExceptionAccepted(false);
          setOpen(true);
        }}
        disabled={!online || save.isPending || (!replacement && !published)}
      >
        {replacement
          ? de
            ? "Dozent:in wechseln"
            : "Replace lecturer"
          : de
            ? "Dozent:in zuweisen"
            : "Assign lecturer"}
      </Button>
      <Dialog
        open={open}
        closeDisabled={save.isPending}
        onOpenChange={setOpen}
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
              ? "Die Zuweisung umfasst alle Termine des Auftrags. Verfügbarkeit, Voraussetzungen und Honorar werden vor der Bestätigung online geprüft."
              : "The assignment includes every session. Availability, requirements and compensation are checked online before confirmation."
        }
      >
        <Field
          id={`assign-search-${formId}`}
          label={de ? "Dozent:innen suchen" : "Find lecturers"}
        >
          <input
            id={`assign-search-${formId}`}
            value={search}
            maxLength={200}
            disabled={save.isPending}
            onChange={(e) => setSearch(e.target.value)}
          />
        </Field>
        {query.isPending ? (
          <Loading />
        ) : query.isError ? (
          <ErrorState retry={() => void query.refetch()} />
        ) : (
          <Field
            id={`assign-user-${formId}`}
            label={de ? "Dozent:in" : "Lecturer"}
          >
            <select
              id={`assign-user-${formId}`}
              value={selected?.id ?? ""}
              disabled={save.isPending}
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
                  {person.name} · {reason(person.eligibility)}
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
        {candidate?.quote && (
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
        {candidate && termsChanged && (
          <Notice kind="error">
            <p>
              {de
                ? "Die Konditionen wurden aktualisiert. Prüfe den neuen Stand, bevor du zuweist."
                : "The terms were updated. Review the current terms before assigning."}
            </p>
            <Button
              type="button"
              variant="secondary"
              disabled={query.isFetching || save.isPending}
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
              disabled={save.isPending}
              onChange={(event) =>
                setExceptionAccepted(event.currentTarget.checked)
              }
            />
            {de
              ? "Für diesen Auftrag von fehlenden Übernahmevoraussetzungen befreien"
              : "Waive missing prerequisites for this assignment"}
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
              disabled={save.isPending}
              onChange={(event) => setReasonText(event.target.value)}
            />
          </Field>
        )}
        <Button
          disabled={
            !online ||
            (Boolean(replacement) && reasonText.trim().length < 5) ||
            save.isPending ||
            query.isFetching ||
            !canAssign
          }
          onClick={() => save.mutate()}
        >
          {replacement
            ? de
              ? "Dozentenwechsel bestätigen"
              : "Confirm replacement"
            : de
              ? "Gesamten Auftrag zuweisen"
              : "Assign complete block"}
        </Button>
        {save.isError && (
          <Notice kind="error">
            {de
              ? "Die Zuweisung wurde nicht bestätigt. Lade den Auftrag neu und versuche es erneut."
              : "The assignment was not confirmed. Reload the job and try again."}
          </Notice>
        )}
        {save.isSuccess && save.data.status !== "confirmed" && (
          <Notice kind="error">{reason(save.data.status)}</Notice>
        )}
      </Dialog>
    </>
  );
}
