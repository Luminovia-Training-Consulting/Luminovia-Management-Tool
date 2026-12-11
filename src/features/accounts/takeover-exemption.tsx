/** Let an administrator update a single scoped exemption and wait for confirmation. */
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { useAuth } from "../auth/auth-context";
import { Button } from "../../components/ui/button";
import { ErrorState, Loading, Notice } from "../../components/common";
import { db } from "../../lib/supabase";
import { requireOnline, useOnline } from "../../lib/online";

export function TakeoverExemption({
  kind,
  id,
}: {
  kind: "lecturer" | "organisation";
  id: string;
}) {
  const { i18n } = useTranslation();
  const de = i18n.language.startsWith("de");
  const actor = useAuth().session!.user.id;
  const online = useOnline();
  const cache = useQueryClient();
  const key = ["takeover-exemption", actor, kind, id];
  const target = { p_kind: kind, p_id: id };
  const query = useQuery({
    queryKey: key,
    retry: false,
    queryFn: async () => {
      const { data, error } = await db().rpc("takeover_exemption", target);
      if (error) throw error;
      return data === true;
    },
  });
  const save = useMutation({
    mutationFn: async (exempt: boolean) => {
      requireOnline();
      if (!query.isSuccess) throw new Error("Missing current exemption");
      const { data, error } = await db().rpc("set_takeover_exemption", {
        ...target,
        p_exempt: exempt,
        p_expected: query.data,
      });
      if (error) throw error;
      return data === true;
    },
    onSuccess: async (exempt) => {
      cache.setQueryData(key, exempt);
      await cache.invalidateQueries({
        queryKey: ["manual-assignment-candidates"],
      });
    },
  });
  if (query.isPending) return <Loading />;
  if (query.isError) return <ErrorState retry={() => void query.refetch()} />;
  return (
    <div>
      <label className="checkbox-label">
        <input
          type="checkbox"
          checked={query.data}
          disabled={!online || save.isPending || save.isError}
          onChange={(event) => save.mutate(event.currentTarget.checked)}
        />
        {kind === "lecturer"
          ? de
            ? "Kursübernahme auch ohne Vertrag und Lebenslauf erlauben"
            : "Allow taking courses without a contract and CV"
          : de
            ? "Von Übernahmevoraussetzungen befreit"
            : "Exempt from assignment prerequisites"}
      </label>
      {kind === "lecturer" && (
        <p className="muted">
          {de
            ? "Gilt für dieses Konto bei der Kursannahme und Zuweisung. Termine und Zugriffsrechte werden weiterhin geprüft."
            : "Applies to this account for course claims and assignment. Schedule and access checks still apply."}
        </p>
      )}
      {save.isError && (
        <Notice kind="error">
          {de
            ? "Die Einstellung wurde nicht gespeichert."
            : "The setting was not saved."}
          <Button
            type="button"
            variant="secondary"
            onClick={async () => {
              const result = await query.refetch();
              if (result.isSuccess) save.reset();
            }}
          >
            {de ? "Neu laden" : "Reload"}
          </Button>
        </Notice>
      )}
    </div>
  );
}
