/** Edit an organisation’s assignment contacts, class names and default meeting links. */
import { useId, useState, type FormEvent } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Link } from "react-router-dom";
import { Button } from "../../components/ui/button";
import { ErrorState, Field, Loading, Notice } from "../../components/common";
import { requireOnline, useOnline } from "../../lib/online";
import { db } from "../../lib/supabase";
import { isMeetingUrl, maxMeetingUrlLength } from "../learning/meeting-url";
import { useInternalLmsAvailability } from "../learning/platform-lms-access";
import {
  companyClassDirectoryQuery,
  companyClassDirectorySchema,
} from "./company-class-directory-api";
import { contactsQuery } from "./data";
import { CompanyClassFeedback } from "./company-class-feedback";
import { refreshCourseContactViews } from "./course-contact-cache";
import "./company-lms.css";

const messages = {
  heading: ["Standardkontakt und Klassen", "Default contact and classes"],
  contactHeading: ["Standardkontakt", "Default contact"],
  intro: [
    "Kurse und Aufträge übernehmen den Standardkontakt des Unternehmens automatisch. Eine eigene Kurszuordnung hat Vorrang.",
    "Courses and assignments automatically use the company's default contact. A contact selected for a course takes precedence.",
  ],
  company: ["Unternehmen", "Company"],
  contact: ["Standardkontakt für Aufträge", "Default assignment contact"],
  noContact: ["Kein Standardkontakt", "No default contact"],
  automatic: [
    "Automatisch gewählter Kontakt",
    "Automatically selected contact",
  ],
  disableAutomatic: [
    "Keinen Standardkontakt verwenden",
    "Use no default contact",
  ],
  automaticHelp: [
    "Wähle die Person ausdrücklich als Standard, damit sie auch bei weiteren Kontakten die Ansprechperson bleibt.",
    "Select that person as the default to keep using them when more contacts are added.",
  ],
  addContact: ["Neuen Auftragskontakt anlegen", "Create assignment contact"],
  name: ["Name", "Name"],
  email: ["E-Mail", "Email"],
  phone: ["Telefon", "Phone"],
  classes: ["Klassen", "Classes"],
  empty: ["Noch keine Klassen vorhanden.", "No classes yet."],
  newClass: ["Klasse anlegen", "Create class"],
  editClass: ["Klasse bearbeiten", "Edit class"],
  showRoster: ["Klassenliste öffnen", "Open class roster"],
  className: ["Klassenname", "Class name"],
  meeting: ["Standard-Meetinglink", "Default meeting link"],
  noMeeting: ["Kein Meetinglink hinterlegt.", "No meeting link set."],
  invalidMeeting: [
    "Gib einen gültigen HTTPS-Link ein.",
    "Enter a valid HTTPS link.",
  ],
  saved: ["Gespeichert.", "Saved."],
  error: [
    "Änderungen konnten nicht gespeichert werden.",
    "Changes could not be saved.",
  ],
} as const;

function useText() {
  const { i18n } = useTranslation();
  return (key: keyof typeof messages) =>
    messages[key][i18n.language.startsWith("de") ? 0 : 1];
}

type Company = { id: string; name: string };
const disableAutomatic = "disable-automatic";
type SaveInput =
  | { kind: "class"; id: string | null; name: string; meetingUrl: string }
  | {
      kind: "contact";
      id: string | null;
      newContact?: { name: string; email: string; phone: string };
    };

export function CompanyDispatchSettings({
  actor,
  organisations,
}: {
  actor: string;
  organisations: Company[];
}) {
  const word = useText();
  const lmsAvailable = useInternalLmsAvailability() !== false;
  const id = useId();
  const [open, setOpen] = useState(false);
  const [selected, select] = useState("");
  const organisation =
    organisations.find((entry) => entry.id === selected) ?? organisations[0];
  if (!organisation) return null;

  return (
    <details
      className="panel"
      onToggle={(event) => setOpen(event.currentTarget.open)}
    >
      <summary>{word(lmsAvailable ? "heading" : "contactHeading")}</summary>
      {open && (
        <div className="form">
          {organisations.length > 1 && (
            <Field id={id} label={word("company")}>
              <select
                id={id}
                value={organisation.id}
                onChange={(event) => select(event.currentTarget.value)}
              >
                {organisations.map((entry) => (
                  <option key={entry.id} value={entry.id}>
                    {entry.name}
                  </option>
                ))}
              </select>
            </Field>
          )}
          <p>{word("intro")}</p>
          <CompanyDispatchEditor
            key={`${actor}:${organisation.id}`}
            actor={actor}
            organisationId={organisation.id}
          />
        </div>
      )}
    </details>
  );
}

export function CompanyDispatchEditor({
  actor,
  organisationId,
  classesOnly = false,
  rosterLink,
}: {
  actor: string;
  organisationId: string;
  classesOnly?: boolean;
  rosterLink?: (classId: string) => string;
}) {
  const word = useText();
  const { t } = useTranslation();
  const online = useOnline();
  const lmsAvailable = useInternalLmsAvailability() !== false;
  const id = useId();
  const cache = useQueryClient();
  const directoryOptions = companyClassDirectoryQuery(actor, organisationId);
  const directory = useQuery({
    ...directoryOptions,
    enabled: !classesOnly || lmsAvailable,
  });
  const [selectedContact, selectContact] = useState<string>();
  const [addingContact, setAddingContact] = useState(false);
  const [classDraft, editClass] = useState<{
    id: string | null;
    name: string;
    meetingUrl: string;
  }>();
  const [invalidMeeting, setInvalidMeeting] = useState(false);
  const save = useMutation({
    mutationFn: async (input: SaveInput) => {
      requireOnline();
      const { data, error } =
        input.kind === "class"
          ? await db().rpc("save_company_dispatch_class", {
              p_organisation_id: organisationId,
              p_class_id: input.id,
              p_name: input.name,
              p_meeting_url: input.meetingUrl,
            })
          : await db().rpc("save_company_dispatch_settings", {
              p_organisation_id: organisationId,
              p_contact_id: input.id,
              ...(input.newContact ? { p_new_contact: input.newContact } : {}),
            });
      if (error) throw error;
      return companyClassDirectorySchema.parse(data);
    },
    onSuccess: async (data, input) => {
      await cache.cancelQueries({ queryKey: directoryOptions.queryKey });
      cache.setQueryData(directoryOptions.queryKey, data);
      if (input.kind === "class") {
        editClass(undefined);
      } else {
        selectContact(undefined);
        setAddingContact(false);
        await refreshCourseContactViews(cache, actor);
        if (input.newContact)
          void cache.invalidateQueries({
            queryKey: contactsQuery(actor, organisationId).queryKey,
          });
      }
    },
  });

  if (classesOnly && !lmsAvailable) return null;
  if (directory.isPending) return <Loading />;
  if (directory.isError)
    return <ErrorState retry={() => void directory.refetch()} />;
  const current = directory.data;
  const automaticContact =
    current.contact_source === "company_single"
      ? current.contacts.find(({ id }) => id === current.contact_id)
      : undefined;
  const initialSelection = automaticContact ? "" : (current.contact_id ?? "");
  const contactId = selectedContact ?? initialSelection;
  const canSave = online && !save.isPending;

  function createContact(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!canSave) return;
    const form = new FormData(event.currentTarget);
    save.mutate({
      kind: "contact",
      id: null,
      newContact: {
        name: String(form.get("name") ?? "").trim(),
        email: String(form.get("email") ?? "").trim(),
        phone: String(form.get("phone") ?? "").trim(),
      },
    });
  }

  function submitClass(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!classDraft || !canSave) return;
    const meetingUrl = classDraft.meetingUrl.trim();
    if (meetingUrl && !isMeetingUrl(meetingUrl)) {
      setInvalidMeeting(true);
      return;
    }
    save.mutate({
      kind: "class",
      id: classDraft.id,
      name: classDraft.name.trim(),
      meetingUrl,
    });
  }

  return (
    <div className="form">
      {!classesOnly && (
        <form
          className="form"
          onSubmit={(event) => {
            event.preventDefault();
            if (canSave && contactId !== initialSelection)
              save.mutate({
                kind: "contact",
                id:
                  contactId && contactId !== disableAutomatic
                    ? contactId
                    : null,
              });
          }}
        >
          <Field
            id={`${id}-contact`}
            label={word("contact")}
            hint={automaticContact ? word("automaticHelp") : undefined}
          >
            <select
              id={`${id}-contact`}
              value={contactId}
              disabled={!canSave}
              onChange={(event) => selectContact(event.currentTarget.value)}
            >
              <option value="">
                {automaticContact
                  ? `${word("automatic")} · ${automaticContact.name}`
                  : word("noContact")}
              </option>
              {current.contacts.map((contact) => (
                <option key={contact.id} value={contact.id}>
                  {contact.name}
                  {contact.email ? ` · ${contact.email}` : ""}
                </option>
              ))}
              {automaticContact && (
                <option value={disableAutomatic}>
                  {word("disableAutomatic")}
                </option>
              )}
            </select>
          </Field>
          <div className="form-actions">
            <Button
              type="submit"
              disabled={!canSave || contactId === initialSelection}
            >
              {t("save")}
            </Button>
            {!addingContact && (
              <Button
                type="button"
                variant="secondary"
                disabled={!canSave}
                onClick={() => {
                  save.reset();
                  setAddingContact(true);
                }}
              >
                {word("addContact")}
              </Button>
            )}
          </div>
        </form>
      )}
      {addingContact && (
        <form
          className="form"
          onSubmit={createContact}
          aria-label={word("addContact")}
        >
          <Field id={`${id}-contact-name`} label={word("name")}>
            <input
              id={`${id}-contact-name`}
              name="name"
              maxLength={120}
              required
            />
          </Field>
          <Field id={`${id}-contact-email`} label={word("email")}>
            <input
              id={`${id}-contact-email`}
              name="email"
              type="email"
              maxLength={254}
            />
          </Field>
          <Field id={`${id}-contact-phone`} label={word("phone")}>
            <input
              id={`${id}-contact-phone`}
              name="phone"
              type="tel"
              maxLength={50}
            />
          </Field>
          <div className="form-actions">
            <Button type="submit" disabled={!canSave}>
              {word("addContact")}
            </Button>
            <Button
              type="button"
              variant="secondary"
              disabled={!canSave}
              onClick={() => setAddingContact(false)}
            >
              {t("cancel")}
            </Button>
          </div>
        </form>
      )}
      {lmsAvailable && (
        <>
          <h3>{word("classes")}</h3>
          {current.classes.length ? (
            <ul className="form">
              {current.classes.map((entry) => (
                <li key={entry.id}>
                  <div className="section-heading company-class-row">
                    <div>
                      <strong>{entry.name}</strong>
                      <p className="muted break-all">
                        {entry.meeting_url || word("noMeeting")}
                      </p>
                    </div>
                    <div className="company-lms-links">
                      {rosterLink && (
                        <Button asChild variant="secondary">
                          <Link
                            to={rosterLink(entry.id)}
                            aria-label={`${word("showRoster")}: ${entry.name}`}
                          >
                            {word("showRoster")}
                          </Link>
                        </Button>
                      )}
                      <Button
                        variant="secondary"
                        disabled={!canSave}
                        aria-label={`${word("editClass")}: ${entry.name}`}
                        onClick={() => {
                          save.reset();
                          setInvalidMeeting(false);
                          editClass({
                            id: entry.id,
                            name: entry.name,
                            meetingUrl: entry.meeting_url ?? "",
                          });
                        }}
                      >
                        {word("editClass")}
                      </Button>
                    </div>
                  </div>
                  <CompanyClassFeedback actor={actor} classId={entry.id} />
                </li>
              ))}
            </ul>
          ) : (
            <p>{word("empty")}</p>
          )}
          {classDraft ? (
            <form
              className="form"
              onSubmit={submitClass}
              aria-label={word(classDraft.id ? "editClass" : "newClass")}
            >
              <Field id={`${id}-class-name`} label={word("className")}>
                <input
                  id={`${id}-class-name`}
                  value={classDraft.name}
                  maxLength={100}
                  required
                  onChange={(event) =>
                    editClass({
                      ...classDraft,
                      name: event.currentTarget.value,
                    })
                  }
                />
              </Field>
              <Field id={`${id}-class-meeting`} label={word("meeting")}>
                <input
                  id={`${id}-class-meeting`}
                  value={classDraft.meetingUrl}
                  type="url"
                  maxLength={maxMeetingUrlLength}
                  aria-invalid={invalidMeeting || undefined}
                  onChange={(event) => {
                    setInvalidMeeting(false);
                    editClass({
                      ...classDraft,
                      meetingUrl: event.currentTarget.value,
                    });
                  }}
                />
              </Field>
              {invalidMeeting && (
                <Notice kind="error">{word("invalidMeeting")}</Notice>
              )}
              <div className="form-actions">
                <Button
                  type="submit"
                  disabled={!canSave || !classDraft.name.trim()}
                >
                  {t("save")}
                </Button>
                <Button
                  type="button"
                  variant="secondary"
                  disabled={!canSave}
                  onClick={() => editClass(undefined)}
                >
                  {t("cancel")}
                </Button>
              </div>
            </form>
          ) : (
            <div className="form-actions">
              <Button
                disabled={!canSave}
                onClick={() => {
                  save.reset();
                  setInvalidMeeting(false);
                  editClass({ id: null, name: "", meetingUrl: "" });
                }}
              >
                {word("newClass")}
              </Button>
            </div>
          )}
        </>
      )}
      {save.isError && <Notice kind="error">{word("error")}</Notice>}
      {save.isSuccess && <Notice>{word("saved")}</Notice>}
    </div>
  );
}
