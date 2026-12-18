/** Reviewed transfer of portable course data, separate from ordinary course editing. */
import { useEffect, useId, useMemo, useRef, useState } from "react";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import type { Session } from "@supabase/supabase-js";
import { Download, Upload } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Link } from "react-router-dom";
import { Field, Notice } from "../../components/common";
import { Button } from "../../components/ui/button";
import { Dialog } from "../../components/ui/dialog";
import { dateTime, dateTimeRange, money } from "../../lib/dates";
import { requireOnline, useOnline } from "../../lib/online";
import { sessionCacheBoundary } from "../auth/session-cache-boundary";
import {
  courseJsonExistingMatchHref,
  courseJsonMatchCandidates,
  getCourseJsonRejection,
  getCourseJsonTimingIssue,
  invalidateCourseJsonImports,
} from "./course-json-import-review";
import {
  downloadCompanyCourseJsonExample,
  downloadCourseJsonExample,
  downloadCourseJsonSchema,
} from "./course-json-download";
import {
  CourseJsonLecturerPicker,
  type CourseJsonLecturerAccount,
} from "./course-json-lecturer-picker";
import {
  CourseJsonValidationError,
  companyCourseJsonRejection,
  courseJsonExampleKinds,
  courseJsonOfferTotal,
  courseJsonRequiresCompany,
  readCourseJsonPackage,
  type CourseJsonExampleKind,
  type CourseJsonPackage,
} from "./course-json-package";
import type {
  CourseJsonExistingCandidate,
  CourseJsonExistingMatch,
} from "./course-json-batch-existing";
import { useInternalCourseAccounts } from "./course-json-internal-accounts";
import "./course-json-transfer-i18n";
import "./course-json-transfer.css";

type ImportProps = {
  session: Session;
  organisations: readonly {
    id: string;
    name: string;
    archived_at?: string | null;
  }[];
  canManageOffers: boolean;
  canImportInternalPrices?: boolean;
  companyOnly?: boolean;
  preferredOrganisationId?: string;
  routeOpen?: boolean;
  onRouteClose?: () => void;
};

type ExportProps = {
  session: Session;
  title: string;
  templateId?: string | null;
  runId?: string | null;
  jobId?: string | null;
};

type BatchReview =
  typeof import("./course-json-batch-review").CourseJsonBatchReview;
type BatchSelection = { key: string; files: File[] } & (
  { status: "loading" | "error" } | { status: "ready"; Review: BatchReview }
);

type ImportAttempt = {
  packageData: CourseJsonPackage;
  organisationId: string | null;
  publish: boolean;
  assign: boolean;
  createCopy: boolean;
  existingJobId?: string;
  requestId: string;
};

const withoutCompany = "none";
const exampleLabels = {
  course: "exampleCourse",
  template: "exampleTemplate",
  marketplace: "exampleMarketplace",
  offer: "exampleOffer",
  priced: "examplePriced",
  company: "exampleCompany",
} as const;

function useTransferSignal() {
  const operation = useRef<AbortController | null>(null);
  useEffect(() => () => operation.current?.abort(), []);
  return () => {
    operation.current?.abort();
    operation.current = new AbortController();
    return operation.current.signal;
  };
}

function sessionKey(session: Session) {
  return `${session.user.id}:${sessionCacheBoundary(session.access_token) ?? "local"}`;
}

export function CourseJsonImportTool(props: ImportProps) {
  return <CourseJsonImportDialog key={sessionKey(props.session)} {...props} />;
}

function CourseJsonImportDialog({
  session,
  organisations,
  canManageOffers,
  canImportInternalPrices = false,
  companyOnly = false,
  preferredOrganisationId,
  routeOpen,
  onRouteClose,
}: ImportProps) {
  const { t } = useTranslation("courseJsonTransfer");
  const prefix = useId();
  const client = useQueryClient();
  const online = useOnline();
  const startOperation = useTransferSignal();
  const [open, setOpen] = useState(false);
  const [exampleKind, setExampleKind] =
    useState<CourseJsonExampleKind>("course");
  const [destination, setDestination] = useState("");
  const [confirmedCompany, setConfirmedCompany] = useState<string>();
  const [publish, setPublish] = useState(false);
  const [assign, setAssign] = useState(false);
  const [lecturerOverride, setLecturerOverride] =
    useState<CourseJsonLecturerAccount>();
  const [attempt, setAttempt] = useState<ImportAttempt>();
  const [existing, setExisting] = useState<{
    fingerprint: string;
    matches: CourseJsonExistingMatch[] | null;
  }>();
  const [matchRetry, setMatchRetry] = useState(0);
  const [jobChoice, setJobChoice] = useState<{
    confirmation: string;
    id: string;
  }>();
  const [copyChoice, setCopyChoice] = useState<string>();
  const [trigger, setTrigger] = useState<HTMLButtonElement | null>(null);
  const [batch, setBatch] = useState<BatchSelection>();
  const [batchBusy, setBatchBusy] = useState(false);
  const [batchStarted, setBatchStarted] = useState(false);

  const readFile = useMutation({
    gcTime: 0,
    retry: false,
    networkMode: "always",
    mutationFn: async (file: File) => ({
      name: file.name,
      packageData: await readCourseJsonPackage(file),
    }),
  });
  const applyPackage = useMutation({
    gcTime: 0,
    retry: false,
    networkMode: "always",
    mutationFn: async ({
      input,
      signal,
    }: {
      input: ImportAttempt;
      signal: AbortSignal;
    }) => {
      requireOnline();
      const { importCompanyCourseJsonPackage, importCourseJsonPackage } =
        await import("./course-json-api");
      if (companyOnly)
        return importCompanyCourseJsonPackage({ session, signal, ...input });
      return importCourseJsonPackage({ session, signal, ...input });
    },
    onSuccess: (receipt) =>
      invalidateCourseJsonImports(client, session.user.id, [receipt]),
  });
  const busy =
    readFile.isPending ||
    applyPackage.isPending ||
    batchBusy ||
    batch?.status === "loading";
  const availableExamples = courseJsonExampleKinds.filter(
    (kind) =>
      canManageOffers ||
      kind === "course" ||
      kind === "template" ||
      (companyOnly && kind === "marketplace"),
  );
  const selectedExample = availableExamples.includes(exampleKind)
    ? exampleKind
    : "course";
  const source = readFile.data;
  const sourceOffer = source?.packageData.offer;
  const recorded = sourceOffer?.publication === "recorded";
  const companyRejection =
    companyOnly && source
      ? companyCourseJsonRejection(source.packageData)
      : undefined;
  const run = source?.packageData.run;
  const activeCompanies = organisations.filter(
    ({ archived_at }) => !archived_at,
  );
  const sourceCompany = source?.packageData.organisation_name;
  const matchingCompanies = sourceCompany
    ? activeCompanies.filter(({ name }) => name === sourceCompany)
    : [];
  const suggestedCompany =
    matchingCompanies.length === 1 ? matchingCompanies[0] : undefined;
  const companyDestination = companyOnly
    ? (activeCompanies.find(({ id }) => id === preferredOrganisationId) ??
      (activeCompanies.length === 1 ? activeCompanies[0] : undefined))
    : undefined;
  const selectedCompany = attempt
    ? (attempt.organisationId ?? withoutCompany)
    : destination || companyDestination?.id || suggestedCompany?.id || "";
  const canChooseLecturer =
    !companyOnly && canManageOffers && Boolean(sourceOffer);
  const internalPrice = sourceOffer?.internal_customer_price;
  const accountNames = useMemo(
    () =>
      internalPrice && sourceOffer?.assignee
        ? [sourceOffer.assignee.display_name]
        : [],
    [sourceOffer, internalPrice],
  );
  const resolveAccount = useInternalCourseAccounts(
    session.user.id,
    accountNames,
    canChooseLecturer && canImportInternalPrices && online,
  );
  const accountMatch = resolveAccount(sourceOffer);
  const selectedLecturer = canChooseLecturer
    ? (lecturerOverride ?? accountMatch.account)
    : undefined;
  const internalIssue = !internalPrice
    ? undefined
    : !canImportInternalPrices
      ? "internalPricePermission"
      : selectedLecturer
        ? undefined
        : accountMatch.issue;
  const offer =
    attempt?.packageData.offer ??
    (selectedLecturer && sourceOffer
      ? { ...sourceOffer, assignee: selectedLecturer }
      : sourceOffer);
  const knownRejection = getCourseJsonRejection(applyPackage.error);
  const total = source ? courseJsonOfferTotal(source.packageData) : undefined;
  const reviewIssue =
    source && !attempt
      ? (internalIssue ??
        getCourseJsonTimingIssue(source.packageData) ??
        (total && "issue" in total ? total.issue : undefined))
      : undefined;
  const companyRequired =
    companyOnly ||
    Boolean(source && courseJsonRequiresCompany(source.packageData));
  const canImportOffer = !offer || canManageOffers || companyOnly;
  const offerReady = Boolean(
    offer?.audience === "company" || (offer?.pricing && offer.terms?.trim()),
  );
  const destinationValid =
    selectedCompany === withoutCompany
      ? !companyRequired
      : activeCompanies.some(({ id }) => id === selectedCompany);
  const fingerprint =
    (open || routeOpen) &&
    online &&
    source &&
    destinationValid &&
    canImportOffer &&
    !companyRejection &&
    !reviewIssue &&
    !attempt
      ? JSON.stringify(
          courseJsonMatchCandidates(
            "single",
            source.packageData,
            selectedCompany === withoutCompany ? null : selectedCompany,
          ),
        )
      : "";
  if (existing && existing.fingerprint !== fingerprint) setExisting(undefined);
  const matches =
    fingerprint && existing?.fingerprint === fingerprint
      ? existing.matches
      : undefined;
  const copyConfirmation = matches?.length
    ? JSON.stringify([fingerprint, matches.map(({ kind, id }) => [kind, id])])
    : undefined;
  const createCopy = Boolean(
    copyConfirmation && copyChoice === copyConfirmation,
  );

  const matchingJobs = matches?.filter(({ kind }) => kind === "job") ?? [];
  const existingJobId =
    internalPrice &&
    !createCopy &&
    jobChoice &&
    jobChoice.confirmation === copyConfirmation &&
    matchingJobs.some(({ id }) => id === jobChoice.id)
      ? jobChoice.id
      : undefined;

  // Ignore responses for a superseded destination or a closed dialog. The import
  // transaction also checks matches, including records that appear after review.
  useEffect(() => {
    if (!fingerprint) return;
    const request = new AbortController();
    async function checkExisting() {
      try {
        const { previewExistingCourseJsonItems } =
          await import("./course-json-batch-existing");
        const candidates = JSON.parse(
          fingerprint,
        ) as CourseJsonExistingCandidate[];
        const result = await previewExistingCourseJsonItems(
          candidates,
          session,
          request.signal,
        );
        if (!request.signal.aborted)
          setExisting({
            fingerprint,
            matches: candidates.flatMap(({ key }) => result[key] ?? []),
          });
      } catch {
        if (!request.signal.aborted)
          setExisting({ fingerprint, matches: null });
      }
    }
    void checkExisting();
    return () => request.abort();
  }, [fingerprint, matchRetry, session]);

  const confirmed = confirmedCompany === selectedCompany;
  const canApply =
    online &&
    confirmed &&
    canImportOffer &&
    !companyRejection &&
    !knownRejection &&
    !reviewIssue &&
    (Boolean(attempt) ||
      (destinationValid &&
        Boolean(matches) &&
        (!matches?.length || internalPrice || createCopy) &&
        (!publish || offerReady)));
  const submitLabel =
    companyOnly && offer
      ? t("submitCompanyOffer")
      : internalPrice
        ? t("internalPriceApply")
        : recorded
          ? t("recordedApply")
          : publish
            ? t("importAndPublish")
            : run || offer
              ? t("importAsDraft")
              : t("importTemplate");
  const receipt = applyPackage.data;
  const clientRequest =
    receipt &&
    "client_request_id" in receipt &&
    typeof receipt.client_request_id === "string"
      ? receipt.client_request_id
      : null;

  function changeOpen(nextOpen: boolean) {
    setOpen(nextOpen);
    if (!nextOpen && batch) reset();
    if (!nextOpen && routeOpen) onRouteClose?.();
  }

  function reset() {
    readFile.reset();
    applyPackage.reset();
    setDestination("");
    setConfirmedCompany(undefined);
    setPublish(false);
    setAssign(false);
    setLecturerOverride(undefined);
    setAttempt(undefined);
    setExisting(undefined);
    setCopyChoice(undefined);
    setJobChoice(undefined);
    setBatch(undefined);
    setBatchBusy(false);
    setBatchStarted(false);
  }

  /** Keep the larger batch and duplicate-check code off the single-file and export paths. */
  async function reviewBatch(files: File[]) {
    const key = crypto.randomUUID();
    setBatch({ key, files, status: "loading" });
    try {
      const { CourseJsonBatchReview } =
        await import("./course-json-batch-review");
      setBatchBusy(true);
      setBatch((current) =>
        current?.key === key
          ? { key, files, status: "ready", Review: CourseJsonBatchReview }
          : current,
      );
    } catch {
      setBatch((current) =>
        current?.key === key ? { key, files, status: "error" } : current,
      );
    }
  }

  /** A retry of the lookup or a confirmed conflict clears the previous copy choice. */
  function recheckExisting() {
    setExisting(undefined);
    setCopyChoice(undefined);
    setJobChoice(undefined);
    setMatchRetry((revision) => revision + 1);
  }

  function returnToReview() {
    recheckExisting();
    applyPackage.reset();
    setConfirmedCompany(undefined);
    setAttempt(undefined);
  }

  function startImport() {
    if (!source || !canApply || busy) return;
    const input = attempt ?? {
      packageData: selectedLecturer
        ? { ...source.packageData, offer }
        : source.packageData,
      organisationId:
        selectedCompany === withoutCompany ? null : selectedCompany,
      publish: Boolean(internalPrice) || recorded || publish,
      assign: Boolean(internalPrice) || recorded || (publish && assign),
      createCopy,
      ...(existingJobId ? { existingJobId } : {}),
      requestId: crypto.randomUUID(),
    };
    setAttempt(input);
    applyPackage.mutate({ input, signal: startOperation() });
  }

  return (
    <>
      <Button
        ref={setTrigger}
        type="button"
        variant="secondary"
        onClick={() => changeOpen(true)}
      >
        <Upload size={17} aria-hidden="true" />
        {t("importTitle")}
      </Button>
      <Dialog
        open={open || Boolean(routeOpen)}
        onOpenChange={changeOpen}
        closeDisabled={busy}
        returnFocusTo={trigger}
        title={t("importTitle")}
        description={t(
          companyOnly ? "companyImportDescription" : "importDescription",
        )}
        wide
      >
        {receipt ? (
          <section aria-label={t("preview")} className="course-json-transfer">
            <Notice>
              {t(
                internalPrice
                  ? "internalPriceSaved"
                  : clientRequest
                    ? "submittedCompanyOffer"
                    : receipt.published
                      ? attempt?.assign
                        ? "importedAssigned"
                        : "importedPublished"
                      : "imported",
              )}
            </Notice>
            <div className="page-actions">
              {clientRequest && (
                <Button asChild>
                  <Link onClick={() => setOpen(false)} to="/courses">
                    {t("openCompanyRequest")}
                  </Link>
                </Button>
              )}
              {receipt.job_id && (
                <Button asChild>
                  <Link
                    onClick={() => setOpen(false)}
                    to={`/jobs/${receipt.job_id}`}
                  >
                    {t("openOffer")}
                  </Link>
                </Button>
              )}
              {receipt.course_run_id && (
                <Button
                  asChild
                  variant={receipt.job_id ? "secondary" : "default"}
                >
                  <Link
                    onClick={() => setOpen(false)}
                    to={`/courses?run=${receipt.course_run_id}`}
                  >
                    {t("openCourse")}
                  </Link>
                </Button>
              )}
              {receipt.template_id && (
                <Button
                  asChild
                  variant={
                    receipt.job_id || receipt.course_run_id
                      ? "secondary"
                      : "default"
                  }
                >
                  <Link
                    onClick={() => setOpen(false)}
                    to={`/courses?tab=templates&template=${receipt.template_id}`}
                  >
                    {t("openTemplate")}
                  </Link>
                </Button>
              )}
              <Button type="button" variant="secondary" onClick={reset}>
                {t("nextImport")}
              </Button>
            </div>
          </section>
        ) : (
          <div className="course-json-transfer">
            <Field label={t("chooseFile")} id={`${prefix}-file`}>
              <input
                type="file"
                accept=".json,.zip,application/json,application/zip,application/x-zip-compressed"
                multiple
                disabled={busy || batchStarted || Boolean(attempt)}
                onChange={(event) => {
                  const files = Array.from(event.currentTarget.files ?? []);
                  if (!files.length) return;
                  // Allow choosing the same file again after correcting it.
                  event.currentTarget.value = "";
                  reset();
                  if (files.length === 1 && !/\.zip$/i.test(files[0].name)) {
                    readFile.mutate(files[0]);
                  } else {
                    void reviewBatch(files);
                  }
                }}
              />
            </Field>
            {batch?.status === "loading" && (
              <p role="status">
                {t("batchReading", { count: batch.files.length })}
              </p>
            )}
            {batch?.status === "error" && (
              <Notice kind="error">
                {t("batchLoadError")}
                <Button
                  type="button"
                  variant="secondary"
                  onClick={() => void reviewBatch(batch.files)}
                >
                  {t("retry")}
                </Button>
              </Notice>
            )}
            {batch?.status === "ready" && (
              <batch.Review
                key={batch.key}
                files={batch.files}
                session={session}
                organisations={organisations}
                companyOnly={companyOnly}
                preferredOrganisationId={preferredOrganisationId}
                canManageOffers={canManageOffers}
                canImportInternalPrices={canImportInternalPrices}
                Preview={CourseJsonPreview}
                onBusyChange={setBatchBusy}
                onStarted={setBatchStarted}
                onReset={reset}
                onNavigate={() => changeOpen(false)}
              />
            )}
            {!source && !batch && (
              <>
                <Field label={t("exampleKind")} id={`${prefix}-example`}>
                  <select
                    value={selectedExample}
                    disabled={busy}
                    onChange={(event) => {
                      const next = availableExamples.find(
                        (kind) => kind === event.currentTarget.value,
                      );
                      if (next) setExampleKind(next);
                    }}
                  >
                    {availableExamples.map((kind) => (
                      <option value={kind} key={kind}>
                        {t(
                          companyOnly && kind === "course"
                            ? "companyExampleCourse"
                            : companyOnly && kind === "marketplace"
                              ? "companyExampleOffer"
                              : exampleLabels[kind],
                        )}
                      </option>
                    ))}
                  </select>
                </Field>
                <div className="page-actions">
                  <Button
                    type="button"
                    variant="secondary"
                    disabled={busy}
                    onClick={() =>
                      companyOnly
                        ? downloadCompanyCourseJsonExample(selectedExample)
                        : downloadCourseJsonExample(selectedExample)
                    }
                  >
                    <Download size={17} aria-hidden="true" />
                    {t("downloadExample")}
                  </Button>
                  <Button
                    type="button"
                    variant="secondary"
                    disabled={busy}
                    onClick={downloadCourseJsonSchema}
                  >
                    {t("schema")}
                  </Button>
                </div>
              </>
            )}
            {readFile.isPending && <p role="status">{t("readFile")}</p>}
            {readFile.error && (
              <Notice kind="error">
                {t("invalidFile")}
                {readFile.error instanceof CourseJsonValidationError &&
                  readFile.error.issues.length > 0 && (
                    <ul>
                      {readFile.error.issues
                        .slice(0, 5)
                        .map(({ path, message, pricingIssue }, index) => (
                          <li key={index}>
                            <code>{path}</code>{" "}
                            {pricingIssue ? t(pricingIssue) : message}
                          </li>
                        ))}
                    </ul>
                  )}
              </Notice>
            )}
            {source && (
              <>
                <CourseJsonPreview {...source} />
                {reviewIssue && <Notice kind="error">{t(reviewIssue)}</Notice>}
                {companyRejection && (
                  <Notice kind="error">{t(companyRejection)}</Notice>
                )}
                <Field
                  id={`${prefix}-destination`}
                  label={t("company")}
                  hint={
                    sourceCompany
                      ? t(
                          suggestedCompany
                            ? "sourceCompanyMatched"
                            : matchingCompanies.length > 1
                              ? "sourceCompanyAmbiguous"
                              : "sourceCompanyUnavailable",
                          { company: sourceCompany },
                        )
                      : undefined
                  }
                >
                  <select
                    value={selectedCompany}
                    onChange={(event) => {
                      setDestination(event.target.value);
                      setConfirmedCompany(undefined);
                      setCopyChoice(undefined);
                      setJobChoice(undefined);
                      setAssign(false);
                    }}
                    disabled={busy || Boolean(attempt)}
                  >
                    <option value="">{t("chooseCompany")}</option>
                    {attempt &&
                      selectedCompany !== withoutCompany &&
                      !activeCompanies.some(
                        ({ id }) => id === selectedCompany,
                      ) && (
                        <option value={selectedCompany}>
                          {t("unavailableDestination")}
                        </option>
                      )}
                    {!companyRequired && (
                      <option value={withoutCompany}>{t("noCompany")}</option>
                    )}
                    {activeCompanies.map(({ id, name }) => (
                      <option key={id} value={id}>
                        {name}
                      </option>
                    ))}
                  </select>
                </Field>
                {companyRequired && !activeCompanies.length && (
                  <Notice kind="error">{t("noDestinationAvailable")}</Notice>
                )}
                {!canImportOffer && (
                  <Notice kind="error">{t("needsOfferPermission")}</Notice>
                )}
                {fingerprint && matches === undefined && (
                  <p role="status">{t("batchCheckingExisting")}</p>
                )}
                {matches === null && (
                  <Notice kind="error">
                    {t("batchExistingCheckFailed")}
                    <Button
                      type="button"
                      variant="secondary"
                      onClick={recheckExisting}
                    >
                      {t("retry")}
                    </Button>
                  </Notice>
                )}
                {copyConfirmation && (
                  <div className="course-json-batch-matches">
                    <p>
                      {t(
                        internalPrice
                          ? "internalPriceExisting"
                          : "batchExistingFound",
                      )}
                    </p>
                    <ul className="course-json-list">
                      {matches?.map((match) => (
                        <li key={`${match.kind}:${match.id}`}>
                          <Link
                            className="text-link"
                            onClick={() => changeOpen(false)}
                            to={courseJsonExistingMatchHref(match)}
                          >
                            {match.label}
                          </Link>
                        </li>
                      ))}
                    </ul>
                    {internalPrice &&
                      matchingJobs.length > 0 &&
                      !createCopy && (
                        <Field
                          id={`${prefix}-existing`}
                          label={t("internalExistingTarget")}
                        >
                          <select
                            value={existingJobId ?? ""}
                            disabled={busy}
                            onChange={(event) => {
                              setJobChoice({
                                confirmation: copyConfirmation,
                                id: event.target.value,
                              });
                              setConfirmedCompany(undefined);
                            }}
                          >
                            <option value="">
                              {t("internalAutomaticTarget")}
                            </option>
                            {matchingJobs.map((match) => (
                              <option key={match.id} value={match.id}>
                                {match.label} · {match.id.slice(0, 8)}
                              </option>
                            ))}
                          </select>
                        </Field>
                      )}
                    <label className="course-json-check">
                      <input
                        type="checkbox"
                        checked={createCopy}
                        disabled={busy}
                        onChange={(event) => {
                          setCopyChoice(
                            event.target.checked ? copyConfirmation : undefined,
                          );
                          setJobChoice(undefined);
                          if (internalPrice) setConfirmedCompany(undefined);
                        }}
                      />
                      <span>
                        {t(
                          internalPrice
                            ? "internalParallelCopy"
                            : "batchCreateCopy",
                        )}
                      </span>
                    </label>
                  </div>
                )}
                {canChooseLecturer && (
                  <CourseJsonLecturerPicker
                    id={`${prefix}-lecturer`}
                    actor={session.user.id}
                    selected={selectedLecturer}
                    hasSourceLecturer={Boolean(sourceOffer?.assignee)}
                    disabled={!online || busy || Boolean(attempt)}
                    onSelect={(account) => {
                      setLecturerOverride(account);
                      setJobChoice(undefined);
                      if (internalPrice) setCopyChoice(undefined);
                      setConfirmedCompany(undefined);
                      setAssign(false);
                    }}
                  />
                )}
                {recorded && !internalPrice && <p>{t("recordedHelp")}</p>}
                {offer && canManageOffers && !recorded && !internalPrice && (
                  <label className="course-json-check">
                    <input
                      type="checkbox"
                      checked={publish}
                      onChange={(event) => {
                        setPublish(event.target.checked);
                        setAssign(false);
                        setConfirmedCompany(undefined);
                      }}
                      disabled={
                        busy ||
                        Boolean(attempt) ||
                        !offerReady ||
                        Boolean(reviewIssue)
                      }
                    />
                    <span>
                      {t("publish")}
                      <small>
                        {t(offerReady ? "publishHelp" : "publishNeedsPrice")}
                      </small>
                    </span>
                  </label>
                )}
                {offer?.assignee &&
                  publish &&
                  canManageOffers &&
                  !recorded &&
                  !internalPrice && (
                    <label className="course-json-check">
                      <input
                        type="checkbox"
                        checked={assign}
                        onChange={(event) => {
                          setAssign(event.target.checked);
                          setConfirmedCompany(undefined);
                        }}
                        disabled={busy || Boolean(attempt)}
                      />
                      <span>
                        {t("assign", { name: offer.assignee.display_name })}
                        <small>{t("assignHelp")}</small>
                      </span>
                    </label>
                  )}
                <label className="course-json-check">
                  <input
                    type="checkbox"
                    checked={confirmed}
                    onChange={(event) =>
                      setConfirmedCompany(
                        event.target.checked ? selectedCompany : undefined,
                      )
                    }
                    disabled={busy || Boolean(attempt)}
                  />
                  <span>{t("reviewConfirmation")}</span>
                </label>
                {applyPackage.isPending && (
                  <p role="status">{t("importing")}</p>
                )}
                {applyPackage.isError && (
                  <Notice kind="error">
                    {t(knownRejection ?? "importError")}
                  </Notice>
                )}
                {!online && <p role="status">{t("offline")}</p>}
                <div className="page-actions">
                  {knownRejection ? (
                    <Button type="button" onClick={returnToReview}>
                      {t("reviewAgain")}
                    </Button>
                  ) : (
                    <Button
                      type="button"
                      disabled={!canApply || busy}
                      onClick={startImport}
                    >
                      {applyPackage.isError ? t("retry") : submitLabel}
                    </Button>
                  )}
                </div>
              </>
            )}
          </div>
        )}
      </Dialog>
    </>
  );
}

function CourseJsonPreview({
  name,
  packageData,
}: {
  name: string;
  packageData: CourseJsonPackage;
}) {
  const { t, i18n } = useTranslation("courseJsonTransfer");
  const locale = i18n.resolvedLanguage ?? i18n.language;
  const { course, offer, run, materials = [] } = packageData;
  const pricing = offer?.pricing;
  const total = courseJsonOfferTotal(packageData);
  const budget = course.planning_budget;
  const usesCourse = offer?.linked_course !== false;
  const examRequired = run?.exam_required ?? course.exam_required;
  const details = [
    { label: t("description"), value: course.description },
    { label: t("syllabus"), value: course.syllabus },
    { label: t("prerequisites"), value: course.prerequisites },
  ].filter(({ value }) => value?.trim());
  const title = usesCourse ? course.title : (offer?.title ?? course.title);
  return (
    <section className="course-json-preview">
      <h3>{t("preview")}</h3>
      <dl className="course-json-facts">
        <div>
          <dt>{t("source")}</dt>
          <dd>{name}</dd>
        </div>
        <div>
          <dt>{t(usesCourse ? (run ? "course" : "template") : "offer")}</dt>
          <dd>{title}</dd>
        </div>
        {usesCourse && examRequired !== undefined && (
          <div>
            <dt>{t("examRequired")}</dt>
            <dd>{t(examRequired ? "yes" : "no")}</dd>
          </div>
        )}
        {run && (
          <>
            <div>
              <dt>{t("timeZone")}</dt>
              <dd>{run.time_zone}</dd>
            </div>
            <div>
              <dt>{t("deliveryMode")}</dt>
              <dd>
                {[t(run.delivery_type), run.venue].filter(Boolean).join(" · ")}
              </dd>
            </div>
          </>
        )}
        {run?.teaching_language && (
          <div>
            <dt>{t("language")}</dt>
            <dd>{t(run.teaching_language === "de" ? "german" : "english")}</dd>
          </div>
        )}
        {usesCourse && budget && (
          <div>
            <dt>{t("budget")}</dt>
            <dd>
              {money(budget.amount, budget.currency, locale)} ·{" "}
              {t(budget.rate_unit ?? "fixed_total")}
            </dd>
          </div>
        )}
      </dl>
      {usesCourse && Boolean(course.topics?.length) && (
        <p>
          <strong>{t("topics")}</strong> ·{" "}
          {course.topics
            ?.map(({ label_de, label_en }) =>
              locale.startsWith("de") ? label_de : label_en,
            )
            .join(", ")}
        </p>
      )}
      {usesCourse && details.length > 0 && (
        <details>
          <summary>{t("details")}</summary>
          <dl className="course-json-facts course-json-copy">
            {details.map(({ label, value }) => (
              <div key={label}>
                <dt>{label}</dt>
                <dd>{value}</dd>
              </div>
            ))}
          </dl>
        </details>
      )}
      {run?.delivery && (
        <details>
          <summary>{t("deliveryDetails")}</summary>
          <CourseJsonDeliveryFacts config={run.delivery.defaults} />
          {run.delivery.overrides_enabled &&
            Boolean(run.delivery.overrides?.length) && (
              <ul className="course-json-list">
                {run.delivery.overrides?.map(
                  ({ starts_at, ends_at, config }) => (
                    <li key={starts_at}>
                      {dateTimeRange(starts_at, ends_at, locale, run.time_zone)}
                      <CourseJsonDeliveryFacts config={config} />
                    </li>
                  ),
                )}
              </ul>
            )}
        </details>
      )}
      {run && (
        <details>
          <summary>
            {t("sessions")} ({run.sessions.length})
          </summary>
          <ol className="course-json-list">
            {run.sessions.map(({ starts_at, ends_at }) => (
              <li key={starts_at}>
                {dateTimeRange(starts_at, ends_at, locale, run.time_zone)}
              </li>
            ))}
          </ol>
        </details>
      )}
      {offer && (
        <div className="course-json-offer">
          <h4>{t("offer")}</h4>
          {offer.internal_customer_price && (
            <p>
              <strong>
                {t("internalPriceSummary", {
                  amount: money(offer.internal_customer_price, "EUR", locale),
                })}
              </strong>
            </p>
          )}
          <p>
            {[
              usesCourse && offer.title,
              t(
                offer.audience === "company"
                  ? "offerCompany"
                  : "offerMarketplace",
              ),
            ]
              .filter(Boolean)
              .join(" · ")}
          </p>
          <dl className="course-json-facts">
            {offer.publication && (
              <div>
                <dt>{t("publicationSource")}</dt>
                <dd>
                  {t(
                    offer.publication === "published"
                      ? "publicationPublished"
                      : offer.publication === "recorded"
                        ? "publicationRecorded"
                        : "publicationDraft",
                  )}
                </dd>
              </div>
            )}
            {offer.location !== undefined && (
              <div>
                <dt>{t("offerLocation")}</dt>
                <dd>{offer.location || t("emptyOfferLocation")}</dd>
              </div>
            )}
            {offer.assignee && (
              <div>
                <dt>{t("sourceAssignee")}</dt>
                <dd>{offer.assignee.display_name}</dd>
              </div>
            )}
            {offer.claim_deadline && (
              <div>
                <dt>{t("claimDeadline")}</dt>
                <dd>
                  {dateTime(
                    offer.claim_deadline,
                    locale,
                    run?.time_zone ?? "UTC",
                  )}
                </dd>
              </div>
            )}
            {offer.requires_contract && (
              <div>
                <dt>{t("requiresContract")}</dt>
                <dd>{t("yes")}</dd>
              </div>
            )}
            {pricing && (
              <>
                <div>
                  <dt>{t(pricing.basis)}</dt>
                  <dd>
                    {money(pricing.amount, pricing.currency, locale)} ·{" "}
                    {t(pricing.rate_unit)}
                  </dd>
                </div>
                {pricing.rate_unit !== "fixed_total" &&
                  total &&
                  "total" in total && (
                    <div>
                      <dt>
                        {t(
                          total.derived
                            ? "scheduledTotalAmount"
                            : "totalAmount",
                        )}
                      </dt>
                      <dd>{money(total.total, total.currency, locale)}</dd>
                    </div>
                  )}
              </>
            )}
          </dl>
          {offer.training_components && pricing && (
            <details>
              <summary>
                {t("trainingComponents")} (
                {offer.training_components.configuration.components.length})
              </summary>
              <ul className="course-json-list">
                {offer.training_components.configuration.components.map(
                  (component, index) => (
                    <li key={index}>
                      {component.label || component.kind} ·{" "}
                      {component.customer_rate} {pricing.currency}
                    </li>
                  ),
                )}
              </ul>
            </details>
          )}
          {Boolean(offer.topics?.length) && (
            <p>
              <strong>{t("topics")}</strong> ·{" "}
              {offer.topics
                ?.map(({ label_de, label_en }) =>
                  locale.startsWith("de") ? label_de : label_en,
                )
                .join(", ")}
            </p>
          )}
          {(offer.terms?.trim() || offer.description?.trim()) && (
            <details>
              <summary>{t("offerTerms")}</summary>
              <div className="course-json-copy">
                {offer.description?.trim() && <p>{offer.description}</p>}
                {offer.terms?.trim() && <p>{offer.terms}</p>}
              </div>
            </details>
          )}
        </div>
      )}
      {materials.length ? (
        <div>
          <h4>
            {t("files")} ({materials.length})
          </h4>
          <ul className="course-json-list">
            {materials.map(
              ({ name, audience, category, size_bytes, sha256 }) => (
                <li key={`${name}-${sha256}-${audience}-${category}`}>
                  <strong>{name}</strong>
                  <span>
                    {" "}
                    · {t(category)} · {t(audience)} ·{" "}
                    {Math.ceil(size_bytes / 1024).toLocaleString(locale)} KiB
                  </span>
                </li>
              ),
            )}
          </ul>
        </div>
      ) : (
        <p>{t("noFiles")}</p>
      )}
    </section>
  );
}

type PortableDeliveryConfig = NonNullable<
  NonNullable<CourseJsonPackage["run"]>["delivery"]
>["defaults"];

function CourseJsonDeliveryFacts({
  config,
}: {
  config: PortableDeliveryConfig;
}) {
  const { t } = useTranslation("courseJsonTransfer");
  return (
    <dl className="course-json-facts">
      {config.mode && (
        <div>
          <dt>{t("deliveryMode")}</dt>
          <dd>{t(config.mode)}</dd>
        </div>
      )}
      {config.venue_name && (
        <div>
          <dt>{t("venue")}</dt>
          <dd>{config.venue_name}</dd>
        </div>
      )}
      {config.meeting_platform && (
        <div>
          <dt>{t("meetingPlatform")}</dt>
          <dd>{t(config.meeting_platform)}</dd>
        </div>
      )}
    </dl>
  );
}

export function CourseJsonExportTool(props: ExportProps) {
  return <CourseJsonExportDialog key={sessionKey(props.session)} {...props} />;
}

function CourseJsonExportDialog({
  session,
  title,
  templateId = null,
  runId = null,
  jobId = null,
}: ExportProps) {
  const { t } = useTranslation("courseJsonTransfer");
  const online = useOnline();
  const startOperation = useTransferSignal();
  const [open, setOpen] = useState(false);
  const [trigger, setTrigger] = useState<HTMLButtonElement | null>(null);
  const [includeBudget, setIncludeBudget] = useState(false);
  const [includeMaterials, setIncludeMaterials] = useState(false);
  const [includeAssignee, setIncludeAssignee] = useState(false);
  const download = useMutation({
    gcTime: 0,
    retry: false,
    networkMode: "always",
    mutationFn: async (signal: AbortSignal) => {
      requireOnline();
      const { exportCourseJsonPackage } = await import("./course-json-api");
      await exportCourseJsonPackage({
        session,
        templateId,
        runId,
        jobId,
        includeBudget,
        includeMaterials,
        includeAssignee,
        signal,
      });
    },
  });

  function show() {
    download.reset();
    setIncludeBudget(false);
    setIncludeMaterials(false);
    setIncludeAssignee(false);
    setOpen(true);
  }

  const exportLabel = t(jobId ? "exportOffer" : "export");
  return (
    <>
      <Button
        type="button"
        variant="secondary"
        aria-haspopup="dialog"
        onClick={(event) => {
          setTrigger(event.currentTarget);
          show();
        }}
      >
        <Download size={17} aria-hidden="true" />
        {exportLabel}
      </Button>
      <Dialog
        open={open}
        onOpenChange={setOpen}
        returnFocusTo={trigger}
        closeDisabled={download.isPending}
        title={exportLabel}
        description={t("exportDescription", { title })}
      >
        <div className="course-json-transfer">
          <p>{t(jobId ? "offerExportContents" : "exportOmissions")}</p>
          <label className="course-json-check">
            <input
              type="checkbox"
              checked={includeBudget}
              onChange={(event) => setIncludeBudget(event.target.checked)}
              disabled={download.isPending}
            />
            <span>{t(jobId ? "includeLinkedBudget" : "includeBudget")}</span>
          </label>
          {(runId || jobId) && (
            <label className="course-json-check">
              <input
                type="checkbox"
                checked={includeMaterials}
                onChange={(event) => setIncludeMaterials(event.target.checked)}
                disabled={download.isPending}
              />
              <span>{t(jobId ? "includeOfferFiles" : "includeFiles")}</span>
            </label>
          )}
          {jobId && (
            <label className="course-json-check">
              <input
                type="checkbox"
                checked={includeAssignee}
                onChange={(event) => setIncludeAssignee(event.target.checked)}
                disabled={download.isPending}
              />
              <span>
                {t("includeAssignee")}
                <small>{t("includeAssigneeHelp")}</small>
              </span>
            </label>
          )}
          {download.isPending && <p role="status">{t("exporting")}</p>}
          {download.isSuccess && <Notice>{t("exported")}</Notice>}
          {download.isError && (
            <Notice kind="error">
              {t(getCourseJsonRejection(download.error) ?? "exportError")}
            </Notice>
          )}
          <div className="page-actions">
            <Button
              type="button"
              onClick={() => download.mutate(startOperation())}
              disabled={!online || download.isPending}
            >
              {t(download.isError ? "retry" : "export")}
            </Button>
          </div>
        </div>
      </Dialog>
    </>
  );
}
