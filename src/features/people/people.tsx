/**
 * Searchable people directory and permitted profiles with courses/reviews. Start DMs through the
 * existing RPC.
 */
import { lazy, memo, Suspense, useEffect, useMemo, useState } from "react";
import { Link, useParams, useSearchParams } from "react-router-dom";
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Download, MessageCircle, Star } from "lucide-react";
import { UnavailablePerson } from "../accounts/unavailable-person";
import { PersonManagementActions } from "../accounts/person-actions";
import { Avatar } from "../profile/avatar";
import { chatContactsQuery } from "../chat/api";
import { saveDownload } from "../files/api";
import { LoadMore } from "../../components/load-more";
import { PersonRatingButton } from "./person-rating";
import { PersonContact } from "./person-contact";
import { LuminoviaTeachingTime } from "./luminovia-teaching-time";
import { useAuth } from "../auth/auth-context";
import { hasCourseJsonTransferRole } from "../auth/internal-capabilities";
import { topicsQuery, userRolesQuery } from "../../lib/queries";
import { portalInternalEdition } from "../../lib/installation-brand";
import {
  CompanyLecturerDirectory,
  CompanyLecturerFeedback,
} from "./company-lecturer-feedback";
import { dateTime } from "../../lib/dates";
import { useOnline } from "../../lib/online";
import { Button } from "../../components/ui/button";
import {
  ErrorState,
  Field,
  Loading,
  PageHeading,
} from "../../components/common";
import {
  type PersonSummary,
  type TaughtCourse,
  peopleDirectoryQuery,
  personQuery,
  profileCoursesQuery,
  reviewsQuery,
} from "./api";
import "./i18n";
import "./people.css";

const directoryBatchSize = 24;
const courseStates = ["current", "upcoming", "past"] as const;

function biographyForLanguage(
  person: Pick<PersonSummary, "bio_de" | "bio_en">,
  german: boolean,
) {
  const primary = german ? person.bio_de : person.bio_en;
  const fallback = german ? person.bio_en : person.bio_de;
  return primary.trim() || fallback.trim();
}

/** Defer card mounts so the avatar lookups for a full directory do not start together. */
const PeopleDirectoryResults = memo(function PeopleDirectoryResults({
  rows,
  showReadiness,
  searchPending,
}: {
  rows: PersonSummary[];
  showReadiness: boolean;
  searchPending: boolean;
}) {
  const { t, i18n } = useTranslation("people");
  const [limit, setLimit] = useState(directoryBatchSize);
  const ratings = useMemo(
    () => new Intl.NumberFormat(i18n.language, { maximumFractionDigits: 1 }),
    [i18n.language],
  );
  const shown = Math.min(rows.length, limit);
  return (
    <div className="section-stack" aria-busy={searchPending}>
      {showReadiness && rows.some((person) => person.readiness) && (
        <small>{t("readinessHint")}</small>
      )}
      <div className="people-grid">
        {rows.slice(0, shown).map((person) => (
          <article key={person.id} className="panel person-card">
            <Avatar
              userId={person.id}
              name={person.display_name}
              decorative
              loadOnIntersection
            />
            <h2>
              <Link to={`/people/${person.id}`}>{person.display_name}</Link>
            </h2>
            <small className="public-user-id">
              {t("publicId")}: <code>{person.luminovia_user_id}</code>
            </small>
            {showReadiness && person.readiness && (
              <dl className="person-readiness">
                <div>
                  <dt>{t("inviteLabel")}</dt>
                  <dd>
                    {t(
                      person.readiness.confirmed_after_invite == null
                        ? "inviteUnknown"
                        : person.readiness.confirmed_after_invite
                          ? "inviteConfirmed"
                          : "inviteSent",
                    )}
                  </dd>
                </div>
                <div>
                  <dt>{t("setupLabel")}</dt>
                  <dd>
                    {t(person.readiness.setup ? "setupDone" : "setupPending")}
                  </dd>
                </div>
                <div>
                  <dt>{t("bookingLabel")}</dt>
                  <dd>{t(`booking_${person.readiness.booking}`)}</dd>
                </div>
              </dl>
            )}
            <p>
              {biographyForLanguage(
                person,
                i18n.language.startsWith("de"),
              ).slice(0, 180) || t("noBio")}
            </p>
            <small>
              {person.country}
              {person.languages.length
                ? ` · ${person.languages.join(", ")}`
                : ""}
            </small>
            <span>
              <Star aria-hidden="true" size={16} />{" "}
              {person.review_count
                ? t("ratingValue", {
                    value: ratings.format(Number(person.rating_average)),
                  })
                : t("noReviews")}
              {person.review_count > 0 &&
                ` · ${t("ratingCount", { count: person.review_count })}`}
            </span>
            <Button asChild variant="secondary">
              <Link to={`/people/${person.id}`}>{t("open")}</Link>
            </Button>
          </article>
        ))}
      </div>
      {shown < rows.length && (
        <LoadMore
          disabled={searchPending}
          pageKey={shown}
          onLoad={() => setLimit(shown + directoryBatchSize)}
        >
          {t("moreProfiles")}
        </LoadMore>
      )}
      {rows.length > directoryBatchSize && (
        <p className="muted" role="status">
          {t("shownProfiles", { shown, total: rows.length })}
        </p>
      )}
    </div>
  );
});

/** Company-only accounts enter the directory of shareable lecturer information. */
export function PeopleDirectory() {
  const actor = useAuth().session!.user.id;
  const [params] = useSearchParams();
  const roles = useQuery({
    ...userRolesQuery(actor),
    enabled: portalInternalEdition,
  });
  if (portalInternalEdition && roles.isPending) return <Loading />;
  if (portalInternalEdition && roles.isError)
    return <ErrorState retry={() => void roles.refetch()} />;
  const company = roles.data?.includes("client");
  const staff = roles.data?.some((role) =>
    ["management", "admin", "lecturer", "senior_lecturer"].includes(role),
  );
  const view = params.get("lecturers");
  if (
    portalInternalEdition &&
    company &&
    (view === "feedback" || (!staff && view !== "booked"))
  ) {
    return <CompanyLecturerDirectory actor={actor} />;
  }
  return (
    <BookedPeopleDirectory
      showReadiness={
        portalInternalEdition &&
        roles.data?.some((role) =>
          ["owner", "admin", "management"].includes(role),
        ) === true
      }
      showCompanyDirectory={portalInternalEdition && company === true}
    />
  );
}

/** Read only confirmed filters and cancel earlier directory requests. */
function BookedPeopleDirectory({
  showCompanyDirectory,
  showReadiness,
}: {
  showReadiness: boolean;
  showCompanyDirectory: boolean;
}) {
  const { t, i18n } = useTranslation("people");
  const { session } = useAuth();
  const actor = session!.user.id;
  const [search, setSearch] = useState("");
  const [appliedSearch, setAppliedSearch] = useState("");
  const [topic, setTopic] = useState("");
  const searchTerm = search.trim();
  useEffect(() => {
    if (searchTerm === appliedSearch) return;
    const timer = setTimeout(() => setAppliedSearch(searchTerm), 250);
    return () => clearTimeout(timer);
  }, [searchTerm, appliedSearch]);
  const people = useQuery(peopleDirectoryQuery(actor, appliedSearch, topic));
  const topics = useQuery(topicsQuery);
  return (
    <>
      <PageHeading title={t("people")} description={t("directoryHelp")} />
      {showCompanyDirectory && (
        <Button asChild variant="secondary">
          <Link to="/people?lecturers=feedback">
            {t("companyFeedbackDirectory")}
          </Link>
        </Button>
      )}
      <div className="panel people-filters">
        <Field id="people-search" label={t("search")}>
          <input
            id="people-search"
            type="search"
            maxLength={100}
            value={search}
            onChange={(e) => setSearch(e.target.value)}
          />
        </Field>
        <Field id="people-topic" label={t("topicFilter")}>
          <select
            id="people-topic"
            value={topic}
            onChange={(e) => {
              setTopic(e.target.value);
              setAppliedSearch(searchTerm);
            }}
          >
            <option value="">{t("allTopics")}</option>
            {topics.data?.map((item) => (
              <option key={item.id} value={item.id}>
                {i18n.language.startsWith("de") ? item.label_de : item.label_en}
              </option>
            ))}
          </select>
        </Field>
      </div>
      {people.isPending ? (
        <Loading />
      ) : people.isError ? (
        <ErrorState retry={() => void people.refetch()} />
      ) : !people.data.length ? (
        <div className="empty-state">{t("empty")}</div>
      ) : (
        <PeopleDirectoryResults
          key={JSON.stringify([actor, appliedSearch, topic])}
          rows={people.data}
          showReadiness={showReadiness}
          searchPending={searchTerm !== appliedSearch}
        />
      )}
    </>
  );
}

/** Keep a shareable lecturer view independent of the existing full profile. */
export function PersonProfile() {
  const { id = "" } = useParams();
  const [params] = useSearchParams();
  const actor = useAuth().session!.user.id;
  if (portalInternalEdition && params.get("lecturers") === "feedback") {
    return <CompanyLecturerFeedback key={id} actor={actor} lecturer={id} />;
  }
  return <BookedPersonProfile id={id} />;
}

/** Combine permitted profile details, courses and reviews and request actual authorized DMs. */
const RecordPlanningTool = lazy(() =>
  import("../json-planning/record-tool").then(({ RecordPlanningTool }) => ({
    default: RecordPlanningTool,
  })),
);

function BookedPersonProfile({ id }: { id: string }) {
  const { t, i18n } = useTranslation("people");
  const { session } = useAuth();
  const online = useOnline();
  const actor = session!.user.id;
  const person = useQuery(personQuery(actor, id));
  const roles = useQuery({
    ...userRolesQuery(actor),
    enabled: portalInternalEdition,
  });
  const courses = useQuery({
    ...profileCoursesQuery(actor, id),
    enabled: person.isSuccess,
  });
  const reviews = useQuery({
    ...reviewsQuery(actor, id),
    enabled: person.isSuccess,
  });
  const contacts = useQuery({
    ...chatContactsQuery(actor),
    enabled: person.isSuccess && id !== actor,
  });
  const [state, setState] = useState("");
  const [downloadingCv, setDownloadingCv] = useState(false);
  const [cvErrorId, setCvErrorId] = useState<string | null>(null);
  const cvError = cvErrorId === id;
  const courseRows = courses.data;
  const coursesByState = useMemo(() => {
    const groups: Record<TaughtCourse["state"], TaughtCourse[]> = {
      current: [],
      upcoming: [],
      past: [],
    };
    for (const course of courseRows ?? []) groups[course.state].push(course);
    return groups;
  }, [courseRows]);
  if (person.isPending) return <Loading />;
  if (person.isError)
    return <UnavailablePerson id={id} retry={() => void person.refetch()} />;
  const details = person.data;
  const cv =
    details.cv && details.cv.id && details.cv.current_version_id
      ? details.cv
      : null;
  const bio = biographyForLanguage(details, i18n.language.startsWith("de"));
  const handleDownloadCv = async () => {
    if (!cv || downloadingCv || !online) return;
    setDownloadingCv(true);
    setCvErrorId(null);
    try {
      await saveDownload(cv.id, cv.name, cv.current_version_id);
    } catch {
      setCvErrorId(id);
    } finally {
      setDownloadingCv(false);
    }
  };
  return (
    <>
      <PageHeading
        title={details.display_name}
        description={details.country || details.time_zone}
      />
      <p className="public-user-id">
        <strong>{t("publicId")}:</strong>{" "}
        <code>{details.luminovia_user_id}</code>
      </p>
      <Avatar userId={id} name={details.display_name} size="large" />
      <div className="page-actions people-profile-actions">
        <PersonRatingButton
          key={id}
          actor={actor}
          person={id}
          name={details.display_name}
        />
        <PersonManagementActions id={id} name={details.display_name} />
        {cv && (
          <Button
            type="button"
            variant="secondary"
            disabled={downloadingCv || !online}
            onClick={() => void handleDownloadCv()}
          >
            <Download size={17} aria-hidden="true" />
            {downloadingCv ? t("downloadCvPending") : t("downloadCv")}
          </Button>
        )}
        {portalInternalEdition &&
          id !== actor &&
          roles.isSuccess &&
          roles.data.includes("client") && (
            <Button asChild variant="secondary">
              <Link to={`/people/${id}?lecturers=feedback`}>
                {t("companyFeedbackView")}
              </Link>
            </Button>
          )}
        <Button asChild variant="ghost">
          <Link
            to={
              portalInternalEdition &&
              roles.isSuccess &&
              roles.data.includes("client")
                ? "/courses"
                : "/people"
            }
          >
            {t("back")}
          </Link>
        </Button>
        {id !== actor &&
          !contacts.isError &&
          contacts.data?.some((contact) => contact.id === id) && (
            <Button asChild>
              <Link to={`/chats?contact=${id}`}>
                <MessageCircle size={17} />
                {t("message")}
              </Link>
            </Button>
          )}
        {portalInternalEdition &&
          online &&
          session &&
          roles.isSuccess &&
          hasCourseJsonTransferRole(roles.data) && (
            <Suspense key={`planning-${id}`} fallback={null}>
              <RecordPlanningTool session={session} kind="lecturer" id={id} />
            </Suspense>
          )}
      </div>

      {cvError && (
        <p role="alert" className="field-error">
          {t("downloadCvError")}
        </p>
      )}

      <div className="section-stack">
        <PersonContact actor={actor} target={id} />
        <div className="people-details-grid">
          <section className="panel">
            <h2>{t("details")}</h2>
            <p className="person-prose">{bio || t("noBio")}</p>

            {details.languages.length > 0 && (
              <p>{details.languages.join(", ")}</p>
            )}
            <LuminoviaTeachingTime minutes={details.teaching_minutes} />
            {details.teaching_experience && (
              <>
                <h3>{t("experience")}</h3>
                <p className="person-prose">{details.teaching_experience}</p>
              </>
            )}
          </section>
          <section className="panel">
            <h2>{t("expertise")}</h2>
            {!details.topics.length ? (
              <p>{t("noTopics")}</p>
            ) : (
              <ul>
                {details.topics.map((topic) => (
                  <li key={topic.id}>
                    {i18n.language.startsWith("de")
                      ? topic.label_de
                      : topic.label_en}{" "}
                    · {t(topic.verified ? "verified" : "selfDeclared")}
                  </li>
                ))}
              </ul>
            )}
          </section>
        </div>
        <section className="panel">
          <h2>{t("courses")}</h2>
          <Field id="profile-course-state" label={t("state")}>
            <select
              id="profile-course-state"
              value={state}
              onChange={(e) => setState(e.target.value)}
            >
              <option value="">{t("allStates")}</option>
              {courseStates.map((value) => (
                <option key={value} value={value}>
                  {t(value)}
                </option>
              ))}
            </select>
          </Field>
          {courses.isPending ? (
            <Loading />
          ) : courses.isError ? (
            <ErrorState retry={() => void courses.refetch()} />
          ) : (
            courseStates
              .filter((value) => !state || state === value)
              .map((value) => (
                <div key={value}>
                  <h3>{t(value)}</h3>
                  {!coursesByState[value].length ? (
                    <p>{t("noCourses")}</p>
                  ) : (
                    <ul className="people-course-list">
                      {coursesByState[value].map((item) => (
                        <li key={item.course_run_id}>
                          <h3>
                            {item.can_open ? (
                              <Link to={`/courses?run=${item.course_run_id}`}>
                                {item.title}
                              </Link>
                            ) : (
                              item.title
                            )}
                          </h3>
                          <small>
                            {dateTime(
                              item.starts_at,
                              i18n.language,
                              item.time_zone,
                            )}{" "}
                            —{" "}
                            {dateTime(
                              item.ends_at,
                              i18n.language,
                              item.time_zone,
                            )}{" "}
                            · {item.time_zone}
                          </small>
                        </li>
                      ))}
                    </ul>
                  )}
                </div>
              ))
          )}
        </section>
        <section className="panel">
          <h2>{t("ratings")}</h2>
          <p className="muted">{t("recentReviews")}</p>
          {reviews.isPending ? (
            <Loading />
          ) : reviews.isError ? (
            <ErrorState retry={() => void reviews.refetch()} />
          ) : !reviews.data.length ? (
            <p>{t("noReviews")}</p>
          ) : (
            <ul className="people-review-list">
              {reviews.data.map((review) => (
                <li key={review.id}>
                  <div className="people-review-heading">
                    <strong>
                      {t("ratingValue", { value: review.rating })} ·{" "}
                      {review.course_title}
                    </strong>
                    <small>{t(review.reviewer_label)}</small>
                  </div>
                  <p className="person-prose">{review.comment}</p>
                  <small>
                    {dateTime(
                      review.created_at,
                      i18n.language,
                      details.time_zone,
                    )}
                  </small>
                </li>
              ))}
            </ul>
          )}
        </section>
      </div>
    </>
  );
}
