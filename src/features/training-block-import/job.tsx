import { useId, useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { ErrorState, Field, Loading, Notice } from "../../components/common";
import { Button } from "../../components/ui/button";
import { money } from "../../lib/dates";
import { requireOnline, useOnline } from "../../lib/online";
import { useRequestKey } from "../../lib/request-key";
import { db } from "../../lib/supabase";
import { saveDownload } from "../files/api";
import { refreshJobState } from "../jobs/lifecycle-api";
import {
  confirmTrainingBlockAssignment,
  qualifyTrainingModule,
  respondToTrainingBlock,
  reviewTrainingBlock,
  trainingBlockReviewKey,
  type TrainingBlockReview,
} from "./api";
import {
  trainingBlockDepartment,
  trainingBlockReviewLabel,
} from "./review-labels";

function useTrainingText() {
  const { i18n } = useTranslation();
  const de = i18n.language.startsWith("de");
  return {
    de,
    language: i18n.language,
    text: (deText: string, enText: string) => (de ? deText : enText),
  };
}

export function TrainingBlockSummary({
  detail,
}: {
  detail: TrainingBlockReview;
}) {
  const { text, de } = useTrainingText();
  return (
    <div className="section-stack">
      <div className="inline-meta">
        {detail.code && <span>{detail.code}</span>}
        {detail.department && (
          <span>{trainingBlockDepartment(detail.department, de)}</span>
        )}
        <span>
          {text(
            `${detail.sessions.length} eingetragene Unterrichtstage`,
            `${detail.sessions.length} scheduled teaching days`,
          )}
        </span>
        <span>
          {text(
            `${detail.scheduled_minutes} Minuten geplante Unterrichtszeitfenster`,
            `${detail.scheduled_minutes} minutes of scheduled teaching windows`,
          )}
        </span>
      </div>
      <p>
        {text("Ansprechpartner", "Contact")}: {detail.contact}
      </p>
      <p>
        {text("Kursassistenz", "Course assistance")}: {text("Offen", "Open")}
      </p>
      {detail.provisional && (
        <Notice>
          {text(
            "Unter Vorbehalt. Eine Vergabe ist derzeit gesperrt.",
            "Provisional. Allocation is currently blocked.",
          )}
        </Notice>
      )}
    </div>
  );
}

export function TrainingBlockResponse({
  actor,
  detail,
}: {
  actor: string;
  detail: TrainingBlockReview;
}) {
  const { text } = useTrainingText();
  const client = useQueryClient();
  const online = useOnline();
  const response = useMutation({
    mutationFn: (action: "interest" | "reserve") =>
      respondToTrainingBlock(detail.job_id, action),
    onSuccess: (updated) =>
      client.setQueryData(
        trainingBlockReviewKey(actor, detail.job_id),
        updated,
      ),
  });
  if (detail.eligibility === "self_claim") return null;
  if (detail.eligibility === "unavailable") {
    return (
      <p>
        {text(
          "Eine Übernahme ist derzeit nicht möglich.",
          "This block is currently unavailable for allocation.",
        )}
      </p>
    );
  }
  return (
    <div className="section-stack">
      {detail.response === "reserved" ? (
        <Notice>
          {text(
            "Ersteinsatz zur Prüfung vorgemerkt. Die Vormerkung ist keine Zusage.",
            "Your first block is pending management review. This is not a confirmed allocation.",
          )}
        </Notice>
      ) : (
        <>
          {detail.response === "interested" && (
            <Notice>
              {text(
                "Interesse wurde erfasst. Es besteht noch keine Zusage.",
                "Your interest was registered. No allocation has been confirmed.",
              )}
            </Notice>
          )}
          {detail.eligibility === "reserve" ? (
            <Button
              type="button"
              disabled={!online || response.isPending}
              onClick={() => response.mutate("reserve")}
            >
              {text(
                "Ersteinsatz zur Prüfung vormerken",
                "Request first-block review",
              )}
            </Button>
          ) : (
            detail.response !== "interested" && (
              <Button
                type="button"
                variant="secondary"
                disabled={!online || response.isPending}
                onClick={() => response.mutate("interest")}
              >
                {text("Interesse bekunden", "Register interest")}
              </Button>
            )
          )}
        </>
      )}
      {response.isError && (
        <Notice kind="error">
          {text(
            "Die Anfrage wurde nicht bestätigt. Lade die Auftragsdaten neu.",
            "The request could not be confirmed. Refresh the assignment details.",
          )}
        </Notice>
      )}
    </div>
  );
}

export function TrainingBlockDocuments({
  detail,
}: {
  detail: TrainingBlockReview;
}) {
  const { text } = useTrainingText();
  const online = useOnline();
  const download = useMutation({
    mutationFn: async (
      item: NonNullable<TrainingBlockReview["documents"]>[number],
    ) => {
      if (!item.document_id || !item.document_version_id)
        throw new Error("document_unavailable");
      await saveDownload(item.document_id, item.name, item.document_version_id);
    },
  });
  const documents = detail.documents ?? [];
  return (
    <section className="panel section-stack">
      <h2>{text("Building Blocks", "Building Blocks")}</h2>
      {detail.management && (
        <p>
          {text("Dokumentstatus", "Document status")}: {detail.document_status}
        </p>
      )}
      {!documents.length && (
        <p>
          {text(
            "Aktuell ist kein Dokument für dich freigegeben.",
            "No document is currently available to you.",
          )}
        </p>
      )}
      {!!documents.length && (
        <ul>
          {documents.map((item) => (
            <li key={item.sha256 ?? item.document_version_id ?? item.name}>
              {item.document_id && item.document_version_id ? (
                <Button
                  type="button"
                  variant="secondary"
                  disabled={!online || download.isPending}
                  onClick={() => download.mutate(item)}
                >
                  {item.name}
                </Button>
              ) : (
                <span>
                  {item.name} · {text("Datei fehlt", "File missing")}
                </span>
              )}
            </li>
          ))}
        </ul>
      )}
      {download.isError && (
        <Notice kind="error">
          {text(
            "Das Dokument konnte nicht geladen werden.",
            "The document could not be downloaded.",
          )}
        </Notice>
      )}
    </section>
  );
}

function feeToCents(value: string) {
  if (!/^\d{1,8}(?:[.,]\d{1,2})?$/.test(value.trim())) return null;
  const [whole, fraction = ""] = value.trim().replace(",", ".").split(".");
  return Number(whole) * 100 + Number(fraction.padEnd(2, "0"));
}

export function TrainingBlockManagement({
  actor,
  detail,
}: {
  actor: string;
  detail: TrainingBlockReview;
}) {
  const { text, language, de } = useTrainingText();
  const provenance = detail.source_notes?.description_provenance;
  const nominalDuration =
    provenance &&
    typeof provenance === "object" &&
    "nominal_duration_label" in provenance &&
    typeof provenance.nominal_duration_label === "string"
      ? provenance.nominal_duration_label
      : null;
  const client = useQueryClient();
  const online = useOnline();
  const id = useId();
  const [title, setTitle] = useState(detail.title);
  const [code, setCode] = useState(detail.code ?? "");
  const [unknownCode, setUnknownCode] = useState(
    detail.code_reviewed_unknown ?? false,
  );
  const [description, setDescription] = useState(detail.description ?? "");
  const [terms, setTerms] = useState(detail.terms ?? "");
  const [delivery, setDelivery] = useState<"online" | "onsite" | "">(
    detail.delivery_type === "online" || detail.delivery_type === "onsite"
      ? detail.delivery_type
      : "",
  );
  const [location, setLocation] = useState(detail.location ?? "");
  const [fee, setFee] = useState(
    detail.lecturer_fee_cents == null
      ? ""
      : (detail.lecturer_fee_cents / 100).toFixed(2),
  );
  const [reason, setReason] = useState("");
  const [clearProvisional, setClearProvisional] = useState(false);
  const [confirmed, setConfirmed] = useState(false);
  const [rights, setRights] = useState<string[]>([]);
  const cents = feeToCents(fee);
  const draft = detail.status === "draft";
  const documentLinks = (detail.documents ?? []).flatMap((doc) =>
    doc.sha256 && doc.document_version_id && rights.includes(doc.sha256)
      ? [
          {
            sha256: doc.sha256,
            document_version_id: doc.document_version_id,
            release_to_lecturers: !doc.release_to_lecturers,
            confirm_current_version: !doc.release_to_lecturers,
          },
        ]
      : [],
  );
  const reviewedFields = draft
    ? {
        title: title.trim() || undefined,
        code: code.trim(),
        code_reviewed_unknown: !code.trim() && unknownCode,
        description: description.trim() || undefined,
        terms: terms.trim() || undefined,
        lecturer_fee_cents: cents ?? undefined,
        clear_provisional: clearProvisional,
        delivery_type: delivery || undefined,
        location: location.trim() || undefined,
      }
    : {};
  const review = useMutation({
    mutationFn: (action: "review" | "publish" | "withdraw") =>
      reviewTrainingBlock(
        detail.job_id,
        detail.version,
        action,
        action === "review"
          ? {
              ...reviewedFields,
              reason: reason.trim(),
              document_links: documentLinks,
            }
          : { reason: reason.trim() },
      ),
    onSuccess: async (result) => {
      client.setQueryData(trainingBlockReviewKey(actor, detail.job_id), result);
      await Promise.all([
        client.invalidateQueries({ queryKey: ["training-blocks", "imports"] }),
        refreshJobState(client),
      ]);
    },
  });
  const dirty =
    title !== detail.title ||
    code !== (detail.code ?? "") ||
    (!code.trim() && unknownCode) !== (detail.code_reviewed_unknown ?? false) ||
    description !== (detail.description ?? "") ||
    terms !== (detail.terms ?? "") ||
    cents !== (detail.lecturer_fee_cents ?? null) ||
    clearProvisional ||
    rights.length > 0 ||
    delivery !== (detail.delivery_type ?? "") ||
    location !== (detail.location ?? "");
  const ready =
    online && !review.isPending && confirmed && Boolean(reason.trim());
  const planned = [
    [
      text("Kundenhonorar (Plan)", "Customer fee (planned)"),
      detail.customer_fee_cents,
    ],
    [
      text("Ziel-Deckungsbeitrag", "Target contribution margin"),
      detail.target_margin_cents,
    ],
    [
      text("Dozentenbudget (Plan)", "Lecturer budget (planned)"),
      detail.lecturer_budget_cents,
    ],
    [
      text("Standardhonorar (Plan)", "Standard fee (planned)"),
      detail.standard_fee_cents,
    ],
  ] as const;
  return (
    <section className="panel section-stack">
      <h2>
        {text(
          "Importierten Lehrblock prüfen",
          "Review imported teaching block",
        )}
      </h2>
      {nominalDuration && (
        <p>
          {text(
            "Soll-Dauer laut Bausteinbeschreibung",
            "Nominal duration in the building block document",
          )}
          : {nominalDuration}
        </p>
      )}
      <dl>
        {planned.map(([label, amount]) => (
          <div key={label}>
            <dt>{label}</dt>
            <dd>
              {amount == null
                ? text("Offen", "Open")
                : money(amount / 100, "EUR", language)}
            </dd>
          </div>
        ))}
      </dl>
      {detail.provisional_code && (
        <p>
          {text("Vorläufiges Kürzel", "Provisional code")}:{" "}
          {detail.provisional_code}
        </p>
      )}
      {!!detail.review_flags?.length && (
        <ul>
          {detail.review_flags.map((flag) => (
            <li key={flag}>{trainingBlockReviewLabel(flag, de)}</li>
          ))}
        </ul>
      )}
      {detail.source_notes && (
        <details>
          <summary>
            {text("Interne Quellennotizen", "Internal source notes")}
          </summary>
          <ul>
            {Object.entries(detail.source_notes).flatMap(([key, value]) =>
              typeof value === "string" && value
                ? [<li key={key}>{value}</li>]
                : [],
            )}
          </ul>
        </details>
      )}
      {draft && (
        <>
          <Field
            id={`${id}-title`}
            label={text("Geprüfter Titel", "Reviewed title")}
          >
            <input
              value={title}
              onChange={(event) => setTitle(event.target.value)}
            />
          </Field>
          <Field
            id={`${id}-code`}
            label={text("Dokumentiertes Kürzel", "Documented code")}
          >
            <input
              value={code}
              onChange={(event) => setCode(event.target.value)}
            />
          </Field>
          {!code.trim() && (
            <label className="checkbox-label">
              <input
                type="checkbox"
                checked={unknownCode}
                onChange={(event) => setUnknownCode(event.target.checked)}
              />
              <span>
                {text(
                  "Kürzel geprüft, derzeit nicht belegt",
                  "Code reviewed and currently undocumented",
                )}
              </span>
            </label>
          )}
          <Field
            id={`${id}-desc`}
            label={text(
              "Freigegebene Kursbeschreibung",
              "Approved course description",
            )}
          >
            <textarea
              value={description}
              onChange={(event) => setDescription(event.target.value)}
            />
          </Field>
          <Field
            id={`${id}-terms`}
            label={text("Freigegebene Vertragsbedingungen", "Approved terms")}
          >
            <textarea
              value={terms}
              onChange={(event) => setTerms(event.target.value)}
            />
          </Field>
          <Field
            id={`${id}-delivery`}
            label={text("Unterrichtsform", "Delivery mode")}
          >
            <select
              value={delivery}
              onChange={(event) =>
                setDelivery(
                  event.target.value === "online" ||
                    event.target.value === "onsite"
                    ? event.target.value
                    : "",
                )
              }
            >
              <option value="">{text("Offen", "Open")}</option>
              <option value="online">Online</option>
              <option value="onsite">{text("Vor Ort", "On-site")}</option>
            </select>
          </Field>
          <Field
            id={`${id}-location`}
            label={text("Unterrichtsort", "Teaching location")}
          >
            <input
              value={location}
              onChange={(event) => setLocation(event.target.value)}
            />
          </Field>
          <Field
            id={`${id}-fee`}
            label={text(
              "Freigegebenes Honorar je Modul (EUR)",
              "Approved fee per module (EUR)",
            )}
            error={
              fee !== "" && cents === null
                ? text("Ungültiger Eurobetrag", "Invalid euro amount")
                : undefined
            }
          >
            <input
              inputMode="decimal"
              value={fee}
              onChange={(event) => setFee(event.target.value)}
            />
          </Field>
          {detail.provisional && (
            <label className="checkbox-label">
              <input
                type="checkbox"
                checked={clearProvisional}
                onChange={(event) => setClearProvisional(event.target.checked)}
              />
              <span>
                {text(
                  "Vorbehalt ausdrücklich aufheben",
                  "Explicitly remove the provisional hold",
                )}
              </span>
            </label>
          )}
        </>
      )}
      {(detail.documents ?? []).map(
        (doc) =>
          doc.sha256 &&
          doc.document_version_id && (
            <label className="checkbox-label" key={doc.sha256}>
              <input
                type="checkbox"
                checked={rights.includes(doc.sha256)}
                onChange={(event) => {
                  const sha = doc.sha256!;
                  setRights((current) =>
                    event.target.checked
                      ? [...current, sha]
                      : current.filter((entry) => entry !== sha),
                  );
                }}
              />
              <span>
                {doc.release_to_lecturers
                  ? text(
                      "Dokumentfreigabe zurücknehmen",
                      "Withdraw document access",
                    )
                  : text(
                      "Aktuelle Version und Rechte bestätigen und Dokument nach Zuweisung freigeben",
                      "Confirm the current version and rights and release after allocation",
                    )}
                : {doc.name}
              </span>
            </label>
          ),
      )}
      <Field
        id={`${id}-reason`}
        label={text("Interne Begründung", "Internal reason")}
      >
        <textarea
          value={reason}
          onChange={(event) => setReason(event.target.value)}
        />
      </Field>
      <label className="checkbox-label">
        <input
          type="checkbox"
          checked={confirmed}
          onChange={(event) => setConfirmed(event.target.checked)}
        />
        <span>
          {text(
            "Ich bestätige die angezeigte Prüfung und Aktion.",
            "I confirm the reviewed details and selected action.",
          )}
        </span>
      </label>
      <div className="form-actions">
        {draft && (
          <>
            <Button
              type="button"
              variant="secondary"
              disabled={!ready || (fee !== "" && cents === null)}
              onClick={() => review.mutate("review")}
            >
              {text("Prüfung speichern", "Save review")}
            </Button>
            <Button
              type="button"
              disabled={
                !ready ||
                dirty ||
                !detail.publication_ready ||
                detail.provisional
              }
              onClick={() => review.mutate("publish")}
            >
              {text("Auftrag veröffentlichen", "Publish assignment")}
            </Button>
          </>
        )}
        {!draft && documentLinks.length > 0 && (
          <Button
            type="button"
            variant="secondary"
            disabled={!ready}
            onClick={() => review.mutate("review")}
          >
            {text("Dokumentfreigaben speichern", "Save document access")}
          </Button>
        )}
        {detail.status === "published" && (
          <Button
            type="button"
            variant="secondary"
            disabled={!ready}
            onClick={() => review.mutate("withdraw")}
          >
            {text("Veröffentlichung zurücknehmen", "Withdraw publication")}
          </Button>
        )}
      </div>
      {review.isError && (
        <Notice kind="error">
          {text(
            "Die Änderung wurde abgelehnt. Prüfe den aktuellen Stand und die Pflichtfelder.",
            "The change was rejected. Check the current version and required fields.",
          )}
        </Notice>
      )}
      <TrainingBlockAllocation actor={actor} detail={detail} />
    </section>
  );
}

function TrainingBlockAllocation({
  actor,
  detail,
}: {
  actor: string;
  detail: TrainingBlockReview;
}) {
  const { text } = useTrainingText();
  const online = useOnline();
  const client = useQueryClient();
  const request = useRequestKey();
  const id = useId();
  const [open, setOpen] = useState(false);
  const [search, setSearch] = useState("");
  const [lecturer, setLecturer] = useState("");
  const [reason, setReason] = useState("");
  const candidates = useQuery({
    queryKey: ["training-blocks", "candidates", actor, detail.job_id, search],
    enabled: open && online,
    queryFn: async ({ signal }) => {
      const { data, error } = await db()
        .rpc("manual_assignment_candidates", {
          p_job_id: detail.job_id,
          p_search: search,
        })
        .abortSignal(signal);
      if (error) throw error;
      return data as { id: string; name: string; terms_version: number }[];
    },
  });
  const selected = (candidates.data ?? []).find((item) => item.id === lecturer);
  const person = (detail.responses ?? []).find(
    (item) => item.lecturer_id === lecturer,
  );
  const mutation = useMutation({
    mutationFn: async (
      action: "qualified" | "completed" | "revoked" | "assign",
    ) => {
      requireOnline();
      if ((!selected && !person) || !reason.trim())
        throw new Error("review_required");
      if (action !== "assign") {
        await qualifyTrainingModule(
          detail.job_id,
          lecturer,
          action,
          reason.trim(),
        );
        return;
      }
      if (!selected) throw new Error("assignment_unavailable");
      const key = request.forInput(
        `${detail.job_id}:${lecturer}:${detail.version}:${reason.trim()}`,
      );
      const result = await confirmTrainingBlockAssignment(
        detail.job_id,
        lecturer,
        detail.version,
        key,
        reason.trim(),
      );
      if (result.status !== "confirmed")
        throw new Error("assignment_unavailable");
      request.clear();
    },
    onSuccess: async () => {
      await Promise.all([
        client.invalidateQueries({ queryKey: ["training-blocks"] }),
        refreshJobState(client),
      ]);
    },
  });
  const choices = new Map(
    (detail.responses ?? []).map((item) => [
      item.lecturer_id,
      { name: item.name ?? item.lecturer_id, response: item.response },
    ]),
  );
  for (const candidate of candidates.data ?? []) {
    if (!choices.has(candidate.id))
      choices.set(candidate.id, { name: candidate.name, response: "" });
  }
  const disabled =
    !online || (!selected && !person) || !reason.trim() || mutation.isPending;
  return (
    <details onToggle={(event) => setOpen(event.currentTarget.open)}>
      <summary>
        {text(
          "Modulfreigabe und manuelle Zuweisung",
          "Module eligibility and manual allocation",
        )}
      </summary>
      {open && (
        <div className="section-stack">
          <Field
            id={`${id}-search`}
            label={text("Dozent:in suchen", "Find lecturer")}
          >
            <input
              value={search}
              onChange={(event) => {
                setSearch(event.target.value);
                setLecturer("");
              }}
            />
          </Field>
          <Field id={`${id}-lecturer`} label={text("Dozent:in", "Lecturer")}>
            <select
              value={lecturer}
              onChange={(event) => setLecturer(event.target.value)}
            >
              <option value="">
                {text("Person auswählen", "Choose a lecturer")}
              </option>
              {[...choices].map(([key, item]) => (
                <option value={key} key={key}>
                  {item.name}
                  {item.response === "reserved"
                    ? ` · ${text("Vorgemerkt", "Reserved")}`
                    : item.response === "interested"
                      ? ` · ${text("Interesse", "Interested")}`
                      : ""}
                </option>
              ))}
            </select>
          </Field>
          {candidates.isPending && online && <Loading />}
          {candidates.isError && (
            <ErrorState retry={() => void candidates.refetch()} />
          )}
          <Field
            id={`${id}-reason`}
            label={text("Begründung oder Nachweis", "Reason or evidence")}
          >
            <textarea
              value={reason}
              onChange={(event) => setReason(event.target.value)}
            />
          </Field>
          <div className="form-actions">
            <Button
              type="button"
              variant="secondary"
              disabled={disabled}
              onClick={() => mutation.mutate("qualified")}
            >
              {text("Modulfähigkeit bestätigen", "Confirm module capability")}
            </Button>
            <Button
              type="button"
              variant="secondary"
              disabled={disabled}
              onClick={() => mutation.mutate("completed")}
            >
              {text(
                "Erfolgreichen Ersteinsatz dokumentieren",
                "Record successful first block",
              )}
            </Button>
            <Button
              type="button"
              variant="secondary"
              disabled={disabled}
              onClick={() => mutation.mutate("revoked")}
            >
              {text("Modulfreigabe widerrufen", "Revoke module eligibility")}
            </Button>
            <Button
              type="button"
              disabled={
                disabled ||
                !selected ||
                detail.provisional ||
                detail.status !== "published"
              }
              onClick={() => mutation.mutate("assign")}
            >
              {text("Zuweisung verbindlich bestätigen", "Confirm allocation")}
            </Button>
          </div>
          {mutation.isError && (
            <Notice kind="error">
              {text(
                "Die Aktion wurde nicht bestätigt. Prüfe Freigabe und Auftragsstatus.",
                "The action was not confirmed. Check eligibility and assignment status.",
              )}
            </Notice>
          )}
          {mutation.isSuccess && (
            <Notice>{text("Änderung bestätigt.", "Change confirmed.")}</Notice>
          )}
        </div>
      )}
    </details>
  );
}
