/**
 * Own country, language, experience and label fields. Keep drafts local, confirm saves only
 * after server success and retain the backend's publication projections.
 */
import { callRpc } from "../../lib/rpc";
import { useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { useAuth } from "../auth/auth-context";
import { requireOnline, useOnline } from "../../lib/online";
import { Button } from "../../components/ui/button";
import { ErrorState, Field, Loading, Notice } from "../../components/common";
import { labelText, type ProfileDetails } from "./api";
import { LuminoviaTeachingTime } from "./luminovia-teaching-time";
import "./i18n";
import "./people.css";

/** Save own additional profile drafts and invalidate the affected projections. */
function DetailsForm({ details }: { details: ProfileDetails }) {
  const { t } = useTranslation("people");
  const online = useOnline();
  const client = useQueryClient();
  const [country, setCountry] = useState(details.country);
  const [languages, setLanguages] = useState(details.languages.join(", "));
  const numericExperience = /^\d{1,2}$/.test(
    details.teaching_experience.trim(),
  );
  const [experience, setExperience] = useState(
    numericExperience ? details.teaching_experience.trim() : "",
  );
  const [invalid, setInvalid] = useState(false);
  const mutation = useMutation({
    mutationFn: async (validatedLanguages: string[]) => {
      requireOnline();
      const payload = {
        country,
        languages: validatedLanguages,
        labels: details.labels,
        teaching_experience: numericExperience
          ? experience
          : experience || details.teaching_experience,
      };
      await callRpc("save_profile_details", { p_payload: payload });
    },
    onSuccess: async () => {
      await Promise.all([
        client.invalidateQueries({ queryKey: ["own-profile-details"] }),
        client.invalidateQueries({ queryKey: ["people-directory"] }),
        client.invalidateQueries({ queryKey: ["person"] }),
      ]);
    },
  });
  return (
    <form
      className="panel profile-form"
      onSubmit={(e) => {
        e.preventDefault();
        setInvalid(false);
        try {
          mutation.mutate(labelText(languages, 15, 50));
        } catch {
          setInvalid(true);
        }
      }}
    >
      <h2>{t("details")}</h2>
      <p>{t("detailsHelp")}</p>
      <LuminoviaTeachingTime minutes={details.teaching_minutes} />
      <Field id="profile-country" label={t("country")}>
        <input
          id="profile-country"
          autoComplete="country-name"
          maxLength={100}
          value={country}
          onChange={(e) => setCountry(e.target.value)}
        />
      </Field>
      <Field id="profile-languages" label={t("languages")}>
        <input
          id="profile-languages"
          maxLength={780}
          value={languages}
          onChange={(e) => setLanguages(e.target.value)}
        />
      </Field>
      <Field id="profile-experience" label={t("experience")}>
        <input
          id="profile-experience"
          type="number"
          min={0}
          max={99}
          step={1}
          value={experience}
          onChange={(e) => setExperience(e.target.value)}
        />
      </Field>
      {!numericExperience && details.teaching_experience && (
        <p className="muted">
          {t("previousExperience")}: {details.teaching_experience}
        </p>
      )}
      <Button disabled={!online || mutation.isPending}>
        {t(mutation.isPending ? "pending" : "save")}
      </Button>
      {mutation.isSuccess && <Notice>{t("saved")}</Notice>}
      {(mutation.isError || invalid) && (
        <Notice kind="error">{t("error")}</Notice>
      )}
    </form>
  );
}

/** Read own private details before opening the experience/country/language/label form. */
export function OwnProfileDetails() {
  const { session } = useAuth();
  const query = useQuery({
    queryKey: ["own-profile-details", session!.user.id],
    queryFn: () => callRpc<ProfileDetails>("own_profile_details"),
  });
  return (
    <div className="people-profile-extra">
      {query.isPending ? (
        <Loading />
      ) : query.isError ? (
        <ErrorState retry={() => void query.refetch()} />
      ) : (
        <DetailsForm details={query.data} />
      )}
    </div>
  );
}
