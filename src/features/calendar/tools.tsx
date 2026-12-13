/** Keep calendar utilities in one place and retain in-progress forms when switching tools. */
import { DismissiblePanel } from "../../components/dismissible-panel";
import { type ReactNode, useId, useState } from "react";
import { useTranslation } from "react-i18next";
import { MoreActions } from "../../components/more-actions";
import { Button } from "../../components/ui/button";
import { CalendarColorPreferences } from "./calendar-colors";
import { CalendarDisplayZone } from "./display-zone";
import { CalendarExport } from "./export";
import { CalendarImport } from "./import";
import { OfflineSchedule } from "./offline";
import { CalendarSubscriptions } from "./subscriptions";

const panes = [
  "display",
  "subscription",
  "import",
  "export",
  "offline",
] as const;
type CalendarTool = (typeof panes)[number];

/** Load the selected utility on demand and keep the calendar's secondary controls out of its initial view. */
export function CalendarTools({
  actor,
  zone,
  profileZone,
  displayZone,
  showingCourses,
  jsonAction,
  onChangeZone,
  onToggleCourses,
}: {
  actor: string;
  zone: string;
  profileZone: string;
  displayZone: string;
  showingCourses: boolean;
  jsonAction?: ReactNode;
  onChangeZone: (zone: string) => void;
  onToggleCourses: () => void;
}) {
  const { t } = useTranslation(["translation", "calendarFilter"]);
  const id = useId();
  const [open, setOpen] = useState(false);
  const [used, setUsed] = useState(false);
  const [selected, setSelected] = useState<CalendarTool>("display");
  const [visited, setVisited] = useState<CalendarTool[]>(["display"]);
  const labels = {
    display: t("calendarFilter:displayTool"),
    subscription: t("calendarSubscriptions:title"),
    import: t("calendarImport:title"),
    export: t("calendarExport:title"),
    offline: t("calendarSubscriptions:offlineTitle"),
  };
  const content = {
    display: (
      <>
        <CalendarDisplayZone
          profileZone={profileZone}
          value={displayZone}
          onChange={onChangeZone}
        />
        <CalendarColorPreferences actor={actor} embedded />
      </>
    ),
    subscription: (
      <CalendarSubscriptions
        actor={actor}
        zone={zone}
        embedded
        active={open && selected === "subscription"}
      />
    ),
    import: <CalendarImport key={zone} actor={actor} zone={zone} embedded />,
    export: <CalendarExport actor={actor} zone={zone} embedded />,
    offline: <OfflineSchedule actor={actor} zone={zone} embedded />,
  };

  return (
    <DismissiblePanel
      className="calendar-tools"
      onToggle={(event) => {
        if (event.target !== event.currentTarget) return;
        setOpen(event.currentTarget.open);
        if (event.currentTarget.open) setUsed(true);
      }}
    >
      <summary>{t("calendarTools")}</summary>
      {used && (
        <div className="calendar-tools-content">
          <div className="calendar-tools-navigation">
            <div
              className="calendar-tool-switcher"
              role="group"
              aria-label={t("calendarTools")}
            >
              {panes.map((pane) => (
                <Button
                  key={pane}
                  id={`${id}-${pane}-control`}
                  type="button"
                  variant="secondary"
                  aria-pressed={selected === pane}
                  aria-controls={`${id}-${pane}`}
                  onClick={() => {
                    setSelected(pane);
                    setVisited((current) =>
                      current.includes(pane) ? current : [...current, pane],
                    );
                  }}
                >
                  {labels[pane]}
                </Button>
              ))}
            </div>
            {jsonAction && <MoreActions>{jsonAction}</MoreActions>}
          </div>
          {panes.map((pane) => (
            <section
              key={pane}
              id={`${id}-${pane}`}
              aria-labelledby={`${id}-${pane}-control`}
              hidden={selected !== pane}
              className="calendar-tool-pane"
            >
              {visited.includes(pane) && content[pane]}
            </section>
          ))}
          <div className="calendar-tool-scope">
            <Button type="button" variant="secondary" onClick={onToggleCourses}>
              {t(
                showingCourses
                  ? "calendarFilter:showPrivateCalendar"
                  : "calendarFilter:showCourseCalendar",
              )}
            </Button>
          </div>
        </div>
      )}
    </DismissiblePanel>
  );
}
