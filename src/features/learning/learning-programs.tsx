import { DismissiblePanel } from "../../components/dismissible-panel";
import { lazy, Suspense, useEffect, useState, type FormEvent } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, useSearchParams } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { ErrorState, Field, Loading, Notice } from "../../components/common";
import { Button } from "../../components/ui/button";
import {
  enrolLearningProgram,
  learningProgramsKey,
  learningProgramClassProgressQuery,
  placeLearningProgramParticipant,
  learningProgramsQuery,
  saveLearningProgram,
  startLearningProgramCourse,
} from "./learning-program-api";
import {
  learningProgramId,
  saveLearningProgramRequest,
  type LearningProgramDetail,
} from "./learning-program-schema";
import { ProgrammePrerequisites } from "./programme-prerequisites";
import { companyLmsMemberContextQuery } from "../operations/company-lms-member-context";
import "./learning-program-i18n";
import "./learning-programs.css";

const ProgrammeCurriculumEditor = lazy(() =>
  import("./programme-curriculum-editor").then((module) => ({
    default: module.ProgrammeCurriculumEditor,
  })),
);
const ProgrammePathExceptions = lazy(() =>
  import("./programme-path-exceptions").then((module) => ({
    default: module.ProgrammePathExceptions,
  })),
);
const ProgrammeGradeReport = lazy(() =>
  import("./programme-grade-report").then((module) => ({
    default: module.ProgrammeGradeReport,
  })),
);

const programUrl = (id: string) =>
  `?view=programmes&program=${encodeURIComponent(id)}`;

type PickerOption = { id: string; name: string };
type Module = { course_id: string | null; title: string };

function useProgrammeSearch(search: string) {
  const term = search.trim();
  const [applied, setApplied] = useState(term);
  useEffect(() => {
    if (!term || term === applied) return;
    const timer = window.setTimeout(() => setApplied(term), 250);
    return () => window.clearTimeout(timer);
  }, [term, applied]);
  return {
    term,
    applied: term ? applied : "",
    ready: !term || term === applied,
  };
}

function ProgramEditor({
  actor,
  organisations,
  fixedCompany,
  program,
  allowCourseTemplates = false,
  saved,
  reload,
}: {
  actor: string;
  organisations: PickerOption[];
  fixedCompany?: PickerOption;
  program?: LearningProgramDetail;
  allowCourseTemplates?: boolean;
  saved: (id: string) => void;
  reload?: () => void;
}) {
  const { t, i18n } = useTranslation("learningPrograms");
  const [id] = useState(() => program?.id ?? crypto.randomUUID());
  const [chosenOrganisation, setOrganisation] = useState(
    program?.organisation_id ??
      (organisations.length === 1 ? organisations[0].id : ""),
  );
  const organisation = fixedCompany?.id ?? chosenOrganisation;
  const [revision] = useState(program?.version ?? 0);
  const stale = Boolean(program && revision !== program.version);
  const cache = useQueryClient();
  const [title, setTitle] = useState(program?.title ?? "");
  const [description, setDescription] = useState(program?.description ?? "");
  const [sequential, setSequential] = useState(program?.sequential ?? true);
  const [modules, setModules] = useState<Module[]>(program?.steps ?? []);
  const [search, setSearch] = useState("");
  const [choice, setChoice] = useState("");
  const hasPathRules = Boolean(Object.keys(program?.path_rules ?? {}).length);
  const orderLocked = hasPathRules || Boolean(program?.curriculum);
  const searchState = useProgrammeSearch(search);
  const courses = useQuery({
    ...learningProgramsQuery(actor, {
      p_organisation_id: organisation,
      p_search: searchState.applied,
    }),
    enabled: Boolean(organisation) && !orderLocked && searchState.ready,
  });
  const save = useMutation({
    mutationFn: saveLearningProgram,
    onSuccess: saved,
    onError: (error) => {
      if (
        program &&
        typeof error === "object" &&
        error !== null &&
        "code" in error &&
        error.code === "PT409"
      )
        void cache.invalidateQueries({ queryKey: learningProgramsKey(actor) });
    },
  });
  const choices =
    searchState.ready && courses.isSuccess && !courses.isFetching
      ? courses.data.courses.filter(
          (item) => !modules.some((step) => step.course_id === item.id),
        )
      : [];
  const selected =
    choices.find((item) => item.id === choice) ??
    (searchState.term && choices.length === 1 ? choices[0] : undefined);
  const addCourse = () => {
    if (stale || orderLocked || !selected || modules.length >= 30) return;
    setModules([...modules, { course_id: selected.id, title: selected.title }]);
    setChoice("");
  };
  const move = (index: number, offset: -1 | 1) => {
    setModules((previous) => {
      const next = [...previous];
      [next[index], next[index + offset]] = [next[index + offset], next[index]];
      return next;
    });
  };

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (stale) return;
    const parsed = saveLearningProgramRequest.safeParse({
      p_program_id: id,
      p_organisation_id: organisation,
      p_title: title,
      p_description: description,
      p_sequential: sequential,
      p_course_ids: modules.map((item) => item.course_id),
      p_archived: program?.archived ?? false,
      p_expected_version: revision,
    });
    if (parsed.success) save.mutate(parsed.data);
  }

  return (
    <form className="panel programme-panel" onSubmit={submit}>
      <h3>{t(program ? "edit" : "create")}</h3>
      <fieldset disabled={save.isPending}>
        {stale && (
          <Notice kind="error">
            <span>{t("editorChanged")}</span>{" "}
            <Button type="button" variant="secondary" onClick={reload}>
              {t("reloadEditor")}
            </Button>
          </Notice>
        )}
        {!program && fixedCompany && (
          <p>
            <strong>{t("organisation")}</strong> · {fixedCompany.name}
          </p>
        )}
        {!program && !fixedCompany && (
          <Field id="programme-company" label={t("organisation")}>
            <select
              id="programme-company"
              value={organisation}
              required
              onChange={(event) => {
                setOrganisation(event.target.value);
                setModules([]);
                setSearch("");
                setChoice("");
              }}
            >
              <option value="">{t("selectOrganisation")}</option>
              {organisations.map((option) => (
                <option key={option.id} value={option.id}>
                  {option.name}
                </option>
              ))}
            </select>
          </Field>
        )}
        <Field id="programme-title" label={t("name")}>
          <input
            id="programme-title"
            value={title}
            maxLength={140}
            required
            onChange={(event) => setTitle(event.target.value)}
          />
        </Field>
        <Field id="programme-description" label={t("description")}>
          <textarea
            id="programme-description"
            value={description}
            maxLength={4000}
            onChange={(event) => setDescription(event.target.value)}
          />
        </Field>
        <label className="checkbox-row">
          <input
            type="checkbox"
            checked={sequential}
            onChange={(event) => setSequential(event.target.checked)}
          />
          {t("sequential")}
        </label>
        <p>{t("sequentialHint")}</p>
        {!orderLocked && (
          <>
            <Field id="programme-course-search" label={t("courseSearch")}>
              <input
                id="programme-course-search"
                type="search"
                maxLength={120}
                disabled={!organisation}
                value={search}
                onKeyDown={(event) => {
                  if (event.key === "Enter" && !event.nativeEvent.isComposing) {
                    event.preventDefault();
                    if (searchState.term) addCourse();
                  }
                }}
                onChange={(event) => {
                  setSearch(event.target.value);
                  setChoice("");
                }}
              />
            </Field>
            {allowCourseTemplates && organisation && (
              <p>
                <Link
                  to={`/courses?tab=templates&company=${encodeURIComponent(organisation)}`}
                  target="_blank"
                  rel="noopener noreferrer"
                >
                  {t("openTemplate")}
                </Link>{" "}
                {t("openTemplateHint")}
              </p>
            )}
            {organisation && !searchState.ready ? (
              <Loading />
            ) : courses.isError ? (
              <ErrorState retry={() => void courses.refetch()} />
            ) : organisation && (courses.isPending || courses.isFetching) ? (
              <Loading />
            ) : (
              <div className="programme-picker">
                <Field id="programme-course" label={t("course")}>
                  <select
                    id="programme-course"
                    value={selected?.id ?? ""}
                    disabled={choices.length === 0}
                    onChange={(event) => setChoice(event.target.value)}
                  >
                    <option value="">{t("selectCourse")}</option>
                    {choices.map((option) => (
                      <option key={option.id} value={option.id}>
                        {option.title}
                        {option.starts_at
                          ? ` · ${new Date(option.starts_at).toLocaleString(i18n.language)}`
                          : ""}
                      </option>
                    ))}
                  </select>
                </Field>
                <Button
                  type="button"
                  variant="secondary"
                  disabled={stale || !selected || modules.length >= 30}
                  onClick={addCourse}
                >
                  {t("addCourse")}
                </Button>
              </div>
            )}
            {organisation &&
              searchState.ready &&
              courses.isSuccess &&
              !courses.isFetching &&
              !choices.length && (
                <p role="status">
                  {t(searchState.term ? "noCourseMatches" : "noCourseOptions")}
                </p>
              )}
          </>
        )}
        {hasPathRules && <p>{t("pathLockedRule")}</p>}
        {program?.curriculum && <p>{t("curriculumLockedOrder")}</p>}
        <h4>{t("selectedCourses")}</h4>
        <p aria-live="polite">{t("moduleCount", { count: modules.length })}</p>
        <ol className="programme-steps">
          {modules.map((module, index) => (
            <li key={module.course_id ?? `unavailable-${index}`}>
              <div className="programme-step">
                <strong>{module.title}</strong>
                {!orderLocked && (
                  <DismissiblePanel
                    className="programme-step-actions"
                    name={`programme-course-actions-${id}`}
                  >
                    <summary
                      aria-label={t("courseActionsFor", {
                        title: module.title,
                      })}
                    >
                      {t("courseActions")}
                    </summary>
                    <div className="form-actions">
                      <Button
                        variant="ghost"
                        type="button"
                        disabled={index === 0}
                        onClick={() => move(index, -1)}
                      >
                        {t("moveUp")}
                      </Button>
                      <Button
                        variant="ghost"
                        type="button"
                        disabled={index === modules.length - 1}
                        onClick={() => move(index, 1)}
                      >
                        {t("moveDown")}
                      </Button>
                      <Button
                        variant="secondary"
                        type="button"
                        onClick={() =>
                          setModules((items) =>
                            items.filter((_, itemIndex) => itemIndex !== index),
                          )
                        }
                      >
                        {t("remove")}
                      </Button>
                    </div>
                  </DismissiblePanel>
                )}
              </div>
            </li>
          ))}
        </ol>
        <Button
          type="submit"
          disabled={
            stale ||
            !organisation ||
            !title.trim() ||
            modules.length < 2 ||
            modules.some((item) => !item.course_id)
          }
        >
          {t("save")}
        </Button>
      </fieldset>
      {save.isError && !stale && (
        <Notice kind="error">{t("saveFailed")}</Notice>
      )}
    </form>
  );
}

function ProgrammeClassProgress({
  actor,
  program,
}: {
  actor: string;
  program: string;
}) {
  const { t } = useTranslation("learningPrograms");
  const [selection, setSelection] = useState("");
  const progress = useQuery(learningProgramClassProgressQuery(actor, program));
  const groups = progress.data ?? [];
  const selected = groups.some((group) => group.class_id === selection)
    ? selection
    : "";
  return (
    <section
      className="panel programme-panel"
      aria-labelledby="programme-class-progress"
    >
      <h3 id="programme-class-progress">{t("classProgress")}</h3>
      {progress.isPending || !progress.isFetchedAfterMount ? (
        <Loading />
      ) : progress.isError ? (
        <ErrorState retry={() => void progress.refetch()} />
      ) : groups.length === 0 ? (
        <p>{t("classProgressEmpty")}</p>
      ) : (
        <>
          <Field id="programme-class-filter" label={t("filterClass")}>
            <select
              id="programme-class-filter"
              value={selected}
              onChange={(event) => setSelection(event.target.value)}
            >
              <option value="">{t("allClasses")}</option>
              {groups.map((group) => (
                <option key={group.class_id} value={group.class_id}>
                  {group.class_name}
                </option>
              ))}
            </select>
          </Field>
          <ul className="programme-roster">
            {groups
              .filter((group) => !selected || group.class_id === selected)
              .map((group) => {
                const courses = t("classProgressModules", {
                  completed: group.modules_completed,
                  total: group.module_slots,
                });
                return (
                  <li className="programme-class-progress" key={group.class_id}>
                    <h4>{group.class_name}</h4>
                    <span>
                      {t("classProgressParticipants", {
                        completed: group.participants_completed,
                        total: group.participants,
                      })}
                    </span>
                    <span>{courses}</span>
                    <progress
                      max={group.module_slots}
                      value={group.modules_completed}
                      aria-label={`${group.class_name}: ${courses}`}
                    />
                  </li>
                );
              })}
          </ul>
        </>
      )}
    </section>
  );
}

function ProgrammeClassPlacement({
  organisation,
  classes,
  roster,
  refresh,
}: {
  organisation: string;
  classes: PickerOption[];
  roster: NonNullable<LearningProgramDetail["roster"]>;
  refresh: () => void;
}) {
  const { t } = useTranslation("learningPrograms");
  const [draft, setDraft] = useState<{
    id: string;
    classId: string;
    version: number;
  } | null>(null);
  const assignment = useMutation({
    mutationFn: placeLearningProgramParticipant,
    onSuccess: () => {
      setDraft(null);
      refresh();
    },
    onError: () => {
      setDraft(null);
      refresh();
    },
  });
  const learners = roster.filter((person) => person.active && person.placement);
  const current = learners.find((person) => person.id === draft?.id)?.placement;
  const changed =
    draft &&
    current &&
    draft.version === current.version &&
    draft.classId !== (current.class_id ?? "");
  if (!classes.length || !learners.length) return null;
  return (
    <>
      <h4>{t("classPlacement")}</h4>
      <p>{t("classPlacementHint")}</p>
      <form
        className="programme-picker"
        onSubmit={(event) => {
          event.preventDefault();
          if (!changed) return;
          assignment.mutate({
            p_organisation_id: organisation,
            p_user_id: draft.id,
            p_class_id: draft.classId || null,
            p_expected_version: draft.version,
          });
        }}
      >
        <Field
          id="programme-placement-learner"
          label={t("placementParticipant")}
        >
          <select
            id="programme-placement-learner"
            value={draft?.id ?? ""}
            disabled={assignment.isPending}
            onChange={(event) => {
              const person = learners.find(
                (entry) => entry.id === event.target.value,
              );
              const placement = person?.placement;
              assignment.reset();
              setDraft(
                person && placement
                  ? {
                      id: person.id,
                      classId: placement.class_id ?? "",
                      version: placement.version,
                    }
                  : null,
              );
            }}
          >
            <option value="">{t("selectParticipant")}</option>
            {learners.map((person) => (
              <option key={person.id} value={person.id}>
                {person.name}
              </option>
            ))}
          </select>
        </Field>
        <Field id="programme-placement-class" label={t("placementClass")}>
          <select
            id="programme-placement-class"
            value={draft?.classId ?? ""}
            disabled={!draft || assignment.isPending}
            onChange={(event) => {
              if (draft) setDraft({ ...draft, classId: event.target.value });
            }}
          >
            <option value="">{t("placementNone")}</option>
            {classes.map((item) => (
              <option key={item.id} value={item.id}>
                {item.name}
              </option>
            ))}
          </select>
        </Field>
        <Button type="submit" disabled={!changed || assignment.isPending}>
          {t("savePlacement")}
        </Button>
      </form>
      {assignment.isSuccess && (
        <Notice kind="success">{t("placementSaved")}</Notice>
      )}
      {(assignment.isError ||
        (draft && (!current || draft.version !== current.version))) && (
        <Notice kind="error">{t("placementFailed")}</Notice>
      )}
    </>
  );
}

function ProgramManager({
  actor,
  program,
  organisations,
  allowCourseTemplates,
  candidates,
  refresh,
  refreshing,
}: {
  actor: string;
  program: LearningProgramDetail;
  candidates: (PickerOption & { reference: string })[];
  organisations: PickerOption[];
  allowCourseTemplates: boolean;
  refresh: () => void;
  refreshing: boolean;
}) {
  const { t } = useTranslation("learningPrograms");
  const [editing, setEditing] = useState(false);
  const [editorEpoch, setEditorEpoch] = useState(0);
  const [editingCurriculum, setEditingCurriculum] = useState(false);
  const [publishedCurriculum, setPublishedCurriculum] = useState(false);
  const [participant, setParticipant] = useState("");
  const [search, setSearch] = useState("");
  const { term, applied: appliedSearch, ready } = useProgrammeSearch(search);
  const currentSearch = Boolean(term && ready);
  const filtered = useQuery({
    ...learningProgramsQuery(actor, {
      p_program_id: program.id,
      p_search: appliedSearch,
    }),
    enabled: currentSearch,
  });
  const searchPending = Boolean(
    term && (!currentSearch || filtered.isPending || filtered.isFetching),
  );
  const searchError = currentSearch && !searchPending && filtered.isError;
  const matches =
    currentSearch && !searchPending && filtered.isSuccess
      ? filtered.data
      : undefined;
  const people = term ? (matches?.candidates ?? []) : candidates;
  const roster = term ? matches?.detail?.roster : program.roster;
  const assignment = useMutation({
    mutationFn: enrolLearningProgram,
    onSuccess: () => {
      setParticipant("");
      refresh();
    },
  });
  const archive = useMutation({
    mutationFn: saveLearningProgram,
    onSuccess: refresh,
  });
  const ids = (program.steps ?? []).map((step) => step.course_id);
  const canEnrol =
    !refreshing &&
    !assignment.isPending &&
    people.some((candidate) => candidate.id === participant);

  if (editing && program.can_edit) {
    return (
      <>
        <Button variant="secondary" onClick={() => setEditing(false)}>
          {t("close")}
        </Button>
        <ProgramEditor
          key={editorEpoch}
          reload={() => setEditorEpoch((epoch) => epoch + 1)}
          actor={actor}
          organisations={organisations}
          program={program}
          allowCourseTemplates={allowCourseTemplates}
          saved={() => {
            setEditing(false);
            refresh();
          }}
        />
      </>
    );
  }

  return (
    <>
      <section className="panel programme-panel">
        <h3>{t("selectedCourses")}</h3>
        <ol className="programme-steps">
          {program.steps?.map((step, index) => (
            <li key={step.course_id ?? `unavailable-${index}`}>
              {step.course_id ? (
                <Link to={`/courses/${step.course_id}/workspace`}>
                  {step.title}
                </Link>
              ) : (
                step.title
              )}
            </li>
          ))}
        </ol>
        {program.can_write && !program.can_edit && <p>{t("orderLocked")}</p>}
        {program.can_write && (
          <div className="form-actions">
            {program.can_edit && (
              <Button variant="secondary" onClick={() => setEditing(true)}>
                {t("edit")}
              </Button>
            )}
            <Button
              type="button"
              variant="secondary"
              disabled={
                archive.isPending || (program.archived && ids.some((id) => !id))
              }
              onClick={() => {
                archive.mutate({
                  p_program_id: program.id,
                  p_organisation_id: program.organisation_id,
                  p_title: program.title,
                  p_description: program.description,
                  p_sequential: program.sequential,
                  p_course_ids: ids,
                  p_archived: !program.archived,
                  p_expected_version: program.version,
                });
              }}
            >
              {t(program.archived ? "restore" : "archive")}
            </Button>
          </div>
        )}
        {archive.isError && <Notice kind="error">{t("saveFailed")}</Notice>}
      </section>
      {program.can_edit && !program.archived && (
        <ProgrammePrerequisites program={program} refresh={refresh} />
      )}
      {program.can_manage_path_exceptions && !program.archived && (
        <Suspense fallback={<Loading />}>
          <ProgrammePathExceptions
            key={program.id}
            program={program.id}
            roster={(roster ?? []).filter(({ active }) => active)}
            refresh={refresh}
          />
        </Suspense>
      )}
      {(program.curriculum || (program.can_edit && !program.archived)) && (
        <section className="panel programme-panel">
          <h3>{t("curriculum")}</h3>
          {program.curriculum && (
            <>
              <p>
                {t("curriculumRevision", {
                  revision: program.curriculum.revision,
                })}
              </p>
              {program.curriculum.overview && (
                <p>{program.curriculum.overview}</p>
              )}
              <p>
                {t("curriculumRequirements", {
                  count: program.curriculum.elective_count,
                })}
              </p>
            </>
          )}
          {publishedCurriculum && <Notice>{t("curriculumSaved")}</Notice>}
          {program.can_edit &&
            !program.archived &&
            (editingCurriculum ? (
              <Suspense fallback={<Loading />}>
                <ProgrammeCurriculumEditor
                  key={program.id}
                  program={program}
                  onCancel={() => setEditingCurriculum(false)}
                  onSaved={() => {
                    setEditingCurriculum(false);
                    setPublishedCurriculum(true);
                    refresh();
                  }}
                />
              </Suspense>
            ) : (
              <Button
                type="button"
                variant="secondary"
                disabled={refreshing}
                onClick={() => {
                  setPublishedCurriculum(false);
                  setEditingCurriculum(true);
                }}
              >
                {t("curriculumEdit")}
              </Button>
            ))}
        </section>
      )}
      <ProgrammeClassProgress actor={actor} program={program.id} />
      <section className="panel programme-panel">
        {program.can_write && !program.archived && <h3>{t("enrolment")}</h3>}
        <Field id="programme-learner-search" label={t("findParticipant")}>
          <input
            type="search"
            id="programme-learner-search"
            value={search}
            maxLength={120}
            onChange={(event) => {
              setParticipant("");
              setSearch(event.target.value);
            }}
          />
        </Field>
        {searchError && <ErrorState retry={() => void filtered.refetch()} />}
        {program.can_write && !program.archived && (
          <form
            className="programme-picker"
            onSubmit={(event) => {
              event.preventDefault();
              if (canEnrol)
                assignment.mutate({
                  p_program_id: program.id,
                  p_user_id: participant,
                  p_expected_version: program.version,
                });
            }}
          >
            <Field id="programme-learner" label={t("participant")}>
              <select
                id="programme-learner"
                value={participant}
                onChange={(event) => setParticipant(event.target.value)}
              >
                <option value="">{t("selectParticipant")}</option>
                {people.map((person) => (
                  <option key={person.id} value={person.id}>
                    {person.name} · {person.reference}
                  </option>
                ))}
              </select>
            </Field>
            <Button disabled={!canEnrol} type="submit">
              {t("enrol")}
            </Button>
          </form>
        )}
        {assignment.isSuccess && (
          <Notice kind="success">{t("enrolmentSaved")}</Notice>
        )}
        {assignment.isError && (
          <Notice kind="error">{t("enrolmentFailed")}</Notice>
        )}
        <h3>{t("roster")}</h3>
        {searchPending ? (
          <Loading />
        ) : roster?.length ? (
          <ul className="programme-roster">
            {roster.map((person) => (
              <li key={person.id}>
                <strong>{person.name}</strong>
                <span>{t("progress", person.progress)}</span>
                {!person.active && <span>{t("inactive")}</span>}
              </li>
            ))}
          </ul>
        ) : !searchError ? (
          <p>{t("rosterEmpty")}</p>
        ) : null}
        {program.can_write && roster && (
          <ProgrammeClassPlacement
            organisation={program.organisation_id}
            classes={program.classes ?? []}
            roster={roster}
            refresh={refresh}
          />
        )}
      </section>
      {program.can_read_grades && (
        <Suspense fallback={<Loading />}>
          <ProgrammeGradeReport
            actor={actor}
            program={program.id}
            learners={(roster ?? []).filter(({ active }) => active)}
          />
        </Suspense>
      )}
    </>
  );
}

function LearnerProgram({
  program,
  writable,
  refresh,
}: {
  program: LearningProgramDetail;
  writable: boolean;
  refresh: () => void;
}) {
  const { t, i18n } = useTranslation("learningPrograms");
  const start = useMutation({
    mutationFn: startLearningProgramCourse,
    onSuccess: refresh,
  });
  const progress = program.progress;
  if (!progress) return null;
  const next = progress.steps.find(
    (item) => item.state === "ready" || item.state === "in_progress",
  );

  return (
    <>
      <section className="panel programme-panel">
        <h3>{t("progress", progress)}</h3>
        {program.curriculum && (
          <>
            {program.curriculum.overview && (
              <p>{program.curriculum.overview}</p>
            )}
            <p>
              {t("curriculumRequirements", {
                count: program.curriculum.elective_count,
              })}
            </p>
          </>
        )}
        <progress
          aria-label={t("progress", progress)}
          max={progress.total}
          value={progress.completed}
        />
        {next && (
          <p>
            <strong>{t("next")}</strong> · {next.title}
          </p>
        )}
        <ol className="programme-steps">
          {progress.steps.map((step, index) => {
            const curriculumStep = step.course_id
              ? program.curriculum?.steps[step.course_id]
              : undefined;
            return (
              <li
                id={`programme-step-${index + 1}`}
                key={step.course_id ?? `unavailable-${index}`}
              >
                <div className="programme-step">
                  <span>
                    <strong>{step.title}</strong> · {t(`state.${step.state}`)}
                  </span>
                  {step.can_open && step.course_id && (
                    <Button asChild variant="secondary">
                      <Link to={`/courses/${step.course_id}/workspace`}>
                        {t("courseAction.open")}
                      </Link>
                    </Button>
                  )}
                  {step.state === "ready" && writable && step.course_id && (
                    <Button
                      type="button"
                      disabled={start.isPending}
                      onClick={() =>
                        start.mutate({
                          p_program_id: program.id,
                          p_course_id: step.course_id!,
                        })
                      }
                    >
                      {t("courseAction.start")}
                    </Button>
                  )}
                </div>
                {curriculumStep && (
                  <>
                    <p>
                      {t(
                        curriculumStep.required
                          ? "curriculumRequired"
                          : "curriculumElective",
                      )}
                    </p>
                    {curriculumStep.objectives && (
                      <p>{curriculumStep.objectives}</p>
                    )}
                  </>
                )}
                {step.prerequisite_exception?.active && (
                  <p>{t("pathExceptionActive")}</p>
                )}
                {step.prerequisites && (
                  <div>
                    <p>
                      {t(
                        step.prerequisites.mode === "any"
                          ? "pathAlternatives"
                          : "pathRequired",
                      )}
                    </p>
                    {curriculumStep?.remediation && (
                      <div>
                        <p>
                          <strong>{t("curriculumRemediationTitle")}</strong>
                        </p>
                        <p>{curriculumStep.remediation}</p>
                      </div>
                    )}
                    <ul className="list-disc ps-5">
                      {step.prerequisites.items
                        .filter((item) => !item.completed)
                        .map((item) => (
                          <li key={item.position}>
                            <a href={`#programme-step-${item.position}`}>
                              {item.title}
                            </a>
                          </li>
                        ))}
                    </ul>
                  </div>
                )}
              </li>
            );
          })}
        </ol>
        {start.isError && <Notice kind="error">{t("startFailed")}</Notice>}
      </section>
      {progress.completed_at &&
        progress.steps.filter(
          (step) => step.receipt_id && step.completion_credited !== false,
        ).length >= progress.total && (
          <article className="panel programme-panel programme-certificate">
            <h3>{t("certificate")}</h3>
            <p>{t("certificateIntro")}</p>
            <p>
              <strong>{program.title}</strong> · {program.learner_name}
            </p>
            <p>
              {t("certificateDate", {
                date: new Date(progress.completed_at).toLocaleDateString(
                  i18n.language,
                ),
              })}
            </p>
            <ul>
              {progress.steps
                .filter(
                  (step) =>
                    step.receipt_id && step.completion_credited !== false,
                )
                .map((step) => (
                  <li key={step.receipt_id}>
                    {step.title} ·{" "}
                    {t("certificateReference", { id: step.receipt_id })}
                  </li>
                ))}
            </ul>
            <Button type="button" onClick={() => window.print()}>
              {t("print")}
            </Button>
          </article>
        )}
    </>
  );
}

type ProgrammeAudience = "company" | "participant" | "staff";
type ProgrammeViewProps = {
  academy?: boolean;
  actor: string;
  audience: ProgrammeAudience;
  allowCourseTemplates?: boolean;
};

export function LearningPrograms(props: ProgrammeViewProps) {
  if (props.audience === "company" && props.academy)
    return <AcademyCompanyPrograms key={props.actor} {...props} />;
  return props.audience === "company" ? (
    <CompanyLearningPrograms key={props.actor} {...props} />
  ) : (
    <ProgrammeWorkspace key={`${props.actor}-${props.audience}`} {...props} />
  );
}

function AcademyCompanyPrograms(props: ProgrammeViewProps) {
  const { t } = useTranslation("learningPrograms");
  // Academy exposes its own authorised catalogue through the learning RPC.
  const scope = useQuery({
    ...learningProgramsQuery(props.actor, { p_search: "" }),
    refetchOnMount: "always",
  });
  if (scope.isError) return <ErrorState retry={() => void scope.refetch()} />;
  if (!scope.isSuccess || !scope.isFetchedAfterMount) return <Loading />;
  const companies = scope.data.organisations;
  if (companies.length !== 1)
    return (
      <Notice>
        {t(companies.length ? "ambiguousCompany" : "missingCompany")}
      </Notice>
    );
  return (
    <ProgrammeWorkspace
      key={companies[0].id}
      {...props}
      fixedCompany={companies[0]}
    />
  );
}

function CompanyLearningPrograms(props: ProgrammeViewProps) {
  const { t } = useTranslation("learningPrograms");
  const context = useQuery(companyLmsMemberContextQuery(props.actor));
  if (context.isError)
    return <ErrorState retry={() => void context.refetch()} />;
  if (!context.isSuccess || !context.isFetchedAfterMount) return <Loading />;
  if (context.data.state !== "company")
    return (
      <Notice>
        {t(
          context.data.state === "none" ? "missingCompany" : "ambiguousCompany",
        )}
      </Notice>
    );
  return (
    <ProgrammeWorkspace
      key={context.data.company.id}
      {...props}
      fixedCompany={context.data.company}
    />
  );
}

function ProgrammeWorkspace({
  actor,
  audience,
  allowCourseTemplates = false,
  fixedCompany,
}: ProgrammeViewProps & { fixedCompany?: PickerOption }) {
  const { t } = useTranslation("learningPrograms");
  const cache = useQueryClient();
  const [params, setParams] = useSearchParams();
  const parsed = learningProgramId.safeParse(params.get("program"));
  const id = parsed.success ? parsed.data : undefined;
  const creating = params.get("action") === "create";
  const query = useQuery({
    ...learningProgramsQuery(actor, {
      p_program_id: id,
      ...(fixedCompany ? { p_organisation_id: fixedCompany.id } : {}),
      p_search: "",
    }),
    refetchOnMount: "always",
  });
  const refresh = () => {
    void cache.invalidateQueries({ queryKey: learningProgramsKey(actor) });
    void cache.invalidateQueries({ queryKey: ["course-workspaces", actor] });
  };
  if (query.isPending || !query.isFetchedAfterMount) return <Loading />;
  if (query.isError) return <ErrorState retry={() => void query.refetch()} />;

  const { programs, detail, candidates, writable } = query.data;
  const organisations = fixedCompany
    ? query.data.organisations.filter(
        (company) => company.id === fixedCompany.id,
      )
    : query.data.organisations;
  if (
    detail &&
    ((fixedCompany && detail.organisation_id !== fixedCompany.id) ||
      (audience === "participant" && !detail.progress))
  )
    return <Notice>{t("empty")}</Notice>;
  if (detail) {
    return (
      <section className="programme-layout">
        <div>
          <Button asChild variant="secondary">
            <Link to="?view=programmes">{t("close")}</Link>
          </Button>
        </div>
        <div>
          <h2>{detail.title}</h2>
          {detail.archived && <Notice>{t("archivedHint")}</Notice>}
          {!writable && <Notice>{t("noWrite")}</Notice>}
          <p>
            {detail.organisation_name} ·{" "}
            {t(detail.sequential ? "ordered" : "openOrder")}
          </p>
          {detail.description && (
            <p className="programme-description">{detail.description}</p>
          )}
        </div>
        {audience !== "participant" && detail.manage && (
          <ProgramManager
            key={detail.id}
            actor={actor}
            program={detail}
            candidates={candidates}
            organisations={organisations}
            allowCourseTemplates={allowCourseTemplates}
            refresh={refresh}
            refreshing={query.fetchStatus !== "idle"}
          />
        )}
        {detail.progress && (
          <>
            <LearnerProgram
              key={`${detail.id}-learner`}
              program={detail}
              writable={writable}
              refresh={refresh}
            />
            <Suspense fallback={<Loading />}>
              <ProgrammeGradeReport
                key={`${detail.id}-grade-report`}
                actor={actor}
                program={detail.id}
              />
            </Suspense>
          </>
        )}
      </section>
    );
  }

  return (
    <section className="programme-layout">
      <div>
        <h2>{t("title")}</h2>
        <p>{t("intro")}</p>
      </div>
      {audience !== "participant" &&
        writable &&
        organisations.length > 0 &&
        (creating ? (
          <>
            <div>
              <Button
                variant="secondary"
                onClick={() => setParams({ view: "programmes" })}
              >
                {t("close")}
              </Button>
            </div>
            <ProgramEditor
              allowCourseTemplates={allowCourseTemplates}
              actor={actor}
              organisations={organisations}
              fixedCompany={fixedCompany}
              saved={(createdId) => {
                refresh();
                setParams({ view: "programmes", program: createdId });
              }}
            />
          </>
        ) : (
          <div>
            <Button
              onClick={() =>
                setParams({ view: "programmes", action: "create" })
              }
            >
              {t("create")}
            </Button>
          </div>
        ))}
      {programs.length === 0 ? (
        <p>{t("empty")}</p>
      ) : (
        <div className="learning-grid">
          {programs.map((program) => (
            <article key={program.id} className="panel learning-card">
              <h3>{program.title}</h3>
              <p>{program.organisation_name}</p>
              {program.archived && (
                <span className="badge">{t("archived")}</span>
              )}
              <Button asChild variant="secondary">
                <Link
                  to={programUrl(program.id)}
                  aria-label={`${t("openProgram")}: ${program.title}`}
                >
                  {t("openProgram")}
                </Link>
              </Button>
            </article>
          ))}
        </div>
      )}
    </section>
  );
}
