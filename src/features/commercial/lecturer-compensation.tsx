/** Administrators maintain future recipient-specific terms; accepted agreements remain snapshots. */
import { currencyCodes, type CurrencyCode } from "../../lib/currencies.ts";
import { useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { useAuth } from "../auth/auth-context";
import { permissionsQuery } from "../../lib/queries";
import { db } from "../../lib/supabase";
import { requireOnline, useOnline } from "../../lib/online";
import { Button } from "../../components/ui/button";
import { ErrorState, Field, Loading, Notice } from "../../components/common";

const maximumDailyRate = 999_999_999_999.99;

interface Compensation {
  mode: "percent" | "daily";
  percent: number;
  daily_rate: number;
  currency: CurrencyCode;
  version: number;
  is_customized: boolean;
}

/** Validate the same cent precision and upper bounds as the compensation RPC. */
function rate(value: string, maximum: number) {
  if (!/^(?:\d+(?:\.\d{0,2})?|\.\d{1,2})$/.test(value)) return null;
  const amount = Number(value);
  return amount <= maximum ? amount : null;
}

function Editor({
  userId,
  value,
  onSaved,
}: {
  userId: string;
  value: Compensation;
  onSaved: () => void;
}) {
  const { i18n } = useTranslation();
  const de = i18n.language.startsWith("de"),
    online = useOnline(),
    client = useQueryClient();
  const [mode, setMode] = useState(value.mode),
    [percent, setPercent] = useState(String(value.percent)),
    [daily, setDaily] = useState(String(value.daily_rate)),
    [currency, setCurrency] = useState(value.currency);
  const percentage = rate(percent, 100);
  const dailyRate = rate(daily, maximumDailyRate);
  const valid = mode === "percent" ? percentage !== null : dailyRate !== null;
  // A partial edit in the other mode must not block a valid displayed rate.
  const values = {
    p_percent: percentage ?? value.percent,
    p_daily_rate: dailyRate ?? value.daily_rate,
  };
  const save = useMutation({
    mutationFn: async () => {
      requireOnline();
      if (!valid) throw Error("Invalid compensation");
      const { data, error } = await db().rpc("save_lecturer_compensation", {
        p_user_id: userId,
        p_mode: mode,
        ...values,
        p_currency: currency,
        p_expected_version: value.version,
      });
      if (error) throw error;
      return data as Compensation;
    },
    onSuccess: async () => {
      onSaved();
      await client.invalidateQueries();
    },
  });
  return (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        if (online && valid && !save.isPending) save.mutate();
      }}
    >
      <p>
        {de
          ? "Das Honorar gilt für neue Auftragsübernahmen und Zuweisungen. Eine eigene Preisaufteilung im Auftrag hat Vorrang."
          : "This fee applies to future claims and assignments. A split configured for the assignment takes precedence."}
      </p>
      <p className="muted">
        {value.is_customized
          ? de
            ? "Für diese Lehrkraft gelten individuelle Konditionen."
            : "This lecturer has individual compensation terms."
          : de
            ? "Aktuell gilt der rollenabhängige Standard."
            : "The current role-based default applies."}
      </p>
      <div className="form-row">
        <Field
          id={`pay-mode-${userId}`}
          label={de ? "Honorarart" : "Compensation mode"}
        >
          <select
            id={`pay-mode-${userId}`}
            value={mode}
            disabled={save.isPending}
            onChange={(e) => setMode(e.target.value as Compensation["mode"])}
          >
            <option value="percent">
              {de ? "Prozentualer Anteil" : "Percentage share"}
            </option>
            <option value="daily">
              {de ? "Fester Tagessatz" : "Fixed daily rate"}
            </option>
          </select>
        </Field>
        {mode === "percent" ? (
          <Field
            id={`pay-percent-${userId}`}
            label={
              de
                ? "Anteil am Unternehmensbudget (%)"
                : "Share of company budget (%)"
            }
          >
            <input
              id={`pay-percent-${userId}`}
              type="number"
              min="0"
              max="100"
              step="0.01"
              required
              value={percent}
              disabled={save.isPending}
              onChange={(e) => setPercent(e.target.value)}
            />
          </Field>
        ) : (
          <>
            <Field
              id={`pay-daily-${userId}`}
              label={
                de
                  ? "Honorar pro Unterrichtstag"
                  : "Compensation per teaching day"
              }
            >
              <input
                id={`pay-daily-${userId}`}
                type="number"
                min="0"
                max={maximumDailyRate}
                step="0.01"
                required
                value={daily}
                disabled={save.isPending}
                onChange={(e) => setDaily(e.target.value)}
              />
            </Field>
            <Field
              id={`pay-currency-${userId}`}
              label={de ? "Währung" : "Currency"}
            >
              <select
                id={`pay-currency-${userId}`}
                value={currency}
                disabled={save.isPending}
                onChange={(e) =>
                  setCurrency(e.target.value as Compensation["currency"])
                }
              >
                {currencyCodes.map((code) => (
                  <option key={code} value={code}>
                    {code}
                  </option>
                ))}
              </select>
            </Field>
          </>
        )}
      </div>
      {mode === "daily" && (
        <p className="muted">
          {de
            ? "Der Tagessatz wird für jeden Unterrichtstag des gesamten Auftrags berechnet. Währung und Unternehmensbudget müssen dazu passen."
            : "The daily rate applies to each teaching day in the complete assignment. Currency and company budget must match."}
        </p>
      )}
      <Button disabled={!online || !valid || save.isPending}>
        {save.isPending
          ? de
            ? "Honorar wird gespeichert …"
            : "Saving compensation…"
          : de
            ? "Honorar speichern"
            : "Save compensation"}
      </Button>
      {save.isError && (
        <Notice kind="error">
          {de
            ? "Das Honorar wurde nicht gespeichert. Lade das Profil neu und prüfe die Angaben."
            : "Compensation was not saved. Reload the profile and check the values."}
        </Notice>
      )}
    </form>
  );
}

export function LecturerCompensation({ userId }: { userId: string }) {
  const [savedFor, setSavedFor] = useState<string | null>(null);
  const actor = useAuth().session!.user.id,
    { i18n } = useTranslation(),
    permissions = useQuery(permissionsQuery(actor));
  const allowed =
    permissions.isSuccess && permissions.data.includes("finance.gross.read");
  const query = useQuery({
    queryKey: ["lecturer-compensation", actor, userId],
    enabled: allowed,
    retry: false,
    queryFn: async () => {
      const { data, error } = await db().rpc("lecturer_compensation", {
        p_user_id: userId,
      });
      if (error) throw error;
      return data as Compensation;
    },
  });
  if (!allowed) return null;
  return (
    <section className="panel">
      <h2>
        {i18n.language.startsWith("de")
          ? "Dozentenhonorar"
          : "Lecturer compensation"}
      </h2>
      {query.isPending ? (
        <Loading />
      ) : query.isError ? (
        <ErrorState retry={() => void query.refetch()} />
      ) : (
        <Editor
          // Equal revisions on different cached profiles are independent drafts.
          key={`${actor}:${userId}:${query.data.version}`}
          userId={userId}
          value={query.data}
          onSaved={() => setSavedFor(userId)}
        />
      )}
      {savedFor === userId && (
        <Notice>
          {i18n.language.startsWith("de")
            ? "Honorar gespeichert."
            : "Compensation saved."}
        </Notice>
      )}
    </section>
  );
}
