/** Review and run an actor-bound collection of independently idempotent course JSON imports. */
import {
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
  type ComponentType,
} from "react";
import { useInternalCourseAccounts } from "./course-json-internal-accounts";
import { useQueryClient } from "@tanstack/react-query";
import type { Session } from "@supabase/supabase-js";
import { useTranslation } from "react-i18next";
import { Link } from "react-router-dom";
import { Field, Notice } from "../../components/common";
import { Button } from "../../components/ui/button";
import { dateTimeRange, money } from "../../lib/dates";
import { requireOnline, useOnline } from "../../lib/online";
import {
  applyCourseJsonBatch,
  CourseJsonArchiveError,
  courseJsonParallelGroups,
  createCourseJsonBatchPlan,
  maxCourseJsonBatchBytes,
  maxCourseJsonBatchFiles,
  readCourseJsonBatch,
  type CourseJsonBatchAttempt,
  type CourseJsonBatchEntry,
  type CourseJsonBatchOutcome,
  type CourseJsonBatchReadyEntry,
  type CourseJsonBatchSelection,
} from "./course-json-batch";
import {
  previewExistingCourseJsonItems,
  type CourseJsonExistingCandidate as MatchCandidate,
} from "./course-json-batch-existing";
import {
  courseJsonExistingMatchHref,
  courseJsonMatchCandidates,
  getCourseJsonRejection,
  getCourseJsonTimingIssue,
  invalidateCourseJsonImports,
  type CourseJsonImportResult,
} from "./course-json-import-review";
import {
  CourseJsonValidationError,
  companyCourseJsonRejection,
  courseJsonOfferTotal,
  courseJsonRequiresCompany,
  type CourseJsonPackage,
} from "./course-json-package";

import {
  CourseJsonLecturerPicker,
  type CourseJsonLecturerAccount,
} from "./course-json-lecturer-picker";

const withoutCompany = "none";
const allStaffingRows = "all";

type SourceAssignee = NonNullable<
  NonNullable<CourseJsonPackage["offer"]>["assignee"]
>;

/** Use the original account when supplied. A portable name may represent a different lecturer. */
function lecturerGroupKey(assignee: SourceAssignee | null) {
  if (!assignee) return "unassigned";
  return assignee.account_id
    ? `account:${assignee.account_id.toLowerCase()}`
    : `file:${assignee.display_name}`;
}

type Company = { id: string; name: string; archived_at?: string | null };
type MatchChoice = {
  confirmation: string;
  action: "copy" | "skip" | "target";
  existingJobId?: string;
};
type Outcome = CourseJsonBatchOutcome<CourseJsonImportResult>;
type PreviewProps = { name: string; packageData: CourseJsonPackage };
type ExistingMatches = Awaited<
  ReturnType<typeof previewExistingCourseJsonItems>
>;

/** Resolve only current, authorized companies. An ambiguous named source needs a human choice. */
function reviewDestination(
  entry: CourseJsonBatchReadyEntry,
  organisations: readonly Company[],
  companyOnly: boolean,
  preferredOrganisationId: string | undefined,
  destinationOverride: string | undefined,
) {
  const { organisation_name: sourceName } = entry.packageData;
  const namedMatches = sourceName
    ? organisations.filter(({ name }) => name === sourceName)
    : [];
  const requiresCompany =
    companyOnly || courseJsonRequiresCompany(entry.packageData);
  const ownCompany = companyOnly
    ? (organisations.find(({ id }) => id === preferredOrganisationId) ??
      (organisations.length === 1 ? organisations[0] : undefined))
    : undefined;
  const destination =
    destinationOverride ??
    ownCompany?.id ??
    (namedMatches.length === 1 ? namedMatches[0].id : undefined) ??
    (!requiresCompany && !sourceName ? withoutCompany : "");
  const valid =
    destination === withoutCompany
      ? !requiresCompany
      : organisations.some(({ id }) => id === destination);
  return {
    destination,
    requiresCompany,
    namedMatches: namedMatches.length,
    valid,
  };
}

/** These assignment failures roll back the write and permit a newly reviewed selection. */
function isAssignmentRejection(outcome: Outcome | undefined) {
  if (outcome?.status !== "failed") return false;
  const rejection = getCourseJsonRejection(outcome.error);
  return (
    rejection === "assigneeNotFound" ||
    rejection === "assigneeIneligible" ||
    rejection === "assigneePrerequisites" ||
    rejection === "assigneeScheduleConflict"
  );
}

/** Replay the frozen request after a temporary error or a corrected account issue. */
function isRetryable(outcome: Outcome | undefined) {
  if (outcome?.status !== "failed") return false;
  const rejection = getCourseJsonRejection(outcome.error);
  return (
    !rejection ||
    rejection === "batchParallelBasePending" ||
    rejection === "batchRequestLimit" ||
    rejection === "batchImportAccess" ||
    rejection === "batchImportUnavailable" ||
    isAssignmentRejection(outcome)
  );
}

/** Receipt links mirror the single-file dialog and close the import before navigating. */
function BatchReceiptLinks({
  receipt,
  onNavigate,
}: {
  receipt: CourseJsonImportResult;
  onNavigate: () => void;
}) {
  const { t } = useTranslation("courseJsonTransfer");
  return (
    <div className="page-actions">
      {receipt.client_request_id && (
        <Link className="text-link" onClick={onNavigate} to="/courses">
          {t("openCompanyRequest")}
        </Link>
      )}
      {receipt.job_id && (
        <Link
          className="text-link"
          onClick={onNavigate}
          to={`/jobs/${receipt.job_id}`}
        >
          {t("openOffer")}
        </Link>
      )}
      {receipt.course_run_id && (
        <Link
          className="text-link"
          onClick={onNavigate}
          to={`/courses?run=${receipt.course_run_id}`}
        >
          {t("openCourse")}
        </Link>
      )}
      {receipt.template_id && (
        <Link
          className="text-link"
          onClick={onNavigate}
          to={`/courses?tab=templates&template=${receipt.template_id}`}
        >
          {t("openTemplate")}
        </Link>
      )}
    </div>
  );
}

export function CourseJsonBatchReview({
  files,
  session,
  organisations,
  companyOnly,
  preferredOrganisationId,
  canManageOffers,
  canImportInternalPrices,
  Preview,
  onBusyChange,
  onStarted,
  onReset,
  onNavigate,
}: {
  files: File[];
  session: Session;
  organisations: readonly Company[];
  companyOnly: boolean;
  preferredOrganisationId?: string;
  canManageOffers: boolean;
  canImportInternalPrices: boolean;
  Preview: ComponentType<PreviewProps>;
  onBusyChange: (busy: boolean) => void;
  onStarted: (started: boolean) => void;
  onReset: () => void;
  onNavigate: () => void;
}) {
  const { t, i18n } = useTranslation("courseJsonTransfer");
  const locale = i18n.resolvedLanguage ?? i18n.language;
  const client = useQueryClient();
  const online = useOnline();
  const prefix = useId();
  const [entries, setEntries] = useState<CourseJsonBatchEntry[]>();
  const [destinations, setDestinations] = useState<Record<string, string>>({});
  const [batchCompany, setBatchCompany] = useState(
    preferredOrganisationId ?? "",
  );
  const [lecturerGroup, setLecturerGroup] = useState("");
  const [lecturerOverrides, setLecturerOverrides] = useState<
    Record<string, CourseJsonLecturerAccount>
  >({});
  const [expandedKey, setExpandedKey] = useState<string>();
  const [lecturerRowKey, setLecturerRowKey] = useState<string>();
  const [plan, setPlan] = useState<Record<string, CourseJsonBatchAttempt>>({});
  const [outcomes, setOutcomes] = useState<Record<string, Outcome>>({});
  const [parallelApproval, setParallelApproval] = useState<string>();
  const [choices, setChoices] = useState<Record<string, MatchChoice>>({});
  const [matchLookup, setMatchLookup] = useState<{
    fingerprint: string;
    matches: ExistingMatches | null;
  }>();
  const [matchRetry, setMatchRetry] = useState(0);
  const [readError, setReadError] = useState<{ archive?: string | null }>();
  const [runError, setRunError] = useState(false);
  const [running, setRunning] = useState(false);
  const activeRun = useRef<AbortController | null>(null);

  // Reading is local. Remount on a new selection or Auth identity so an old batch cannot submit.
  useEffect(() => {
    const reader = new AbortController();
    async function readSelection() {
      try {
        const reviewed = await readCourseJsonBatch(files, reader.signal);
        if (!reader.signal.aborted) setEntries(reviewed);
      } catch (error) {
        if (!reader.signal.aborted)
          setReadError(
            error instanceof CourseJsonArchiveError
              ? { archive: error.filename }
              : {},
          );
      } finally {
        if (!reader.signal.aborted) onBusyChange(false);
      }
    }
    void readSelection();
    return () => {
      reader.abort();
      activeRun.current?.abort();
    };
  }, [files, onBusyChange]);

  const activeCompanies = useMemo(
    () => organisations.filter(({ archived_at }) => !archived_at),
    [organisations],
  );
  // File times are invariant while matching, selecting accounts or receiving results.
  const periods = useMemo(() => {
    const ranges = new Map<string, string>();
    for (const entry of entries ?? []) {
      if (entry.status !== "ready") continue;
      const run = entry.packageData.run;
      if (!run?.sessions.length) continue;
      let first = run.sessions[0].starts_at;
      let last = run.sessions[0].ends_at;
      for (const slot of run.sessions) {
        if (Date.parse(slot.starts_at) < Date.parse(first))
          first = slot.starts_at;
        if (Date.parse(slot.ends_at) > Date.parse(last)) last = slot.ends_at;
      }
      ranges.set(entry.key, dateTimeRange(first, last, locale, run.time_zone));
    }
    return ranges;
  }, [entries, locale]);
  const mayPublish = canManageOffers && !companyOnly;
  const names = useMemo(
    () =>
      (entries ?? []).flatMap((entry) =>
        entry.status === "ready" &&
        entry.packageData.offer?.internal_customer_price &&
        entry.packageData.offer.assignee
          ? [entry.packageData.offer.assignee.display_name]
          : [],
      ),
    [entries],
  );
  const resolveAccount = useInternalCourseAccounts(
    session.user.id,
    names,
    mayPublish && canImportInternalPrices && online,
  );
  const reviewed = useMemo(
    () =>
      (entries ?? []).map((original) => {
        if (original.status !== "ready")
          return { entry: original, review: undefined, sourceAssignee: null };
        const originalOffer = original.packageData.offer;
        const destination = reviewDestination(
          original,
          activeCompanies,
          companyOnly,
          preferredOrganisationId,
          destinations[original.key],
        );
        const accountMatch = resolveAccount(originalOffer);
        const override =
          lecturerOverrides[original.key] ?? accountMatch.account;
        const internalIssue = !originalOffer?.internal_customer_price
          ? undefined
          : !canImportInternalPrices
            ? "internalPricePermission"
            : override
              ? undefined
              : accountMatch.issue;
        const entry =
          override && originalOffer
            ? {
                ...original,
                packageData: {
                  ...original.packageData,
                  offer: {
                    ...originalOffer,
                    assignee: override,
                  },
                },
              }
            : original;
        const { offer } = entry.packageData;
        const total = courseJsonOfferTotal(entry.packageData);
        const companyRejection = companyOnly
          ? companyCourseJsonRejection(entry.packageData)
          : undefined;
        const rejection =
          companyRejection ??
          internalIssue ??
          getCourseJsonTimingIssue(entry.packageData) ??
          (total && "issue" in total ? total.issue : undefined) ??
          (offer && !companyOnly && !canManageOffers
            ? "needsOfferPermission"
            : undefined);
        const publishIssue =
          offer &&
          offer.audience !== "company" &&
          (!offer.pricing || !offer.terms?.trim());
        return {
          entry,
          sourceAssignee: originalOffer?.assignee ?? null,
          review: {
            ...destination,
            rejection,
            publishIssue,
            total,
          },
        };
      }),
    [
      activeCompanies,
      resolveAccount,
      canImportInternalPrices,
      canManageOffers,
      companyOnly,
      destinations,
      lecturerOverrides,
      entries,
      preferredOrganisationId,
    ],
  );
  const candidateRows = useMemo(
    () =>
      reviewed.flatMap(({ entry, review }) =>
        entry.status === "ready" && review?.valid && !review.rejection
          ? [
              {
                entry,
                review,
                candidates: courseJsonMatchCandidates(
                  entry.key,
                  entry.packageData,
                  review.destination === withoutCompany
                    ? null
                    : review.destination,
                ),
              },
            ]
          : [],
      ),
    [reviewed],
  );
  const matchFingerprint = useMemo(
    () => JSON.stringify(candidateRows.flatMap(({ candidates }) => candidates)),
    [candidateRows],
  );
  if (matchLookup && matchLookup.fingerprint !== matchFingerprint)
    setMatchLookup(undefined);
  const observedMatches =
    matchLookup?.fingerprint === matchFingerprint
      ? matchLookup.matches
      : undefined;
  const matchedRows = useMemo(
    () =>
      new Map(
        candidateRows.map(({ entry, candidates }) => {
          const matches = candidates.flatMap(
            ({ key }) => observedMatches?.[key] ?? [],
          );
          const confirmation = JSON.stringify([
            candidates,
            entry.packageData.offer?.assignee,
            matches.map(({ kind, id }) => [kind, id]),
          ]);
          // A choice belongs to the reviewed destination, lecturer and exact matches.
          const choice =
            choices[entry.key]?.action === "skip" ||
            choices[entry.key]?.confirmation === confirmation
              ? choices[entry.key]
              : undefined;
          return [entry.key, { matches, confirmation, choice }];
        }),
      ),
    [candidateRows, observedMatches, choices],
  );
  const existingRows = candidateRows.filter(
    ({ entry }) =>
      !plan[entry.key] && matchedRows.get(entry.key)?.matches.length,
  );
  const allMatchesSkipped = existingRows.every(
    ({ entry }) => matchedRows.get(entry.key)?.choice?.action === "skip",
  );

  function choose(
    keys: string[],
    action?: MatchChoice["action"],
    existingJobId?: string,
  ) {
    if (running) return;
    setChoices((current) => {
      const next = { ...current };
      for (const key of keys) {
        const match = matchedRows.get(key);
        if (!action || !match) delete next[key];
        else
          next[key] = {
            confirmation: match.confirmation,
            action,
            existingJobId,
          };
      }
      return next;
    });
  }

  const { availableBeforeParallel, repeatedTargets } = useMemo(() => {
    const targets = new Set<string>();
    const repeatedTargets = new Set<string>();
    const availableBeforeParallel = candidateRows.filter(({ entry }) => {
      const existing = matchedRows.get(entry.key);
      const choice = existing?.choice;
      if (!observedMatches || plan[entry.key] || choice?.action === "skip")
        return false;
      if (choice?.existingJobId) {
        if (targets.has(choice.existingJobId))
          repeatedTargets.add(choice.existingJobId);
        targets.add(choice.existingJobId);
      }
      return Boolean(
        entry.packageData.offer?.internal_customer_price ||
        !existing?.matches.length ||
        choice?.action === "copy",
      );
    });
    return {
      availableBeforeParallel: availableBeforeParallel.filter(
        ({ entry }) =>
          !repeatedTargets.has(
            matchedRows.get(entry.key)?.choice?.existingJobId ?? "",
          ),
      ),
      repeatedTargets,
    };
  }, [candidateRows, matchedRows, observedMatches, plan]);
  const { availableByKey, parallelGroups, parallelKeys, parallelFingerprint } =
    useMemo(() => {
      const groups = courseJsonParallelGroups(
        // An explicitly selected assignment or copy is already disambiguated.
        availableBeforeParallel
          .filter(({ entry }) => !matchedRows.get(entry.key)?.choice)
          .map(({ entry, candidates }) => ({
            key: entry.key,
            candidates,
          })),
      );
      const rowsByKey = new Map(
        availableBeforeParallel.map((row) => [row.entry.key, row]),
      );
      return {
        availableByKey: rowsByKey,
        parallelGroups: groups,
        parallelKeys: new Set(groups.flat()),
        parallelFingerprint: JSON.stringify(
          groups.map((group) =>
            group.map((key) => [
              key,
              matchedRows.get(key)?.confirmation,
              rowsByKey.get(key)?.entry.packageData.offer?.assignee,
            ]),
          ),
        ),
      };
    }, [availableBeforeParallel, matchedRows]);
  const parallelApproved = parallelApproval === parallelFingerprint;
  const available = parallelApproved
    ? availableBeforeParallel
    : availableBeforeParallel.filter(
        ({ entry }) => !parallelKeys.has(entry.key),
      );

  // Match once per exact destination snapshot. Superseded responses cannot authorize any import.
  useEffect(() => {
    if (!online || matchFingerprint === "[]") return;
    const request = new AbortController();
    async function matchSelection() {
      try {
        const candidates = JSON.parse(matchFingerprint) as MatchCandidate[];
        const matches = await previewExistingCourseJsonItems(
          candidates,
          session,
          request.signal,
        );
        if (!request.signal.aborted)
          setMatchLookup({ fingerprint: matchFingerprint, matches });
      } catch {
        if (!request.signal.aborted)
          setMatchLookup({ fingerprint: matchFingerprint, matches: null });
      }
    }
    void matchSelection();
    return () => request.abort();
  }, [matchFingerprint, matchRetry, online, session]);
  const draftable = available.filter(
    ({ entry }) =>
      !entry.packageData.offer?.internal_customer_price &&
      entry.packageData.offer?.publication !== "recorded",
  );
  const openRows = reviewed.filter(
    ({ entry }) => entry.status === "ready" && !plan[entry.key],
  );
  // Keep open marketplace listings out of the default group assignment. An operator can
  // still explicitly choose a lecturer from such a file's individual review.
  const staffingRows = reviewed.filter(
    ({ entry, sourceAssignee }) =>
      entry.status === "ready" &&
      (entry.packageData.offer?.audience === "company" || sourceAssignee) &&
      (!plan[entry.key] || isAssignmentRejection(outcomes[entry.key])),
  );
  const lecturerGroups = new Map<
    string,
    { sourceAssignee: SourceAssignee | null; count: number }
  >();
  const companyGroups = new Map<string, number>();
  for (const { sourceAssignee, review } of staffingRows) {
    const group = lecturerGroupKey(sourceAssignee);
    lecturerGroups.set(group, {
      sourceAssignee,
      count: (lecturerGroups.get(group)?.count ?? 0) + 1,
    });
    if (review?.valid && review.destination !== withoutCompany)
      companyGroups.set(
        review.destination,
        (companyGroups.get(review.destination) ?? 0) + 1,
      );
  }
  const companyScope = lecturerGroup.startsWith("company:")
    ? lecturerGroup.slice("company:".length)
    : "";
  const activeLecturerGroup =
    lecturerGroup === allStaffingRows ||
    lecturerGroups.has(lecturerGroup) ||
    companyGroups.has(companyScope)
      ? lecturerGroup
      : lecturerGroups.size === 1
        ? allStaffingRows
        : "";
  const lecturerRows =
    activeLecturerGroup === allStaffingRows
      ? staffingRows
      : staffingRows.filter(({ sourceAssignee, review }) =>
          companyGroups.has(companyScope)
            ? review?.valid && review.destination === companyScope
            : lecturerGroupKey(sourceAssignee) === activeLecturerGroup,
        );
  const lecturerTargets = lecturerRows.map(({ entry }) => entry.key);
  const hasMarketplaceStaffing = staffingRows.some(
    ({ entry }) =>
      entry.status === "ready" &&
      entry.packageData.offer?.audience === "marketplace",
  );

  const withPublish = available.filter(
    ({ entry, review }) => !entry.packageData.offer || !review.publishIssue,
  );
  const publishCount = withPublish.filter(
    ({ entry }) => entry.packageData.offer,
  ).length;
  const assignCount = withPublish.filter(
    ({ entry }) => entry.packageData.offer?.assignee,
  ).length;
  const internalAssignmentsOnly =
    publishCount > 0 &&
    assignCount === publishCount &&
    withPublish.every(
      ({ entry }) =>
        !entry.packageData.offer ||
        entry.packageData.offer.audience === "company",
    );
  const pricedRows = withPublish.filter(
    ({ entry }) => entry.packageData.offer?.internal_customer_price,
  );
  const pricedTotal =
    pricedRows.reduce(
      (cents, { entry }) =>
        cents +
        Math.round(
          (entry.packageData.offer?.internal_customer_price ?? 0) * 100,
        ),
      0,
    ) / 100;
  const pricedLecturers = [
    ...new Set(
      pricedRows.map(
        ({ entry }) => entry.packageData.offer?.assignee?.display_name,
      ),
    ),
  ];
  const importedCount = Object.values(outcomes).filter(
    (entry) => entry.status === "imported",
  ).length;
  const failedRows = Object.values(outcomes).filter(
    (entry) => entry.status === "failed",
  );
  const duplicates = failedRows.filter(
    ({ error }) => getCourseJsonRejection(error) === "batchExistingConflict",
  ).length;
  const prerequisites = failedRows.filter(
    ({ error }) => getCourseJsonRejection(error) === "assigneePrerequisites",
  ).length;
  const failedCount = failedRows.length - duplicates;
  const skippedCount =
    (entries?.length ?? 0) -
    available.length -
    Object.keys(plan).length +
    duplicates;
  const matching = matchFingerprint !== "[]" && observedMatches === undefined;
  const retryable = Object.values(plan).filter(
    ({ key }) => !outcomes[key] || isRetryable(outcomes[key]),
  );
  const removedTargets = Object.values(plan).filter(
    ({ key, existingJobId }) => {
      // A selected job cannot be silently replaced with a new one.
      if (existingJobId) return false;
      const outcome = outcomes[key];
      return (
        outcome?.status === "failed" &&
        getCourseJsonRejection(outcome.error) === "batchTargetsRemoved"
      );
    },
  );

  function restoreRemovedTargets() {
    void run({
      attempts: removedTargets.map((attempt) => ({
        ...attempt,
        requestId: crypto.randomUUID(),
        createCopy: false,
        parallelBaseKey: undefined,
      })),
    });
  }

  /** Freeze each exact attempt before dispatch. Confirmed rows never participate in a retry. */
  async function run(
    input:
      | { attempts: readonly CourseJsonBatchAttempt[] }
      | { selections: readonly CourseJsonBatchSelection[] },
  ) {
    if (!online || activeRun.current) return;
    const operation = new AbortController();
    activeRun.current = operation;
    const succeeded: CourseJsonImportResult[] = [];
    setRunning(true);
    setRunError(false);
    onBusyChange(true);
    try {
      const attempts =
        "attempts" in input
          ? input.attempts
          : await createCourseJsonBatchPlan(
              input.selections,
              session.user.id,
              companyOnly ? "company" : "staff",
            );
      operation.signal.throwIfAborted();
      if (!attempts.length) return;
      onStarted(true);
      setPlan((current) => ({
        ...current,
        ...Object.fromEntries(
          attempts.map((attempt) => [attempt.key, attempt]),
        ),
      }));
      setOutcomes((current) => {
        const next = { ...current };
        for (const attempt of attempts) delete next[attempt.key];
        return next;
      });
      const importer = import("./course-json-api");
      await applyCourseJsonBatch(
        attempts,
        async (attempt, signal) => {
          requireOnline();
          const { importCompanyCourseJsonPackage, importCourseJsonPackage } =
            await importer;
          const importInput = {
            ...attempt,
            createCopy: attempt.createCopy ?? false,
            session,
            signal,
          };
          return companyOnly
            ? importCompanyCourseJsonPackage(importInput)
            : importCourseJsonPackage(importInput);
        },
        {
          signal: operation.signal,
          importedKeys: Object.values(outcomes)
            .filter((entry) => entry.status === "imported")
            .map(({ key }) => key),
          onOutcome: (outcome) => {
            if (outcome.status === "imported") succeeded.push(outcome.receipt);
            if (!operation.signal.aborted)
              setOutcomes((current) => ({
                ...current,
                [outcome.key]: outcome,
              }));
          },
        },
      );
    } catch {
      if (!operation.signal.aborted) setRunError(true);
    } finally {
      if (!operation.signal.aborted) {
        invalidateCourseJsonImports(client, session.user.id, succeeded);
        setRunning(false);
        onBusyChange(false);
      }
      activeRun.current = null;
    }
  }

  /** Run one staff publishing action or one draft/company action for the reviewed, valid rows. */
  function importAvailable(publish: boolean) {
    const selected = publish ? withPublish : draftable;
    const selectedKeys = new Set(selected.map(({ entry }) => entry.key));
    const parallelBases = new Map<string, string>();
    if (parallelApproved)
      for (const group of parallelGroups) {
        const [base, ...copies] = group.filter((key) => selectedKeys.has(key));
        if (base !== undefined)
          for (const copy of copies) parallelBases.set(copy, base);
      }
    void run({
      selections: selected.map(({ entry, review }) => {
        const existing = matchedRows.get(entry.key);
        const existingCopy = existing?.choice?.action === "copy";
        const existingJobId = existing?.choice?.existingJobId;
        // Never silently duplicate an existing priced order after a group confirmation.
        const parallelBaseKey = existing?.matches.length
          ? undefined
          : parallelBases.get(entry.key);
        return {
          entry,
          organisationId:
            review.destination === withoutCompany ? null : review.destination,
          publish: publish && mayPublish && Boolean(entry.packageData.offer),
          assign:
            publish && mayPublish && Boolean(entry.packageData.offer?.assignee),
          createCopy: existingCopy || parallelBaseKey !== undefined,
          ...(existingJobId ? { existingJobId } : {}),
          parallelBaseKey,
        };
      }),
    });
  }

  /** Apply a reviewed batch default only to rows the operator can still edit. */
  function applyCompanyToBatch(onlyUnmatched: boolean) {
    if (!activeCompanies.some(({ id }) => id === batchCompany)) return;
    const targets = openRows.filter(
      ({ review }) => !onlyUnmatched || !review?.valid,
    );
    setDestinations((previous) => ({
      ...previous,
      ...Object.fromEntries(
        targets.map(({ entry }) => [entry.key, batchCompany]),
      ),
    }));
  }

  /** Store the selected platform account independently of the destination. */
  function applyLecturerSelection(
    targets: readonly string[],
    account: CourseJsonLecturerAccount | undefined,
  ) {
    if (!mayPublish || running) return;
    setLecturerOverrides((previous) => {
      const next = { ...previous };
      for (const key of targets) {
        if (account) next[key] = account;
        else delete next[key];
      }
      return next;
    });
    const failedKeys = targets.filter(
      (key) => plan[key] && isAssignmentRejection(outcomes[key]),
    );
    if (failedKeys.length) reviewCurrentMatch(failedKeys);
  }

  /** Change visibility only after an explicit action and a known rolled-back assignment error. */
  function publishWithoutAssignment(entry: CourseJsonBatchReadyEntry) {
    const previous = plan[entry.key];
    if (
      !previous ||
      !mayPublish ||
      !activeCompanies.some(({ id }) => id === previous.organisationId)
    )
      return;
    void run({
      selections: [
        {
          entry,
          organisationId: previous.organisationId,
          publish: true,
          assign: false,
          createCopy: previous.createCopy,
        },
      ],
    });
  }

  /** The server confirmed no write. Reopen this row's review and keep the other receipts. */
  function reviewCurrentMatch(keys: readonly string[]) {
    setPlan((current) => {
      const next = { ...current };
      for (const key of keys) delete next[key];
      return next;
    });
    setOutcomes((current) => {
      const next = { ...current };
      for (const key of keys) delete next[key];
      return next;
    });
    setChoices((current) => {
      const next = { ...current };
      for (const key of keys) delete next[key];
      return next;
    });
    setMatchLookup(undefined);
    setMatchRetry((retry) => retry + 1);
  }

  if (readError)
    return (
      <Notice kind="error">
        {readError.archive === undefined
          ? t("batchReadError", {
              files: maxCourseJsonBatchFiles,
              megabytes: maxCourseJsonBatchBytes / 1024 / 1024,
            })
          : readError.archive
            ? t("archiveInvalid", { filename: readError.archive })
            : t("archiveEmpty")}
      </Notice>
    );
  if (!entries)
    return <p role="status">{t("batchReading", { count: files.length })}</p>;

  return (
    <section className="course-json-transfer" aria-label={t("batchReview")}>
      <header className="course-json-batch-header">
        <h3>{t("batchReview")}</h3>
        <p>
          {t(
            companyOnly
              ? "batchCompanyHelp"
              : names.length === entries.length && names.length > 0
                ? "internalPriceHelp"
                : mayPublish
                  ? "batchPublishHelp"
                  : "batchReviewHelp",
          )}
        </p>
        {!matching && (
          <p role="status">
            {t("batchProgress", {
              ready: available.length,
              imported: importedCount,
              failed: failedCount,
              skipped: skippedCount,
            })}
          </p>
        )}
        {existingRows.length > 0 && (
          <div className="page-actions">
            <strong>
              {t("batchMatchedFiles", { count: existingRows.length })}
            </strong>
            <Button
              type="button"
              variant="secondary"
              disabled={running}
              onClick={() =>
                choose(
                  existingRows.map(({ entry }) => entry.key),
                  allMatchesSkipped ? undefined : "skip",
                )
              }
            >
              {t(allMatchesSkipped ? "batchResetMatches" : "batchSkipMatches")}
            </Button>
          </div>
        )}
        {prerequisites > 0 && (
          <Notice kind="error">
            {t("batchMissingLecturerDocuments", { count: prerequisites })}
          </Notice>
        )}
        {pricedRows.length > 0 && (
          <div>
            <strong>
              {t("internalPriceTargets", {
                count: pricedRows.length,
                name: pricedLecturers.join(", "),
              })}
            </strong>
            <p>
              {t("internalPriceSummary", {
                amount: money(pricedTotal, "EUR", locale),
              })}
            </p>
          </div>
        )}
        {publishCount > 0 &&
          mayPublish &&
          pricedRows.length !== withPublish.length && (
            <p>
              {t(
                internalAssignmentsOnly
                  ? "batchStaffingImpact"
                  : "batchPublishingImpact",
                {
                  published: publishCount,
                  assigned: assignCount,
                  drafts: withPublish.length - publishCount,
                },
              )}
            </p>
          )}
        {matching && online && (
          <p role="status">{t("batchCheckingExisting")}</p>
        )}
        {observedMatches === null && (
          <Notice kind="error">
            {t("batchExistingCheckFailed")}
            <Button
              type="button"
              variant="secondary"
              disabled={!online || running}
              onClick={() => {
                setMatchLookup(undefined);
                setMatchRetry((retry) => retry + 1);
              }}
            >
              {t("retry")}
            </Button>
          </Notice>
        )}
        {openRows.length > 1 && activeCompanies.length > 0 && (
          <div className="course-json-batch-matches">
            <Field
              id={`${prefix}-batch-company`}
              label={t("batchCompanyTarget")}
            >
              <select
                id={`${prefix}-batch-company`}
                value={batchCompany}
                disabled={running}
                onChange={(event) => setBatchCompany(event.target.value)}
              >
                <option value="">{t("chooseCompany")}</option>
                {activeCompanies.map(({ id, name }) => (
                  <option key={id} value={id}>
                    {name}
                  </option>
                ))}
              </select>
            </Field>
            <div className="page-actions">
              <Button
                type="button"
                variant="secondary"
                disabled={
                  running ||
                  !batchCompany ||
                  openRows.every(({ review }) => review?.valid)
                }
                onClick={() => applyCompanyToBatch(true)}
              >
                {t("batchApplyCompany")}
              </Button>
              <Button
                type="button"
                variant="secondary"
                disabled={running || !batchCompany}
                onClick={() => applyCompanyToBatch(false)}
              >
                {t("batchApplyCompanyAll")}
              </Button>
            </div>
          </div>
        )}
        {mayPublish && staffingRows.length > 0 && (
          <div className="course-json-batch-matches section-stack">
            <Field
              id={`${prefix}-lecturer-group`}
              label={t("batchLecturerGroup")}
              hint={
                companyGroups.size > 1
                  ? t("batchLecturerCompanyGroupHint")
                  : undefined
              }
            >
              <select
                id={`${prefix}-lecturer-group`}
                value={activeLecturerGroup}
                disabled={running}
                onChange={(event) => setLecturerGroup(event.target.value)}
              >
                <option value="">{t("batchLecturerGroupPrompt")}</option>
                <option value={allStaffingRows}>
                  {t(
                    hasMarketplaceStaffing
                      ? "batchLecturerGroupAllAssignments"
                      : "batchLecturerGroupAll",
                    { count: staffingRows.length },
                  )}
                </option>
                {lecturerGroups.size > 1 &&
                  Array.from(
                    lecturerGroups,
                    ([key, { sourceAssignee, count }]) => (
                      <option key={key} value={key}>
                        {sourceAssignee?.account_id
                          ? t("batchLecturerDuplicateName", {
                              name: sourceAssignee.display_name,
                              id: sourceAssignee.account_id.toLowerCase(),
                            })
                          : (sourceAssignee?.display_name ??
                            t("batchLecturerGroupUnassigned"))}{" "}
                        ({count})
                      </option>
                    ),
                  )}
                {companyGroups.size > 1 &&
                  activeCompanies.map(({ id, name }) => {
                    const count = companyGroups.get(id);
                    return count ? (
                      <option key={id} value={`company:${id}`}>
                        {t("batchLecturerCompanyGroup", { name, count })}
                      </option>
                    ) : null;
                  })}
              </select>
            </Field>
            <CourseJsonLecturerPicker
              key={activeLecturerGroup}
              id={`${prefix}-batch-lecturer`}
              actor={session.user.id}
              blocked={!activeLecturerGroup}
              disabled={!online || running}
              applyLabel={
                lecturerTargets.length
                  ? t("batchApplyLecturer", { count: lecturerTargets.length })
                  : t("batchApplyLecturerAction")
              }
              onSelect={(account) =>
                applyLecturerSelection(lecturerTargets, account)
              }
            />
          </div>
        )}
        {parallelGroups.length > 0 && (
          <div className="course-json-batch-matches">
            <p>{t("batchParallelGroups", { count: parallelGroups.length })}</p>
            <ul className="course-json-list">
              {parallelGroups.map((group) => (
                <li key={group[0]}>
                  {group
                    .map((key) => {
                      const { entry } = availableByKey.get(key)!;
                      const who =
                        entry.packageData.offer?.assignee?.display_name ??
                        entry.name;
                      return `${entry.packageData.offer?.title ?? entry.packageData.course.title} · ${who}`;
                    })
                    .join(" / ")}
                </li>
              ))}
            </ul>
            <label className="course-json-check">
              <input
                type="checkbox"
                checked={parallelApproved}
                disabled={running}
                onChange={(event) =>
                  setParallelApproval(
                    event.target.checked ? parallelFingerprint : undefined,
                  )
                }
              />
              <span>{t("batchConfirmParallelGroups")}</span>
            </label>
          </div>
        )}
        {runError && <Notice kind="error">{t("importError")}</Notice>}
        {!online && <p>{t("offline")}</p>}
        <div className="page-actions">
          {publishCount > 0 && mayPublish && (
            <Button
              type="button"
              disabled={!online || running}
              onClick={() => importAvailable(true)}
            >
              {t(
                pricedRows.length === withPublish.length
                  ? "internalPriceApply"
                  : internalAssignmentsOnly
                    ? "batchAssign"
                    : "batchPublish",
              )}
            </Button>
          )}
          {draftable.length > 0 && (
            <Button
              type="button"
              variant={publishCount > 0 && mayPublish ? "secondary" : "default"}
              disabled={!online || running}
              onClick={() => importAvailable(false)}
            >
              {t(
                companyOnly
                  ? "batchSubmitCompany"
                  : publishCount > 0
                    ? "batchSaveDrafts"
                    : "batchImport",
              )}
            </Button>
          )}
          {retryable.length > 0 && (
            <Button
              type="button"
              disabled={!online || running}
              onClick={() => void run({ attempts: retryable })}
            >
              {t("batchRetry", { count: retryable.length })}
            </Button>
          )}
          {removedTargets.length > 0 && (
            <Button
              type="button"
              disabled={!online || running}
              onClick={restoreRemovedTargets}
            >
              {t("batchRestoreRemoved", { count: removedTargets.length })}
            </Button>
          )}
          {Object.keys(plan).length > 0 && (
            <Button
              type="button"
              variant="secondary"
              disabled={running}
              onClick={onReset}
            >
              {t("batchNextSelection")}
            </Button>
          )}
        </div>
        {running && <p role="status">{t("importing")}</p>}
      </header>
      <ol className="course-json-batch-list" aria-label={t("batchFiles")}>
        {reviewed.map(({ entry, review, sourceAssignee }) => {
          const { key, name } = entry;
          const attempt = plan[key];
          const outcome = outcomes[key];
          const rejection =
            outcome?.status === "failed"
              ? getCourseJsonRejection(outcome.error)
              : undefined;
          const assignmentRejected = isAssignmentRejection(outcome);
          const mayOmitLecturer =
            mayPublish &&
            attempt?.assign &&
            !attempt.packageData.offer?.internal_customer_price &&
            attempt.packageData.offer?.publication !== "recorded" &&
            assignmentRejected;
          const expanded = key === expandedKey;
          const rowId = `${prefix}-${key}`;
          const rowTitle = `${rowId}-title`;
          const existing = matchedRows.get(key);
          const matches = existing?.matches ?? [];
          const choice = existing?.choice;
          const jobs = matches.filter((match) => match.kind === "job");
          const priced =
            entry.status === "ready" &&
            entry.packageData.offer?.internal_customer_price;
          return (
            <li key={key} aria-labelledby={rowTitle}>
              <h4 id={rowTitle}>{name}</h4>
              {entry.status === "duplicate" && (
                <>
                  <p>
                    {t("batchDuplicate", { filename: entry.firstFilename })}
                  </p>
                  <Button
                    type="button"
                    variant="secondary"
                    disabled={running}
                    onClick={() =>
                      setEntries((current) =>
                        current?.map((row) =>
                          row.key === key
                            ? {
                                status: "ready",
                                key,
                                name,
                                packageData: entry.packageData,
                              }
                            : row,
                        ),
                      )
                    }
                  >
                    {t("batchReviewDuplicate")}
                  </Button>
                </>
              )}
              {entry.status === "invalid" && (
                <div>
                  <p>{t("invalidFile")}</p>
                  {entry.error instanceof CourseJsonValidationError &&
                    entry.error.issues.length > 0 && (
                      <ul className="course-json-list">
                        {entry.error.issues
                          .slice(0, 3)
                          .map(({ path, message, pricingIssue }, index) => (
                            <li key={index}>
                              <code>{path}</code>{" "}
                              {pricingIssue ? t(pricingIssue) : message}
                            </li>
                          ))}
                      </ul>
                    )}
                </div>
              )}
              {entry.status === "ready" && review && (
                <>
                  <p>
                    {entry.packageData.offer?.title ??
                      entry.packageData.course.title}
                  </p>
                  {periods.get(key) && <p>{periods.get(key)}</p>}
                  {!attempt &&
                  existing &&
                  observedMatches &&
                  (priced || !matches.length) ? (
                    <label className="course-json-check">
                      <input
                        type="checkbox"
                        disabled={running}
                        checked={choice?.action === "skip"}
                        onChange={(event) =>
                          choose(
                            [key],
                            event.target.checked ? "skip" : undefined,
                          )
                        }
                      />
                      <span>{t("batchSkipFile")}</span>
                    </label>
                  ) : null}
                  {entry.packageData.offer?.internal_customer_price && (
                    <p>
                      {t("internalPriceSummary", {
                        amount: money(
                          entry.packageData.offer.internal_customer_price,
                          "EUR",
                          locale,
                        ),
                      })}
                    </p>
                  )}
                  {review.total && "total" in review.total && (
                    <p>
                      {t(
                        review.total.derived
                          ? "scheduledTotalAmount"
                          : "totalAmount",
                      )}{" "}
                      ·{" "}
                      {money(review.total.total, review.total.currency, locale)}
                    </p>
                  )}
                  {entry.packageData.offer?.assignee && mayPublish && (
                    <p>
                      {t(
                        lecturerOverrides[key] ||
                          (entry.packageData.offer.internal_customer_price &&
                            entry.packageData.offer.assignee.account_id)
                          ? "batchSelectedAssignee"
                          : "batchFileAssignee",
                        {
                          name: entry.packageData.offer.assignee.display_name,
                        },
                      )}
                    </p>
                  )}
                  {!attempt && (
                    <>
                      <Field
                        id={`${rowId}-destination`}
                        label={t("company")}
                        hint={
                          entry.packageData.organisation_name
                            ? t(
                                review.namedMatches === 1
                                  ? "sourceCompanyMatched"
                                  : review.namedMatches > 1
                                    ? "sourceCompanyAmbiguous"
                                    : "sourceCompanyUnavailable",
                                {
                                  company: entry.packageData.organisation_name,
                                },
                              )
                            : undefined
                        }
                      >
                        <select
                          value={review.destination}
                          disabled={running}
                          onChange={(event) => {
                            const destination = event.target.value;
                            setDestinations((current) => ({
                              ...current,
                              [key]: destination,
                            }));
                          }}
                        >
                          <option value="">{t("chooseCompany")}</option>
                          {!review.requiresCompany && (
                            <option value={withoutCompany}>
                              {t("noCompany")}
                            </option>
                          )}
                          {activeCompanies.map(({ id, name }) => (
                            <option key={id} value={id}>
                              {name}
                            </option>
                          ))}
                        </select>
                      </Field>
                      {review.rejection && (
                        <p className="course-json-batch-error">
                          {t(review.rejection)}
                        </p>
                      )}
                      {!review.valid && (
                        <p className="course-json-batch-error">
                          {t(
                            activeCompanies.length
                              ? "chooseCompany"
                              : "noDestinationAvailable",
                          )}
                        </p>
                      )}
                      {mayPublish && review.publishIssue && (
                        <p>{t("publishNeedsPrice")}</p>
                      )}
                      {matches.length > 0 && (
                        <div className="course-json-batch-matches">
                          <p>
                            {t(
                              entry.packageData.offer?.internal_customer_price
                                ? "internalPriceExisting"
                                : "batchExistingFound",
                            )}
                          </p>
                          <ul className="course-json-list">
                            {matches.map((match) => (
                              <li key={`${match.kind}:${match.id}`}>
                                {!running ? (
                                  <Link
                                    className="text-link"
                                    onClick={onNavigate}
                                    to={courseJsonExistingMatchHref(match)}
                                  >
                                    {match.label}
                                  </Link>
                                ) : (
                                  match.label
                                )}
                                {match.kind === "job" && (
                                  <small> · {match.id.slice(0, 8)}</small>
                                )}
                              </li>
                            ))}
                          </ul>
                          {priced && jobs.length > 0 ? (
                            <Field
                              id={rowId + "-target"}
                              label={t("internalExistingTarget")}
                            >
                              <select
                                disabled={
                                  running ||
                                  choice?.action === "skip" ||
                                  choice?.action === "copy"
                                }
                                value={choice?.existingJobId ?? ""}
                                onChange={(event) =>
                                  choose(
                                    [key],
                                    event.target.value ? "target" : undefined,
                                    event.target.value,
                                  )
                                }
                              >
                                <option value="">
                                  {t("internalAutomaticTarget")}
                                </option>
                                {jobs.map((job) => (
                                  <option key={job.id} value={job.id}>
                                    {job.label} · {job.id.slice(0, 8)}
                                  </option>
                                ))}
                              </select>
                            </Field>
                          ) : null}
                          {choice?.existingJobId &&
                            repeatedTargets.has(choice.existingJobId) && (
                              <p className="course-json-batch-error">
                                {t("batchRepeatedTarget")}
                              </p>
                            )}
                          <label className="course-json-check">
                            <input
                              type="checkbox"
                              disabled={
                                running ||
                                (Boolean(priced) && choice?.action === "skip")
                              }
                              checked={choice?.action === "copy"}
                              onChange={(event) =>
                                choose(
                                  [key],
                                  event.target.checked ? "copy" : undefined,
                                )
                              }
                            />
                            <span>
                              {t(
                                priced
                                  ? "internalParallelCopy"
                                  : "batchCreateCopy",
                              )}
                            </span>
                          </label>
                        </div>
                      )}
                    </>
                  )}
                  {mayPublish &&
                    entry.packageData.offer &&
                    (!attempt || assignmentRejected) && (
                      <div className="section-stack">
                        {expanded || lecturerRowKey === key ? (
                          <CourseJsonLecturerPicker
                            key={key}
                            id={`${rowId}-lecturer`}
                            actor={session.user.id}
                            selected={
                              lecturerOverrides[key] ??
                              resolveAccount(entry.packageData.offer).account
                            }
                            hasSourceLecturer={Boolean(sourceAssignee)}
                            disabled={!online || running}
                            onSelect={(account) =>
                              applyLecturerSelection([key], account)
                            }
                          />
                        ) : (
                          <div className="page-actions">
                            <Button
                              type="button"
                              variant="secondary"
                              disabled={!online || running}
                              onClick={() => setLecturerRowKey(key)}
                            >
                              {t("batchChooseLecturer")}
                            </Button>
                          </div>
                        )}
                      </div>
                    )}
                  {attempt && !outcome && <p>{t("batchAwaitingResult")}</p>}
                  {outcome?.status === "imported" && (
                    <div className="course-json-batch-result">
                      <p>
                        {t(
                          attempt?.packageData.offer?.internal_customer_price
                            ? "internalPriceSaved"
                            : outcome.receipt.client_request_id
                              ? "submittedCompanyOffer"
                              : outcome.receipt.published
                                ? attempt?.assign
                                  ? "importedAssigned"
                                  : "importedPublished"
                                : "imported",
                        )}
                      </p>
                      {!running && (
                        <BatchReceiptLinks
                          receipt={outcome.receipt}
                          onNavigate={onNavigate}
                        />
                      )}
                    </div>
                  )}
                  {outcome?.status === "failed" && (
                    <p className="course-json-batch-error">
                      {t(rejection ?? "importError")}
                      {!rejection &&
                        typeof outcome.error === "object" &&
                        outcome.error !== null &&
                        "code" in outcome.error &&
                        typeof outcome.error.code === "string" &&
                        /^(?:[A-Z0-9]{5}|PGRST\d{3})$/.test(
                          outcome.error.code,
                        ) &&
                        ` ${t("batchSupportCode", { code: outcome.error.code })}`}
                    </p>
                  )}
                  {(rejection === "internalPriceConflict" ||
                    rejection === "batchExistingConflict" ||
                    (rejection === "batchTargetsRemoved" &&
                      attempt?.existingJobId) ||
                    rejection === "batchTargetsPartial" ||
                    rejection === "batchParallelBasePending") && (
                    <Button
                      type="button"
                      variant="secondary"
                      disabled={!online || running}
                      onClick={() => reviewCurrentMatch([key])}
                    >
                      {t("batchReviewExisting")}
                    </Button>
                  )}
                  {mayOmitLecturer && (
                    <Button
                      type="button"
                      variant="secondary"
                      disabled={
                        !online ||
                        running ||
                        !activeCompanies.some(
                          ({ id }) => id === attempt.organisationId,
                        )
                      }
                      onClick={() => publishWithoutAssignment(entry)}
                    >
                      {t("batchPublishWithoutAssignee")}
                    </Button>
                  )}
                  <Button
                    type="button"
                    variant="ghost"
                    aria-expanded={expanded}
                    aria-controls={expanded ? `${rowId}-preview` : undefined}
                    onClick={() => setExpandedKey(expanded ? undefined : key)}
                  >
                    {t(expanded ? "batchCloseDetails" : "batchShowDetails")}
                  </Button>
                  {expanded && (
                    <div id={`${rowId}-preview`} className="section-stack">
                      <Preview name={name} packageData={entry.packageData} />
                    </div>
                  )}
                </>
              )}
            </li>
          );
        })}
      </ol>
    </section>
  );
}
