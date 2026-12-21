import {
  CourseBulkArchiveActions,
  CourseBulkArchiveSelection,
  CourseBulkSelectionActions,
} from "./course-bulk-archive";
import {
  refreshCourseArchiveViews,
  useCourseBulkArchive,
} from "./use-course-bulk-archive";
import { LoadMore } from "../../components/load-more";
import { CourseTimeline } from "../../components/course-timeline";
import { PermanentDeleteAction } from "../deletions/deletions";
import { ResultFilter } from "../../components/result-filter";
/**
 * Reusable templates and actual course runs with concrete sessions. Content, participant
 * management and versioned publication of linked teaching offers.
 */
import "../taxonomy/i18n";
import {
  lazy,
  Suspense,
  useCallback,
  useDeferredValue,
  useEffect,
  useMemo,
  useRef,
  useState,
  type MouseEvent,
  type ReactNode,
} from "react";
import { useDeadlineClock } from "../../lib/deadline-clock";
import {
  Link,
  Navigate,
  useLocation,
  useNavigate,
  useSearchParams,
} from "react-router-dom";
import { z } from "zod";
import "../learning/i18n";
import "./course-json-transfer-i18n";
import { courseWorkspaceEntitlementQuery } from "../learning/api";
import { useInternalLmsAvailability } from "../learning/platform-lms-access";
import { CourseExchange } from "../comments/comments";
import { CourseOrderOffer } from "./course-order-offer";
import { CourseJsonViewButton } from "./course-json-view";
import { CoursePhaseFilter } from "../learning/course-phase-filter";
import {
  coursePhaseTone,
  compareCourseSchedules,
  scheduledCourseSummary,
  type CoursePhaseSelection,
} from "../learning/course-phase";
import {
  useIsMutating,
  useMutation,
  useQueries,
  useQuery,
  useQueryClient,
} from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import {
  ArrowUpRight,
  BookOpen,
  CalendarDays,
  ChevronDown,
  ClipboardCheck,
  Copy,
  Layers,
  Plus,
} from "lucide-react";
import "./i18n";
import "../../components/course-card.css";
import { courseCardAccents } from "../../components/course-card-accent";
import "./styles.css";
import { useAuth } from "../auth/auth-context";
import { checkedMutationSession } from "../auth/mutation-session";
import { CompanyContracts } from "./company-contract-trigger";
import { clientOrganisationsQuery } from "../commercial/commission-api";
import {
  permissionsQuery,
  topicsQuery,
  userRolesQuery,
} from "../../lib/queries";
import {
  hasCourseJsonTransferRole,
  hasTeachingRole,
} from "../auth/internal-capabilities";
import { canOpenPortalMaterials } from "../learning/portal-audience";
import { calendarCourseSchedule } from "../../lib/course-calendar-link";
import { db } from "../../lib/supabase";
import { isDatabasePermissionDenied } from "../../lib/database-errors";
import { portalInternalEdition } from "../../lib/installation-brand";
import { dateTime, dateTimeOrNull, validZone } from "../../lib/dates";
import { requireOnline, useOnline } from "../../lib/online";
import { CourseSpreadsheetImport } from "./course-spreadsheet-import";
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
  buildingBlockCodesQuery,
  companyCourseAssignmentsQuery,
  companyCourseDetailQuery,
  type CourseRun,
  orgQuery,
  runsQuery,
  type Template,
  templateLinkedRunsQuery,
  templatesQuery,
} from "./data";
import { BuildingBlockReference, CourseRunOfferLink } from "./building-blocks";
import { courseOfferSaveKey } from "./building-blocks-api";
import { CourseCardProgress } from "../readiness/course-card-progress";
import { courseCardReadinessQuery } from "../readiness/api";
import { courseCardReadinessLimit } from "../readiness/schema";
import { courseListSections, type CourseSection } from "./course-list-sections";
import { CourseOfferTable } from "./course-offer-table";
import { LecturerDirectLinks } from "./lecturer-direct-links";
import { earningsQuery } from "../commercial/api";
import {
  classifyCourseOffer,
  hasConfirmedAssignment,
  isCourseOfferOpen,
  type CourseOfferGroup,
} from "./course-offer-status";
import { CourseDraftCloseDialog } from "./course-draft-close-dialog";
import { useDraftNavigation } from "./use-draft-navigation";
import {
  courseCreatorDraftId,
  courseCreatorDraftsQuery,
  reloadCourseCreatorDraft,
  type CourseCreatorDraft,
} from "./course-creator-drafts-api";
import { CourseSeriesForm } from "./course-series";
import { PublishOfferDraft } from "../jobs/publish-draft";
import { trainingBlockReviewQuery } from "../training-block-import/api";

const courseRunIdSchema = z.uuid();
const CourseJsonImportTool = lazy(() =>
  import("./course-json-transfer").then(({ CourseJsonImportTool }) => ({
    default: CourseJsonImportTool,
  })),
);
const CourseJsonExportTool = lazy(() =>
  import("./course-json-transfer").then(({ CourseJsonExportTool }) => ({
    default: CourseJsonExportTool,
  })),
);
import type {
  CourseCatalogueExportRole,
  CourseCatalogueStatusFilter,
} from "./course-json-catalogue-export";
const CourseJsonCatalogueExportTool = lazy(() =>
  import("./course-json-catalogue-export-dialog").then(
    ({ CourseJsonCatalogueExportTool }) => ({
      default: CourseJsonCatalogueExportTool,
    }),
  ),
);

const RecordPlanningTool = lazy(() =>
  import("../json-planning/record-tool").then(({ RecordPlanningTool }) => ({
    default: RecordPlanningTool,
  })),
);

const CourseCreatorDraftLibrary = lazy(() =>
  import("./course-creator-drafts").then(({ CourseCreatorDraftLibrary }) => ({
    default: CourseCreatorDraftLibrary,
  })),
);
const CourseReuseForm = lazy(() =>
  import("./course-reuse").then((module) => ({
    default: module.CourseReuseForm,
  })),
);

const CoursePreparationPanel = lazy(() =>
  import("../readiness/readiness").then(({ CoursePreparationPanel }) => ({
    default: CoursePreparationPanel,
  })),
);

const CourseSeriesRevision = lazy(() => import("./course-series-revision"));

const BulkCourseDeleteAction = lazy(() =>
  import("../deletions/bulk-course-deletion").then(
    ({ BulkCourseDeleteAction }) => ({ default: BulkCourseDeleteAction }),
  ),
);

const TrainingBlockCourseDetails = lazy(() =>
  import("../training-block-import/course").then((module) => ({
    default: module.TrainingBlockCourseDetails,
  })),
);

const CourseOfferForm = lazy(() =>
  import("../admin/admin").then(({ CourseOfferForm }) => ({
    default: CourseOfferForm,
  })),
);

import { companyCourseDraftSnapshot } from "./course-editor-schema";

const RunForm = lazy(() =>
  import("./course-editor").then(({ RunForm }) => ({ default: RunForm })),
);
const TemplateForm = lazy(() =>
  import("./course-editor").then(({ TemplateForm }) => ({
    default: TemplateForm,
  })),
);

function courseOfferState(run: CourseRun, now: number) {
  const jobs = run.jobs ?? [];
  const liveOffers = jobs.filter((job) => isCourseOfferOpen(job, now));
  const closedReason = jobs.some(hasConfirmedAssignment)
    ? "marketplaceAssigned"
    : jobs.some(
          ({ status, claim_deadline }) =>
            status === "published" &&
            claim_deadline &&
            Date.parse(claim_deadline) <= now,
        )
      ? "marketplaceExpired"
      : jobs.some(
            ({ status, first_session }) =>
              status === "published" &&
              Date.parse(first_session?.[0]?.starts_at ?? "") <= now,
          )
        ? "marketplaceStarted"
        : jobs.some(({ status }) => status === "draft")
          ? "marketplaceDraft"
          : jobs.length
            ? "marketplaceClosed"
            : "marketplaceMissing";
  return { liveOffers, closedReason } as const;
}

/** Classify the course separately from the availability of individual offers. */
function courseRunStatus(run: CourseRun) {
  if (run.archived_at) return "archived";
  if (
    run.published ||
    run.jobs?.some(
      (job) =>
        job.status === "published" ||
        job.status === "filled" ||
        (job.status !== "draft" &&
          (job.own_claim?.length ||
            job.job_claims?.some(({ status }) => status === "confirmed"))),
    )
  )
    return "published";
  return "planning";
}

const unpublishedGroups: readonly CourseOfferGroup[] = [
  "noOffer",
  "draftOffer",
];
const publishedGroups: readonly CourseOfferGroup[] = [
  "openOffer",
  "filledOffer",
  "closedOffer",
];
/** Broad and exact offer filters share the same states used by the tables. */
function matchesOfferFilter(group: CourseOfferGroup, filter: string) {
  if (filter === "all" || filter === "assigned") return group !== "archivedRun";
  if (filter === "unpublished") return unpublishedGroups.includes(group);
  if (filter === "published") return publishedGroups.includes(group);
  return group === filter;
}

function mapPageStatusToExportStatus(
  status: string,
): CourseCatalogueStatusFilter {
  if (status === "planning") return "unpublished";
  if (status === "archived") return "archivedRun";
  if (status === "assigned") return "filledOffer";
  if (
    status === "all" ||
    status === "allWithArchived" ||
    status === "unpublished" ||
    status === "openOffer" ||
    status === "filledOffer" ||
    status === "published" ||
    status === "closedOffer" ||
    status === "archivedRun"
  )
    return status;
  return "all";
}

function CompanyCourseSource({
  templates,
  onChoose,
  onCreate,
  online,
}: {
  templates: Template[];
  onChoose: (id: string) => void;
  onCreate: () => void;
  online: boolean;
}) {
  const { t } = useTranslation("operations");
  const [selected, setSelected] = useState("");
  const source =
    templates.find((template) => template.id === selected) ??
    (templates.length === 1 ? templates[0] : undefined);
  return (
    <>
      {templates.length ? (
        <Field id="company-course-source" label={t("template")}>
          <select
            id="company-course-source"
            value={source?.id ?? ""}
            onChange={(event) => setSelected(event.target.value)}
          >
            <option value="" disabled>
              {t("chooseCompanyCourseTemplate")}
            </option>
            {templates.map((template) => (
              <option key={template.id} value={template.id}>
                {template.title}
              </option>
            ))}
          </select>
        </Field>
      ) : (
        <p>{t("companyCourseNeedsTemplate")}</p>
      )}
      <div className="page-actions">
        {templates.length > 0 && (
          <Button
            disabled={!online || !source}
            onClick={() => source && onChoose(source.id)}
          >
            {t("planFromCompanyTemplate")}
          </Button>
        )}
        <Button
          variant={templates.length ? "secondary" : "default"}
          disabled={!online}
          onClick={onCreate}
        >
          {t("newTemplate")}
        </Button>
      </div>
    </>
  );
}

/** Close the action disclosure without losing the keyboard's position. */
function closeCourseActions(disclosure: HTMLDetailsElement) {
  disclosure.open = false;
  disclosure.querySelector("summary")?.focus();
}

/** Radix captures Escape before React's bubbling handler inside a modal. */
function dismissRecordActionsOnEscape(event: KeyboardEvent) {
  const disclosure =
    event.target instanceof Element &&
    event.target.closest(".course-record-tools .course-card-more[open]");
  if (!(disclosure instanceof HTMLDetailsElement)) return;
  event.preventDefault();
  closeCourseActions(disclosure);
}

function CourseActionDisclosure({ children }: { children: ReactNode }) {
  const { t } = useTranslation("operations");
  return (
    <details
      className="course-card-more"
      onKeyDown={(event) => {
        const disclosure = event.currentTarget;
        if (
          event.key !== "Escape" ||
          !disclosure.open ||
          !(event.target instanceof Node) ||
          !disclosure.contains(event.target)
        )
          return;
        event.preventDefault();
        event.stopPropagation();
        closeCourseActions(disclosure);
      }}
    >
      <summary className="button button-ghost">
        {t("courseMoreActions")}
        <ChevronDown size={16} aria-hidden="true" />
      </summary>
      <div className="operations-actions course-secondary-actions">
        {children}
      </div>
    </details>
  );
}

/** Record tools share one native disclosure, with data transfer kept together. */
function CourseRecordMoreActions({
  dataActions,
  dataLabel = "courseData",
  children,
}: {
  dataActions?: ReactNode;
  dataLabel?: "courseData" | "orderData";
  children?: ReactNode;
}) {
  const { t } = useTranslation("courseJsonTransfer");
  if (!dataActions && !children) return null;
  return (
    <div className="course-record-tools">
      <CourseActionDisclosure>
        {dataActions && (
          <div
            className="course-record-data-actions"
            role="group"
            aria-label={t(dataLabel)}
          >
            <p>{t(dataLabel)}</p>
            <div className="operations-actions">{dataActions}</div>
          </div>
        )}
        {children && <div className="operations-actions">{children}</div>}
      </CourseActionDisclosure>
    </div>
  );
}

/** Hydrate review links only when the native preview reports dependent runs. */
function TemplateDeletionRuns({
  actor,
  templateId,
  close,
}: {
  actor: string;
  templateId: string;
  close: () => void;
}) {
  const { t, i18n } = useTranslation(["operations", "deletions"]);
  const runs = useQuery({
    ...templateLinkedRunsQuery(actor, templateId),
    refetchOnMount: "always",
    retry: false,
  });
  if (runs.isPending || !runs.isFetchedAfterMount) return <Loading />;
  if (runs.isError)
    return <ErrorState error={runs.error} retry={() => void runs.refetch()} />;
  if (!runs.data.length) return null;
  return (
    <section>
      <h4>{t("deletions:linkedCourseRuns")}</h4>
      <ul>
        {runs.data.map(({ id, course_sessions, time_zone }) => (
          <li key={id}>
            <Link to={`/courses?run=${id}&view=course`} onClick={close}>
              {course_sessions[0]
                ? dateTime(
                    course_sessions[0].starts_at,
                    i18n.language,
                    time_zone,
                  )
                : t("courseRunWithoutSessions")}
            </Link>
          </li>
        ))}
      </ul>
    </section>
  );
}

/** Let the native checkbox own keyboard and selection state while card text remains selectable. */
function toggleCourseTileSelection(event: MouseEvent<HTMLElement>) {
  const { target, currentTarget } = event;
  if (
    event.defaultPrevented ||
    event.altKey ||
    event.ctrlKey ||
    event.metaKey ||
    event.shiftKey ||
    !(target instanceof Element) ||
    target.closest(
      "a, button, input, label, select, textarea, summary, [contenteditable], [role=button]",
    )
  )
    return;
  const selection = currentTarget.ownerDocument.getSelection();
  if (
    selection &&
    !selection.isCollapsed &&
    selection.rangeCount > 0 &&
    selection.getRangeAt(0).intersectsNode(currentTarget)
  )
    return;
  currentTarget
    .querySelector<HTMLInputElement>(".course-tile-selection > input")
    ?.click();
}

/** Combine templates/runs with explicitly requested publication/copy actions. */
export function CoursesPage() {
  const { t, i18n } = useTranslation([
    "operations",
    "courseSeries",
    "learning",
    "courseJsonTransfer",
  ]);
  const { session } = useAuth();
  const {
    pathname,
    search: routeSearch,
    hash,
    state: routeState,
  } = useLocation();
  const actor = session!.user.id;
  const permissions = useQuery(permissionsQuery(actor));
  const manage = permissions.data?.includes("courses.manage") === true;
  const canPrepareOffer =
    manage && permissions.data?.includes("jobs.manage") === true;
  const roles = useQuery(userRolesQuery(actor));
  const scopeReady = permissions.isSuccess && roles.isSuccess;
  const canTransferJson =
    portalInternalEdition &&
    scopeReady &&
    manage &&
    hasCourseJsonTransferRole(roles.data);
  const companyViewer = !manage && roles.data?.includes("client");
  // Compound accounts can also receive course access through their independent
  // teaching, enrolment or administrative roles.
  const companyOnlyCatalogue =
    Boolean(companyViewer) &&
    roles.data?.length === 1 &&
    !permissions.data?.includes("jobs.manage") &&
    !permissions.data?.includes("organisations.manage");
  const teachingCourseList = !manage && hasTeachingRole(roles.data) === true;
  const hasOfferView = Boolean(
    canPrepareOffer || companyViewer || teachingCourseList,
  );
  // Lecturers use the directories to enrich cards. Course content and access
  // still depend on the authorized runs and templates queries.
  const optionalRunDirectories = teachingCourseList && !companyViewer;
  const ownCompanies = useQuery({
    ...clientOrganisationsQuery(actor),
    enabled: scopeReady && Boolean(companyViewer),
  });
  const canImportCompanyJson =
    portalInternalEdition &&
    scopeReady &&
    Boolean(
      companyViewer && ownCompanies.isSuccess && ownCompanies.data.length,
    );
  const client = useQueryClient();
  const online = useOnline();
  const lmsAvailability = useInternalLmsAvailability();
  const allowLms = !portalInternalEdition || lmsAvailability === true;
  const canOpenMaterials =
    allowLms && canOpenPortalMaterials(roles.data, permissions.data);
  const [search, setSearch] = useState("");
  const [planningOpen, setPlanningOpen] = useState(false);
  const searchField = useRef<HTMLInputElement>(null);
  const planningToggle = useRef<HTMLButtonElement>(null);
  const restorePlanningFocus = useRef(false);
  const deferredSearch = useDeferredValue(search);
  const needle = useMemo(
    () => deferredSearch.trim().toLowerCase(),
    [deferredSearch],
  );
  const [phase, setPhase] = useState<CoursePhaseSelection>("all");
  const [runStatus, setRunStatus] = useState("all");
  const [publishedOffer, setPublishedOffer] = useState<{
    title: string;
  }>();
  const publicationNotice = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!publishedOffer) return;
    const frame = requestAnimationFrame(() =>
      publicationNotice.current?.focus(),
    );
    return () => cancelAnimationFrame(frame);
  }, [publishedOffer]);
  const [lecturerSelection, setLecturerSelection] = useState<{
    actor: string;
    id: string;
    name: string;
  }>();
  const selectedLecturer =
    scopeReady && hasOfferView && lecturerSelection?.actor === actor
      ? lecturerSelection
      : undefined;
  if (lecturerSelection && !selectedLecturer) setLecturerSelection(undefined);
  const lecturer = selectedLecturer?.id ?? "";
  const [templateEdit, setTemplateEdit] = useState<Template | null>();
  const [seriesTemplate, setSeriesTemplate] = useState<Template | null>();
  const [seriesBusy, setSeriesBusy] = useState(false);
  const [seriesResults, setSeriesResults] = useState<string[]>([]);
  const [runEdit, setRunEdit] = useState<CourseRun | null | undefined>();
  const [companyDraftRevision, setCompanyDraftRevision] = useState<string>();
  const [runSaving, setRunSaving] = useState(false);
  const [runEditDirty, setRunEditDirty] = useState(false);
  const [confirmRunClose, setConfirmRunClose] = useState(false);
  const [creatorPending, setCreatorPending] = useState(false);
  const [creatorToClose, setCreatorToClose] = useState<string>();
  const [offerPending, setOfferPending] = useState(false);
  const [offerToClose, setOfferToClose] = useState<string>();
  const [focusTarget, setFocusTarget] = useState<
    "schedule" | "organisation" | "delivery"
  >();
  const [params, setParams] = useSearchParams();
  const courseJsonImportRoute =
    (canTransferJson || canImportCompanyJson) &&
    params.get("courseJson") === "import";
  const offerRunId = scopeReady && canPrepareOffer ? params.get("offer") : null;

  /** Remove the direct import link and return keyboard focus to the planning control. */
  function dismissJsonImportRoute() {
    restorePlanningFocus.current = true;
    setParams(
      (current) => {
        const updated = new URLSearchParams(current);
        updated.delete("courseJson");
        return updated;
      },
      { replace: true },
    );
  }
  const creatorText = useTranslation("courseCreator").t;
  const creatorRoute = params.get("creator");
  const requestedCreatorId = courseCreatorDraftId.safeParse(creatorRoute).data;
  const creatorId =
    scopeReady && (manage || companyViewer) ? requestedCreatorId : undefined;
  const creatorRead = useQuery({
    ...courseCreatorDraftsQuery(actor, creatorId),
    enabled: Boolean(creatorId) && online,
    retry: false,
    refetchOnReconnect: false,
  });
  const creatorRecord = creatorRead.data?.[0];
  const creatorFresh = params.get("startCreator") === "1";
  const creatorTemplateParam = params.get("creatorTemplate");
  const [creatorEpoch, setCreatorEpoch] = useState(0);
  useEffect(() => {
    if (manage && creatorRoute === "new") {
      setParams(
        (previous) => {
          const next = new URLSearchParams(previous);
          next.set("creator", crypto.randomUUID());
          next.set("startCreator", "1");
          return next;
        },
        { replace: true },
      );
    }
  }, [creatorRoute, manage, setParams]);
  const calendarPlan =
    manage && runEdit === undefined
      ? calendarCourseSchedule(
          params.get("planFrom"),
          params.get("planUntil"),
          params.get("planZone"),
        )
      : undefined;
  const company = params.get("company")?.toLowerCase() ?? "";
  const companyOrganisations = useMemo(
    () => (companyViewer && ownCompanies.isSuccess ? ownCompanies.data : []),
    [companyViewer, ownCompanies.isSuccess, ownCompanies.data],
  );
  // Only infer a company when there is exactly one active membership and no explicit request.
  const templateCompany = company
    ? companyOrganisations.find(({ id }) => id === company)
    : companyOrganisations.length === 1
      ? companyOrganisations[0]
      : undefined;
  const templateCompanyId = `${templateCompany?.id ?? ""}`;
  const catalogueExportRole: CourseCatalogueExportRole | null = !scopeReady
    ? null
    : canTransferJson
      ? "management"
      : companyViewer && companyOrganisations.length > 0 && teachingCourseList
        ? "mixed"
        : companyViewer && companyOrganisations.length > 0
          ? "company"
          : teachingCourseList
            ? "lecturer"
            : null;
  const canExportCatalogue = Boolean(online && session && catalogueExportRole);
  const courseJsonExportRoute =
    canExportCatalogue && params.get("courseJson") === "export";

  /** Remove the direct export link and restore planning focus when applicable. */
  function dismissJsonExportRoute() {
    if (manage || templateCompanyId || canImportCompanyJson)
      restorePlanningFocus.current = true;
    setParams(
      (current) => {
        const updated = new URLSearchParams(current);
        updated.delete("courseJson");
        return updated;
      },
      { replace: true },
    );
  }
  const missingFramework = templateCompany?.has_framework_contract === false;
  const frameworkNotice = (organisation: { id: string; name: string }) => (
    <div className="form-actions">
      <Notice kind="error">{t("companyFrameworkRequired")}</Notice>
      <CompanyContracts
        actor={actor}
        organisationId={organisation.id}
        organisationName={organisation.name}
        archived={false}
        showOrganisationName
      />
    </div>
  );
  const canStartCompanyCourse = Boolean(
    companyViewer && companyOrganisations.length,
  );
  const startingCompanyCourse =
    canStartCompanyCourse && params.get("startCompanyCourse") === "1";
  const setCourseView = (view: Record<string, string>, replace = false) =>
    setParams(
      (manage || companyViewer) && company ? { ...view, company } : view,
      { replace },
    );
  const courseRunHref = (runId: string) => {
    const next = new URLSearchParams(
      (manage || companyViewer) && company ? { company } : {},
    );
    next.set("run", runId);
    return `${pathname}?${next.toString()}`;
  };
  const courseLinks = (runId: string) => {
    const href = courseRunHref(runId);
    return (
      <span className="course-view-link-group">
        <Button asChild variant="secondary">
          <Link to={href}>{t("viewCourseRun")}</Link>
        </Button>
        <Button asChild variant="secondary" size="icon">
          <Link
            to={href}
            target="_blank"
            rel="noopener noreferrer"
            title={t("courseNewTab")}
            aria-label={t("courseNewTab")}
          >
            <ArrowUpRight size={16} aria-hidden="true" />
          </Link>
        </Button>
      </span>
    );
  };
  const selectedRunStatus =
    hasOfferView ||
    (manage && ["planning", "published", "archived"].includes(runStatus))
      ? runStatus
      : "all";
  const onlyAssignedRuns = hasOfferView && selectedRunStatus === "assigned";
  const tab =
    (manage || companyViewer) && params.get("tab") === "templates"
      ? "templates"
      : "runs";
  const requestedRun = params.get("run")?.toLowerCase() ?? null;
  const editId = params.get("editRun")?.toLowerCase() ?? null;
  const requestsRunEdit = manage && editId !== null;
  const linkedRunRoute = requestedRun ?? (requestsRunEdit ? editId : null);
  const linkedRunId = courseRunIdSchema.safeParse(linkedRunRoute).data;
  const needsRuns = tab === "runs" || courseJsonExportRoute;
  // The native directory can project card fields without scanning every
  // template and its syllabus. Keep mixed-role company libraries independent.
  const nativeCards = Boolean(
    import.meta.env.PORTAL_STORAGE_ONLY && !companyViewer,
  );
  const embeddedCards = companyOnlyCatalogue || nativeCards;
  const unfilteredCatalogue = runsQuery(
    actor,
    hasOfferView,
    embeddedCards,
    teachingCourseList,
  );
  const catalogueOrganisation = manage && company ? company : undefined;
  const catalogue = catalogueOrganisation
    ? runsQuery(
        actor,
        hasOfferView,
        embeddedCards,
        teachingCourseList,
        undefined,
        catalogueOrganisation,
      )
    : unfilteredCatalogue;
  const warmCatalogue = catalogueOrganisation
    ? client.getQueryState(unfilteredCatalogue.queryKey)
    : undefined;
  const warmRuns =
    warmCatalogue?.status === "success" && !warmCatalogue.isInvalidated
      ? warmCatalogue.data
      : undefined;
  // Embedded cards carry a summary. Read fresh exact details before opening
  // an editor or presenting content from any previously visible run.
  const listedRun =
    !embeddedCards &&
    linkedRunRoute &&
    client.getQueryState(catalogue.queryKey)?.status === "success"
      ? client
          .getQueryData(catalogue.queryKey)
          ?.find(({ id }) => id === linkedRunRoute)
      : undefined;
  const readLinkedRun =
    scopeReady && online && Boolean(linkedRunId) && !listedRun;
  const linkedRun = useQuery({
    ...(companyOnlyCatalogue
      ? companyCourseDetailQuery(actor, linkedRunId ?? null)
      : runsQuery(
          actor,
          hasOfferView,
          true,
          teachingCourseList,
          linkedRunId ?? null,
        )),
    enabled: readLinkedRun,
    gcTime: 0,
    retry: false,
  });
  const checkingCompanyRun =
    companyOnlyCatalogue && !linkedRun.isFetchedAfterMount;
  const waitingForLinkedRun =
    readLinkedRun &&
    (linkedRun.isPending || (checkingCompanyRun && linkedRun.isFetching));
  const linkedResult =
    linkedRun.isSuccess && !checkingCompanyRun ? linkedRun.data[0] : undefined;
  const linkedRunData =
    linkedResult?.id === linkedRunId ? linkedResult : undefined;
  // A read-only bookmark owns its exact projection. Start the larger
  // directories when the reader returns to the list or opens a planning form.
  const viewingLinkedRun = Boolean(
    tab === "runs" &&
    requestedRun &&
    readLinkedRun &&
    linkedRunData &&
    !requestsRunEdit &&
    runEdit === undefined &&
    templateEdit === undefined &&
    !planningOpen &&
    !creatorId &&
    !calendarPlan &&
    !params.has("offer") &&
    !params.has("template") &&
    !courseJsonImportRoute &&
    !courseJsonExportRoute,
  );
  // The offer reads its own run and pricing. A direct JSON import only needs
  // the available destination companies until the reader returns to the list.
  const openingCatalogueTool = Boolean(
    (offerRunId || (online && courseJsonImportRoute)) &&
    !linkedRunRoute &&
    !creatorId &&
    !calendarPlan &&
    !params.has("editSeries") &&
    !params.has("startCompanyCourse") &&
    !params.has("template") &&
    runEdit === undefined &&
    templateEdit === undefined,
  );
  const importNeedsOrganisations =
    openingCatalogueTool && courseJsonImportRoute && manage;
  const catalogueReadyToLoad =
    !waitingForLinkedRun && !viewingLinkedRun && !openingCatalogueTool;
  const runs = useQuery({
    ...catalogue,
    // Preserve instant local filtering when the same authorised list is warm.
    initialData: warmRuns
      ? () =>
          warmRuns.filter(
            ({ organisation_id }) => organisation_id === catalogueOrganisation,
          )
      : undefined,
    initialDataUpdatedAt: warmCatalogue?.dataUpdatedAt,
    enabled: scopeReady && needsRuns && catalogueReadyToLoad,
  });
  // A company library already has its owner names. Taxonomy is needed by run
  // cards and is loaded separately by editors when their fields are opened.
  const needsOrganisationDirectory =
    manage || (tab === "runs" && !companyOnlyCatalogue);
  const needsTopics = tab === "runs" && !hasOfferView;
  const orgs = useQuery({
    ...orgQuery(actor),
    enabled:
      scopeReady &&
      needsOrganisationDirectory &&
      (importNeedsOrganisations ||
        catalogueReadyToLoad ||
        (viewingLinkedRun &&
          canPrepareOffer &&
          (!linkedRunData?.organisations ||
            Boolean(linkedRunData.organisations.archived_at)))),
  });
  const topics = useQuery({
    ...topicsQuery,
    enabled: scopeReady && needsTopics && catalogueReadyToLoad,
  });
  const recoveredCompany = companyViewer
    ? companyOrganisations.find(
        ({ id }) => id === creatorRecord?.payload?.run.organisation_id,
      )
    : undefined;
  const recoveredCompanyTemplates = useQuery({
    ...templatesQuery(actor, recoveredCompany?.id ?? ""),
    enabled: Boolean(
      creatorId &&
      recoveredCompany &&
      recoveredCompany.id !== templateCompanyId,
    ),
  });
  const needsCompanyLibrary =
    Boolean(templateCompanyId) &&
    (!companyOnlyCatalogue ||
      tab === "templates" ||
      params.has("template") ||
      Boolean(creatorId));
  // The Runs page still offers series creation from planning, even
  // when a reusable company template has not produced any runs yet.
  const companyLibraryForTools =
    !needsCompanyLibrary &&
    Boolean(templateCompanyId) &&
    (planningOpen || seriesTemplate !== undefined || courseJsonExportRoute);
  const companyLibrary = useQuery({
    ...templatesQuery(actor, templateCompanyId),
    enabled:
      (needsCompanyLibrary || companyLibraryForTools) && catalogueReadyToLoad,
  });
  const needsFullLibrary =
    tab === "templates" ||
    params.has("template") ||
    Boolean(creatorId || calendarPlan || requestsRunEdit) ||
    runEdit !== undefined ||
    templateEdit !== undefined ||
    planningOpen ||
    courseJsonExportRoute;
  const useRunMetadata =
    !companyOnlyCatalogue &&
    (!nativeCards || needsFullLibrary) &&
    (!companyViewer ||
      tab === "runs" ||
      requestedRun !== null ||
      requestsRunEdit);
  const templates = useQuery({
    ...templatesQuery(actor),
    enabled:
      scopeReady &&
      (useRunMetadata || (manage && seriesTemplate !== undefined)) &&
      catalogueReadyToLoad,
  });
  const linkedTemplate = linkedRunData?.course_templates ?? undefined;
  const failedLinkedRun =
    readLinkedRun &&
    linkedRun.isError &&
    !isDatabasePermissionDenied(linkedRun.error);
  const buildingBlockCodes = useQuery({
    ...buildingBlockCodesQuery(actor),
    enabled: manage && tab === "templates" && !openingCatalogueTool,
  });
  const batchSize = 24;
  const listKey = JSON.stringify(
    tab === "runs"
      ? [actor, tab, needle, company, phase, selectedRunStatus, lecturer]
      : [actor, tab, needle, templateCompanyId],
  );
  const [visibleList, setVisibleList] = useState<{
    key: string;
    count: number;
    limits: Partial<Record<CourseSection, number>>;
  }>({ key: listKey, count: batchSize, limits: {} });
  if (visibleList.key !== listKey)
    setVisibleList({ key: listKey, count: batchSize, limits: {} });
  const setTab = (next: "runs" | "templates") => {
    setCourseView(next === "templates" ? { tab: next } : {});
  };
  const canCreateTemplate =
    manage || Boolean(templateCompany && !missingFramework);
  const templatesById = useMemo(
    () =>
      new Map(
        companyOnlyCatalogue
          ? []
          : templates.data?.map((item) => [item.id, item]),
      ),
    [companyOnlyCatalogue, templates.data],
  );
  const runAccents = useMemo(
    () => courseCardAccents(runs.data ?? []),
    [runs.data],
  );
  const findFullTemplate = useCallback(
    (run: CourseRun) =>
      run.course_templates ??
      templatesById.get(run.template_id) ??
      (linkedTemplate?.id === run.template_id ? linkedTemplate : undefined),
    [linkedTemplate, templatesById],
  );
  const findTemplate = useCallback(
    (run: CourseRun) => run.course_template_summary ?? findFullTemplate(run),
    [findFullTemplate],
  );
  const organisationsById = useMemo(
    () =>
      new Map(
        companyOnlyCatalogue ? [] : orgs.data?.map((item) => [item.id, item]),
      ),
    [companyOnlyCatalogue, orgs.data],
  );
  const companyOrganisationNames = useMemo(() => {
    const names = new Map(ownCompanies.data?.map(({ id, name }) => [id, name]));
    if (companyOnlyCatalogue) {
      for (const run of runs.data ?? []) {
        if (run.organisation_id && run.organisations)
          names.set(run.organisation_id, run.organisations.name);
      }
    }
    return names;
  }, [companyOnlyCatalogue, ownCompanies.data, runs.data]);
  const topicsById = useMemo(
    () => new Map(topics.data?.map((item) => [item.id, item])),
    [topics.data],
  );
  const assignmentsByRun = useMemo(
    () =>
      new Map(
        runs.data?.map((run) => [
          run.id,
          (run.jobs ?? []).flatMap((job) => {
            const claims = job.job_claims?.filter(
              ({ status }) => status === "confirmed",
            );
            return claims?.length
              ? [
                  {
                    lecturers: claims.flatMap(({ lecturer_id, profiles }) =>
                      profiles?.display_name
                        ? [{ id: lecturer_id, name: profiles.display_name }]
                        : [],
                    ),
                  },
                ]
              : [];
          }),
        ]),
      ),
    [runs.data],
  );
  const lecturerOptions = useMemo(
    () =>
      Array.from(
        new Map(
          Array.from(assignmentsByRun.values()).flatMap((assignments) =>
            assignments.flatMap(({ lecturers }) =>
              lecturers.flatMap(({ id, name }) =>
                id ? [[id, name] as const] : [],
              ),
            ),
          ),
        ),
      ).sort((a, b) => a[1].localeCompare(b[1], i18n.language)),
    [assignmentsByRun, i18n.language],
  );
  const organisationName = useCallback(
    (id: string | null | undefined) =>
      id
        ? (organisationsById.get(id)?.name ??
          (companyViewer ? companyOrganisationNames.get(id) : undefined))
        : undefined,
    [organisationsById, companyViewer, companyOrganisationNames],
  );
  const canManageTemplate = useCallback(
    (template: Template) =>
      manage ||
      Boolean(
        templateCompanyId &&
        template.owner_organisation_id === templateCompanyId,
      ),
    [manage, templateCompanyId],
  );
  const canEditTemplate = (template: Template) =>
    manage ||
    (canManageTemplate(template) &&
      !template.building_block_id &&
      !template.building_block_source_id);
  const navigate = useNavigate();
  const draftPending = creatorPending || offerPending || runEditDirty;
  const { blocker: draftBlocker, leave: leaveDraft } =
    useDraftNavigation(draftPending);
  const closeCreator = () => {
    setCreatorToClose(undefined);
    leaveDraft(() =>
      setCourseView(tab === "templates" ? { tab: "templates" } : {}, true),
    );
  };
  const startCreator = () =>
    setCourseView({ creator: crypto.randomUUID(), startCreator: "1" });
  const openCreator = (id: string) => setCourseView({ creator: id });
  const continueCreator = (draft: CourseCreatorDraft) => {
    if (!draft.course_run_id) return;
    setCourseView(
      draft.next_action === "offer" && canPrepareOffer
        ? { offer: draft.course_run_id }
        : { run: draft.course_run_id },
    );
  };
  const detail = requestedRun ? listedRun || linkedRunData : undefined;
  const detailTemplate = detail ? findFullTemplate(detail) : undefined;
  // A compound company/lecturer account can also open a course it only teaches.
  const detailCompany = companyOrganisations.find(
    ({ id }) => id === detail?.organisation_id,
  );
  const companyOwnsDetail = Boolean(detailCompany);
  const hasOwnClaim = useCallback(
    (job: NonNullable<CourseRun["jobs"]>[number]) =>
      job.own_claim?.some(({ lecturer_id }) => lecturer_id === actor) ===
        true ||
      job.job_claims?.some(
        ({ lecturer_id, status }) =>
          lecturer_id === actor && status === "confirmed",
      ) === true,
    [actor],
  );
  const canOpenPreparation =
    detail &&
    !detail.archived_at &&
    (manage ||
      companyOwnsDetail ||
      (teachingCourseList && detail.jobs?.some(hasOwnClaim)));
  // An existing checklist bookmark still resolves against the live readiness
  // endpoint, including when its role-scoped course metadata is sparse.
  const preparationRequested =
    hash === "#course-preparation" &&
    (manage || companyViewer || teachingCourseList);
  const companyPortableOrganisationId =
    portalInternalEdition &&
    companyOwnsDetail &&
    detail &&
    detailTemplate &&
    detail.course_sessions.length >= 1 &&
    detail.course_sessions.length <= 60
      ? detail.organisation_id
      : undefined;
  const companyAssignments = useQuery({
    ...companyCourseAssignmentsQuery(actor, detail?.id ?? ""),
    enabled: online && companyOwnsDetail,
  });
  const availableOrders = companyOwnsDetail
    ? companyAssignments.isSuccess && companyAssignments.isFetchedAfterMount
      ? companyAssignments.data
      : []
    : (detail?.jobs?.filter(({ status }) => status !== "archived") ?? []);
  const primaryOrder =
    scopeReady &&
    detail &&
    !detail.archived_at &&
    !hash &&
    !params.has("view") &&
    !params.has("editSeries") &&
    !params.has("focus") &&
    !offerRunId &&
    availableOrders.length === 1 &&
    (!("status" in availableOrders[0]) || availableOrders[0].status !== "draft")
      ? availableOrders[0]
      : undefined;
  const companyDraftAccess = useQuery({
    queryKey: [
      "operations",
      actor,
      "company-course-draft-access",
      detail?.organisation_id,
      detail?.id,
    ],
    enabled: Boolean(
      online && companyOwnsDetail && detail && !detail.archived_at,
    ),
    staleTime: 0,
    refetchOnMount: "always",
    retry: false,
    queryFn: async () => {
      const { data, error } = await db().rpc("company_course_draft_access", {
        p_organisation_id: detail!.organisation_id,
        p_run_id: detail!.id,
      });
      if (error) throw error;
      return data === true;
    },
  });
  const canEditCompanyDraft = Boolean(
    companyOwnsDetail &&
    online &&
    detailCompany?.has_framework_contract !== false &&
    companyDraftAccess.isSuccess &&
    companyDraftAccess.isFetchedAfterMount &&
    companyDraftAccess.data,
  );
  const readCompanyDraft = useMutation({
    retry: false,
    gcTime: 0,
    mutationFn: async (target: CourseRun) => {
      const { client, session: current } = await checkedMutationSession(
        actor,
        session,
      );
      const { data, error } = await client
        .rpc("company_course_draft_snapshot", {
          p_organisation_id: target.organisation_id,
          p_run_id: target.id,
        })
        .setHeader("Authorization", `Bearer ${current.access_token}`);
      if (error) throw error;
      const snapshot = companyCourseDraftSnapshot.parse(data);
      if (
        snapshot.run.id !== target.id ||
        snapshot.run.organisation_id !== target.organisation_id ||
        snapshot.run.archived_at
      )
        throw new Error("company_course_draft_unavailable");
      await checkedMutationSession(actor, session);
      return snapshot;
    },
  });
  const canEditDetail =
    (manage || canEditCompanyDraft) && detail && !detail.archived_at;
  const canEditDetailSchedule =
    canEditDetail &&
    detail.course_sessions.length > 0 &&
    (detail.jobs?.length ?? 0) <= 1 &&
    !detail.jobs?.some(hasConfirmedAssignment);
  const canCorrectLiveAssignment =
    online &&
    portalInternalEdition &&
    canPrepareOffer &&
    roles.isSuccess &&
    hasCourseJsonTransferRole(roles.data);
  const isOwnConfirmedAssignment = (
    job: NonNullable<CourseRun["jobs"]>[number],
  ) =>
    job.job_claims?.some(
      ({ lecturer_id, status }) =>
        lecturer_id === actor && status === "confirmed",
    ) === true;
  // Direct correction is for another lecturer's single-position confirmed job.
  // Shared course schedules continue through the coordinated staffing workflow.
  const directAssignment = (run: CourseRun | null | undefined) => {
    const job = run?.jobs?.length === 1 ? run.jobs[0] : undefined;
    return canCorrectLiveAssignment &&
      run &&
      !run.archived_at &&
      job &&
      job.status !== "archived" &&
      (job.capacity ?? 1) === 1 &&
      hasConfirmedAssignment(job) &&
      !isOwnConfirmedAssignment(job)
      ? job
      : undefined;
  };
  const detailAssignment = directAssignment(detail);
  // Source-bound runs own a single native offer. Leave multi-offer courses on their regular path.
  const possibleTrainingBlockJob =
    detail?.jobs?.length === 1 ? detail.jobs[0].id : "";
  const checkTrainingBlock =
    online &&
    !primaryOrder &&
    Boolean(possibleTrainingBlockJob) &&
    (canPrepareOffer || teachingCourseList);
  const trainingBlockReview = useQuery({
    ...trainingBlockReviewQuery(actor, possibleTrainingBlockJob),
    enabled: checkTrainingBlock,
    staleTime: 0,
    refetchOnMount: "always",
  });
  const trainingBlock =
    checkTrainingBlock &&
    trainingBlockReview.isSuccess &&
    trainingBlockReview.isFetchedAfterMount
      ? trainingBlockReview.data
      : null;
  const staffing = useRef<HTMLDivElement>(null);
  const staffingRequested = params.get("focus") === "staffing";
  useEffect(() => {
    if (!detail || !staffingRequested) return;
    const frame = requestAnimationFrame(() => staffing.current?.focus());
    return () => cancelAnimationFrame(frame);
  }, [detail, staffingRequested]);
  const linkedRunForEdit =
    (runs.isSuccess ? runs.data.find((run) => run.id === editId) : undefined) ??
    (readLinkedRun && editId === linkedRunData?.id ? linkedRunData : undefined);
  const editedRun =
    runEdit !== undefined
      ? runEdit
      : linkedRunForEdit?.archived_at
        ? undefined
        : linkedRunForEdit;
  const editTemplate = editedRun && findFullTemplate(editedRun);
  const editorTemplates = manage ? (templates.data ?? []) : [];
  const editedAssignment = directAssignment(editedRun);
  const closeRunEditor = () => {
    setConfirmRunClose(false);
    setRunEdit(undefined);
    setCompanyDraftRevision(undefined);
    leaveDraft(() => {
      if (editId) setCourseView({ run: editId }, true);
      else if (calendarPlan) setCourseView({}, true);
    });
  };

  function closeOffer() {
    if (!offerRunId) return;
    setOfferToClose(undefined);
    leaveDraft(() => setCourseView({}, true));
  }
  const unavailableRunLink =
    scopeReady &&
    !waitingForLinkedRun &&
    !failedLinkedRun &&
    !offerRunId &&
    !creatorId &&
    ((requestedRun !== null && !detail) ||
      (editId !== null && (!manage || !editedRun)));
  const offerSaving =
    useIsMutating({
      mutationKey: courseOfferSaveKey(actor, offerRunId),
      exact: true,
    }) > 0;
  // The scoped overview lookup also authorizes the core course export for
  // non-staff accounts while the LMS is paused.
  const workspaceEntitlement = useQuery({
    ...courseWorkspaceEntitlementQuery(actor, detail?.id ?? ""),
    enabled:
      online &&
      !primaryOrder &&
      (allowLms || !canTransferJson) &&
      Boolean(detail && !detail.archived_at),
  });
  const staffJsonSession = online && canTransferJson ? session : null;
  const reviewedWorkspace =
    online &&
    detail &&
    !detail.archived_at &&
    workspaceEntitlement.isSuccess &&
    workspaceEntitlement.isFetchedAfterMount
      ? workspaceEntitlement.data
      : undefined;
  const canExportCourseView = !canTransferJson && Boolean(reviewedWorkspace);
  const showsCollaboration =
    allowLms && reviewedWorkspace?.lms_enabled === true;
  const templateId = params.get("template");
  const libraryDetail = companyLibrary.data?.find(
    (template) => template.id === templateId && canManageTemplate(template),
  );
  // A company can open a platform template through a visible course. Hydrate
  // through that same run's exact RLS projection before showing its contents.
  const platformTemplateRunId =
    companyOnlyCatalogue &&
    !company &&
    tab === "runs" &&
    templateId &&
    !libraryDetail
      ? runs.data?.find(
          ({ course_template_summary: summary }) =>
            summary?.id === templateId && !summary.owner_organisation_id,
        )?.id
      : undefined;
  const platformTemplateRun = useQuery({
    ...companyCourseDetailQuery(actor, platformTemplateRunId ?? null),
    enabled: scopeReady && online && Boolean(platformTemplateRunId),
  });
  const platformTemplate =
    platformTemplateRun.isSuccess && platformTemplateRun.isFetchedAfterMount
      ? platformTemplateRun.data[0]?.course_templates
      : undefined;
  const runTemplateDetail = companyOnlyCatalogue
    ? platformTemplate?.id === templateId &&
      !platformTemplate.owner_organisation_id
      ? platformTemplate
      : undefined
    : templatesById.get(templateId ?? "");
  const templateDetail = companyViewer
    ? (libraryDetail ??
      (!company && tab === "runs" && !runTemplateDetail?.owner_organisation_id
        ? runTemplateDetail
        : undefined))
    : runTemplateDetail;
  const editRun = (
    run: CourseRun | null,
    target?: "schedule" | "organisation" | "delivery",
  ) => {
    if (!manage) {
      if (!run || !canEditCompanyDraft || run.id !== detail?.id) return;
      // Pin the editable values and revision together. Refetching the list
      // while the form is open must never advance its expected revision.
      readCompanyDraft.mutate(run, {
        onSuccess: ({ run, revision }) => {
          setFocusTarget(target);
          setCompanyDraftRevision(revision);
          setRunEdit(run);
        },
      });
      return;
    }
    setCompanyDraftRevision(undefined);
    setFocusTarget(target);
    setRunEdit(run);
  };
  const reviewSchedule = (run: CourseRun) => {
    editRun(run, "schedule");
  };
  function assignmentCorrection(jobId: string) {
    return (
      <Suspense fallback={<Loading />}>
        <RecordPlanningTool
          session={session!}
          kind="job"
          id={jobId}
          showForm
          label={t("courseOrderCorrectScheduleOrFee")}
        />
      </Suspense>
    );
  }
  const templateRunAction = t("createRunFromTemplate");
  const planRun = (templateId: string) => {
    // Keep the validated template in the URL until the first acknowledged save.
    setCourseView({
      tab: "templates",
      creator: crypto.randomUUID(),
      startCreator: "1",
      creatorTemplate: templateId,
      ...(!manage && templateCompanyId ? { company: templateCompanyId } : {}),
    });
  };
  const [copy, setCopy] = useState<
    | { type: "template"; id: string; title: string }
    | { type: "run"; id: string; title: string; run: CourseRun }
  >();
  const [copyTitle, setCopyTitle] = useState("");
  const [message, setMessage] = useState("");
  const [savedRun, setSavedRun] = useState<string>();
  const bulkItem = useCallback(
    (run: CourseRun) => ({
      id: run.id,
      title: findTemplate(run)?.title ?? t("courses"),
      published: run.published,
      archived_at: run.archived_at,
      organisation_id: run.organisation_id,
      organisation_name:
        organisationName(run.organisation_id) ?? t("noCustomer"),
      starts_at: run.course_sessions[0]?.starts_at ?? null,
      time_zone: run.time_zone,
    }),
    [findTemplate, organisationName, t],
  );
  const bulkItems = useMemo(
    () => (manage ? (runs.data ?? []).map(bulkItem) : []),
    [manage, runs.data, bulkItem],
  );
  const bulkArchive = useCourseBulkArchive(bulkItems, () =>
    setMessage(t("archiveSaved")),
  );
  const archiveRun = useMutation({
    mutationFn: async ({
      run,
      archived,
    }: {
      run: CourseRun;
      archived: boolean;
    }) => {
      requireOnline();
      const { error } = await db().rpc("set_course_visibility", {
        p_id: run.id,
        p_published: run.published,
        p_archived: archived,
      });
      if (error) throw error;
    },
    onSuccess: () => {
      setMessage(t("archiveSaved"));
      refreshCourseArchiveViews(client);
    },
  });
  const duplicate = useMutation({
    mutationFn: async () => {
      requireOnline();
      if (!copy || copy.type !== "template") throw new Error("missing");
      const { error } = await db().rpc("duplicate_course_template", {
        p_id: copy.id,
        p_title: copyTitle.trim(),
      });
      if (error) throw error;
    },
    onSuccess: () => {
      setCopy(undefined);
      setMessage(t("copied"));
      void client.invalidateQueries({ queryKey: ["operations", "templates"] });
    },
  });
  const [courseClock, setCourseClock] = useState(Date.now);
  const courseNow = Math.max(courseClock, runs.dataUpdatedAt);
  const { indexedRuns, nextBoundary } = useMemo(() => {
    let nextBoundary = Infinity;
    const indexedRuns = [];
    for (const run of runs.data ?? []) {
      const schedule = scheduledCourseSummary(run.course_sessions, courseNow);
      nextBoundary = Math.min(nextBoundary, schedule.nextBoundary);
      for (const offer of run.jobs ?? []) {
        if (offer.status !== "published") continue;
        const deadline = Date.parse(offer.claim_deadline ?? "");
        const start = Date.parse(offer.first_session?.[0]?.starts_at ?? "");
        if (deadline > courseNow)
          nextBoundary = Math.min(nextBoundary, deadline);
        if (start > courseNow) nextBoundary = Math.min(nextBoundary, start);
      }
      indexedRuns.push({
        run,
        status: courseRunStatus(run),
        createdAt: Date.parse(run.created_at ?? "") || 0,
        offerGroup: classifyCourseOffer(run, courseNow),
        ...schedule,
      });
    }
    return { indexedRuns, nextBoundary };
  }, [runs.data, courseNow]);
  useDeadlineClock(
    tab === "runs" || detail ? nextBoundary : Infinity,
    setCourseClock,
  );
  const searchingRuns = tab === "runs" && Boolean(needle);
  const runSearchText = useMemo(() => {
    if (!searchingRuns) return null;
    return new Map(
      (runs.data ?? []).map((run) => {
        const template = findTemplate(run);
        const lecturers = hasOfferView
          ? (assignmentsByRun
              .get(run.id)
              ?.flatMap((assignment) =>
                assignment.lecturers.map(({ name }) => name),
              ) ?? [])
          : [];
        return [
          run.id,
          [
            template?.title,
            template?.description,
            organisationName(run.organisation_id),
            run.venue,
            ...lecturers,
          ]
            .join(" ")
            .toLowerCase(),
        ];
      }),
    );
  }, [
    searchingRuns,
    runs.data,
    findTemplate,
    organisationName,
    hasOfferView,
    assignmentsByRun,
  ]);
  const { filteredRuns, draftCount } = useMemo(() => {
    if (tab !== "runs") return { filteredRuns: [], draftCount: 0 };
    let draftCount = 0;
    const matches: typeof indexedRuns = [];
    for (const entry of indexedRuns) {
      const { run, status, offerGroup } = entry;
      const assignments = assignmentsByRun.get(run.id) ?? [];
      if (
        (!manage && run.archived_at) ||
        (onlyAssignedRuns && !assignments.length) ||
        (hasOfferView &&
          lecturer &&
          !assignments.some(({ lecturers }) =>
            lecturers.some(({ id }) => id === lecturer),
          )) ||
        (phase !== "all" && entry.phase !== phase)
      )
        continue;
      if (needle && !runSearchText?.get(run.id)?.includes(needle)) continue;
      if (status === "planning") draftCount++;
      if (
        hasOfferView
          ? !matchesOfferFilter(offerGroup, selectedRunStatus)
          : selectedRunStatus !== "all" && status !== selectedRunStatus
      )
        continue;
      matches.push(entry);
    }
    return {
      filteredRuns: matches.sort((a, b) => {
        if (a.status === "planning" || b.status === "planning") {
          if (a.status !== b.status) return a.status === "planning" ? -1 : 1;
          return b.createdAt - a.createdAt || compareCourseSchedules(a, b);
        }
        return compareCourseSchedules(a, b);
      }),
      draftCount,
    };
  }, [
    tab,
    indexedRuns,
    assignmentsByRun,
    manage,
    onlyAssignedRuns,
    hasOfferView,
    lecturer,
    phase,
    needle,
    runSearchText,
    selectedRunStatus,
  ]);
  const visibleTemplates = useMemo(
    () =>
      manage
        ? (templates.data ?? [])
        : (companyLibrary.isError ? [] : (companyLibrary.data ?? [])).filter(
            canManageTemplate,
          ),
    [
      manage,
      templates.data,
      companyLibrary.isError,
      companyLibrary.data,
      canManageTemplate,
    ],
  );
  const blockCodes = useMemo(
    () =>
      new Map(buildingBlockCodes.data?.map((block) => [block.id, block.code])),
    [buildingBlockCodes.data],
  );
  const templateAccents = useMemo(
    () => courseCardAccents(visibleTemplates),
    [visibleTemplates],
  );
  const filteredTemplates = useMemo(
    () =>
      tab === "templates" && needle
        ? visibleTemplates.filter((template) =>
            [
              template.title,
              template.description,
              template.syllabus,
              blockCodes.get(template.building_block_id ?? ""),
            ]
              .join(" ")
              .toLowerCase()
              .includes(needle),
          )
        : visibleTemplates,
    [tab, needle, visibleTemplates, blockCodes],
  );
  // Select across all matches, but only load readiness for visible cards.
  const total = tab === "runs" ? filteredRuns.length : filteredTemplates.length;
  const shownCount = Math.min(visibleList.count, total);
  const sections = useMemo(
    () => courseListSections(filteredRuns, visibleList.limits, batchSize),
    [filteredRuns, visibleList.limits],
  );
  const visibleRuns = useMemo(
    () => sections.flatMap(({ entries }) => entries),
    [sections],
  );
  const selectionScopes = useMemo(
    () =>
      manage && filteredRuns.length > 1
        ? { matching: filteredRuns.map(({ run }) => bulkItem(run)) }
        : undefined,
    [manage, filteredRuns, bulkItem],
  );
  const companyOwnsRun = useCallback(
    (run: CourseRun) =>
      Boolean(
        companyViewer &&
        run.organisation_id &&
        companyOrganisations.some(({ id }) => id === run.organisation_id),
      ),
    [companyViewer, companyOrganisations],
  );
  const readinessBatches = useMemo(() => {
    if (
      !scopeReady ||
      !online ||
      tab !== "runs" ||
      (!manage && !teachingCourseList && !companyViewer)
    )
      return [];
    const ids = visibleRuns.flatMap(({ run }) =>
      !run.archived_at &&
      (manage || companyOwnsRun(run) || run.jobs?.some(hasOwnClaim))
        ? [run.id]
        : [],
    );
    const batches: string[][] = [];
    for (let index = 0; index < ids.length; index += courseCardReadinessLimit)
      batches.push(ids.slice(index, index + courseCardReadinessLimit));
    return batches;
  }, [
    scopeReady,
    online,
    tab,
    manage,
    teachingCourseList,
    companyViewer,
    companyOwnsRun,
    visibleRuns,
    hasOwnClaim,
  ]);
  const preparationSummaries = useQueries({
    queries: readinessBatches.map((ids) =>
      courseCardReadinessQuery(actor, ids),
    ),
    combine: (results) =>
      results.flatMap((result) => (result.isSuccess ? result.data : [])),
  });
  const preparationByRun = useMemo(
    () => new Map(preparationSummaries.map((course) => [course.id, course])),
    [preparationSummaries],
  );
  const hasCompletedOwnVisibleRun = useMemo(
    () =>
      teachingCourseList &&
      tab === "runs" &&
      visibleRuns.some(
        ({ run, phase }) =>
          phase === "completed" &&
          !run.archived_at &&
          run.jobs?.some((job) => !job.company_internal && hasOwnClaim(job)),
      ),
    [teachingCourseList, tab, visibleRuns, hasOwnClaim],
  );
  const ownEarnings = useQuery({
    ...earningsQuery(actor, false),
    enabled: scopeReady && online && hasCompletedOwnVisibleRun,
    retry: false,
  });
  const eligibleInvoiceClaimByJob = useMemo(() => {
    const map = new Map<string, string>();
    if (!ownEarnings.isSuccess) return map;
    for (const row of ownEarnings.data) {
      if (
        row.lecturer_id === actor &&
        !row.invoice_id &&
        !row.invoice_review_required &&
        Number(row.total_amount) > 0 &&
        row.invoice_eligible_at !== null &&
        Date.parse(row.invoice_eligible_at) <= courseNow
      ) {
        map.set(row.job_id, row.claim_id);
      }
    }
    return map;
  }, [ownEarnings.isSuccess, ownEarnings.data, actor, courseNow]);
  function courseInvoiceLink(run: CourseRun) {
    if (!teachingCourseList || run.archived_at) return null;
    const claimId = run.jobs
      ?.filter((job) => !job.company_internal && hasOwnClaim(job))
      .map((job) => eligibleInvoiceClaimByJob.get(job.id))
      .find(Boolean);
    if (!claimId) return null;
    return (
      <Button asChild variant="secondary">
        <Link to={`/finance?claim=${encodeURIComponent(claimId)}`}>
          {i18n.language.startsWith("de")
            ? "Rechnung einreichen"
            : "Submit invoice"}
        </Link>
      </Button>
    );
  }
  function coursePreparation(run: CourseRun) {
    if (run.archived_at || !(manage || teachingCourseList || companyViewer))
      return null;
    const course = preparationByRun.get(run.id);
    if (course) return <CourseCardProgress course={course} />;
    // The checklist link is available while the card summary is loading.
    if (manage || companyOwnsRun(run) || run.jobs?.some(hasOwnClaim)) {
      return (
        <Link className="text-link" to={`/readiness/${run.id}`}>
          {t("detail", { ns: "readiness" })}
        </Link>
      );
    }
    return null;
  }
  const feedback = message && (
    <Notice>
      {message}
      {savedRun && runs.data?.some(({ id }) => id === savedRun) && (
        <>
          {" "}
          <Link to={`/courses?run=${encodeURIComponent(savedRun)}`}>
            {t("openSavedRun")}
          </Link>
        </>
      )}
    </Notice>
  );
  // A confirmed write should be acknowledged while the destination catalogue loads.
  const savedDraftFeedback =
    scopeReady && savedRun && message === t("courseDraftCreated") ? (
      <Notice>{message}</Notice>
    ) : null;
  const catalogueQueries = [
    useRunMetadata && templates,
    needsCompanyLibrary && companyLibrary,
    companyViewer && ownCompanies,
    needsRuns && runs,
    !optionalRunDirectories && needsOrganisationDirectory && orgs,
  ];
  const failedCatalogueQuery = catalogueQueries.find(
    (query) => query && query.isError,
  );
  const catalogueError = Boolean(failedCatalogueQuery);
  const cataloguePending = catalogueQueries.some(
    (query) => query && query.isPending,
  );
  useEffect(() => {
    if (
      courseJsonImportRoute ||
      courseJsonExportRoute ||
      !restorePlanningFocus.current
    )
      return;
    const frame = requestAnimationFrame(() => {
      if (!planningToggle.current) return;
      restorePlanningFocus.current = false;
      planningToggle.current.focus();
    });
    return () => cancelAnimationFrame(frame);
  }, [
    catalogueError,
    cataloguePending,
    courseJsonImportRoute,
    courseJsonExportRoute,
  ]);
  const pageQueries = openingCatalogueTool
    ? [importNeedsOrganisations && orgs]
    : linkedRunId
      ? []
      : catalogueQueries;
  const retryCatalogue = () => {
    if (scopeReady)
      for (const query of openingCatalogueTool ? pageQueries : catalogueQueries)
        if (query && query.isError) void query.refetch();
  };
  const failedPageQuery = pageQueries.find((query) => query && query.isError);
  // Actor authority still gates the whole page. A valid deep link owns its own
  // loading state so a slow directory cannot delay or dismiss the course dialog.
  if (roles.isError || permissions.isError || failedPageQuery)
    return (
      <>
        {savedDraftFeedback}
        <ErrorState
          error={
            roles.error ??
            permissions.error ??
            (failedPageQuery && failedPageQuery.error)
          }
          retry={() => {
            if (roles.isError) void roles.refetch();
            if (permissions.isError) void permissions.refetch();
            retryCatalogue();
          }}
        />
      </>
    );
  if (
    roles.isPending ||
    permissions.isPending ||
    pageQueries.some((query) => query && query.isPending)
  )
    return (
      <>
        {savedDraftFeedback}
        <Loading />
      </>
    );
  const creatorTemplate =
    creatorId && creatorFresh && !creatorRecord
      ? visibleTemplates.find(
          (template) =>
            template.id === creatorTemplateParam && !template.archived_at,
        )
      : undefined;
  const creatorSourceUnavailable =
    creatorFresh &&
    (creatorTemplateParam !== null || !manage) &&
    !creatorRecord &&
    !creatorTemplate;
  const directoryOrganisations = orgs.data ?? [];
  const planningOrganisations = manage
    ? directoryOrganisations
    : templateCompany
      ? [templateCompany]
      : [];
  // A browser history change can switch scope without using the company picker.
  const mayOpenTemplateEditor =
    canCreateTemplate && (!templateEdit || canEditTemplate(templateEdit));
  const mayOpenSeries =
    canCreateTemplate && (!seriesTemplate || canManageTemplate(seriesTemplate));
  const mayOpenRunEditor =
    manage ||
    Boolean(
      companyViewer &&
      companyDraftRevision &&
      editedRun &&
      editedRun.id === requestedRun &&
      companyOrganisations.some(({ id }) => id === editedRun.organisation_id),
    );
  const offerStatus = (
    run: CourseRun,
    { liveOffers, closedReason }: ReturnType<typeof courseOfferState>,
  ) => {
    const lecturerNames = Array.from(
      new Set(
        assignmentsByRun
          .get(run.id)
          ?.flatMap(({ lecturers }) => lecturers.map(({ name }) => name)),
      ),
    ).join(", ");
    const filled = closedReason === "marketplaceAssigned";
    const status =
      filled && lecturerNames
        ? t("marketplaceAssignedWithLecturers", { names: lecturerNames })
        : t(closedReason);
    const staffing =
      !filled && lecturerNames
        ? t("confirmedCourseLecturers", { names: lecturerNames })
        : null;
    const summary = [filled || !liveOffers.length ? status : null, staffing]
      .filter(Boolean)
      .join(" · ");
    return summary ? <p className="muted">{summary}</p> : null;
  };
  const marketplaceAction = (run: CourseRun, compact = false) => {
    if (run.archived_at) return null;
    if (!canPrepareOffer)
      return compact ? null : (
        <p className="muted">{t("offerPermissionRequired")}</p>
      );
    const company =
      organisationsById.get(run.organisation_id ?? "") ?? run.organisations;
    if (company && !company.archived_at)
      return (
        <CourseRunOfferLink
          runId={run.id}
          additional={Boolean(run.jobs?.length)}
        />
      );
    if (!directoryOrganisations.some((org) => !org.archived_at)) {
      return (
        <>
          {!compact && (
            <p className="muted">{t("offerNeedsActiveOrganisation")}</p>
          )}
          {permissions.data.includes("organisations.manage") && (
            <Button asChild variant="secondary">
              <Link to="/clients">{t("translation:companies")}</Link>
            </Button>
          )}
        </>
      );
    }
    return (
      <Button
        type="button"
        variant="secondary"
        disabled={!online}
        onClick={() => editRun(run, "organisation")}
      >
        {t("assignOrganisationForOffer")}
      </Button>
    );
  };
  const manageRunActions = (
    run: CourseRun,
    template: Pick<Template, "title"> | undefined,
  ) => (
    <>
      <Button
        type="button"
        variant="ghost"
        onClick={() => setCourseView({ run: run.id, view: "course" })}
      >
        {t("courseOpenOperations")}
      </Button>
      <Button
        variant="ghost"
        disabled={!online}
        onClick={() => {
          duplicate.reset();
          setCopy({
            type: "run",
            id: run.id,
            title: template?.title ?? "",
            run,
          });
        }}
      >
        <Copy size={15} />
        {t("duplicate")}
      </Button>
      <Button
        variant="ghost"
        disabled={!online || archiveRun.isPending}
        onClick={() =>
          archiveRun.mutate({
            run,
            archived: !run.archived_at,
          })
        }
      >
        {t(run.archived_at ? "restore" : "archiveAction")}
      </Button>
      <PermanentDeleteAction
        shortLabel
        kind="course_run"
        id={run.id}
        label={template?.title ?? t("courses")}
        linkedJobs={run.jobs}
        onReviewSessions={() => reviewSchedule(run)}
      />
    </>
  );
  /** Each course row opens the same record; offer details stay with that record. */
  const offerRow = ({
    run,
    first,
    phase,
    offerGroup,
  }: (typeof indexedRuns)[number]) => {
    const item = bulkItem(run);
    const jobs = run.jobs ?? [];
    const drafts = jobs.filter(({ status }) => status === "draft");
    const singleDraft =
      offerGroup === "draftOffer" && drafts.length === 1
        ? drafts[0]
        : undefined;
    const open = jobs.filter((job) => isCourseOfferOpen(job, courseNow));
    const lecturers = Array.from(
      new Map(
        (assignmentsByRun.get(run.id) ?? []).flatMap(({ lecturers }) =>
          lecturers.map((entry) => [entry.id ?? entry.name, entry]),
        ),
      ).values(),
    );
    const company =
      organisationName(run.organisation_id) ??
      t(
        optionalRunDirectories && run.organisation_id && orgs.isPending
          ? "courseOrganisationLoading"
          : optionalRunDirectories && run.organisation_id && orgs.isError
            ? "courseOrganisationUnavailable"
            : "noCustomer",
      );
    const closedReason =
      offerGroup === "closedOffer"
        ? courseOfferState(run, courseNow).closedReason
        : null;
    const statusDetail =
      offerGroup === "openOffer"
        ? open.every((job) => job.company_internal || run.own_lecturers_only)
          ? ("listedCompany" as const)
          : ("listedMarketplace" as const)
        : closedReason === "marketplaceExpired" ||
            closedReason === "marketplaceStarted"
          ? closedReason
          : null;
    return {
      run,
      first,
      phase,
      group: offerGroup,
      accentStyle: runAccents.get(run.id),
      preparation: coursePreparation(run),
      name: item.title,
      company,
      statusDetail,
      lecturers,
      selection: manage ? (
        <CourseBulkArchiveSelection
          checkboxOnly
          item={item}
          controls={bulkArchive}
        />
      ) : null,
      actions: (
        <div className="course-offer-row-actions">
          {canPrepareOffer && singleDraft && (
            <PublishOfferDraft
              jobId={singleDraft.id}
              offerTitle={singleDraft.title}
              triggerLabel={t("courseReviewPublication")}
              onPublished={() =>
                setPublishedOffer({ title: singleDraft.title })
              }
            />
          )}
          {canPrepareOffer &&
            offerGroup === "noOffer" &&
            first &&
            marketplaceAction(run, true)}
          {courseInvoiceLink(run)}
          {courseLinks(run.id)}
          {manage && (
            <CourseActionDisclosure>
              {manageRunActions(run, findTemplate(run))}
            </CourseActionDisclosure>
          )}
        </div>
      ),
    };
  };
  const seriesLibrary = manage ? templates : companyLibrary;
  const seriesTemplates = visibleTemplates.filter(
    (template) => !template.archived_at,
  );
  const templateDeletion = (template: Template) => (
    <PermanentDeleteAction
      shortLabel
      kind="course_template"
      id={template.id}
      label={template.title}
      linkedRuns={(close) => (
        <TemplateDeletionRuns
          actor={actor}
          templateId={template.id}
          close={close}
        />
      )}
    />
  );
  const spreadsheetOrganisation = canImportCompanyJson
    ? templateCompany
    : undefined;
  const canImportSpreadsheet = manage || Boolean(spreadsheetOrganisation);
  const canOpenPlanning =
    manage || Boolean(templateCompanyId) || canImportCompanyJson;
  const planningLabel = t(
    manage || canImportCompanyJson ? "planningImport" : "coursePlanning",
  );
  const showPlanning =
    planningOpen ||
    courseJsonImportRoute ||
    (canOpenPlanning && courseJsonExportRoute);
  const activeFilters =
    Number(phase !== "all") +
    Number(manage && Boolean(company)) +
    Number(hasOfferView && Boolean(lecturer)) +
    Number((hasOfferView || manage) && selectedRunStatus !== "all");
  const clearRunFilters = () => {
    setSearch("");
    setPhase("all");
    setLecturerSelection(undefined);
    setRunStatus("all");
  };
  const resetList = () => {
    if (tab === "runs") {
      clearRunFilters();
      if (manage && company) {
        const next = new URLSearchParams(params);
        next.delete("company");
        setParams(next, { replace: true });
      }
    } else setSearch("");
    searchField.current?.focus();
  };
  if (primaryOrder && detail) {
    const returnParams = new URLSearchParams(routeSearch);
    returnParams.delete("run");
    return (
      <Navigate
        replace
        to={`/jobs/${encodeURIComponent(primaryOrder.id)}`}
        state={{
          courseRunId: detail.id,
          orderOrigin:
            routeState?.orderOrigin?.pathname === "/calendar"
              ? routeState.orderOrigin
              : { pathname: "/courses", search: returnParams.toString() },
        }}
      />
    );
  }
  const renderRun = (entry: (typeof indexedRuns)[number]) => {
    const { run, status, first, phase: runPhase } = entry;
    const template = findTemplate(run);
    const offers = courseOfferState(run, courseNow);
    const { liveOffers, closedReason } = offers;
    const firstLabel =
      first && validZone(run.time_zone)
        ? dateTimeOrNull(first.instant, i18n.language, run.time_zone, "short")
        : null;
    const customer =
      organisationName(run.organisation_id) ??
      t(
        optionalRunDirectories && run.organisation_id && orgs.isPending
          ? "courseOrganisationLoading"
          : optionalRunDirectories && run.organisation_id && orgs.isError
            ? "courseOrganisationUnavailable"
            : "noCustomer",
      );
    const stateTone =
      status === "archived"
        ? "coral"
        : status === "planning"
          ? "amber"
          : "mint";
    const cardTone =
      status === "published" ? coursePhaseTone[runPhase] : stateTone;
    const companyListing = liveOffers.every(
      (offer) => offer.company_internal || run.own_lecturers_only,
    );
    return (
      <article
        className="panel operations-course course-card-surface"
        style={runAccents.get(run.id)}
        data-tone={cardTone}
        key={run.id}
        onClick={manage ? toggleCourseTileSelection : undefined}
      >
        {manage && (
          <CourseBulkArchiveSelection
            tile
            item={bulkItem(run)}
            controls={bulkArchive}
          />
        )}

        <header className="course-card-header">
          <span className="course-card-symbol" aria-hidden="true">
            <BookOpen size={20} />
          </span>
          <div className="course-card-identity">
            <div className="tags course-run-badges">
              <span className="badge course-state-chip" data-tone={stateTone}>
                {t(
                  status === "archived"
                    ? "archive"
                    : status === "published"
                      ? "published"
                      : "courseRunTemplate",
                )}
              </span>
              {status === "published" && (
                <span className="badge course-state-chip">
                  {t(`learning:phaseLabel.${runPhase}`)}
                </span>
              )}
              {status !== "archived" && liveOffers.length > 0 && (
                <span
                  className="badge course-state-chip"
                  data-tone={companyListing ? "violet" : "blue"}
                >
                  {t(companyListing ? "listedCompany" : "listedMarketplace")}
                </span>
              )}
              {!manage &&
                status === "published" &&
                closedReason === "marketplaceAssigned" && (
                  <span className="badge course-state-chip" data-tone="mint">
                    {t("courseRunAssigned")}
                  </span>
                )}
              {status !== "archived" &&
                liveOffers.length === 0 &&
                (closedReason === "marketplaceExpired" ||
                  closedReason === "marketplaceStarted" ||
                  closedReason === "marketplaceClosed") && (
                  <span className="badge course-state-chip" data-tone="coral">
                    {t("closedCourseOffer")}
                  </span>
                )}
            </div>
            <h3>{template?.title ?? t("template")}</h3>
            <p className="muted course-card-meta">
              {customer} · {t(run.delivery_type)}
            </p>
            {manage && (
              <p className="muted course-card-meta">
                {t(`courseCreationOrigin.${run.creation_origin ?? "unknown"}`)}
              </p>
            )}
          </div>
        </header>
        {manage && offerStatus(run, offers)}
        {template?.description && (
          <p className="course-card-description">{template.description}</p>
        )}
        {template && template.course_template_topics.length > 0 && (
          <div className="tags">
            {template.course_template_topics.map((item) => {
              const topic = topicsById.get(item.topic_id);
              return topic ? (
                <span className="badge course-topic-chip" key={topic.id}>
                  {i18n.language.startsWith("de")
                    ? topic.label_de
                    : topic.label_en}
                </span>
              ) : null;
            })}
          </div>
        )}
        <p className="operations-session-summary">
          <CalendarDays size={17} aria-hidden="true" />
          <span>
            {first && firstLabel && (
              <>
                <time dateTime={first.iso}>{firstLabel}</time>
                {" · "}
              </>
            )}
            {t("courseSessionCount", {
              count: run.course_sessions.length,
            })}
            {first && ` · ${run.time_zone}`}
          </span>
        </p>
        {coursePreparation(run)}
        <div className="course-card-actions">
          {courseInvoiceLink(run)}
          {courseLinks(run.id)}
          {manage && (
            <CourseActionDisclosure>
              {manageRunActions(run, template)}
            </CourseActionDisclosure>
          )}
        </div>
      </article>
    );
  };
  const catalogueExportTool =
    canExportCatalogue && catalogueExportRole && session ? (
      <Suspense fallback={null}>
        <CourseJsonCatalogueExportTool
          session={session}
          role={catalogueExportRole}
          canPrepareOffer={canPrepareOffer}
          allowedCompanyIds={
            catalogueExportRole === "company" || catalogueExportRole === "mixed"
              ? companyOrganisations.map(({ id }) => id)
              : []
          }
          organisations={
            catalogueExportRole === "management"
              ? directoryOrganisations
              : catalogueExportRole === "lecturer"
                ? []
                : companyOrganisations
          }
          runs={warmRuns ?? runs.data ?? []}
          templates={
            catalogueExportRole === "management"
              ? (templates.data ?? [])
              : catalogueExportRole === "lecturer"
                ? []
                : visibleTemplates
          }
          pageFilters={{
            search,
            phase,
            status: mapPageStatusToExportStatus(selectedRunStatus),
            companyId: manage
              ? company
              : companyViewer
                ? templateCompanyId
                : "",
            lecturerId: hasOfferView && !teachingCourseList ? lecturer : "",
          }}
          loading={cataloguePending}
          routeOpen={courseJsonExportRoute}
          onRouteClose={dismissJsonExportRoute}
        />
      </Suspense>
    ) : null;
  return (
    <>
      {canPrepareOffer && tab === "runs" && publishedOffer && (
        <div ref={publicationNotice} tabIndex={-1}>
          <Notice>
            {t("courseOfferPublishedNotice", { title: publishedOffer.title })}
          </Notice>
        </div>
      )}
      <PageHeading
        title={teachingCourseList ? t("translation:myCourses") : t("courses")}
        action={
          (tab === "templates"
            ? canCreateTemplate
            : manage || canStartCompanyCourse) && (
            <Button
              disabled={!online}
              onClick={() => {
                if (tab === "templates") setTemplateEdit(null);
                else if (manage) editRun(null);
                else
                  setCourseView({ tab: "templates", startCompanyCourse: "1" });
              }}
            >
              <Plus size={17} />
              {t(tab === "templates" ? "newTemplate" : "newCourse")}
            </Button>
          )
        }
      />
      {missingFramework &&
        !startingCompanyCourse &&
        frameworkNotice(templateCompany)}
      {waitingForLinkedRun && <Loading />}
      {failedLinkedRun && (
        <ErrorState
          error={linkedRun.error}
          retry={() => void linkedRun.refetch()}
        />
      )}
      {platformTemplateRunId && online && platformTemplateRun.isPending && (
        <Loading />
      )}
      {platformTemplateRunId &&
        platformTemplateRun.isError &&
        !isDatabasePermissionDenied(platformTemplateRun.error) && (
          <ErrorState
            error={platformTemplateRun.error}
            retry={() => void platformTemplateRun.refetch()}
          />
        )}
      {unavailableRunLink && (
        <Notice kind="error">
          <span>{t("courseLinkUnavailable")}</span>
          <Button
            type="button"
            variant="secondary"
            onClick={() =>
              setParams(
                (previous) => {
                  const next = new URLSearchParams(previous);
                  next.delete("run");
                  next.delete("editRun");
                  next.delete("editSeries");
                  return next;
                },
                { replace: true },
              )
            }
          >
            {t("dismissCourseLink")}
          </Button>
        </Notice>
      )}
      <section className="panel course-toolbar" aria-label={t("catalogue")}>
        {(manage ||
          companyViewer ||
          canOpenMaterials ||
          canOpenPlanning ||
          canExportCatalogue) && (
          <div className="course-catalogue-navigation">
            {(manage || companyViewer) && (
              <div
                className="course-view-switch"
                role="group"
                aria-label={t("catalogue")}
              >
                <Button
                  variant="navigation"
                  aria-pressed={tab === "runs"}
                  onClick={() => setTab("runs")}
                >
                  {t("runs")}
                </Button>
                <Button
                  variant="navigation"
                  aria-pressed={tab === "templates"}
                  onClick={() => setTab("templates")}
                >
                  {t("templates")}
                </Button>
              </div>
            )}
            <div className="course-catalogue-links">
              {canOpenMaterials && (
                <Button asChild variant="secondary">
                  <Link to="/learning?view=materials">
                    <BookOpen size={16} aria-hidden="true" />
                    {t("learning:materialLibrary")}
                  </Link>
                </Button>
              )}
              {tab === "runs" && canCreateTemplate && (
                <Button
                  variant="secondary"
                  disabled={!online}
                  onClick={() => setSeriesTemplate(null)}
                >
                  <CalendarDays size={16} aria-hidden="true" />
                  {t("courseSeries:title")}
                </Button>
              )}
              {!canOpenPlanning && catalogueExportTool}
              {canOpenPlanning && (
                <Button
                  ref={planningToggle}
                  type="button"
                  variant="secondary"
                  aria-expanded={showPlanning}
                  aria-controls="course-catalogue-planning"
                  onClick={() => setPlanningOpen(!showPlanning)}
                >
                  <CalendarDays size={16} aria-hidden="true" />
                  {planningLabel}
                </Button>
              )}
            </div>
          </div>
        )}
        {canOpenPlanning && (
          <section
            id="course-catalogue-planning"
            className="course-planning-panel"
            hidden={!showPlanning}
            aria-label={planningLabel}
          >
            {showPlanning && (
              <>
                {canImportCompanyJson &&
                  tab === "runs" &&
                  (companyOrganisations.length > 1 || !templateCompany) && (
                    <Field
                      id="course-planning-company"
                      label={t("companyCoursePlanningOrganisation")}
                    >
                      <select
                        id="course-planning-company"
                        value={templateCompanyId}
                        onChange={(event) => {
                          const organisation = event.target.value;
                          setParams(
                            (previous) => {
                              const next = new URLSearchParams(previous);
                              next.set("company", organisation);
                              return next;
                            },
                            { replace: true },
                          );
                        }}
                      >
                        <option value="" disabled>
                          {t("none")}
                        </option>
                        {companyOrganisations.map(({ id, name }) => (
                          <option key={id} value={id}>
                            {name}
                          </option>
                        ))}
                      </select>
                    </Field>
                  )}
                <div className="course-tools-actions">
                  {online &&
                    (canTransferJson || canImportCompanyJson) &&
                    session && (
                      <Suspense fallback={null}>
                        <CourseJsonImportTool
                          session={session}
                          organisations={
                            manage
                              ? planningOrganisations
                              : companyOrganisations
                          }
                          canManageOffers={canPrepareOffer}
                          canImportInternalPrices={
                            permissions.data?.includes("finance.manage") &&
                            permissions.data.includes("finance.gross.read")
                          }
                          companyOnly={canImportCompanyJson}
                          preferredOrganisationId={company}
                          routeOpen={courseJsonImportRoute}
                          onRouteClose={dismissJsonImportRoute}
                        />
                      </Suspense>
                    )}
                  {catalogueExportTool}
                  {manage && tab === "runs" && (
                    <Button
                      variant="secondary"
                      disabled={!online}
                      onClick={startCreator}
                    >
                      {creatorText("start")}
                    </Button>
                  )}
                  {canImportSpreadsheet && (
                    <CourseSpreadsheetImport
                      key={`${tab}:${spreadsheetOrganisation?.id ?? "staff"}`}
                      kind={tab}
                      company={spreadsheetOrganisation}
                      templates={visibleTemplates}
                      organisations={directoryOrganisations}
                    />
                  )}
                  {companyLibraryForTools && companyLibrary.isPending && (
                    <Loading />
                  )}
                  {companyLibraryForTools && companyLibrary.isError && (
                    <ErrorState
                      error={companyLibrary.error}
                      retry={() => void companyLibrary.refetch()}
                    />
                  )}
                </div>
                {!openingCatalogueTool &&
                  !manage &&
                  tab === "templates" &&
                  templateCompanyId && (
                    <Suspense fallback={null}>
                      <CourseCreatorDraftLibrary
                        actor={actor}
                        courseOnly={!manage}
                        hideWhenEmpty
                        onOpen={openCreator}
                        onContinue={continueCreator}
                      />
                    </Suspense>
                  )}
              </>
            )}
          </section>
        )}
        {tab === "runs" &&
          !openingCatalogueTool &&
          (manage || canStartCompanyCourse) && (
            <Suspense fallback={null}>
              <CourseCreatorDraftLibrary
                actor={actor}
                courseOnly={!manage}
                hideWhenEmpty
                unfinished
                onOpen={openCreator}
                onContinue={continueCreator}
              />
            </Suspense>
          )}
        <div className="result-tools course-search-row">
          {companyViewer &&
            tab === "templates" &&
            companyOrganisations.length > 0 && (
              <Field id="template-library-company" label={t("organisation")}>
                <select
                  id="template-library-company"
                  value={templateCompany?.id ?? ""}
                  onChange={(event) => {
                    setTemplateEdit(undefined);
                    setSeriesTemplate(undefined);
                    setRunEdit(undefined);
                    setParams(
                      { tab: "templates", company: event.target.value },
                      { replace: true },
                    );
                  }}
                >
                  <option value="" disabled>
                    {t("none")}
                  </option>
                  {companyOrganisations.map(({ id, name }) => (
                    <option key={id} value={id}>
                      {name}
                    </option>
                  ))}
                </select>
              </Field>
            )}
          <Field id="course-search" label={t("search")}>
            <input
              id="course-search"
              ref={searchField}
              type="search"
              placeholder={
                hasOfferView && tab === "runs"
                  ? t("searchCoursesAndLecturers")
                  : undefined
              }
              value={search}
              onChange={(event) => {
                setSearch(event.target.value);
              }}
            />
          </Field>
          {tab === "runs" && (
            <ResultFilter
              label={t("courseFilters")}
              activeCount={activeFilters}
            >
              <div className="course-toolbar-filters">
                <CoursePhaseFilter
                  id="catalogue-course-phase"
                  value={phase}
                  onChange={setPhase}
                />
                {hasOfferView && (
                  <>
                    <Field
                      id="course-offer-filter"
                      label={t("courseOfferStatusFilter")}
                    >
                      <select
                        id="course-offer-filter"
                        value={selectedRunStatus}
                        onChange={(event) => setRunStatus(event.target.value)}
                      >
                        <option value="all">{t("allCourseRunStatuses")}</option>
                        <option value="unpublished">
                          {t("courseOfferDrafts")}
                        </option>
                        <optgroup label={t("courseOffersPublished")}>
                          <option value="published">
                            {t("courseOffersPublished")}
                          </option>
                          <option value="openOffer">
                            {t("courseOpenOffer")}
                          </option>
                          <option value="filledOffer">
                            {t("courseRunAssigned")}
                          </option>
                          <option value="closedOffer">
                            {t("courseClosedOffer")}
                          </option>
                        </optgroup>
                        <option value="assigned">
                          {t("onlyAssignedRuns")}
                        </option>
                        <option value="archivedRun">
                          {t("courseArchivedRuns")}
                        </option>
                      </select>
                    </Field>
                    <Field
                      id="course-lecturer-filter"
                      label={t("courseLecturerFilter")}
                    >
                      <select
                        id="course-lecturer-filter"
                        value={lecturer}
                        onChange={(event) => {
                          const { value, selectedOptions } =
                            event.currentTarget;
                          setLecturerSelection(
                            value
                              ? {
                                  actor,
                                  id: value,
                                  name: selectedOptions[0]?.label ?? value,
                                }
                              : undefined,
                          );
                        }}
                      >
                        <option value="">{t("allCourseLecturers")}</option>
                        {selectedLecturer &&
                          !lecturerOptions.some(
                            ([id]) => id === selectedLecturer.id,
                          ) && (
                            <option value={selectedLecturer.id}>
                              {selectedLecturer.name}
                            </option>
                          )}
                        {lecturerOptions.map(([id, name]) => (
                          <option key={id} value={id}>
                            {name}
                          </option>
                        ))}
                      </select>
                    </Field>
                  </>
                )}
                {manage && (
                  <>
                    <Field
                      id="course-company-filter"
                      label={t("courseCompanyFilter")}
                    >
                      <select
                        id="course-company-filter"
                        value={company}
                        onChange={(event) => {
                          const next = new URLSearchParams(params);
                          if (event.target.value)
                            next.set("company", event.target.value);
                          else next.delete("company");
                          setParams(next, { replace: true });
                        }}
                      >
                        <option value="">{t("allCourseCompanies")}</option>
                        {directoryOrganisations.map(({ id, name }) => (
                          <option key={id} value={id}>
                            {name}
                          </option>
                        ))}
                      </select>
                    </Field>
                    {!canPrepareOffer && (
                      <Field
                        id="course-staffing-filter"
                        label={t("courseRunStatusFilter")}
                      >
                        <select
                          id="course-staffing-filter"
                          value={selectedRunStatus}
                          onChange={(event) => setRunStatus(event.target.value)}
                        >
                          <option value="all">
                            {t("allCourseRunStatuses")}
                          </option>
                          <option value="planning">
                            {t("courseDraftCount", { count: draftCount })}
                          </option>
                          <option value="published">{t("published")}</option>
                          <option value="archived">{t("archive")}</option>
                        </select>
                      </Field>
                    )}
                  </>
                )}
              </div>
            </ResultFilter>
          )}
        </div>
      </section>
      {optionalRunDirectories && (orgs.isError || topics.isError) && (
        <Notice kind="error">
          <span>{t("courseDirectoryUnavailable")}</span>
          <Button
            type="button"
            variant="secondary"
            onClick={() => {
              if (orgs.isError) void orgs.refetch();
              if (topics.isError) void topics.refetch();
            }}
          >
            {t("translation:retry")}
          </Button>
        </Notice>
      )}
      {manage && tab === "templates" && buildingBlockCodes.isError && (
        <ErrorState
          error={buildingBlockCodes.error}
          retry={() => void buildingBlockCodes.refetch()}
        />
      )}
      {(!detail || savedRun !== detail.id) && feedback}
      {archiveRun.isError && (
        <Notice kind="error">
          {t(archiveRun.error.message === "course_locked" ? "locked" : "error")}
        </Notice>
      )}
      {manage &&
        tab === "runs" &&
        runs.isSuccess &&
        !catalogueError &&
        !cataloguePending &&
        selectionScopes &&
        search === deferredSearch && (
          <CourseBulkSelectionActions
            controls={bulkArchive}
            {...selectionScopes}
          />
        )}
      {manage && tab === "runs" && (
        <CourseBulkArchiveActions
          controls={bulkArchive}
          selectionAction={
            online && (
              <Suspense fallback={<Loading />}>
                <BulkCourseDeleteAction
                  selection={bulkArchive.nextBatch}
                  triggerLabel={
                    bulkArchive.nextBatch.length < bulkArchive.selection.length
                      ? t("bulkDeleteBatchReview", {
                          count: bulkArchive.nextBatch.length,
                        })
                      : undefined
                  }
                  onCompleted={bulkArchive.remove}
                />
              </Suspense>
            )
          }
        />
      )}
      {openingCatalogueTool &&
      (catalogueError || cataloguePending) ? null : catalogueError ? (
        <ErrorState
          error={failedCatalogueQuery && failedCatalogueQuery.error}
          retry={retryCatalogue}
        />
      ) : cataloguePending ? (
        <Loading />
      ) : total === 0 ? (
        <div className="empty-state">
          <p role="status">
            {t(
              needle || (tab === "runs" && manage && company)
                ? optionalRunDirectories && orgs.isPending
                  ? "courseSearchOrganisationLoading"
                  : "courseNoMatches"
                : tab === "templates"
                  ? "noCourseTemplates"
                  : onlyAssignedRuns
                    ? "noAssignedRuns"
                    : selectedRunStatus !== "all"
                      ? "noCoursesWithStatus"
                      : phase === "all"
                        ? "learning:noCourses"
                        : "learning:noCoursesInPhase",
            )}
          </p>
          {(needle || (tab === "runs" && activeFilters > 0)) && (
            <Button type="button" variant="secondary" onClick={resetList}>
              {t("courseResetList")}
            </Button>
          )}
        </div>
      ) : tab === "runs" ? (
        <div className="course-offer-tables">
          {sections.map(({ key, entries, total: sectionTotal }) => {
            const heading = t(`courseSection_${key}`);
            const titleId = `course-section-${key}`;
            return (
              <section
                key={key}
                aria-labelledby={titleId}
                className="course-offer-section"
              >
                <header className="course-section-header">
                  <h2 id={titleId}>{heading}</h2>
                  <span className="badge">{sectionTotal}</span>
                </header>
                {hasOfferView ? (
                  <CourseOfferTable
                    heading={heading}
                    rows={entries.map(offerRow)}
                    showLecturerActions={Boolean(companyViewer)}
                  />
                ) : (
                  <div className="operations-courses-grid">
                    {entries.map(renderRun)}
                  </div>
                )}
                {sectionTotal > batchSize && (
                  <div className="page-actions course-list-footer">
                    <p role="status">
                      {t("courseListCount", {
                        count: entries.length,
                        total: sectionTotal,
                      })}
                    </p>
                    {entries.length < sectionTotal && (
                      <Button
                        type="button"
                        variant="secondary"
                        onClick={() =>
                          setVisibleList((previous) => ({
                            ...previous,
                            limits: {
                              ...previous.limits,
                              [key]: entries.length + batchSize,
                            },
                          }))
                        }
                      >
                        {t("loadMoreRuns")}
                      </Button>
                    )}
                  </div>
                )}
              </section>
            );
          })}
        </div>
      ) : (
        <div className="operations-courses-grid">
          {filteredTemplates.slice(0, shownCount).map((template) => (
            <article
              className="panel operations-course course-card-surface"
              style={templateAccents.get(template.id)}
              data-tone={template.archived_at ? "coral" : "violet"}
              key={template.id}
            >
              <header className="course-card-header">
                <span className="course-card-symbol" aria-hidden="true">
                  <Layers size={20} />
                </span>
                <div className="course-card-identity">
                  <h2>{template.title}</h2>
                  <p className="muted course-card-meta">
                    {organisationName(template.owner_organisation_id) ??
                      (template.owner_organisation_id
                        ? t("templateOwner")
                        : t("internalTemplate"))}
                  </p>
                  {(template.archived_at ||
                    (template.building_block_id &&
                      blockCodes.has(template.building_block_id))) && (
                    <div className="tags">
                      {template.archived_at && (
                        <span className="badge course-state-chip">
                          {t("archive")}
                        </span>
                      )}
                      {template.building_block_id &&
                        blockCodes.has(template.building_block_id) && (
                          <span className="badge course-topic-chip">
                            {blockCodes.get(template.building_block_id)}
                          </span>
                        )}
                    </div>
                  )}
                </div>
              </header>
              {template.description && (
                <p className="course-card-description">
                  {template.description}
                </p>
              )}
              <div className="operations-actions">
                <Button
                  variant="secondary"
                  onClick={() =>
                    setCourseView({ tab: "templates", template: template.id })
                  }
                >
                  {t("view")}
                </Button>
                {!template.archived_at && (
                  <Button
                    disabled={!online || missingFramework}
                    onClick={() => planRun(template.id)}
                  >
                    {templateRunAction}
                  </Button>
                )}
                {canEditTemplate(template) && (
                  <Button
                    variant="secondary"
                    disabled={!online || missingFramework}
                    onClick={() => setTemplateEdit(template)}
                  >
                    {t("edit")}
                  </Button>
                )}
                {!template.archived_at && canManageTemplate(template) && (
                  <Button
                    variant="secondary"
                    disabled={!online || missingFramework}
                    onClick={() => setSeriesTemplate(template)}
                  >
                    {t("courseSeries:title")}
                  </Button>
                )}
                {canManageTemplate(template) && templateDeletion(template)}
                {manage && (
                  <CourseActionDisclosure>
                    <Button
                      variant="ghost"
                      disabled={!online}
                      onClick={() => {
                        duplicate.reset();
                        setCopy({
                          type: "template",
                          id: template.id,
                          title: template.title,
                        });
                        setCopyTitle(`${template.title} · ${t("copySuffix")}`);
                      }}
                    >
                      <Copy size={16} />
                      {t("duplicate")}
                    </Button>
                  </CourseActionDisclosure>
                )}
              </div>
            </article>
          ))}
        </div>
      )}
      {!catalogueError &&
        !cataloguePending &&
        tab === "templates" &&
        total > batchSize && (
          <div className="page-actions course-list-footer">
            <p role="status">
              {t("courseListCount", { count: shownCount, total })}
            </p>
            {shownCount < total && (
              <LoadMore
                pageKey={`${listKey}:${shownCount}`}
                onLoad={() =>
                  setVisibleList({
                    key: listKey,
                    count: visibleList.count + batchSize,
                    limits: {},
                  })
                }
              >
                {t("loadMoreTemplates")}
              </LoadMore>
            )}
          </div>
        )}
      <Dialog
        wide
        open={mayOpenSeries && seriesTemplate !== undefined && !offerRunId}
        closeDisabled={seriesBusy}
        onOpenChange={(open) => {
          if (!open && !seriesBusy) {
            setSeriesTemplate(undefined);
            setSeriesResults([]);
          }
        }}
        title={t("courseSeries:title")}
        description={t("courseSeries:intro")}
      >
        {mayOpenSeries &&
          seriesTemplate !== undefined &&
          (seriesLibrary.isError ? (
            <ErrorState
              error={seriesLibrary.error}
              retry={() => void seriesLibrary.refetch()}
            />
          ) : seriesLibrary.isPending || (manage && orgs.isPending) ? (
            <Loading />
          ) : manage && orgs.isError ? (
            <ErrorState error={orgs.error} retry={() => void orgs.refetch()} />
          ) : !seriesTemplates.length ? (
            <Notice>{t("courseSeries:needsTemplate")}</Notice>
          ) : (
            <CourseSeriesForm
              key={templateCompanyId}
              actor={actor}
              organisations={planningOrganisations.filter(
                (organisation) =>
                  !("archived_at" in organisation) || !organisation.archived_at,
              )}
              templates={seriesTemplates}
              defaultTemplate={seriesTemplate?.id}
              canPrepareOffer={canPrepareOffer}
              savedRuns={seriesResults}
              onSaved={setSeriesResults}
              defaultOrganisation={
                seriesTemplate?.owner_organisation_id ??
                (planningOrganisations.length === 1
                  ? planningOrganisations[0].id
                  : "")
              }
              onOpen={() => {
                setSeriesTemplate(undefined);
                setSeriesResults([]);
                clearRunFilters();
              }}
              onBusy={setSeriesBusy}
            />
          ))}
      </Dialog>
      <Dialog
        open={startingCompanyCourse && templateEdit === undefined}
        onOpenChange={(open) => {
          if (!open) setCourseView({}, true);
        }}
        title={t("newCourse")}
        description={templateCompany?.name ?? t("chooseCourseCompany")}
      >
        {startingCompanyCourse && (
          <div className="section-stack">
            {(companyOrganisations.length > 1 || !templateCompany) && (
              <Field id="company-course-owner" label={t("organisation")}>
                <select
                  id="company-course-owner"
                  value={templateCompanyId}
                  onChange={(event) =>
                    setParams(
                      {
                        tab: "templates",
                        startCompanyCourse: "1",
                        company: event.target.value,
                      },
                      { replace: true },
                    )
                  }
                >
                  <option value="" disabled>
                    {t("chooseCourseCompany")}
                  </option>
                  {companyOrganisations.map((organisation) => (
                    <option key={organisation.id} value={organisation.id}>
                      {organisation.name}
                    </option>
                  ))}
                </select>
              </Field>
            )}
            {missingFramework
              ? frameworkNotice(templateCompany)
              : templateCompany && (
                  <CompanyCourseSource
                    key={templateCompany.id}
                    templates={visibleTemplates.filter(
                      (template) => !template.archived_at,
                    )}
                    online={online}
                    onChoose={planRun}
                    onCreate={() => setTemplateEdit(null)}
                  />
                )}
          </div>
        )}
      </Dialog>
      <Dialog
        wide
        open={mayOpenTemplateEditor && templateEdit !== undefined}
        onOpenChange={(open) => {
          if (!open) setTemplateEdit(undefined);
        }}
        title={t(templateEdit ? "edit" : "newTemplate")}
        description={t("templateEditorDescription")}
      >
        <Suspense fallback={<Loading />}>
          <TemplateForm
            key={`${templateCompany?.id ?? "global"}:${templateEdit?.id ?? "new"}`}
            original={templateEdit ?? undefined}
            organisations={planningOrganisations}
            companyOnly={!manage}
            forNewCourse={startingCompanyCourse}
            onDone={(id) => {
              setTemplateEdit(undefined);
              if (startingCompanyCourse) planRun(id);
              else setMessage(t("saved"));
            }}
          />
        </Suspense>
      </Dialog>
      <Dialog
        wide
        open={Boolean(creatorId)}
        onOpenChange={(open) => {
          if (open || runSaving) return;
          if (creatorPending) setCreatorToClose(creatorId);
          else closeCreator();
        }}
        closeDisabled={runSaving}
        title={creatorText(manage ? "start" : "startCourse")}
        description={
          manage
            ? t("createRunDraftDescription")
            : creatorText("courseDraftDescription")
        }
      >
        {creatorId &&
          (!online && !creatorRecord && !creatorFresh ? (
            <Notice kind="error">{creatorText("offline")}</Notice>
          ) : creatorRead.isPending && online ? (
            <Loading />
          ) : creatorRead.isError && !creatorRead.data ? (
            <ErrorState
              error={creatorRead.error}
              retry={() => void creatorRead.refetch()}
            />
          ) : creatorRecord?.state === "created" ? (
            <Button
              type="button"
              onClick={() => continueCreator(creatorRecord)}
            >
              {creatorText(
                creatorRecord.next_action === "offer"
                  ? "continueOffer"
                  : "openCourse",
              )}
            </Button>
          ) : creatorSourceUnavailable ? (
            <Notice kind="error">{t("courseRecordUnavailable")}</Notice>
          ) : recoveredCompany &&
            recoveredCompany.id !== templateCompanyId &&
            recoveredCompanyTemplates.isPending ? (
            <Loading />
          ) : recoveredCompanyTemplates.isError ? (
            <ErrorState
              error={recoveredCompanyTemplates.error}
              retry={() => void recoveredCompanyTemplates.refetch()}
            />
          ) : !manage &&
            creatorRecord?.state === "editing" &&
            !recoveredCompany ? (
            <Notice kind="error">{t("courseRecordUnavailable")}</Notice>
          ) : (recoveredCompany ?? templateCompany)?.has_framework_contract ===
            false ? (
            <Notice kind="error">{t("companyFrameworkRequired")}</Notice>
          ) : creatorRecord?.state === "editing" || creatorFresh ? (
            <Suspense fallback={<Loading />}>
              <RunForm
                key={`${creatorId}:${creatorEpoch}`}
                creator={{ id: creatorId, saved: creatorRecord }}
                initialTemplateId={creatorTemplate?.id}
                initialSchedule={calendarPlan}
                reloadCreator={async () => {
                  await reloadCourseCreatorDraft(client, actor, creatorId);
                  setCreatorEpoch((epoch) => epoch + 1);
                }}
                templates={
                  recoveredCompany && recoveredCompany.id !== templateCompanyId
                    ? (recoveredCompanyTemplates.data ?? [])
                    : visibleTemplates
                }
                organisations={
                  recoveredCompany ? [recoveredCompany] : planningOrganisations
                }
                companyOnly={!manage}
                canPrepareOffer={canPrepareOffer}
                onDraftPendingChange={setCreatorPending}
                onBusy={setRunSaving}
                onDone={(_result, offer, run) => {
                  if (creatorRecord?.from_enquiry) {
                    void client.invalidateQueries({
                      queryKey: ["enquiry-detail", actor],
                    });
                    void client.invalidateQueries({
                      queryKey: ["enquiry-inbox", actor],
                    });
                  }
                  if (run) {
                    setSavedRun(run);
                    clearRunFilters();
                  }
                  leaveDraft(() =>
                    setCourseView(
                      offer
                        ? { offer, offerStep: "compensation" }
                        : run
                          ? { run }
                          : {},
                    ),
                  );
                  if (!offer) setMessage(t("courseDraftCreated"));
                }}
              />
            </Suspense>
          ) : (
            <Notice kind="error">{creatorText("error")}</Notice>
          ))}
      </Dialog>
      <CourseDraftCloseDialog
        open={Boolean(creatorId) && creatorToClose === creatorId}
        pending={creatorPending}
        onResume={() => setCreatorToClose(undefined)}
        onClose={closeCreator}
      />
      <Dialog
        wide
        open={
          mayOpenRunEditor &&
          (editedRun !== undefined || Boolean(calendarPlan && !creatorRoute))
        }
        onOpenChange={(open) => {
          if (open || runSaving) return;
          if (runEditDirty) setConfirmRunClose(true);
          else closeRunEditor();
        }}
        closeDisabled={runSaving}
        title={t(
          editedAssignment
            ? "courseEditDetails"
            : editedRun
              ? "edit"
              : "newCourse",
        )}
        description={
          editedRun
            ? (editTemplate?.title ?? t("courseRecordUnavailable"))
            : t("createRunDraftDescription")
        }
      >
        {editedAssignment && (
          <div className="course-editor-quick-actions">
            {assignmentCorrection(editedAssignment.id)}
          </div>
        )}
        <Suspense fallback={<Loading />}>
          <RunForm
            key={
              editedRun?.id ??
              `new:${calendarPlan ? `${calendarPlan.starts_at}/${calendarPlan.ends_at}/${calendarPlan.time_zone}` : "default"}`
            }
            original={editedRun ?? undefined}
            companyDraftRevision={companyDraftRevision}
            templates={
              editTemplate &&
              !editorTemplates.some(({ id }) => id === editTemplate.id)
                ? [editTemplate, ...editorTemplates]
                : editorTemplates
            }
            organisations={
              manage
                ? planningOrganisations
                : companyOrganisations.filter(
                    ({ id }) => id === editedRun?.organisation_id,
                  )
            }
            initialSchedule={calendarPlan}
            companyOnly={!manage}
            focusTarget={
              editId && params.get("focus") === "delivery"
                ? "delivery"
                : focusTarget
            }
            canPrepareOffer={canPrepareOffer}
            preferDirectAssignment={Boolean(editedAssignment)}
            onBusy={setRunSaving}
            onEditDirtyChange={editedRun ? setRunEditDirty : undefined}
            onDone={(result, offerRun, savedId) => {
              setRunEdit(undefined);
              setCompanyDraftRevision(undefined);
              setSavedRun(savedId);
              if (!editedRun && savedId) clearRunFilters();
              leaveDraft(() => {
                if (offerRun) {
                  navigate(`/courses?offer=${encodeURIComponent(offerRun)}`);
                  return;
                }
                if (editId) setCourseView({ run: savedId ?? editId }, true);
                else if (savedId !== requestedRun)
                  setCourseView(
                    savedId
                      ? { run: savedId }
                      : result === "template"
                        ? { tab: "templates" }
                        : {},
                  );
                setMessage(t("saved"));
              });
            }}
          />
        </Suspense>
      </Dialog>
      <CourseDraftCloseDialog
        open={confirmRunClose}
        pending
        manualEdit
        onResume={() => setConfirmRunClose(false)}
        onClose={closeRunEditor}
      />
      <Dialog
        open={Boolean(templateDetail)}
        onOpenChange={(open) => {
          if (!open) setCourseView({ tab: "templates" }, true);
        }}
        onEscapeKeyDown={dismissRecordActionsOnEscape}
        title={templateDetail?.title ?? t("template")}
        description={t("template")}
        wide
      >
        {templateDetail && (
          <div className="course-record-detail" key={templateDetail.id}>
            {missingFramework && frameworkNotice(templateCompany)}
            {canManageTemplate(templateDetail) && (
              <div className="course-record-actions">
                <div className="course-record-primary">
                  <Button
                    disabled={
                      !online ||
                      missingFramework ||
                      Boolean(templateDetail.archived_at)
                    }
                    onClick={() => planRun(templateDetail.id)}
                  >
                    {templateRunAction}
                  </Button>
                  {canEditTemplate(templateDetail) && (
                    <Button
                      variant="secondary"
                      disabled={!online || missingFramework}
                      onClick={() => {
                        setTab("templates");
                        setTemplateEdit(templateDetail);
                      }}
                    >
                      {t("edit")}
                    </Button>
                  )}
                </div>
                <CourseRecordMoreActions
                  dataActions={
                    staffJsonSession ? (
                      <Suspense fallback={null}>
                        <CourseJsonExportTool
                          key={templateDetail.id}
                          session={staffJsonSession}
                          title={templateDetail.title}
                          templateId={templateDetail.id}
                        />
                        <RecordPlanningTool
                          session={staffJsonSession}
                          kind="course_template"
                          id={templateDetail.id}
                        />
                      </Suspense>
                    ) : !manage &&
                      companyViewer &&
                      templateDetail.owner_organisation_id ? (
                      <CourseJsonViewButton
                        templateId={templateDetail.id}
                        organisationId={templateDetail.owner_organisation_id}
                      />
                    ) : null
                  }
                >
                  {templateDeletion(templateDetail)}
                </CourseRecordMoreActions>
              </div>
            )}
            {(templateDetail.description.trim() ||
              templateDetail.syllabus.trim() ||
              templateDetail.prerequisites.trim()) && (
              <section
                className="course-description-panel"
                aria-labelledby="template-course-description"
              >
                <h3 id="template-course-description">{t("description")}</h3>
                {templateDetail.description.trim() && (
                  <p className="preserve-text">{templateDetail.description}</p>
                )}
                {templateDetail.syllabus.trim() && (
                  <section className="course-description-section">
                    <h4>{t("syllabus")}</h4>
                    <p className="preserve-text">{templateDetail.syllabus}</p>
                  </section>
                )}
                {templateDetail.prerequisites.trim() && (
                  <section className="course-description-section">
                    <h4>{t("prerequisites")}</h4>
                    <p className="preserve-text">
                      {templateDetail.prerequisites}
                    </p>
                  </section>
                )}
              </section>
            )}
            {manage && templateDetail.building_block_id && (
              <BuildingBlockReference
                buildingBlockId={templateDetail.building_block_id}
                sourceId={templateDetail.building_block_source_id}
              />
            )}
            <CourseExchange kind="template" resourceId={templateDetail.id} />
          </div>
        )}
      </Dialog>
      <Dialog
        wide={copy?.type === "run"}
        open={Boolean(copy)}
        onOpenChange={(open) => {
          if (!open) setCopy(undefined);
        }}
        title={t("duplicate")}
        description={t(
          copy?.type === "template" ? "templateCopyHint" : "copyHint",
        )}
      >
        {copy?.type === "run" ? (
          <Suspense fallback={<Loading />}>
            <CourseReuseForm
              key={copy.id}
              title={copy.title}
              run={copy.run}
              onSaved={(runId) => {
                setCopy(undefined);
                clearRunFilters();
                setMessage(t("copied"));
                setCourseView({ editRun: runId });
                void client.invalidateQueries({ queryKey: ["operations"] });
              }}
            />
          </Suspense>
        ) : (
          copy?.type === "template" && (
            <>
              <p>{copy.title}</p>
              <Field id="copy-title" label={t("copyTitle")}>
                <input
                  id="copy-title"
                  value={copyTitle}
                  onChange={(event) => setCopyTitle(event.target.value)}
                  maxLength={200}
                />
              </Field>
              <Button
                disabled={!online || duplicate.isPending || !copyTitle.trim()}
                onClick={() => duplicate.mutate()}
              >
                {t("duplicate")}
              </Button>
              {duplicate.isError && <Notice kind="error">{t("error")}</Notice>}
            </>
          )
        )}
      </Dialog>
      <Dialog
        wide
        open={Boolean(offerRunId)}
        closeDisabled={offerSaving}
        onOpenChange={(open) => {
          if (open || offerSaving) return;
          if (offerPending && offerRunId) setOfferToClose(offerRunId);
          else closeOffer();
        }}
        title={t("createRunOffer")}
        description={t("offerEditorDescription")}
      >
        {offerRunId && (
          <Suspense fallback={<Loading />}>
            <CourseOfferForm
              runId={offerRunId}
              returnToCourse
              startAtCompensation={params.get("offerStep") === "compensation"}
              onDraftPendingChange={setOfferPending}
            />
          </Suspense>
        )}
      </Dialog>
      {draftBlocker.state === "blocked" && (
        <CourseDraftCloseDialog
          open
          pending={draftPending}
          offer={Boolean(offerRunId)}
          manualEdit={runEditDirty}
          onResume={draftBlocker.reset}
          onClose={() => {
            if (runEditDirty) {
              setRunEdit(undefined);
              setCompanyDraftRevision(undefined);
            }
            draftBlocker.proceed();
          }}
        />
      )}
      <CourseDraftCloseDialog
        open={Boolean(offerRunId) && offerToClose === offerRunId}
        pending={offerPending}
        offer
        onResume={() => setOfferToClose(undefined)}
        onClose={closeOffer}
      />
      <Dialog
        wide
        open={Boolean(detail) && !offerRunId}
        onOpenChange={(open) => {
          if (!open) setCourseView({}, true);
        }}
        onEscapeKeyDown={dismissRecordActionsOnEscape}
        title={detailTemplate?.title ?? t("courses")}
        description={t(
          detail?.jobs?.length ? "courseOrderHeading" : "courseOverviewHeading",
        )}
      >
        {detail && (
          <div className="course-record-detail">
            {message && savedRun === detail.id && (
              <Notice kind="success">{message}</Notice>
            )}
            <div className="tags" aria-label={t("courseOrderStatus")}>
              <span className="badge">
                {t(
                  detail.archived_at
                    ? "archive"
                    : detail.jobs?.some(hasConfirmedAssignment)
                      ? scheduledCourseSummary(
                          detail.course_sessions,
                          courseNow,
                        ).phase === "completed"
                        ? "courseOrderDelivered"
                        : "courseOrderConfirmed"
                      : detail.jobs?.some(
                            ({ status }) => status === "published",
                          )
                        ? "courseOrderOpen"
                        : "courseRunTemplate",
                )}
              </span>
              <span className="badge">
                {t(
                  detail.published ||
                    detail.jobs?.some(
                      ({ status }) =>
                        status === "published" || status === "filled",
                    )
                    ? "published"
                    : "courseOrderInternal",
                )}
              </span>
            </div>
            <p className="course-record-context">
              <strong>
                {organisationName(detail.organisation_id) ??
                  detail.organisations?.name ??
                  linkedRunData?.organisations?.name ??
                  t("noCustomer")}
              </strong>
              <span>
                {[t(detail.delivery_type), detail.venue, detail.time_zone]
                  .filter(Boolean)
                  .join(" · ")}
              </span>
            </p>
            <div className="course-record-actions">
              <div className="course-record-primary">
                {detailCompany?.has_framework_contract === false &&
                  frameworkNotice(detailCompany)}
                {!companyViewer &&
                  detail.jobs?.map((job, _, jobs) => (
                    <Button key={job.id} asChild variant="secondary">
                      <Link
                        to={`/jobs/${encodeURIComponent(job.id)}`}
                        state={{
                          courseRunId: detail.id,
                          orderOrigin: {
                            pathname: "/courses",
                            search: routeSearch,
                          },
                        }}
                      >
                        {jobs.length === 1
                          ? t("courseOpenOrder")
                          : t("courseOpenNamedOrder", { title: job.title })}
                      </Link>
                    </Button>
                  ))}
                {detailAssignment && assignmentCorrection(detailAssignment.id)}
                {canEditDetail && (
                  <Button
                    variant={detailAssignment ? "secondary" : "default"}
                    disabled={!online || readCompanyDraft.isPending}
                    onClick={() => editRun(detail)}
                  >
                    {t(detailAssignment ? "courseEditDetails" : "edit")}
                  </Button>
                )}
                {online &&
                  companyOwnsDetail &&
                  companyAssignments.isSuccess &&
                  companyAssignments.isFetchedAfterMount &&
                  companyAssignments.data.map((job, _, jobs) => (
                    <Button key={job.id} asChild variant="secondary">
                      <Link
                        to={`/jobs/${encodeURIComponent(job.id)}`}
                        state={{
                          courseRunId: detail.id,
                          orderOrigin: {
                            pathname: "/courses",
                            search: routeSearch,
                          },
                        }}
                      >
                        {jobs.length === 1
                          ? t("courseCompanyOrderDetails")
                          : t("courseCompanyNamedOrderDetails", {
                              title: job.title,
                            })}
                      </Link>
                    </Button>
                  ))}
                {canEditDetailSchedule && (
                  <Button
                    variant="secondary"
                    disabled={!online || readCompanyDraft.isPending}
                    onClick={() => reviewSchedule(detail)}
                  >
                    {t("courseEditTeachingDates")}
                  </Button>
                )}
                {canEditDetail &&
                  detailTemplate &&
                  !detailTemplate.archived_at &&
                  canEditTemplate(detailTemplate) && (
                    <Button
                      variant="secondary"
                      disabled={!online}
                      onClick={() => setTemplateEdit(detailTemplate)}
                    >
                      {t("courseEditLinkedTemplate")}
                    </Button>
                  )}
                {canOpenPreparation && (
                  <Button asChild variant="secondary">
                    <Link
                      to={{ search: routeSearch, hash: "#course-preparation" }}
                    >
                      <ClipboardCheck size={16} aria-hidden="true" />
                      {t("detail", { ns: "readiness" })}
                    </Link>
                  </Button>
                )}
                {showsCollaboration && (
                  <>
                    <Button asChild variant="secondary">
                      <Link to={`/courses/${detail.id}/workspace`}>
                        {t("courseOrderWorkspace")}
                      </Link>
                    </Button>
                    {companyOwnsDetail && (
                      <Button asChild variant="secondary">
                        <Link
                          to={`/courses/${detail.id}/workspace#course-materials`}
                        >
                          {t("courseUploadMaterials")}
                        </Link>
                      </Button>
                    )}
                  </>
                )}
              </div>
              <CourseRecordMoreActions
                dataActions={
                  staffJsonSession ? (
                    <Suspense fallback={null}>
                      <CourseJsonExportTool
                        key={detail.id}
                        session={staffJsonSession}
                        title={detailTemplate?.title ?? t("courses")}
                        runId={detail.id}
                      />
                      <RecordPlanningTool
                        session={staffJsonSession}
                        kind="course_run"
                        id={detail.id}
                      />
                    </Suspense>
                  ) : !canTransferJson &&
                    (companyPortableOrganisationId || canExportCourseView) ? (
                    <>
                      {companyPortableOrganisationId && (
                        <CourseJsonViewButton
                          run={detail.id}
                          organisationId={companyPortableOrganisationId}
                        />
                      )}
                      {canExportCourseView && (
                        <CourseJsonViewButton run={detail.id} />
                      )}
                    </>
                  ) : null
                }
              >
                {manage ? (
                  <>
                    {!trainingBlock &&
                    detail.jobs?.length &&
                    !detail.jobs.some(({ status }) => status === "draft") &&
                    scheduledCourseSummary(detail.course_sessions, courseNow)
                      .phase === "upcoming"
                      ? marketplaceAction(detail, true)
                      : null}
                    {manageRunActions(detail, detailTemplate)}
                  </>
                ) : canEditCompanyDraft ? (
                  <PermanentDeleteAction
                    shortLabel
                    kind="course_run"
                    id={detail.id}
                    label={detailTemplate?.title ?? t("courses")}
                    linkedJobs={detail.jobs}
                  />
                ) : null}
              </CourseRecordMoreActions>
            </div>
            {companyViewer &&
              readCompanyDraft.isError &&
              readCompanyDraft.variables?.id === detail.id && (
                <Notice kind="error">{t("companyDraftReadError")}</Notice>
              )}
            {online && companyOwnsDetail && companyAssignments.isError && (
              <Notice kind="error">
                {t("courseCompanyOrdersUnavailable")}{" "}
                <Button
                  variant="secondary"
                  disabled={companyAssignments.isFetching}
                  onClick={() => void companyAssignments.refetch()}
                >
                  {t("retry")}
                </Button>
              </Notice>
            )}
            <div className="course-record-overview">
              {(detailTemplate?.description?.trim() ||
                detailTemplate?.syllabus?.trim() ||
                detailTemplate?.prerequisites?.trim() ||
                detail.teaching_language) && (
                <section
                  className="course-description-panel"
                  aria-labelledby="course-description-title"
                >
                  <h3 id="course-description-title">
                    {t("courseOrderCourseDetails")}
                  </h3>
                  {detailTemplate?.description?.trim() && (
                    <p className="preserve-text">
                      {detailTemplate.description}
                    </p>
                  )}
                  {detail.teaching_language && (
                    <p>
                      <strong>{t("teachingLanguage")}</strong>{" "}
                      {t(
                        detail.teaching_language === "de"
                          ? "teachingLanguageGerman"
                          : "teachingLanguageEnglish",
                      )}
                    </p>
                  )}
                  {detailTemplate?.syllabus?.trim() && (
                    <section className="course-description-section">
                      <h4>{t("syllabus")}</h4>
                      <p className="preserve-text">{detailTemplate.syllabus}</p>
                    </section>
                  )}
                  {detailTemplate?.prerequisites?.trim() && (
                    <section className="course-description-section">
                      <h4>{t("prerequisites")}</h4>
                      <p className="preserve-text">
                        {detailTemplate.prerequisites}
                      </p>
                    </section>
                  )}
                </section>
              )}
              <div className="course-record-schedule">
                <h3>{t("courseTimeline")}</h3>
                {detail.course_sessions.length === 0 && (
                  <p className="muted">{t("courseDatesMissing")}</p>
                )}
                <CourseTimeline
                  sessions={detail.course_sessions}
                  history={
                    manage && !detail.archived_at
                      ? { actor, courseId: detail.id }
                      : undefined
                  }
                  milestones={[
                    ...(detail.created_at
                      ? [
                          {
                            id: "created",
                            label: t("courseTimelineCreated"),
                            at: detail.created_at,
                          },
                        ]
                      : []),
                    ...(detail.archived_at
                      ? [
                          {
                            id: "archived",
                            label: t("courseTimelineArchived"),
                            at: detail.archived_at,
                          },
                        ]
                      : []),
                  ]}
                  label={t("courseTimeline")}
                  language={i18n.language}
                  zone={detail.time_zone}
                  className="session-list"
                />
              </div>
            </div>
            {trainingBlock && (
              <Suspense fallback={null}>
                <TrainingBlockCourseDetails
                  detail={trainingBlock}
                  nativeDescription={detailTemplate?.description}
                />
              </Suspense>
            )}
            <div
              ref={staffing}
              tabIndex={-1}
              aria-label={t("courseOrderStaffing")}
            >
              {companyViewer &&
                companyOwnsDetail &&
                (() => {
                  const detailLecturers = Array.from(
                    new Map(
                      (assignmentsByRun.get(detail.id) ?? []).flatMap(
                        ({ lecturers }) =>
                          lecturers
                            .filter((entry) => entry.id && entry.id !== actor)
                            .map((entry) => [entry.id!, entry]),
                      ),
                    ).values(),
                  );
                  if (!detailLecturers.length) return null;
                  return (
                    <section className="course-marketplace-state">
                      <h3>{t("courseLecturerFilter")}</h3>
                      <ul className="job-life-history">
                        {detailLecturers.map((entry) => (
                          <li key={entry.id}>
                            <span className="course-lecturer-entry">
                              <strong>{entry.name}</strong>
                              <LecturerDirectLinks lecturerId={entry.id!} />
                            </span>
                          </li>
                        ))}
                      </ul>
                    </section>
                  );
                })()}
              {detail.jobs?.map((job) => (
                <CourseOrderOffer
                  actor={actor}
                  key={job.id}
                  offer={job}
                  canManage={canPrepareOffer}
                  canCorrectAssignment={
                    canCorrectLiveAssignment &&
                    job.status !== "archived" &&
                    !isOwnConfirmedAssignment(job) &&
                    detailAssignment?.id !== job.id
                  }
                  teaching={hasTeachingRole(roles.data)}
                  archived={Boolean(detail.archived_at)}
                  usesTrainingBlockReview={trainingBlock?.job_id === job.id}
                  fileActions={
                    online &&
                    canTransferJson &&
                    canPrepareOffer &&
                    session && (
                      <CourseRecordMoreActions
                        dataLabel="orderData"
                        dataActions={
                          <Suspense fallback={null}>
                            <CourseJsonExportTool
                              session={session}
                              title={job.title}
                              jobId={job.id}
                            />
                            <RecordPlanningTool
                              session={session}
                              kind="job"
                              id={job.id}
                            />
                          </Suspense>
                        }
                      />
                    )
                  }
                  offerTypeUnavailable={
                    checkTrainingBlock &&
                    (!trainingBlockReview.isSuccess ||
                      !trainingBlockReview.isFetchedAfterMount)
                  }
                />
              ))}
              {manage &&
                !detail.jobs?.length &&
                (detail.course_sessions.length > 0 ? (
                  marketplaceAction(detail)
                ) : (
                  <Button
                    variant="secondary"
                    disabled={!online}
                    onClick={() => reviewSchedule(detail)}
                  >
                    {t("coursePlanDates")}
                  </Button>
                ))}
            </div>
            {!detail.archived_at && preparationRequested && (
              <Suspense fallback={<Loading />}>
                <CoursePreparationPanel run={detail.id} actor={actor} />
              </Suspense>
            )}
            {!detail.archived_at && (manage || companyOwnsDetail) && online && (
              <Suspense fallback={null}>
                <CourseSeriesRevision
                  key={actor + ":" + detail.id}
                  actor={actor}
                  courseId={detail.id}
                  startOpen={params.get("editSeries") === "1"}
                />
              </Suspense>
            )}
          </div>
        )}
      </Dialog>
    </>
  );
}
