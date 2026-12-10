/** Own dashboard layout and daily teaching context: private checklist stays distinct from scoped shared course facts. */
import { useCallback, useState, type ReactNode } from "react";
import {
  useIsMutating,
  useMutation,
  useQuery,
  useQueryClient,
} from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Link } from "react-router-dom";
import { CalendarCheck } from "lucide-react";
import { DateTime } from "luxon";
import { Button } from "../../components/ui/button";
import { Notice } from "../../components/common";
import { useOnline } from "../../lib/online";
import { dateTime, firstLocalInstant } from "../../lib/dates";
import { useDeadlineClock } from "../../lib/deadline-clock";
import {
  dashboardPreferencesQuery,
  defaultDashboardPreferences,
  preparationIds,
  saveTeachingPreparation,
  type TeachingDay,
  teachingDayKey,
  teachingDayQuery,
  teachingLink,
  type WidgetId,
} from "./personal-api";
import { contactEmailLink, contactPhoneLink } from "../profile/contact-api";
import { DownloadButton } from "../learning/resources";
import "./i18n";
import "./widgets.css";

/** Apply only confirmed presentation preferences; each contained widget retains its resource boundary. */
export function PersonalizedWidgets({
  actor,
  widgets,
}: {
  actor: string;
  widgets: Partial<Record<WidgetId, ReactNode>>;
}) {
  const { t } = useTranslation("dashboard");
  const preferences = useQuery(dashboardPreferencesQuery(actor));
  // The default layout would mount even the widgets hidden by the saved
  // preferences, starting their data requests before the layout is known.
  if (preferences.isLoading)
    return (
      <p className="muted" role="status">
        {t("loading")}
      </p>
    );
  const saved = preferences.data ?? defaultDashboardPreferences;
  return (
    <div className="dashboard-widgets">
      {saved.widget_order
        .filter((id) => !saved.hidden_widgets.includes(id))
        .map((id) =>
          widgets[id] ? (
            <div className="dashboard-widget-slot" key={id}>
              {widgets[id]}
            </div>
          ) : null,
        )}
    </div>
  );
}

/** Store only this claimant’s private preparation; shared course progress remains independent. */
function Preparation({
  actor,
  session,
}: {
  actor: string;
  session: TeachingDay["sessions"][number];
}) {
  const { t } = useTranslation("dashboard");
  const client = useQueryClient();
  const online = useOnline();
  const mutationKey = ["teaching-preparation", actor, session.claim_id];
  const preparing = useIsMutating({ mutationKey, exact: true });
  const save = useMutation({
    mutationKey,
    mutationFn: ({
      item,
      done,
    }: {
      item: (typeof preparationIds)[number];
      done: boolean;
    }) =>
      saveTeachingPreparation(
        session.claim_id,
        item,
        done,
        session.preparation.version,
      ),
    onSettled: () =>
      client.invalidateQueries({ queryKey: teachingDayKey(actor) }),
  });
  return (
    <fieldset
      className="teaching-readiness"
      disabled={!online || preparing > 0}
    >
      <legend>{t("personalPreparation")}</legend>
      <p className="muted dashboard-widget-hint">
        {t("personalPreparationHint")}
      </p>
      {preparationIds.map((item) => (
        <label key={item}>
          <input
            type="checkbox"
            checked={session.preparation[item]}
            onChange={(event) =>
              save.mutate({ item, done: event.target.checked })
            }
          />
          {t(item)}
        </label>
      ))}
      {save.isError && <Notice kind="error">{t("preparationError")}</Notice>}
    </fieldset>
  );
}

/** Show the effective course contact and exact versions returned by the teaching-day read. */
function TeachingCourseContext({
  session,
}: {
  session: TeachingDay["sessions"][number];
}) {
  const { t } = useTranslation("dashboard");
  if (!session.course_run_id) return null;
  const contact = session.course_contact,
    email = contact ? contactEmailLink(contact.email) : null,
    phone = contact ? contactPhoneLink(contact.phone) : null;
  const materials = `/courses/${session.course_run_id}/workspace#course-materials`;
  return (
    <div className="teaching-course-context">
      <h3>{t("courseContact")}</h3>
      {contact ? (
        <address>
          <strong>{contact.name}</strong>
          {contact.email && (
            <p>{email ? <a href={email}>{contact.email}</a> : contact.email}</p>
          )}
          {contact.phone && (
            <p>{phone ? <a href={phone}>{contact.phone}</a> : contact.phone}</p>
          )}
        </address>
      ) : (
        <p className="muted">{t("noCourseContact")}</p>
      )}
      <h3>{t("sharedPreparation")}</h3>
      <p>
        {session.shared_preparation?.total
          ? t("sharedPreparationProgress", session.shared_preparation)
          : t("noSharedPreparation")}
      </p>
      <p className="muted dashboard-widget-hint">
        {t("sharedPreparationHint")}
      </p>
      <h3>{t("sharedCourseResources")}</h3>
      {session.course_resources.length ? (
        <ul>
          {session.course_resources.map((resource) => (
            <li key={resource.id}>
              <strong>{resource.name}</strong>
              <small>
                {t(
                  resource.category === "report"
                    ? "sharedReport"
                    : "sharedMaterial",
                )}
              </small>
              <DownloadButton
                kind="resource"
                id={resource.id}
                name={resource.name}
                label={t("learning:materialDownload", { name: resource.name })}
              />
            </li>
          ))}
        </ul>
      ) : (
        <p className="muted">{t("noSharedCourseResources")}</p>
      )}
      {session.course_resource_count > session.course_resources.length && (
        <p>
          {t("moreSharedResources", {
            count:
              session.course_resource_count - session.course_resources.length,
          })}
        </p>
      )}
      <div className="page-actions">
        <Link to={`/courses?run=${session.course_run_id}`}>
          {t("openTeachingCourse")}
        </Link>
        {session.course_materials_available !== false && (
          <Link to={materials}>{t("openCourseMaterials")}</Link>
        )}
      </div>
    </div>
  );
}

/** Distinguish the repeated local minutes while preserving the original instant. */
function TeachingTime({
  instant,
  language,
  zone,
}: {
  instant: string;
  language: string;
  zone: string;
}) {
  const local = DateTime.fromISO(instant, { zone });
  const offset =
    local.getPossibleOffsets().length > 1 ? ` UTC${local.toFormat("ZZ")}` : "";
  return (
    <time dateTime={instant}>
      {dateTime(instant, language, zone)}
      {offset}
    </time>
  );
}

/** Render the fresh own-day preview; current permissions remain authoritative on linked screens. */
export function TeachingDayWidget({
  actor,
  withinDisclosure = false,
}: {
  actor: string;
  withinDisclosure?: boolean;
}) {
  const { t, i18n } = useTranslation("dashboard");
  const query = useQuery(teachingDayQuery(actor));
  const { refetch } = query;
  const [openedAt] = useState(Date.now);
  const day = query.data;
  const rollover = day
    ? firstLocalInstant(
        DateTime.fromISO(day.day, { zone: day.time_zone })
          .plus({ days: 1 })
          .startOf("day"),
      ).toMillis()
    : Infinity;
  const refreshDay = useCallback(() => void refetch(), [refetch]);
  // An old cached snapshot needs one catch-up. A newly fetched date that
  // already preceded this visit needs no second identical request.
  useDeadlineClock(
    rollover >= openedAt || rollover > query.dataUpdatedAt
      ? rollover
      : Infinity,
    refreshDay,
  );
  // Keep the chronological sessions. Files and the private checklist belong
  // to the accepted assignment and only need one instance in the day's list.
  const displayedClaims = new Set<string>();
  return (
    <section
      className="panel dashboard-widget dashboard-teaching-day"
      aria-label={t("teachingDay")}
    >
      {!withinDisclosure && (
        <div className="section-heading">
          <h2>{t("teachingDay")}</h2>
          <CalendarCheck size={22} aria-hidden="true" />
        </div>
      )}
      <p className="muted dashboard-widget-hint">{t("teachingDayHint")}</p>
      {query.isError ? (
        <>
          <p role="alert">{t("widgetError")}</p>
          <Button variant="ghost" onClick={() => void query.refetch()}>
            {t("retry")}
          </Button>
        </>
      ) : query.isPending ? (
        <p role="status">{t("loading")}</p>
      ) : (
        <>
          <p className="muted">
            {query.data.day} · {query.data.time_zone}
          </p>
          {!query.data.sessions.length ? (
            <p>{t("noTeachingToday")}</p>
          ) : (
            <ol className="dashboard-preview-list teaching-day-sessions">
              {query.data.sessions.map((session) => {
                const firstForClaim = !displayedClaims.has(session.claim_id);
                displayedClaims.add(session.claim_id);
                const link =
                  session.delivery_type === "online"
                    ? teachingLink(session.location)
                    : null;
                return (
                  <li key={session.id}>
                    <Link to={`/jobs/${session.job_id}`}>{session.title}</Link>
                    <p>{session.customer_name}</p>
                    <small>
                      <TeachingTime
                        instant={session.starts_at}
                        language={i18n.language}
                        zone={query.data.time_zone}
                      />{" "}
                      –{" "}
                      <TeachingTime
                        instant={session.ends_at}
                        language={i18n.language}
                        zone={query.data.time_zone}
                      />
                    </small>
                    {link ? (
                      <a href={link} target="_blank" rel="noopener noreferrer">
                        {t("openTeachingLink")}
                      </a>
                    ) : (
                      session.location && <p>{session.location}</p>
                    )}
                    {firstForClaim && (
                      <>
                        <TeachingCourseContext session={session} />
                        <h3>{t("courseDocuments")}</h3>
                        {session.documents.length ? (
                          <ul>
                            {session.documents.map((file) => (
                              <li key={file.id}>
                                <strong>{file.name}</strong>
                                <DownloadButton
                                  kind="document"
                                  id={file.id}
                                  name={file.name}
                                  label={t("learning:materialDownload", {
                                    name: file.name,
                                  })}
                                />
                              </li>
                            ))}
                          </ul>
                        ) : (
                          <p className="muted">{t("noCourseDocuments")}</p>
                        )}
                        {(session.document_count ?? session.documents.length) >
                          session.documents.length && (
                          <Link to={`/jobs/${session.job_id}#job-documents`}>
                            {t("moreJobDocuments")}
                          </Link>
                        )}
                        <Preparation actor={actor} session={session} />
                      </>
                    )}
                  </li>
                );
              })}
            </ol>
          )}
          <Button
            variant="ghost"
            onClick={() => void query.refetch()}
            disabled={query.isFetching}
          >
            {t("refreshTeachingDay")}
          </Button>
        </>
      )}
    </section>
  );
}
