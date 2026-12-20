/**
 * Visibility-filtered people, course and review projections. Own details and shared
 * profiles remain separate; target person IDs are not proof of permission.
 */
import { queryOptions } from "@tanstack/react-query";
import { profileRead, profileReadPolicy } from "../profile/profile-read";
import { db } from "../../lib/supabase";

/** Intentionally shared expertise projection with verification status. */
interface PublicTopic {
  id: string;
  label_de: string;
  label_en: string;
  kind: string;
  verified: boolean;
}

/** Permitted people-directory summary without private contract/contact data. */
export interface PersonSummary {
  id: string;
  luminovia_user_id: string;
  display_name: string;
  bio_de: string;
  bio_en: string;
  time_zone: string;
  country: string;
  languages: string[];
  labels: string[];
  topics: PublicTopic[];
  readiness?: {
    confirmed_after_invite: boolean | null;
    setup: boolean;
    booking: "setup" | "cv" | "contract" | "ready";
  };
  rating_average: number;
  review_count: number;
}

export function awaitingSetup(person: PersonSummary) {
  return (
    person.readiness?.setup === false &&
    typeof person.readiness.confirmed_after_invite === "boolean"
  );
}

/** Extended authorized profile view for the selected person. */
export interface PersonDetails extends Omit<
  PersonSummary,
  "rating_average" | "review_count" | "readiness"
> {
  teaching_experience: string;
  teaching_minutes: number | null;
  cv?: {
    id: string;
    current_version_id: string;
    name: string;
  } | null;
}

/** Own additional experience, language, country and label fields. */
export interface ProfileDetails {
  country: string;
  languages: string[];
  teaching_experience: string;
  teaching_minutes: number | null;
  labels: string[];
}

/** Permitted teaching history with an explicit course-opening capability. */
export interface TaughtCourse {
  can_open: boolean;
  course_run_id: string;
  title: string;
  time_zone: string;
  starts_at: string;
  ends_at: string;
  state: "upcoming" | "current" | "past";
  topic_ids: string[];
}

/** Authorized course review with edit/withdrawal state. */
export interface CourseReview {
  id: string;
  course_run_id: string;
  course_title: string;
  rating: number;
  comment: string;
  version: number;
  created_at: string;
  updated_at: string;
  mine: boolean;
  reviewer_label: "self" | "participant";
  reviewer_id: string | null;
}

/** Server-confirmed reviewable course/lecturer relationship and any existing own review. */
export interface ReviewableCourse {
  course_run_id: string;
  title: string;
  lecturer_id: string;
  lecturer_name: string;
  ends_at: string;
  review: {
    id: string;
    rating: number;
    comment: string;
    version: number;
    hidden: boolean;
    moderation_reason: string;
    deleted: boolean;
  } | null;
}

/** Read the permitted directory by search and topic with actor-scoped caching. */
export const peopleDirectoryQuery = (
  actor: string,
  search: string,
  topic: string,
) =>
  queryOptions({
    queryKey: ["people-directory", actor, search, topic],
    gcTime: 0,
    queryFn: async ({ signal }) => {
      const { data, error } = await db()
        .rpc("people_directory", {
          p_search: search,
          p_label: "",
          p_topic_id: topic || null,
        })
        .abortSignal(signal);
      if (error) throw error;
      return data as PersonSummary[];
    },
  });
/** Read the authorized target profile; actor partitions caches while the server checks target visibility. */
export const personQuery = (actor: string, target: string) =>
  queryOptions({
    queryKey: ["person", actor, target],
    queryFn: async ({ signal }) => {
      const profile = await profileRead<PersonDetails>(
        "person_profile",
        target,
        signal,
      );
      if (profile?.id !== target.toLowerCase())
        throw new Error("invalid_person_profile");
      return profile;
    },
    ...profileReadPolicy,
  });
/** Read only the selected person's teaching history permitted for the caller. */
export const profileCoursesQuery = (actor: string, target: string) =>
  queryOptions({
    queryKey: ["profile-courses", actor, target],
    queryFn: ({ signal }) =>
      profileRead<TaughtCourse[]>("profile_courses", target, signal),
    ...profileReadPolicy,
  });
/** Read visible reviews without exposing private course relationships. */
export const reviewsQuery = (actor: string, target: string) =>
  queryOptions({
    queryKey: ["lecturer-reviews", actor, target],
    queryFn: ({ signal }) =>
      profileRead<CourseReview[]>("lecturer_reviews", target, signal),
    ...profileReadPolicy,
  });

/** Split comma lists, bound count/length and reject controls before saving own profile labels. */
export function labelText(value: string, maximum = 20, length = 40): string[] {
  const values = value
    .split(",")
    .map((v) => v.trim())
    .filter(Boolean);
  if (
    values.length > maximum ||
    values.some((v) => v.length > length || /[\p{Cc}]/u.test(v))
  )
    throw new Error("invalid_labels");
  return [...new Map(values.map((v) => [v.toLocaleLowerCase(), v])).values()];
}
