/** Download an authorised calendar window and apply a versioned batch of commands. */
import { useTransferDownload } from "../../components/use-transfer-download";
import type { Session } from "@supabase/supabase-js";
import { useId, useRef, useState } from "react";
import { Link } from "react-router-dom";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { DateTime } from "luxon";
import { Braces } from "lucide-react";
import { Field, Notice } from "../../components/common";
import { Button } from "../../components/ui/button";
import { Dialog } from "../../components/ui/dialog";
import { useOnline } from "../../lib/online";
import { refreshJobState } from "../jobs/lifecycle-api";
import { applyPlanningCalendar, readPlanningCalendar } from "./api";
import {
  calendarCommandsSchema,
  calendarSnapshotSchema,
  type JsonCalendarScope,
} from "./contracts";
import {
  calendarExample,
  downloadPlanningGuide,
  downloadPlanningJson,
  downloadPlanningSchema,
  readPlanningFile,
} from "./files";
import { PlanningError } from "./record-tool";
import "./i18n";
import "./planning.css";

const updateKeys = {
  personal: [
    "title",
    "description",
    "meeting_url",
    "starts_at",
    "ends_at",
    "time_zone",
  ],
  availability: [
    "kind",
    "notes",
    "share_with_management",
    "starts_at",
    "ends_at",
    "time_zone",
  ],
  global: [
    "title",
    "description",
    "link_url",
    "starts_at",
    "ends_at",
    "time_zone",
  ],
};

/** An exported snapshot can edit live entries without implying deletes or publication. */
function commandsFromSnapshot(
  snapshot: Awaited<ReturnType<typeof readPlanningCalendar>>,
) {
  const { scope } = snapshot;
  const operations = snapshot.items
    .filter(({ archived }) => archived !== true)
    .map((item) => ({
      action: "update",
      id: item.id,
      expected_version: item.version,
      values: Object.fromEntries(
        Object.entries(item).filter(
          ([key, value]) => value !== null && updateKeys[scope].includes(key),
        ),
      ),
    }));
  if (!operations.length) throw new Error("calendar_no_commands");
  if (operations.length > 100) throw new Error("calendar_too_many_commands");
  return calendarCommandsSchema.parse({
    format: "luminovia.calendar.commands",
    version: 1,
    scope,
    operations,
  });
}

type ToolProps = {
  session: Session;
  scopes: readonly JsonCalendarScope[];
  initialScope: JsonCalendarScope;
  zone: string;
  canManagePlatform?: boolean;
};

/** Use the display zone for chosen wall dates, including daylight-saving transitions. */
export function CalendarPlanningTool({
  session,
  scopes,
  initialScope,
  zone,
  canManagePlatform,
}: ToolProps) {
  const { t, i18n } = useTranslation("jsonPlanning");
  const prefix = useId();
  const client = useQueryClient();
  const online = useOnline();
  const [dialog, openDialog] = useState(false);
  const [trigger, setTrigger] = useState<HTMLButtonElement | null>(null);
  const [scope, setScope] = useState(initialScope);
  const [from, setFrom] = useState(
    () => DateTime.now().setZone(zone).startOf("month").toISODate() ?? "",
  );
  const [to, setTo] = useState(
    () => DateTime.now().setZone(zone).endOf("month").toISODate() ?? "",
  );
  const [text, setText] = useState("");
  const delivery = useTransferDownload();
  const [localError, setLocalError] = useState<unknown>();
  const request = useRef<{ payload: string; id: string } | undefined>(
    undefined,
  );
  const start = DateTime.fromISO(from, { zone });
  const end = DateTime.fromISO(to, { zone }).plus({ days: 1 });
  const validRange =
    start.isValid &&
    end.isValid &&
    end > start &&
    end.diff(start, "hours").hours <= 93 * 24;
  const download = useMutation({
    mutationFn: async (asCommands: boolean) => {
      if (!validRange) throw new Error("calendar_range_invalid");
      const snapshot = await readPlanningCalendar(
        session,
        scope,
        start.toUTC().toISO()!,
        end.toUTC().toISO()!,
      );
      const value = asCommands ? commandsFromSnapshot(snapshot) : snapshot;
      downloadPlanningJson(
        value,
        `luminovia-calendar-${scope}-${asCommands ? "commands" : "snapshot"}.json`,
      );
    },
    retry: false,
    gcTime: 0,
  });
  const apply = useMutation({
    mutationFn: (source: string) => {
      const input: unknown = JSON.parse(source);
      const snapshot = calendarSnapshotSchema.safeParse(input);
      const parsed = snapshot.success
        ? commandsFromSnapshot(snapshot.data)
        : calendarCommandsSchema.parse(input);
      if (!scopes.includes(parsed.scope)) throw new Error("record_identity");
      const payload = JSON.stringify(parsed);
      if (request.current?.payload !== payload)
        request.current = { payload, id: crypto.randomUUID() };
      return applyPlanningCalendar(session, parsed, request.current.id);
    },
    retry: false,
    gcTime: 0,
    onSuccess: async () => {
      setText("");
      await refreshJobState(client);
      await client.invalidateQueries({
        predicate: ({ queryKey }) => queryKey.includes(session.user.id),
      });
    },
  });
  const busy = download.isPending || apply.isPending;
  return (
    <>
      <Button
        ref={setTrigger}
        type="button"
        variant="secondary"
        aria-haspopup="dialog"
        onClick={() => {
          setScope(initialScope);
          setLocalError(undefined);
          setText("");
          apply.reset();
          download.reset();
          openDialog(true);
        }}
      >
        <Braces size={16} aria-hidden="true" />
        {t("calendarTitle")}
      </Button>
      <Dialog
        open={dialog}
        onOpenChange={openDialog}
        returnFocusTo={trigger}
        closeDisabled={busy}
        title={t("calendarTitle")}
        description={t("calendarHelp")}
        wide
      >
        <div className="json-planning">
          <div className="json-planning-fields">
            <Field id={`${prefix}-scope`} label={t("area")}>
              <select
                value={scope}
                disabled={busy}
                onChange={(event) => {
                  const next = scopes.find(
                    (item) => item === event.target.value,
                  );
                  if (next) setScope(next);
                }}
              >
                {scopes.map((item) => (
                  <option key={item} value={item}>
                    {t(item)}
                  </option>
                ))}
              </select>
            </Field>
            <Field id={`${prefix}-from`} label={t("from")}>
              <input
                type="date"
                value={from}
                disabled={busy}
                onChange={(event) => setFrom(event.target.value)}
              />
            </Field>
            <Field id={`${prefix}-to`} label={t("to")}>
              <input
                type="date"
                value={to}
                disabled={busy}
                onChange={(event) => setTo(event.target.value)}
              />
            </Field>
          </div>
          {!validRange && <Notice kind="error">{t("rangeInvalid")}</Notice>}
          <div className="json-planning-actions">
            <Button
              type="button"
              variant="secondary"
              disabled={!validRange || !online || busy}
              onClick={() => download.mutate(false)}
            >
              {t("download")}
            </Button>
            <Button
              type="button"
              variant="secondary"
              disabled={!validRange || !online || busy}
              onClick={() => download.mutate(true)}
            >
              {t("downloadCommands")}
            </Button>
            <Button
              type="button"
              variant="secondary"
              onClick={() =>
                delivery.run(() =>
                  downloadPlanningJson(
                    calendarExample(scope),
                    `luminovia-calendar-${scope}-beispiel.json`,
                  ),
                )
              }
            >
              {t("example")}
            </Button>
            <Button
              type="button"
              variant="secondary"
              onClick={() =>
                delivery.run(() => downloadPlanningSchema("calendar"))
              }
            >
              {t("schema")}
            </Button>
            <Button
              type="button"
              variant="ghost"
              onClick={() =>
                delivery.run(() =>
                  downloadPlanningGuide("calendar", i18n.language),
                )
              }
            >
              {t("guide")}
            </Button>
            {canManagePlatform && (
              <Button asChild variant="ghost">
                <Link to={`/admin/platform/json?kind=calendar_${scope}`}>
                  {i18n.t("adminPlatformJson")}
                </Link>
              </Button>
            )}
          </div>
          <Field id={`${prefix}-file`} label={t("choose")}>
            <input
              type="file"
              accept=".json,application/json"
              disabled={busy}
              onChange={(event) => {
                const file = event.target.files?.[0];
                event.target.value = "";
                if (file)
                  void readPlanningFile(file).then((value) => {
                    setLocalError(undefined);
                    setText(value);
                  }, setLocalError);
              }}
            />
          </Field>
          <Field
            id={`${prefix}-json`}
            label={t("editor")}
            hint={t("calendarFileHint")}
          >
            <textarea
              spellCheck={false}
              rows={8}
              value={text}
              disabled={busy}
              onChange={(event) => setText(event.target.value)}
            />
          </Field>
          {delivery.notice}
          <PlanningError
            stage={localError ? "preview" : apply.error ? "apply" : "export"}
            error={localError ?? apply.error ?? download.error}
          />
          {apply.isSuccess && (
            <Notice>
              {t("savedCalendar", { count: apply.data.results.length })}
            </Notice>
          )}
          <div className="json-planning-actions">
            <Button
              type="button"
              disabled={!text.trim() || !online || busy}
              onClick={() => apply.mutate(text)}
            >
              {t("apply")}
            </Button>
          </div>
        </div>
      </Dialog>
    </>
  );
}
