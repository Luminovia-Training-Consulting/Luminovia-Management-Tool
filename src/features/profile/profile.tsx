import { isGuestOnly, isParticipantOnly } from "../auth/guest-navigation";
/**
 * Own profile fields, time zone and expertise with evidence/avatar controls.
 * Self-declared expertise is separate from management verification; the own
 * qualification card follows the current role gate and server permissions.
 */
import { biography } from "./biography";
import "./profile-layout.css";
import { OwnQualificationEvidence } from "../qualifications/evidence";
import { selectableTopics } from "../taxonomy/selection";
import "../taxonomy/i18n";
import { AvatarEditor } from "./avatar";
import { OwnContactVisibility } from "./contact-visibility";

import { OwnTopicVisibility } from "./topic-visibility";
import { OwnQualificationPassport } from "../qualifications/passport";
import { PersonRatingButton } from "../people/person-rating";
import { OwnProfileDetails } from "../people/profile-details";
import { DisplayNameEditor } from "./display-name-editor";
import { AccountSettings } from "./account-settings";
import { ProfileLanguage } from "./profile-language";
import { ProfileEvidence } from "../files/profile-evidence";
import { lazy, Suspense, useRef, useState, type Ref } from "react";
import { Link } from "react-router-dom";
import { useForm } from "react-hook-form";
import { z } from "zod";
import { zodResolver } from "@hookform/resolvers/zod";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { useAuth } from "../auth/auth-context";
import { db } from "../../lib/supabase";
import {
  expertiseQuery,
  permissionsQuery,
  profileQuery,
  topicsQuery,
  userRolesQuery,
} from "../../lib/queries";
import type { Profile } from "../../lib/types";
import { validZone } from "../../lib/dates";
import { TimeZoneOptions } from "../../components/time-zone-options";
import { requireOnline, useOnline } from "../../lib/online";
import { hasTeachingRole } from "../auth/internal-capabilities";
import { portalInternalEdition } from "../../lib/installation-brand";
import { Button } from "../../components/ui/button";
import {
  ErrorState,
  Field,
  Loading,
  Notice,
  PageHeading,
} from "../../components/common";

const ProfileOutlook = lazy(() =>
  import("../analytics/profile-outlook").then(({ ProfileOutlook }) => ({
    default: ProfileOutlook,
  })),
);
const ProfileContract = lazy(() =>
  import("../commercial/contracts").then(({ ProfileContract }) => ({
    default: ProfileContract,
  })),
);
const ProfileCompanyContracts = lazy(() =>
  import("./company-contracts").then(({ ProfileCompanyContracts }) => ({
    default: ProfileCompanyContracts,
  })),
);

/** Validate form input locally; the server independently enforces permissions, references and business-state constraints. */
const schema = z.object({
  display_name: z.string().trim().min(1).max(120),
  bio_de: z.string().max(4000),
  phone: z.string().max(50),
  time_zone: z.string().refine(validZone),
});

type ProfileFields = z.infer<typeof schema>;
type ProfilePatch = Partial<ProfileFields & { bio_en: string }>;

function editableProfile(
  profile: Pick<Profile, keyof ProfilePatch>,
): ProfileFields {
  return {
    display_name: profile.display_name,
    bio_de: biography(profile),
    phone: profile.phone ?? "",
    time_zone: profile.time_zone,
  };
}

/** Validate own profile fields and expose the heading as a focus target for the page shortcut. */
function ProfileForm({
  profile,
  headingRef,
}: {
  profile: Profile;
  headingRef?: Ref<HTMLHeadingElement>;
}) {
  const { t } = useTranslation();
  const online = useOnline();
  const client = useQueryClient();
  const [done, setDone] = useState(false);
  const {
    register,
    handleSubmit,
    reset,
    formState: { errors, dirtyFields },
  } = useForm<ProfileFields>({
    resolver: zodResolver(schema),
    values: editableProfile(profile),
    resetOptions: { keepDirtyValues: true },
  });
  const mutation = useMutation({
    mutationFn: async (patch: ProfilePatch) => {
      requireOnline();
      const { data, error } = await db().rpc("save_account_profile", {
        p_payload: patch,
      });
      if (error) throw error;
      const saved = data?.profile;
      if (saved?.id !== profile.id) throw new Error("not_saved");
      // The account envelope contains private data. Cache only the same
      // editable fields as the profile query, never roles or contact email.
      const fields: Pick<Profile, keyof ProfilePatch> = {
        display_name: saved.display_name,
        bio_de: saved.bio_de,
        bio_en: saved.bio_en,
        phone: saved.phone,
        time_zone: saved.time_zone,
      };
      return fields;
    },
    onSuccess: async (saved) => {
      reset(editableProfile(saved));
      client.setQueryData<Profile | null>(
        profileQuery(profile.id).queryKey,
        (current) => (current ? { ...current, ...saved } : current),
      );
      await Promise.all([
        client.invalidateQueries({ queryKey: ["profile", profile.id] }),
        client.invalidateQueries({
          queryKey: ["contact-visibility", profile.id],
        }),
      ]);
      setDone(true);
    },
  });
  return (
    <form
      className="panel profile-form"
      noValidate
      onSubmit={handleSubmit((values) => {
        if (mutation.isPending || !online) return;
        const patch: ProfilePatch = {};
        for (const field of schema.keyof().options) {
          if (dirtyFields[field]) patch[field] = values[field];
        }
        if (!Object.keys(patch).length) return;
        // Keep both legacy readers in sync only after an explicit biography edit.
        if (dirtyFields.bio_de) patch.bio_en = values.bio_de;
        setDone(false);
        mutation.mutate(patch);
      })}
    >
      <h2 ref={headingRef} tabIndex={headingRef ? -1 : undefined}>
        {t("profile")}
      </h2>
      <fieldset className="profile-form-fields" disabled={mutation.isPending}>
        <Field
          id="display-name"
          label={t("displayName")}
          error={Boolean(errors.display_name)}
        >
          <input
            id="display-name"
            autoComplete="name"
            {...register("display_name")}
            aria-invalid={Boolean(errors.display_name)}
          />
        </Field>
        <Field id="phone" label={t("phone")} error={Boolean(errors.phone)}>
          <input
            id="phone"
            type="tel"
            autoComplete="tel"
            {...register("phone")}
          />
        </Field>
        <Field
          id="profile-zone"
          label={t("timezone")}
          hint={t("profileTimeZoneHint")}
          error={Boolean(errors.time_zone)}
        >
          <select {...register("time_zone")}>
            <option value="" disabled>
              {t("chooseTimeZone")}
            </option>
            <TimeZoneOptions current={profile.time_zone} />
          </select>
        </Field>
        <Field
          id="biography"
          label={t("biography")}
          error={Boolean(errors.bio_de)}
        >
          <textarea
            id="biography"
            rows={5}
            maxLength={4000}
            {...register("bio_de")}
          />
        </Field>
      </fieldset>
      <Button disabled={!online || mutation.isPending}>
        {t(mutation.isPending ? "saving" : "saveProfile")}
      </Button>
      {done && <Notice>{t("saved")}</Notice>}
      {mutation.isError && <Notice kind="error">{t("error")}</Notice>}
    </form>
  );
}

// Stable IDs seeded by the teaching subject areas migration.
const teachingSubjects = new Set([
  "fbb0c720-bcdf-4c96-aac4-16931325ba01",
  "fbb0c720-bcdf-4c96-aac4-16931325ba02",
  "fbb0c720-bcdf-4c96-aac4-16931325ba03",
]);
const isTeachingSubject = (id: string) => teachingSubjects.has(id);

/** Combine own profile, expertise, evidence and avatar under the current session. */
const TeachingMatchingPreferences = lazy(() =>
  import("../jobs/matching-preferences").then(
    ({ TeachingMatchingPreferences }) => ({
      default: TeachingMatchingPreferences,
    }),
  ),
);

export function ProfilePage() {
  const { t, i18n } = useTranslation();
  const formHeading = useRef<HTMLHeadingElement>(null);
  const { session } = useAuth();
  const online = useOnline();
  const client = useQueryClient();
  const profile = useQuery(profileQuery(session!.user.id));
  const roles = useQuery(userRolesQuery(session!.user.id));
  const guestOnly = isGuestOnly(roles.data);
  const participantOnly = isParticipantOnly(roles.data);
  const operational = roles.isSuccess && !guestOnly && !participantOnly;
  const topics = useQuery({ ...topicsQuery, enabled: operational });
  const expertise = useQuery({
    ...expertiseQuery(session!.user.id),
    enabled: operational,
  });
  const permissions = useQuery({
    ...permissionsQuery(session!.user.id),
    enabled: operational,
  });
  const edit = useMutation({
    mutationFn: async ({ topic, add }: { topic: string; add: boolean }) => {
      requireOnline();
      const { error } = await db().rpc("save_own_expertise", {
        p_topic_id: topic,
        p_selected: add,
      });
      if (!error) return;
      // Only a definitive missing-function response from an older PostgREST
      // installation permits its original table write. Never retry an
      // uncertain commit, a conflict, an authorization error or a timeout.
      if (
        import.meta.env.PORTAL_STORAGE_ONLY ||
        error.code !== "PGRST202" ||
        !error.message.includes("save_own_expertise")
      )
        throw error;
      const result = add
        ? await db()
            .from("lecturer_topics")
            .insert({ user_id: session!.user.id, topic_id: topic })
        : await db()
            .from("lecturer_topics")
            .delete()
            .eq("user_id", session!.user.id)
            .eq("topic_id", topic);
      if (result.error) throw result.error;
    },
    onSuccess: async () => {
      await Promise.all([
        client.invalidateQueries({ queryKey: ["expertise", session!.user.id] }),
        client.invalidateQueries({ queryKey: ["jobs"] }),
      ]);
    },
  });
  if (
    profile.isPending ||
    roles.isPending ||
    (operational && (topics.isPending || expertise.isPending))
  )
    return <Loading />;
  if (
    profile.isError ||
    roles.isError ||
    (operational && (topics.isError || expertise.isError))
  )
    return (
      <ErrorState
        retry={() => {
          void profile.refetch();
          void roles.refetch();
          if (operational) {
            void topics.refetch();
            void expertise.refetch();
          }
        }}
      />
    );
  if (!profile.data) return <Notice kind="error">{t("profileMissing")}</Notice>;
  if (guestOnly || participantOnly)
    return (
      <>
        <PageHeading title={t("profile")} description={session!.user.email} />
        {participantOnly && (
          <div className="page-actions">
            <PersonRatingButton
              actor={session!.user.id}
              person={session!.user.id}
            />
          </div>
        )}
        <p className="public-user-id">
          <strong>{t("luminoviaUserId")}:</strong>{" "}
          <code>{profile.data.luminovia_user_id}</code>
        </p>
        <div className="section-stack profile-sections">
          {guestOnly && (
            <>
              <section className="panel" aria-labelledby="guest-account-access">
                <h2 id="guest-account-access">{t("guestAccountAccess")}</h2>
                <p>{t("guestAccountAccessHelp")}</p>
                <div className="form-actions">
                  <Button asChild variant="secondary">
                    <Link to="/settings">{t("personalSettings")}</Link>
                  </Button>
                  <Button asChild variant="secondary">
                    <Link to="/help?topic=profile">{t("helpSupport")}</Link>
                  </Button>
                </div>
              </section>
              <ProfileForm profile={profile.data} />
            </>
          )}
          {participantOnly && (
            <DisplayNameEditor
              key={`name:${session!.user.id}`}
              initial={profile.data.display_name}
              save={async (display_name) => {
                const { error } = await db().rpc("save_profile_display_name", {
                  p_display_name: display_name,
                });
                if (error) throw error;
                await client.invalidateQueries({
                  queryKey: ["profile", session!.user.id],
                });
              }}
            />
          )}
          <div className="profile-account-grid">
            <ProfileLanguage
              key={session!.user.id}
              actor={session!.user.id}
              locale={profile.data.locale}
            />
            <AccountSettings email={session!.user.email ?? ""} />
          </div>
        </div>
        {participantOnly && (
          <Link className="text-link" to="/api">
            {i18n.language.startsWith("de")
              ? "API & Integrationen"
              : "API & integrations"}
          </Link>
        )}
      </>
    );
  const selectedTopicIds = new Set(
    expertise.data?.map(({ topic_id }) => topic_id),
  );
  return (
    <>
      <PageHeading
        title={t("profile")}
        description={session!.user.email}
        action={
          <div className="page-actions profile-heading-actions">
            <Button type="button" onClick={() => formHeading.current?.focus()}>
              {t("editProfile")}
            </Button>
            <Button asChild variant="secondary">
              <Link to={`/people/${session!.user.id}`}>{t("people:open")}</Link>
            </Button>
          </div>
        }
      />
      <p className="public-user-id">
        <strong>{t("luminoviaUserId")}:</strong>{" "}
        <code>{profile.data.luminovia_user_id}</code>
      </p>
      {portalInternalEdition && hasTeachingRole(roles.data) && (
        <nav className="profile-shortcuts" aria-label={t("profile")}>
          <Link className="text-link" to="/profile/contracts">
            {t("contracts")}
          </Link>
          <a className="text-link" href="#profile-expertise-heading">
            {t("expertise")}
          </a>
          <a className="text-link" href="#profile-documents">
            {t("files:cv")} · {t("files:certificate")}
          </a>
        </nav>
      )}
      <div className="section-stack profile-sections">
        <AvatarEditor name={profile.data.display_name} />
        {portalInternalEdition &&
          (hasTeachingRole(roles.data) ||
            permissions.data?.includes("contracts.read") ||
            permissions.data?.includes("contracts.manage")) && (
            <Suspense fallback={<Loading />}>
              <ProfileContract
                key={session!.user.id}
                actor={session!.user.id}
                zone={profile.data.time_zone}
                canUpload={hasTeachingRole(roles.data)}
              />
            </Suspense>
          )}
        {portalInternalEdition && roles.data?.includes("client") && (
          <Suspense fallback={<Loading />}>
            <ProfileCompanyContracts
              key={session!.user.id}
              actor={session!.user.id}
            />
          </Suspense>
        )}
        {portalInternalEdition && online && hasTeachingRole(roles.data) && (
          <Suspense fallback={<Loading />}>
            <ProfileOutlook
              key={session!.user.id}
              actor={session!.user.id}
              zone={profile.data.time_zone}
            />
          </Suspense>
        )}
        <div className="profile-account-grid">
          <ProfileLanguage
            key={session!.user.id}
            actor={session!.user.id}
            locale={profile.data.locale}
          />
          <AccountSettings email={session!.user.email ?? ""} />
        </div>
        <div className="profile-layout">
          <ProfileForm profile={profile.data} headingRef={formHeading} />
          <section className="panel profile-expertise">
            <h2 id="profile-expertise-heading">{t("expertise")}</h2>
            <p>{t("expertiseHelp")}</p>
            {permissions.data?.includes("taxonomy.manage") && (
              <Button asChild variant="secondary">
                <Link to="/topics">{t("manageExpertise")}</Link>
              </Button>
            )}
            <div
              className="expertise-list"
              role="region"
              aria-labelledby="profile-expertise-heading"
              tabIndex={0}
            >
              {selectableTopics(topics.data ?? [], [...selectedTopicIds])
                .sort(
                  (a, b) =>
                    Number(isTeachingSubject(b.id)) -
                    Number(isTeachingSubject(a.id)),
                )
                .map((topic) => {
                  const selected = selectedTopicIds.has(topic.id);
                  return (
                    <label className="expertise-option" key={topic.id}>
                      <input
                        type="checkbox"
                        checked={selected}
                        disabled={!online || edit.isPending}
                        onChange={(e) =>
                          edit.mutate({
                            topic: topic.id,
                            add: e.target.checked,
                          })
                        }
                      />
                      <span>
                        <strong>
                          {i18n.language.startsWith("de")
                            ? topic.label_de
                            : topic.label_en}
                          {topic.archived_at && (
                            <> ({t("taxonomy:archived")})</>
                          )}
                        </strong>
                        {selected && (
                          <small>{t("selfDeclaredExpertise")}</small>
                        )}
                      </span>
                    </label>
                  );
                })}
            </div>
            {edit.isError && <Notice kind="error">{t("error")}</Notice>}
          </section>
        </div>
        <div className="page-actions">
          <PersonRatingButton
            actor={session!.user.id}
            person={session!.user.id}
          />
        </div>
        <OwnProfileDetails />
        {portalInternalEdition && hasTeachingRole(roles.data) && (
          <Suspense fallback={null}>
            <TeachingMatchingPreferences actor={session!.user.id} />
          </Suspense>
        )}
        <div className="profile-privacy-grid">
          <OwnContactVisibility actor={session!.user.id} />
          <OwnTopicVisibility actor={session!.user.id} />
        </div>
        <OwnQualificationPassport
          key={`passport:${session!.user.id}`}
          actor={session!.user.id}
        />
        <div id="profile-documents" tabIndex={-1}>
          <ProfileEvidence ownerId={session!.user.id} />
        </div>
        <OwnQualificationEvidence
          key={`evidence:${session!.user.id}`}
          topics={selectableTopics(topics.data ?? [], [...selectedTopicIds])}
          assignment={{
            selected: selectedTopicIds,
            pending: edit.isPending,
            failed:
              edit.isError && edit.variables?.add
                ? edit.variables.topic
                : undefined,
            add: (topic) => edit.mutate({ topic, add: true }),
          }}
        />
      </div>
    </>
  );
}
