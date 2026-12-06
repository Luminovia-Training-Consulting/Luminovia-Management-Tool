/** Edit course defaults and per-session changes under the existing workspace authority. */
import { useId, useState, type FormEvent, type ReactNode } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { z } from "zod";
import { ErrorState, Field, Loading, Notice } from "../../components/common";
import { Button } from "../../components/ui/button";
import { dateTime } from "../../lib/dates";
import { db } from "../../lib/supabase";
import { requireOnline, useOnline } from "../../lib/online";
import {
  deliveryMode,
  deliveryModes,
  deliveryView,
  meetingPlatforms,
  venueSchema,
  type DeliveryConfig,
  type Venue,
} from "./delivery-schema";
import { VenueDirectory } from "./venues";
import "./delivery-i18n";
import "./delivery.css";

type DeliveryView = z.infer<typeof deliveryView>;
type CourseProps = {
  course: string;
  zone: string;
  actor: string;
  allowEdit: boolean;
};
const platforms: Record<(typeof meetingPlatforms)[number], string> = {
  teams: "Microsoft Teams",
  zoom: "Zoom",
  meet: "Google Meet",
  webex: "Webex",
  other: "HTTPS",
  company: "",
};

function configInput({ venue, ...config }: DeliveryConfig) {
  void venue;
  return config;
}

function DeliveryFields({
  value,
  venues,
  inherit,
  disabled,
  change,
}: {
  value: DeliveryConfig;
  venues: Venue[];
  inherit: boolean;
  disabled: boolean;
  change: (value: DeliveryConfig) => void;
}) {
  const id = useId();
  const { t } = useTranslation("trainingDelivery");
  const selectedVenue = venues.find(({ id }) => id === value.venue_id);
  return (
    <div className="training-delivery-grid">
      <Field id={`${id}-mode`} label={t("mode")}>
        <select
          id={`${id}-mode`}
          disabled={disabled}
          value={value.mode ?? ""}
          onChange={(event) => {
            const mode = deliveryMode.safeParse(event.currentTarget.value).data;
            change({ ...value, mode });
          }}
        >
          {inherit && <option value="">{t("inherit")}</option>}
          {deliveryModes.map((mode) => (
            <option key={mode} value={mode}>
              {t(mode)}
            </option>
          ))}
        </select>
      </Field>
      <Field id={`${id}-venue`} label={t("venue")}>
        <select
          id={`${id}-venue`}
          disabled={disabled}
          value={
            value.venue_id ?? (inherit && value.venue_id === null ? "none" : "")
          }
          onChange={(event) => {
            const id = event.currentTarget.value;
            change({
              ...value,
              venue_id:
                id === "none" ? null : id || (inherit ? undefined : null),
            });
          }}
        >
          <option value="">{t(inherit ? "inherit" : "noVenue")}</option>
          {inherit && <option value="none">{t("noVenue")}</option>}
          {value.venue_id && (!selectedVenue || selectedVenue.archived_at) && (
            <option value={value.venue_id}>
              {value.venue?.name ?? t("historicVenue")}
            </option>
          )}
          {venues
            .filter(({ archived_at }) => !archived_at)
            .map(({ id, details }) => (
              <option key={id} value={id}>
                {[details.name, details.city, details.room]
                  .filter(Boolean)
                  .join(" · ")}
              </option>
            ))}
        </select>
      </Field>
      <Field id={`${id}-platform`} label={t("meeting_platform")}>
        <select
          id={`${id}-platform`}
          disabled={disabled}
          value={value.meeting_platform ?? ""}
          onChange={(event) => {
            const platform = event.currentTarget
              .value as DeliveryConfig["meeting_platform"];
            change({
              ...value,
              meeting_platform: platform || (inherit ? undefined : null),
            });
          }}
        >
          <option value="">{t(inherit ? "inherit" : "choose")}</option>
          {meetingPlatforms
            .filter((platform) => platform !== "company")
            .map((platform) => (
              <option key={platform} value={platform}>
                {platforms[platform]}
              </option>
            ))}
        </select>
      </Field>
      {(
        [
          "meeting_url",
          "meeting_id",
          "meeting_access",
          "teaching_instructions",
        ] as const
      ).map((field) => (
        <Field id={`${id}-${field}`} key={field} label={t(field)}>
          <input
            id={`${id}-${field}`}
            maxLength={2000}
            disabled={disabled}
            type={field === "meeting_url" ? "url" : "text"}
            placeholder={inherit ? t("inherit") : undefined}
            value={value[field] ?? ""}
            onChange={(event) =>
              change({
                ...value,
                [field]:
                  event.currentTarget.value || (inherit ? undefined : null),
              })
            }
          />
        </Field>
      ))}
    </div>
  );
}

function DeliveryEditor({
  actor,
  course,
  zone,
  data,
  venues,
  onSaved,
}: CourseProps & { data: DeliveryView; venues: Venue[]; onSaved: () => void }) {
  const { t, i18n } = useTranslation("trainingDelivery");
  const online = useOnline();
  const cache = useQueryClient();
  const [defaults, setDefaults] = useState<DeliveryConfig>(() => {
    const preferred = venues.find(
      ({ is_default, archived_at }) => is_default && !archived_at,
    );
    return {
      ...data.defaults,
      ...(data.revision === 0 && preferred ? { venue_id: preferred.id } : {}),
    };
  });
  const [enabled, setEnabled] = useState(data.overrides_enabled);
  const [changes, setChanges] = useState<Record<string, DeliveryConfig | null>>(
    {},
  );
  const modes = new Set(
    data.sessions.map(
      (slot) =>
        (enabled
          ? (changes[slot.id] === undefined ? slot.override : changes[slot.id])
              ?.mode
          : undefined) ?? defaults.mode,
    ),
  );
  const mode =
    modes.size > 1
      ? "mixed"
      : (modes.values().next().value ?? defaults.mode ?? "online");
  const save = useMutation({
    mutationFn: async () => {
      requireOnline();
      const { data: receipt, error } = await db().rpc(
        "save_training_delivery",
        {
          p_course_run_id: course,
          p_expected_revision: data.revision,
          p_payload: {
            defaults: configInput(defaults),
            overrides_enabled: enabled,
            overrides: Object.fromEntries(
              Object.entries(changes).map(([id, value]) => [
                id,
                value ? configInput(value) : null,
              ]),
            ),
          },
        },
      );
      if (error) throw error;
      return deliveryView.parse(receipt);
    },
    onSuccess: (receipt) => {
      cache.setQueryData(["training-delivery", actor, course], receipt);
      void cache.invalidateQueries({ queryKey: ["readiness", actor] });
      onSaved();
    },
  });
  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (online && !save.isPending) save.mutate();
  }
  return (
    <form className="stack" onSubmit={submit}>
      <p>
        <strong>{t(mode)}</strong>
      </p>
      <fieldset>
        <legend>{t("courseDefault")}</legend>
        <DeliveryFields
          value={defaults}
          venues={venues}
          inherit={false}
          disabled={save.isPending}
          change={setDefaults}
        />
      </fieldset>
      <label className="checkbox-label">
        <input
          type="checkbox"
          checked={enabled}
          disabled={save.isPending}
          onChange={(event) => setEnabled(event.currentTarget.checked)}
        />
        {t("individual")}
      </label>
      {!enabled && data.sessions.some(({ override }) => override) && (
        <p className="muted">{t("retained")}</p>
      )}
      {enabled &&
        data.sessions.map((slot) => {
          const current =
            changes[slot.id] === undefined ? slot.override : changes[slot.id];
          return (
            <details className="training-delivery-session" key={slot.id}>
              <summary>
                {dateTime(slot.starts_at, i18n.language, zone)} ·{" "}
                {t(current?.mode ?? defaults.mode ?? "online")}
              </summary>
              <DeliveryFields
                value={current ?? {}}
                venues={venues}
                inherit
                disabled={save.isPending}
                change={(value) =>
                  setChanges((previous) => ({ ...previous, [slot.id]: value }))
                }
              />
              {current && (
                <Button
                  type="button"
                  variant="secondary"
                  size="sm"
                  disabled={save.isPending}
                  onClick={() =>
                    setChanges((previous) => ({ ...previous, [slot.id]: null }))
                  }
                >
                  {t("reset")}
                </Button>
              )}
            </details>
          );
        })}
      {save.isError && <Notice kind="error">{t("error")}</Notice>}
      <div className="form-actions">
        <Button type="submit" disabled={!online || save.isPending}>
          {t("save")}
        </Button>
        {save.isError && (
          <Button
            type="button"
            variant="secondary"
            onClick={() =>
              void cache.resetQueries({
                queryKey: ["training-delivery", actor, course],
              })
            }
          >
            {t("refresh")}
          </Button>
        )}
      </div>
    </form>
  );
}

/** Render the authorised location and join information inside the existing session timeline. */
function DeliveryFacts({ effective }: { effective: DeliveryConfig }) {
  const { t } = useTranslation("trainingDelivery");
  const venue = effective.venue;
  const room =
    venue &&
    [venue.name, venue.building, venue.floor, venue.room]
      .filter(Boolean)
      .join(" · ");
  const address = [
    venue?.street &&
      [venue.street, venue.house_number].filter(Boolean).join(" "),
    venue?.address_line,
    [venue?.postal_code, venue?.city].filter(Boolean).join(" "),
    venue?.region,
    venue?.country,
  ]
    .filter(Boolean)
    .join(", ");
  return (
    <div className="training-session-facts">
      {effective.mode && <span>{t(effective.mode)}</span>}
      {room && <span>{room}</span>}
      {address && (
        <a
          href={`https://www.openstreetmap.org/search?query=${encodeURIComponent(address)}`}
          target="_blank"
          rel="noreferrer"
        >
          {address}
        </a>
      )}
      {effective.meeting_platform === "company" && (
        <span>{t("companyPlatform")}</span>
      )}
      {effective.meeting_url?.startsWith("https://") && (
        <a href={effective.meeting_url} target="_blank" rel="noreferrer">
          {effective.meeting_platform &&
          effective.meeting_platform !== "company"
            ? platforms[effective.meeting_platform]
            : t("meeting_url")}
        </a>
      )}
      {effective.meeting_id && (
        <span>
          {t("meeting_id")} · {effective.meeting_id}
        </span>
      )}
      {effective.meeting_access && <span>{effective.meeting_access}</span>}
      {effective.teaching_instructions && (
        <span>{effective.teaching_instructions}</span>
      )}
      {venue &&
        (
          [
            "reception",
            "access",
            "parking",
            "transport",
            "accessibility",
            "equipment",
          ] as const
        ).map(
          (key) =>
            venue[key] && (
              <span key={key}>
                {t(key)} · {venue[key]}
              </span>
            ),
        )}
    </div>
  );
}

/** Combine read-only delivery facts with the schedule and load editing on demand. */
export default function StructuredDelivery({
  renderSchedule,
  ...props
}: CourseProps & {
  renderSchedule: (sessionDetails?: (id: string) => ReactNode) => ReactNode;
}) {
  const { actor, course, zone, allowEdit } = props;
  const { t } = useTranslation("trainingDelivery");
  const [editing, setEditing] = useState(false);
  const [saved, setSaved] = useState(false);
  const online = useOnline();

  const query = useQuery({
    queryKey: ["training-delivery", actor, course],
    enabled: online,
    retry: false,
    queryFn: async ({ signal }) => {
      const { data, error } = await db()
        .rpc("training_delivery_view", { p_course_run_id: course })
        .abortSignal(signal);
      if (error) throw error;
      return deliveryView.nullable().parse(data ?? null);
    },
  });
  const data = online && query.isSuccess ? query.data : null;
  const organisation = data?.organisation_id;
  const canEdit = allowEdit && data?.can_edit === true;
  const directory = useQuery({
    queryKey: ["training-venues", actor, organisation],
    enabled: Boolean(canEdit && editing && organisation),
    retry: false,
    queryFn: async ({ signal }) => {
      const { data, error } = await db()
        .rpc("training_venue_directory", { p_organisation_id: organisation! })
        .abortSignal(signal);
      if (error) throw error;
      return z.array(venueSchema).parse(data);
    },
  });
  const effective = new Map(
    data?.sessions.map((session) => [session.id, session.effective]),
  );
  const venues = directory.data ?? [];
  return (
    <>
      {renderSchedule((id) => {
        const session = effective.get(id);
        return session ? <DeliveryFacts effective={session} /> : null;
      })}
      {query.isError && <ErrorState retry={() => void query.refetch()} />}
      {saved && <Notice kind="success">{t("saved")}</Notice>}
      {canEdit && data && (
        <details
          className="training-delivery-disclosure"
          onToggle={(event) => setEditing(event.currentTarget.open)}
        >
          <summary>{t("editScheduleDelivery")}</summary>
          {editing && (
            <div className="stack">
              {organisation && directory.isPending ? (
                <Loading />
              ) : (
                <DeliveryEditor
                  {...props}
                  key={data.revision}
                  data={data}
                  venues={venues}
                  onSaved={() => setSaved(true)}
                />
              )}
              {organisation &&
                (directory.isError ? (
                  <ErrorState retry={() => void directory.refetch()} />
                ) : (
                  directory.isSuccess && (
                    <VenueDirectory
                      actor={actor}
                      organisation={organisation}
                      zone={zone}
                      venues={venues}
                    />
                  )
                ))}
            </div>
          )}
        </details>
      )}
    </>
  );
}
