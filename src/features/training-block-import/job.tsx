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
import { lifecycleQuery, refreshJobState } from "../jobs/lifecycle-api";
import { ManualAssignment } from "../jobs/manual-assignment";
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
  trainingBlockProvisionalNotice,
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
        {text("Kursassistenz", "Course assistance")}:{" "}
        {detail.course_assistance ?? text("Offen", "Open")}
      </p>
      {detail.provisional && (
        <Notice>
          {text(
            "Unter Vorbehalt. Eine verbindliche Übernahme ist bis zur Aufhebung gesperrt.",
            "Provisional. A binding claim is blocked until the hold is lifted.",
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
  if (detail.eligibility === "self_claim" && !detail.provisional) return null;
  if (
    detail.eligibility === "unavailable" ||
    (detail.provisional && detail.eligibility !== "interest")
  ) {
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
      {detail.response === "reserved" && !detail.provisional ? (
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

export function TrainingBlockNominalDuration({
  detail,
}: {
  detail: TrainingBlockReview;
}) {
  const { text } = useTrainingText();
  const provenance = detail.source_notes?.description_provenance;
  if (
    !detail.management ||
    !provenance ||
    typeof provenance !== "object" ||
    !("nominal_duration_label" in provenance) ||
    typeof provenance.nominal_duration_label !== "string"
  )
    return null;

  return (
    <p>
      {text(
        "Soll-Dauer laut Bausteinbeschreibung",
        "Nominal duration in the building block document",
      )}
      : {provenance.nominal_duration_label}
    </p>
  );
}

const provisionalNotice = trainingBlockProvisionalNotice(true);

function addProvisionalNotice(value: string, separator: string) {
  const content = value.trim();
  return content && !content.includes(provisionalNotice)
    ? `${provisionalNotice}${separator}${content}`
    : content;
}

function removeProvisionalNotice(value: string, separator: string) {
  const prefix = provisionalNotice + separator;
  return value.startsWith(prefix) ? value.slice(prefix.length) : value;
}

export function TrainingBlockManagement({
  actor,
  detail,
}: {
  actor: string;
  detail: TrainingBlockReview;
}) {
  const { text, language, de } = useTrainingText();
  const client = useQueryClient();
  const online = useOnline();
  const id = useId();
  const baseTitle = removeProvisionalNotice(detail.title, " · ");
  const baseDescription = removeProvisionalNotice(
    detail.description ?? "",
    "\n\n",
  );
  const [title, setTitle] = useState(baseTitle);
  const [code, setCode] = useState(detail.code ?? "");
  const [unknownCode, setUnknownCode] = useState(
    detail.code_reviewed_unknown ?? false,
  );
  const [description, setDescription] = useState(baseDescription);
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
  const [confirmed, setConfirmed] = useState(false);
  const [rights, setRights] = useState<string[]>([]);
  const cents = feeToCents(fee);
  const draft = detail.status === "draft";
  const reviewTitle = detail.provisional
    ? addProvisionalNotice(title, " · ")
    : title.trim();
  const reviewDescription = detail.provisional
    ? addProvisionalNotice(description, "\n\n")
    : description.trim();
  const titleTooLong = reviewTitle.length > 200;
  const descriptionTooLong = reviewDescription.length > 12000;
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
        title: reviewTitle || undefined,
        code: code.trim(),
        code_reviewed_unknown: !code.trim() && unknownCode,
        description: reviewDescription || undefined,
        terms: terms.trim() || undefined,
        lecturer_fee_cents: cents ?? undefined,
        delivery_type: delivery || undefined,
        location: location.trim() || undefined,
      }
    : {};
  const review = useMutation({
    mutationFn: (action: "review" | "publish" | "withdraw" | "clear") =>
      reviewTrainingBlock(
        detail.job_id,
        detail.version,
        action === "clear" ? "review" : action,
        action === "clear"
          ? {
              clear_provisional: true,
              reason: reason.trim(),
              title: baseTitle !== detail.title ? baseTitle : undefined,
              description:
                baseDescription !== (detail.description ?? "")
                  ? baseDescription
                  : undefined,
            }
          : action === "review"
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
    title !== baseTitle ||
    code !== (detail.code ?? "") ||
    (!code.trim() && unknownCode) !== (detail.code_reviewed_unknown ?? false) ||
    description !== baseDescription ||
    terms !== (detail.terms ?? "") ||
    cents !== (detail.lecturer_fee_cents ?? null) ||
    rights.length > 0 ||
    delivery !== (detail.delivery_type ?? "") ||
    location !== (detail.location ?? "");
  const ready =
    online && !review.isPending && confirmed && Boolean(reason.trim());
  const canPublish = ready && !dirty && detail.publication_ready;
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
      {detail.provisional && (
        <Notice>
          <p>{trainingBlockProvisionalNotice(de)}</p>
          <p>
            {draft
              ? text(
                  "Der Hinweis wird beim Speichern der Prüfung in Titel und Beschreibung aufgenommen.",
                  "The notice is added to the title and description when you save the review.",
                )
              : text(
                  "Für eine verbindliche Vergabe zuerst die Veröffentlichung zurücknehmen und den Vorbehalt im Entwurf aufheben.",
                  "To enable a confirmed allocation, first withdraw the offer and clear the hold in the draft.",
                )}
          </p>
        </Notice>
      )}
      <TrainingBlockNominalDuration detail={detail} />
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
            error={
              titleTooLong
                ? text(
                    "Der Titel einschließlich Vorbehalt darf höchstens 200 Zeichen haben.",
                    "The title including the notice may contain at most 200 characters.",
                  )
                : undefined
            }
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
            error={
              descriptionTooLong
                ? text(
                    "Die Beschreibung einschließlich Vorbehalt darf höchstens 12.000 Zeichen haben.",
                    "The description including the notice may contain at most 12,000 characters.",
                  )
                : undefined
            }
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
              disabled={
                !ready ||
                titleTooLong ||
                descriptionTooLong ||
                (fee !== "" && cents === null)
              }
              onClick={() => review.mutate("review")}
            >
              {text("Prüfung speichern", "Save review")}
            </Button>
            <Button
              type="button"
              disabled={!canPublish}
              onClick={() => review.mutate("publish")}
            >
              {detail.provisional
                ? text(
                    "Unter Vorbehalt veröffentlichen",
                    "Publish provisionally",
                  )
                : text("Auftrag veröffentlichen", "Publish assignment")}
            </Button>
            {detail.provisional && (
              <Button
                type="button"
                variant="secondary"
                disabled={!ready || dirty || reason.trim().length < 5}
                onClick={() => review.mutate("clear")}
              >
                {text(
                  "Vorbehalt ausdrücklich aufheben",
                  "Explicitly remove the provisional hold",
                )}
              </Button>
            )}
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
            disabled={!ready || reason.trim().length < 5}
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
      <div id="job-allocation" tabIndex={-1}>
        <TrainingBlockAllocation actor={actor} detail={detail} />
        {detail.management &&
          !detail.provisional &&
          (detail.status === "filled" || detail.status === "published") && (
            <TrainingBlockReplacement actor={actor} jobId={detail.job_id} />
          )}
      </div>
    </section>
  );
}

function TrainingBlockReplacement({
  actor,
  jobId,
}: {
  actor: string;
  jobId: string;
}) {
  const { text } = useTrainingText();
  const online = useOnline();
  const lifecycle = useQuery({
    ...lifecycleQuery(actor, jobId),
    enabled: online,
  });
  if (!lifecycle.isSuccess || !lifecycle.data.can_manage || !online)
    return null;
  const { claims, replaceable_claim_ids, version } = lifecycle.data;
  return claims
    .filter(
      (claim) =>
        claim.status === "confirmed" &&
        replaceable_claim_ids?.includes(claim.id),
    )
    .map((claim) => (
      <div key={claim.id} className="job-life-actions job-life-claim-actions">
        <span>
          {text("Bestätigte Besetzung", "Confirmed lecturer")} ·{" "}
          {claim.lecturer_name}
        </span>
        <ManualAssignment
          jobId={jobId}
          version={version}
          published={false}
          replacement={{ claimId: claim.id, lecturer: claim.lecturer_name }}
        />
      </div>
    ));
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
