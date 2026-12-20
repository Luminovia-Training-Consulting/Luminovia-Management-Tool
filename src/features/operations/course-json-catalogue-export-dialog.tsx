/** Configurable course catalogue JSON export dialog with role-tailored filters and strict RBAC isolation. */
import { useEffect, useId, useMemo, useRef, useState } from "react";
import type { Session } from "@supabase/supabase-js";
import { useMutation } from "@tanstack/react-query";
import { Download } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Field, Loading, Notice } from "../../components/common";
import { Button } from "../../components/ui/button";
import { Dialog } from "../../components/ui/dialog";
import { dateTimeOrNull, validZone } from "../../lib/dates";
import { portalInternalEdition } from "../../lib/installation-brand";
import { requireOnline, useOnline } from "../../lib/online";
import i18n from "../../lib/i18n";
import {
  scheduledCourseSummary,
  type CoursePhaseSelection,
} from "../learning/course-phase";
import { CoursePhaseFilter } from "../learning/course-phase-filter";
import {
  courseCatalogueExportJsonSchema,
  exportCourseCatalogueJson,
  filterExportCourses,
  filterExportTemplates,
  scopeExportCandidates,
  type CourseCatalogueExportFilters,
  type CourseCatalogueExportRole,
  type CourseCatalogueStatusFilter,
} from "./course-json-catalogue-export";
import { courseJsonExportReason } from "./course-json-import-review";
import { CourseJsonDiagnostic } from "./course-json-diagnostic";
import { downloadCourseJson, sessionKey } from "./course-json-save";
import { classifyCourseOffer } from "./course-offer-status";
import type { CourseRun, Template } from "./data";
import "./course-json-transfer-i18n";
import "./course-json-transfer.css";

const extraExportLabels = {
  catalogueExportUnavailable: [
    "Der Katalogexport ist in dieser Edition nicht verfügbar.",
    "Catalogue export is not available in this edition.",
  ],
  catalogueExportScopeViolation: [
    "Der Export wurde wegen einer Bereichsverletzung abgebrochen.",
    "The export was stopped due to a scope violation.",
  ],
  catalogueExportMaterialChanged: [
    "Eine eingebettete Datei hat sich während des Exports geändert. Starte den Export erneut.",
    "An embedded file changed during export. Please start the export again.",
  ],
} as const;

for (const [index, locale] of ["de", "en"].entries()) {
  i18n.addResourceBundle(
    locale,
    "courseJsonTransfer",
    Object.fromEntries(
      Object.entries(extraExportLabels).map(([key, text]) => [
        key,
        text[index],
      ]),
    ),
    true,
    false,
  );
}

export type CourseCataloguePageFilters = {
  search: string;
  phase: CoursePhaseSelection;
  status: CourseCatalogueStatusFilter;
  companyId: string;
  lecturerId: string;
};

type Props = {
  session: Session;
  role: CourseCatalogueExportRole;
  canPrepareOffer: boolean;
  allowedCompanyIds: readonly string[];
  organisations: readonly {
    id: string;
    name: string;
    archived_at?: string | null;
  }[];
  runs: readonly CourseRun[];
  templates: readonly Template[];
  pageFilters: CourseCataloguePageFilters;
  loading?: boolean;
  routeOpen?: boolean;
  onRouteClose?: () => void;
};

const statusOptionsByRole: Record<
  CourseCatalogueExportRole,
  readonly { value: CourseCatalogueStatusFilter; labelKey: string }[]
> = {
  management: [
    { value: "all", labelKey: "catalogueExportStatusAll" },
    {
      value: "allWithArchived",
      labelKey: "catalogueExportStatusAllWithArchived",
    },
    { value: "unpublished", labelKey: "catalogueExportStatusUnpublished" },
    { value: "openOffer", labelKey: "catalogueExportStatusOpenOffer" },
    { value: "filledOffer", labelKey: "catalogueExportStatusFilledOffer" },
    { value: "published", labelKey: "catalogueExportStatusPublished" },
    { value: "closedOffer", labelKey: "catalogueExportStatusClosedOffer" },
    { value: "archivedRun", labelKey: "catalogueExportStatusArchived" },
  ],
  company: [
    { value: "all", labelKey: "catalogueExportStatusAll" },
    { value: "unpublished", labelKey: "catalogueExportStatusUnpublished" },
    { value: "openOffer", labelKey: "catalogueExportStatusOpenOffer" },
    { value: "filledOffer", labelKey: "catalogueExportStatusFilledOffer" },
    { value: "published", labelKey: "catalogueExportStatusPublished" },
    { value: "closedOffer", labelKey: "catalogueExportStatusClosedOffer" },
  ],
  mixed: [
    { value: "all", labelKey: "catalogueExportStatusAll" },
    { value: "unpublished", labelKey: "catalogueExportStatusUnpublished" },
    { value: "openOffer", labelKey: "catalogueExportStatusOpenOffer" },
    { value: "filledOffer", labelKey: "catalogueExportStatusFilledOffer" },
    { value: "published", labelKey: "catalogueExportStatusPublished" },
    { value: "closedOffer", labelKey: "catalogueExportStatusClosedOffer" },
  ],
  lecturer: [
    { value: "all", labelKey: "catalogueExportStatusAll" },
    { value: "published", labelKey: "catalogueExportStatusPublished" },
    { value: "openOffer", labelKey: "catalogueExportStatusOpenOffer" },
    { value: "filledOffer", labelKey: "catalogueExportStatusFilledOffer" },
    { value: "closedOffer", labelKey: "catalogueExportStatusClosedOffer" },
  ],
};

const statusLabelKeys: Record<string, string> = {
  noOffer: "catalogueExportStatusUnpublished",
  draftOffer: "catalogueExportStatusUnpublished",
  openOffer: "catalogueExportStatusOpenOffer",
  filledOffer: "catalogueExportStatusFilledOffer",
  closedOffer: "catalogueExportStatusClosedOffer",
  archivedRun: "catalogueExportStatusArchived",
};

const descriptionKeyByRole: Record<CourseCatalogueExportRole, string> = {
  management: "catalogueExportDescManagement",
  company: "catalogueExportDescCompany",
  lecturer: "catalogueExportDescLecturer",
  mixed: "catalogueExportDescMixed",
};

function defaultFilters(): CourseCatalogueExportFilters {
  return {
    selectionMode: "filtered",
    status: "all",
    phase: "all",
    companyId: "",
    lecturerId: "",
    search: "",
    includeCourses: true,
    includeTemplates: false,
    includeOffers: false,
    includeAssignee: false,
    includeBudget: false,
    includeMaterials: false,
    selectedRunIds: [],
    selectedTemplateIds: [],
  };
}

function exportErrorMessageKey(error: unknown) {
  if (error instanceof Error) {
    if (error.message === "course_json_export_empty")
      return "catalogueExportEmptyError";
    if (error.message === "course_json_material_limit")
      return "catalogueExportMaterialLimit";
    if (error.message === "course_json_export_unavailable")
      return "catalogueExportUnavailable";
    if (error.message === "course_json_export_scope_violation")
      return "catalogueExportScopeViolation";
    if (error.message === "course_json_material_changed")
      return "catalogueExportMaterialChanged";
  }
  return courseJsonExportReason(error);
}

export function CourseJsonCatalogueExportTool(props: Props) {
  return (
    <CourseJsonCatalogueExportDialog
      key={sessionKey(props.session)}
      {...props}
    />
  );
}

function CourseJsonCatalogueExportDialog({
  session,
  role,
  canPrepareOffer,
  allowedCompanyIds,
  organisations,
  runs,
  templates,
  pageFilters,
  loading = false,
  routeOpen = false,
  onRouteClose,
}: Props) {
  const { t, i18n } = useTranslation("courseJsonTransfer");
  const online = useOnline();
  const actor = session.user.id;
  const phaseId = useId();
  const statusId = useId();
  const companyIdField = useId();
  const lecturerIdField = useId();
  const searchId = useId();

  const [localOpen, setLocalOpen] = useState(false);
  const [trigger, setTrigger] = useState<HTMLButtonElement | null>(null);
  const [filters, setFilters] =
    useState<CourseCatalogueExportFilters>(defaultFilters);
  const [progress, setProgress] = useState<{
    current: number;
    total: number;
  } | null>(null);
  const operation = useRef<AbortController | null>(null);

  useEffect(() => () => operation.current?.abort(), []);

  const dialogOpen = localOpen || routeOpen;
  const allowedStatuses = statusOptionsByRole[role];
  const allowedStatusValues = useMemo(
    () => new Set(allowedStatuses.map((item) => item.value)),
    [allowedStatuses],
  );
  const showCompanyFilter =
    role === "management" ||
    ((role === "company" || role === "mixed") && organisations.length > 1);
  const showTemplateOption = role !== "lecturer";

  const scoped = useMemo(
    () =>
      scopeExportCandidates({
        role,
        actor,
        allowedCompanyIds,
        runs,
        templates,
      }),
    [role, actor, allowedCompanyIds, runs, templates],
  );

  const orgNames = useMemo(
    () => new Map(organisations.map(({ id, name }) => [id, name])),
    [organisations],
  );

  const templatesById = useMemo(
    () => new Map(templates.map((template) => [template.id, template])),
    [templates],
  );

  const language = i18n.language;
  const lecturerOptions = useMemo(() => {
    if (role === "lecturer") return [];
    const seen = new Map<string, string>();
    for (const run of scoped.runs) {
      for (const job of run.jobs ?? []) {
        for (const claim of job.job_claims ?? []) {
          if (
            claim.status === "confirmed" &&
            claim.lecturer_id &&
            claim.profiles?.display_name
          ) {
            seen.set(claim.lecturer_id, claim.profiles.display_name);
          }
        }
      }
    }
    return Array.from(seen.entries()).sort((a, b) =>
      a[1].localeCompare(b[1], language),
    );
  }, [role, scoped.runs, language]);

  const showLecturerFilter = role !== "lecturer" && lecturerOptions.length > 0;

  const hasActivePageFilters = useMemo(() => {
    const allowedStatus =
      allowedStatusValues.has(pageFilters.status) &&
      pageFilters.status !== "all";
    return Boolean(
      pageFilters.search.trim() ||
      pageFilters.phase !== "all" ||
      allowedStatus ||
      (showCompanyFilter && pageFilters.companyId) ||
      (showLecturerFilter && pageFilters.lecturerId),
    );
  }, [allowedStatusValues, pageFilters, showCompanyFilter, showLecturerFilter]);

  const [now, setNow] = useState(Date.now);

  const visiblePickerRuns = useMemo(() => {
    const needle = filters.search.trim().toLowerCase();
    return scoped.runs.filter((run) => {
      if (!needle) return true;
      const template =
        run.course_templates ??
        run.course_template_summary ??
        templatesById.get(run.template_id);
      const orgName =
        (run.organisation_id ? orgNames.get(run.organisation_id) : undefined) ??
        run.organisations?.name;
      const lecturers =
        role === "lecturer"
          ? []
          : (run.jobs ?? []).flatMap((job) =>
              (job.job_claims ?? []).flatMap((claim) =>
                claim.status === "confirmed" && claim.profiles?.display_name
                  ? [claim.profiles.display_name]
                  : [],
              ),
            );
      return [
        template?.title,
        template?.description,
        orgName,
        run.venue,
        ...lecturers,
      ]
        .filter(Boolean)
        .join(" ")
        .toLowerCase()
        .includes(needle);
    });
  }, [scoped.runs, filters.search, templatesById, orgNames, role]);

  const visiblePickerTemplates = useMemo(() => {
    if (role === "lecturer") return [];
    const needle = filters.search.trim().toLowerCase();
    return scoped.templates.filter((template) => {
      if (!needle) return true;
      return [template.title, template.description, template.syllabus]
        .filter(Boolean)
        .join(" ")
        .toLowerCase()
        .includes(needle);
    });
  }, [role, scoped.templates, filters.search]);

  const scope = useMemo(
    () => ({ role, actor, allowedCompanyIds, runs, templates }),
    [role, actor, allowedCompanyIds, runs, templates],
  );

  const matchingRuns = useMemo(
    () =>
      filterExportCourses(scope, filters, {
        now,
        organisationNames: orgNames,
      }),
    [scope, filters, now, orgNames],
  );

  const matchingTemplates = useMemo(
    () => filterExportTemplates(scope, filters),
    [scope, filters],
  );

  const totalSelected = matchingRuns.length + matchingTemplates.length;

  const exportMutation = useMutation({
    gcTime: 0,
    retry: false,
    networkMode: "always",
    mutationFn: async (signal: AbortSignal) => {
      requireOnline();
      setProgress(null);
      return exportCourseCatalogueJson({
        session,
        role,
        portalInternalEdition,
        canPrepareOffer,
        allowedCompanyIds,
        organisations,
        runs,
        templates,
        filters,
        now,
        signal,
        onProgress: setProgress,
      });
    },
  });

  function resetDialogState() {
    operation.current?.abort();
    operation.current = null;
    exportMutation.reset();
    setProgress(null);
    setNow(Date.now());
    setFilters(defaultFilters());
  }

  function handleOpen(opener: HTMLButtonElement) {
    setTrigger(opener);
    resetDialogState();
    setLocalOpen(true);
  }

  function handleOpenChange(next: boolean) {
    if (!next) {
      operation.current?.abort();
      operation.current = null;
      setProgress(null);
      setLocalOpen(false);
      if (routeOpen) onRouteClose?.();
    } else {
      setLocalOpen(true);
    }
  }

  function applyPageFilters() {
    setFilters((current) => ({
      ...current,
      selectionMode: "filtered",
      search: pageFilters.search,
      phase: pageFilters.phase,
      status: allowedStatusValues.has(pageFilters.status)
        ? pageFilters.status
        : "all",
      companyId: showCompanyFilter ? pageFilters.companyId : "",
      lecturerId: showLecturerFilter ? pageFilters.lecturerId : "",
    }));
  }

  function toggleRunSelection(runId: string) {
    setFilters((current) => {
      const next = new Set(current.selectedRunIds);
      if (next.has(runId)) next.delete(runId);
      else next.add(runId);
      return { ...current, selectedRunIds: Array.from(next) };
    });
  }

  function toggleTemplateSelection(templateId: string) {
    setFilters((current) => {
      const next = new Set(current.selectedTemplateIds);
      if (next.has(templateId)) next.delete(templateId);
      else next.add(templateId);
      return { ...current, selectedTemplateIds: Array.from(next) };
    });
  }

  function selectAllVisible() {
    setFilters((current) => {
      const nextRuns = new Set(current.selectedRunIds);
      if (current.includeCourses) {
        for (const run of visiblePickerRuns) nextRuns.add(run.id);
      }
      const nextTemplates = new Set(current.selectedTemplateIds);
      if (showTemplateOption && current.includeTemplates) {
        for (const template of visiblePickerTemplates)
          nextTemplates.add(template.id);
      }
      return {
        ...current,
        selectedRunIds: Array.from(nextRuns),
        selectedTemplateIds: Array.from(nextTemplates),
      };
    });
  }

  function clearManualSelection() {
    setFilters((current) => ({
      ...current,
      selectedRunIds: [],
      selectedTemplateIds: [],
    }));
  }

  function startExport() {
    operation.current?.abort();
    const controller = new AbortController();
    operation.current = controller;
    exportMutation.mutate(controller.signal);
  }

  function runMetaSummary(run: CourseRun) {
    const offerGroup = classifyCourseOffer(run, now);
    const statusLabel =
      role === "lecturer"
        ? t("catalogueExportCourseViewBadge")
        : t(statusLabelKeys[offerGroup] ?? "catalogueExportStatusAll");
    const schedule = scheduledCourseSummary(run.course_sessions, now);
    const firstDate =
      schedule.first && validZone(run.time_zone)
        ? dateTimeOrNull(
            schedule.first.iso,
            i18n.language,
            run.time_zone,
            "short",
          )
        : null;
    const parts = [statusLabel, firstDate ?? t("catalogueExportNoDate")];
    if (role !== "lecturer") {
      const companyName = run.organisation_id
        ? (orgNames.get(run.organisation_id) ?? run.organisations?.name)
        : null;
      if (companyName) parts.push(companyName);
      else if (role === "management") parts.push(t("catalogueExportNoCompany"));
      const lecturers = Array.from(
        new Set(
          (run.jobs ?? []).flatMap((job) =>
            (job.job_claims ?? []).flatMap((claim) =>
              claim.status === "confirmed" && claim.profiles?.display_name
                ? [claim.profiles.display_name]
                : [],
            ),
          ),
        ),
      );
      if (lecturers.length) parts.push(lecturers.join(", "));
    }
    return parts.join(" · ");
  }

  const busy = exportMutation.isPending;

  return (
    <>
      <Button
        type="button"
        variant="secondary"
        aria-haspopup="dialog"
        disabled={!online}
        onClick={(event) => handleOpen(event.currentTarget)}
      >
        <Download size={16} aria-hidden="true" />
        {t("export")}
      </Button>
      <Dialog
        open={dialogOpen}
        onOpenChange={handleOpenChange}
        returnFocusTo={trigger}
        wide
        title={t("catalogueExportTitle")}
        description={t(descriptionKeyByRole[role])}
      >
        <div className="course-json-transfer">
          {!online && (
            <Notice kind="error">{t("catalogueExportOffline")}</Notice>
          )}
          {loading ? (
            <>
              <Loading />
              <p role="status">{t("catalogueExportLoading")}</p>
            </>
          ) : (
            <>
              <div
                className="course-json-export-mode"
                role="group"
                aria-label={t("catalogueExportMode")}
              >
                <Button
                  type="button"
                  variant="navigation"
                  aria-pressed={filters.selectionMode === "filtered"}
                  disabled={busy}
                  onClick={() =>
                    setFilters((current) => ({
                      ...current,
                      selectionMode: "filtered",
                    }))
                  }
                >
                  {t("catalogueExportModeFiltered")}
                </Button>
                <Button
                  type="button"
                  variant="navigation"
                  aria-pressed={filters.selectionMode === "manual"}
                  disabled={busy}
                  onClick={() =>
                    setFilters((current) => ({
                      ...current,
                      selectionMode: "manual",
                    }))
                  }
                >
                  {t("catalogueExportModeManual")}
                </Button>
                {hasActivePageFilters && (
                  <Button
                    type="button"
                    variant="secondary"
                    disabled={busy}
                    onClick={applyPageFilters}
                  >
                    {t("catalogueExportApplyPageFilters")}
                  </Button>
                )}
              </div>

              {filters.selectionMode === "filtered" ? (
                <div className="course-json-export-grid">
                  <Field id={statusId} label={t("catalogueExportStatus")}>
                    <select
                      id={statusId}
                      value={filters.status}
                      disabled={busy}
                      onChange={(event) =>
                        setFilters((current) => ({
                          ...current,
                          status: event.target
                            .value as CourseCatalogueStatusFilter,
                        }))
                      }
                    >
                      {allowedStatuses.map((option) => (
                        <option key={option.value} value={option.value}>
                          {t(option.labelKey)}
                        </option>
                      ))}
                    </select>
                  </Field>
                  <CoursePhaseFilter
                    id={phaseId}
                    value={filters.phase}
                    onChange={(phase) =>
                      setFilters((current) => ({ ...current, phase }))
                    }
                  />
                  {showCompanyFilter && (
                    <Field
                      id={companyIdField}
                      label={t("catalogueExportCompany")}
                    >
                      <select
                        id={companyIdField}
                        value={filters.companyId}
                        disabled={busy}
                        onChange={(event) =>
                          setFilters((current) => ({
                            ...current,
                            companyId: event.target.value,
                          }))
                        }
                      >
                        <option value="">
                          {t("catalogueExportAllCompanies")}
                        </option>
                        {organisations.map((org) => (
                          <option key={org.id} value={org.id}>
                            {org.name}
                          </option>
                        ))}
                      </select>
                    </Field>
                  )}
                  {showLecturerFilter && (
                    <Field
                      id={lecturerIdField}
                      label={t("catalogueExportLecturer")}
                    >
                      <select
                        id={lecturerIdField}
                        value={filters.lecturerId}
                        disabled={busy}
                        onChange={(event) =>
                          setFilters((current) => ({
                            ...current,
                            lecturerId: event.target.value,
                          }))
                        }
                      >
                        <option value="">
                          {t("catalogueExportAllLecturers")}
                        </option>
                        {lecturerOptions.map(([id, name]) => (
                          <option key={id} value={id}>
                            {name}
                          </option>
                        ))}
                      </select>
                    </Field>
                  )}
                  <Field id={searchId} label={t("catalogueExportSearch")}>
                    <input
                      id={searchId}
                      type="search"
                      value={filters.search}
                      disabled={busy}
                      placeholder={t("catalogueExportSearchPlaceholder")}
                      onChange={(event) =>
                        setFilters((current) => ({
                          ...current,
                          search: event.target.value,
                        }))
                      }
                    />
                  </Field>
                </div>
              ) : (
                <div className="course-json-export-picker">
                  <div className="course-json-export-picker-toolbar">
                    <Field id={searchId} label={t("catalogueExportSearch")}>
                      <input
                        id={searchId}
                        type="search"
                        value={filters.search}
                        disabled={busy}
                        placeholder={t("catalogueExportSearchPlaceholder")}
                        onChange={(event) =>
                          setFilters((current) => ({
                            ...current,
                            search: event.target.value,
                          }))
                        }
                      />
                    </Field>
                    <div className="page-actions">
                      <Button
                        type="button"
                        variant="secondary"
                        disabled={busy}
                        onClick={selectAllVisible}
                      >
                        {t("catalogueExportSelectVisible")}
                      </Button>
                      <Button
                        type="button"
                        variant="ghost"
                        disabled={
                          busy ||
                          (filters.selectedRunIds.length === 0 &&
                            filters.selectedTemplateIds.length === 0)
                        }
                        onClick={clearManualSelection}
                      >
                        {t("catalogueExportClearSelection")}
                      </Button>
                    </div>
                  </div>
                  {filters.includeCourses && (
                    <section>
                      <h3>
                        {t("catalogueExportCoursesHeading", {
                          count: visiblePickerRuns.length,
                        })}
                      </h3>
                      {visiblePickerRuns.length === 0 ? (
                        <p className="muted">
                          {t("catalogueExportNoCandidates")}
                        </p>
                      ) : (
                        <div className="course-json-export-picker-list">
                          {visiblePickerRuns.map((run) => {
                            const template =
                              run.course_templates ??
                              run.course_template_summary ??
                              templatesById.get(run.template_id);
                            const checked = filters.selectedRunIds.includes(
                              run.id,
                            );
                            return (
                              <label className="course-json-check" key={run.id}>
                                <input
                                  type="checkbox"
                                  checked={checked}
                                  disabled={busy}
                                  onChange={() => toggleRunSelection(run.id)}
                                />
                                <span>
                                  {template?.title ?? t("course")}
                                  <small className="course-json-export-option-meta">
                                    {runMetaSummary(run)}
                                  </small>
                                </span>
                              </label>
                            );
                          })}
                        </div>
                      )}
                    </section>
                  )}
                  {showTemplateOption && filters.includeTemplates && (
                    <section>
                      <h3>
                        {t("catalogueExportTemplatesHeading", {
                          count: visiblePickerTemplates.length,
                        })}
                      </h3>
                      {visiblePickerTemplates.length === 0 ? (
                        <p className="muted">
                          {t("catalogueExportNoTemplates")}
                        </p>
                      ) : (
                        <div className="course-json-export-picker-list">
                          {visiblePickerTemplates.map((template) => {
                            const checked =
                              filters.selectedTemplateIds.includes(template.id);
                            const companyName = template.owner_organisation_id
                              ? orgNames.get(template.owner_organisation_id)
                              : null;
                            const meta = [
                              template.archived_at
                                ? t("catalogueExportTemplateArchived")
                                : null,
                              companyName,
                            ]
                              .filter(Boolean)
                              .join(" · ");
                            return (
                              <label
                                className="course-json-check"
                                key={template.id}
                              >
                                <input
                                  type="checkbox"
                                  checked={checked}
                                  disabled={busy}
                                  onChange={() =>
                                    toggleTemplateSelection(template.id)
                                  }
                                />
                                <span>
                                  {template.title}
                                  {meta && (
                                    <small className="course-json-export-option-meta">
                                      {meta}
                                    </small>
                                  )}
                                </span>
                              </label>
                            );
                          })}
                        </div>
                      )}
                    </section>
                  )}
                </div>
              )}

              <div className="course-json-export-options">
                <h3>{t("catalogueExportContents")}</h3>
                <label className="course-json-check">
                  <input
                    type="checkbox"
                    checked={filters.includeCourses}
                    disabled={busy}
                    onChange={(event) =>
                      setFilters((current) => ({
                        ...current,
                        includeCourses: event.target.checked,
                      }))
                    }
                  />
                  <span>{t("catalogueExportIncludeCourses")}</span>
                </label>
                {showTemplateOption && (
                  <label className="course-json-check">
                    <input
                      type="checkbox"
                      checked={filters.includeTemplates}
                      disabled={busy}
                      onChange={(event) =>
                        setFilters((current) => ({
                          ...current,
                          includeTemplates: event.target.checked,
                        }))
                      }
                    />
                    <span>{t("catalogueExportIncludeTemplates")}</span>
                  </label>
                )}
                {role === "management" && canPrepareOffer && (
                  <label className="course-json-check">
                    <input
                      type="checkbox"
                      checked={filters.includeOffers}
                      disabled={busy}
                      onChange={(event) =>
                        setFilters((current) => ({
                          ...current,
                          includeOffers: event.target.checked,
                          includeAssignee: event.target.checked
                            ? current.includeAssignee
                            : false,
                        }))
                      }
                    />
                    <span>
                      {t("catalogueExportIncludeOffers")}
                      <small>{t("catalogueExportIncludeOffersHelp")}</small>
                    </span>
                  </label>
                )}
                {role === "management" &&
                  canPrepareOffer &&
                  filters.includeOffers && (
                    <label className="course-json-check">
                      <input
                        type="checkbox"
                        checked={filters.includeAssignee}
                        disabled={busy}
                        onChange={(event) =>
                          setFilters((current) => ({
                            ...current,
                            includeAssignee: event.target.checked,
                          }))
                        }
                      />
                      <span>
                        {t("catalogueExportIncludeAssignee")}
                        <small>{t("includeAssigneeHelp")}</small>
                      </span>
                    </label>
                  )}
                {role === "management" && (
                  <>
                    <label className="course-json-check">
                      <input
                        type="checkbox"
                        checked={filters.includeBudget}
                        disabled={busy}
                        onChange={(event) =>
                          setFilters((current) => ({
                            ...current,
                            includeBudget: event.target.checked,
                          }))
                        }
                      />
                      <span>{t("catalogueExportIncludeBudget")}</span>
                    </label>
                    <label className="course-json-check">
                      <input
                        type="checkbox"
                        checked={filters.includeMaterials}
                        disabled={busy}
                        onChange={(event) =>
                          setFilters((current) => ({
                            ...current,
                            includeMaterials: event.target.checked,
                          }))
                        }
                      />
                      <span>{t("catalogueExportIncludeMaterials")}</span>
                    </label>
                  </>
                )}
              </div>

              <dl className="course-json-facts">
                <div>
                  <dt>{t("catalogueExportContents")}</dt>
                  <dd>
                    {role === "lecturer"
                      ? t("catalogueExportSummaryLecturer", {
                          courses: matchingRuns.length,
                        })
                      : t("catalogueExportSummary", {
                          courses: matchingRuns.length,
                          templates: matchingTemplates.length,
                        })}
                  </dd>
                </div>
              </dl>

              {busy && (
                <p role="status">
                  {progress
                    ? t("catalogueExportProgress", {
                        current: progress.current,
                        total: progress.total,
                      })
                    : t("exporting")}
                </p>
              )}
              {exportMutation.isSuccess && (
                <Notice>
                  {t(
                    exportMutation.data.skippedCount > 0
                      ? "catalogueExportDoneWithSkipped"
                      : "catalogueExportDone",
                    {
                      courses: exportMutation.data.courseCount,
                      templates: exportMutation.data.templateCount,
                      skipped: exportMutation.data.skippedCount,
                      filename: exportMutation.data.filename,
                    },
                  )}
                </Notice>
              )}
              {exportMutation.isError && (
                <Notice kind="error">
                  {t(exportErrorMessageKey(exportMutation.error))}
                  <CourseJsonDiagnostic
                    error={exportMutation.error}
                    stage="export"
                    item={
                      progress && progress.current < progress.total
                        ? progress.current + 1
                        : undefined
                    }
                  />
                </Notice>
              )}
              <div className="page-actions">
                <Button
                  type="button"
                  disabled={!online || busy || loading || totalSelected === 0}
                  onClick={startExport}
                >
                  {t(
                    exportMutation.isError ? "retry" : "catalogueExportAction",
                  )}
                </Button>
                <Button
                  type="button"
                  variant="secondary"
                  disabled={busy}
                  onClick={() =>
                    downloadCourseJson(
                      courseCatalogueExportJsonSchema(),
                      "luminovia-kurse-export-v1.schema.json",
                    )
                  }
                >
                  {t("schema")}
                </Button>
              </div>
            </>
          )}
        </div>
      </Dialog>
    </>
  );
}
