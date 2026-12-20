import { DismissiblePanel } from "../../components/dismissible-panel";
import { useInternalLmsAvailability } from "../learning/platform-lms-access";
import { CompanyLmsActivation } from "./company-lms-activation";
import { PermanentDeleteAction } from "../deletions/deletions";
/**
 * Customer directory with authorized contacts, internal notes and organization settings. Shared
 * metadata and private business fields keep their separate table permissions.
 */
import { lazy, Suspense, useId, useRef, useState } from "react";
import type { Session } from "@supabase/supabase-js";
import { useForm, useWatch } from "react-hook-form";
import { z } from "zod";
import { Link } from "react-router-dom";
import { zodResolver } from "@hookform/resolvers/zod";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import {
  ArrowRight,
  Building2,
  ChevronDown,
  Mail,
  Phone,
  Plus,
} from "lucide-react";
import "./i18n";
import "./styles.css";
import "./clients.css";
import { checkedMutationSession } from "../auth/mutation-session";
import { maxAttendanceImportRows } from "../learning/attendance-schema";
import { useAuth } from "../auth/auth-context";
import { hasCourseJsonTransferRole } from "../auth/internal-capabilities";
import { commissionAccessQuery } from "../commercial/commission-api";
import "../accounts/i18n";
import { AssignmentCustomerSettings } from "../admin/assignment-customer-settings";
import { TakeoverExemption } from "../accounts/takeover-exemption";
import { permissionsQuery, userRolesQuery } from "../../lib/queries";
import { validZone } from "../../lib/dates";
import { db } from "../../lib/supabase";
import { requireOnline, useOnline } from "../../lib/online";
import { saveBlob } from "../../lib/blob-download";
import { tableJsonBlob } from "../../components/table-json";
import { TransferDiagnostic } from "../../components/transfer-diagnostic";
import { TableImport } from "../../components/table-import";
import { importTableRow } from "../../components/table-import-api";
import { Button } from "../../components/ui/button";
import { Dialog } from "../../components/ui/dialog";
import {
  ErrorState,
  Field,
  Loading,
  Notice,
  PageHeading,
} from "../../components/common";
import {
  companyPremiumSettingsQuery,
  type Contact,
  contactsQuery,
  notesQuery,
  type Organisation,
  orgQuery,
} from "./data";
import { CompanyDispatchSettings } from "./company-dispatch-settings";
import { refreshCourseContactViews } from "./course-contact-cache";
import { CompanyPremiumControl } from "./company-premium";
import { CompanyLecturers } from "./company-lecturers";
import { CompanyLecturerBlocks } from "./company-lecturer-blocks";
import { CompanyIntegrations } from "./company-integrations";
import { CompanyParticipantsPanel } from "./company-participants";
import { CompanyContracts } from "./company-contract-trigger";
import { CompanyEmployees } from "./company-employees";

/** Validate form input locally; the server independently enforces permissions, references and business-state constraints. */
const orgSchema = z.object({
  name: z.string().trim().min(1).max(200),
  country: z.string().max(100),
  time_zone: z.string().refine(validZone),
  industry: z.string().max(120),
  city: z.string().max(120),
  tags: z.string().max(1200),
  private_notes: z.string().max(8000),
  archived: z.boolean(),
});
/** Validate form input locally; the server independently enforces permissions, references and business-state constraints. */
const contactSchema = z.object({
  name: z.string().trim().min(1).max(120),
  position: z.string().max(120),
  email: z.union([z.email(), z.literal("")]),
  phone: z.string().max(50),
  notes: z.string().max(4000),
  archived: z.boolean(),
});

declare const __PORTAL_INTERNAL_EDITION__: boolean;
const CompanyOperationalPresets = lazy(() => import("./operational-presets"));

function organisationPayload(values: z.infer<typeof orgSchema>) {
  return {
    ...values,
    tags: values.tags
      .split(",")
      .map((tag) => tag.trim())
      .filter(Boolean),
  };
}

async function saveOrganisation(
  values: z.infer<typeof orgSchema>,
  id: string | null,
  premiumRequestId?: string,
) {
  requireOnline();
  const { data, error } = await db().rpc("save_organisation", {
    p_id: id,
    p_payload: {
      ...organisationPayload(values),
      ...(premiumRequestId ? { premium_request_id: premiumRequestId } : {}),
    },
  });
  if (error) throw error;
  return data as string;
}

async function saveContact(
  values: z.infer<typeof contactSchema>,
  organisation: string,
  id: string | null,
) {
  requireOnline();
  const { error } = await db().rpc("save_organisation_contact", {
    p_id: id,
    p_organisation_id: organisation,
    p_payload: values,
  });
  if (error) throw error;
}

/** Validate organization metadata and await the owning create/update RPC. */
function OrganisationForm({
  original,
  notes,
  canEnablePremium,
  onDone,
}: {
  original?: Organisation;
  notes: string;
  canEnablePremium: boolean;
  onDone: (id: string) => void;
}) {
  const { t } = useTranslation("operations");
  const client = useQueryClient();
  const online = useOnline();
  const showPremium = canEnablePremium && !original;
  const [premium, setPremium] = useState(false);
  const premiumRequest = useRef<string | undefined>(undefined);
  const {
    register,
    handleSubmit,
    control,
    formState: { errors },
  } = useForm<z.infer<typeof orgSchema>>({
    resolver: zodResolver(orgSchema),
    defaultValues: {
      name: original?.name ?? "",
      country: original?.country ?? "",
      time_zone: original?.time_zone ?? "Europe/Berlin",
      industry: original?.industry ?? "",
      city: original?.city ?? "",
      tags: original?.tags.join(", ") ?? "",
      private_notes: notes,
      archived: Boolean(original?.archived_at),
    },
  });
  const archived = useWatch({ control, name: "archived" });
  const save = useMutation({
    mutationFn: (values: z.infer<typeof orgSchema>) => {
      if (showPremium && premium && !values.archived) {
        premiumRequest.current ??= crypto.randomUUID();
        return saveOrganisation(values, null, premiumRequest.current);
      }
      return saveOrganisation(values, original?.id ?? null);
    },
    onSuccess: async (id) => {
      await client.invalidateQueries({ queryKey: ["operations"] });
      onDone(id);
    },
  });
  return (
    <form onSubmit={handleSubmit((v) => save.mutate(v))} noValidate>
      {(
        ["name", "country", "industry", "city", "time_zone", "tags"] as const
      ).map((key) => (
        <Field
          key={key}
          id={`org-${key}`}
          label={t(key === "time_zone" ? "timezone" : key)}
          error={Boolean(errors[key])}
        >
          <input id={`org-${key}`} {...register(key)} />
        </Field>
      ))}
      <Field
        id="org-notes"
        label={t("notes")}
        hint={t("privateHint")}
        error={Boolean(errors.private_notes)}
      >
        <textarea id="org-notes" rows={5} {...register("private_notes")} />
      </Field>
      <label className="checkbox-label">
        <input type="checkbox" {...register("archived")} />
        {t("archive")}
      </label>
      {showPremium && (
        <div className="form-actions">
          <Button
            type="button"
            variant="secondary"
            role="switch"
            aria-label={t("premiumSwitch")}
            aria-checked={premium && !archived}
            aria-describedby="org-premium-help"
            className={`premium-switch premium-switch-${premium && !archived ? "on" : "off"}`}
            disabled={archived || save.isPending}
            onClick={() => setPremium((enabled) => !enabled)}
          >
            <span className="premium-switch-indicator" aria-hidden="true" />
            {t(premium && !archived ? "premiumEnabled" : "premiumDisabled")}
          </Button>
          <small className="muted" id="org-premium-help">
            {t(archived ? "premiumArchived" : "premiumOnCreateHelp")}
          </small>
        </div>
      )}
      <Button disabled={!online || save.isPending}>{t("save")}</Button>
      {save.isError && <Notice kind="error">{t("error")}</Notice>}
    </form>
  );
}

/** Edit organization contacts under their existing private data permissions. */
function ContactForm({
  actor,
  original,
  organisation,
  onDone,
}: {
  actor: string;
  original?: Contact;
  organisation: string;
  onDone: () => void;
}) {
  const { t } = useTranslation("operations");
  const client = useQueryClient();
  const online = useOnline();
  const {
    register,
    handleSubmit,
    formState: { errors },
  } = useForm<z.infer<typeof contactSchema>>({
    resolver: zodResolver(contactSchema),
    defaultValues: {
      name: original?.name ?? "",
      position: original?.position ?? "",
      email: original?.email ?? "",
      phone: original?.phone ?? "",
      notes: original?.notes ?? "",
      archived: Boolean(original?.archived_at),
    },
  });
  const save = useMutation({
    mutationFn: (values: z.infer<typeof contactSchema>) =>
      saveContact(values, organisation, original?.id ?? null),
    onSuccess: async () => {
      await Promise.all([
        client.invalidateQueries({
          queryKey: contactsQuery(actor, organisation).queryKey,
        }),
        client.invalidateQueries({
          queryKey: ["company-class-directory", actor, organisation],
        }),
        refreshCourseContactViews(client, actor),
      ]);
      onDone();
    },
  });
  return (
    <form onSubmit={handleSubmit((v) => save.mutate(v))} noValidate>
      {(["name", "position", "email", "phone"] as const).map((key) => (
        <Field
          key={key}
          id={`contact-${key}`}
          label={t(key)}
          error={Boolean(errors[key])}
        >
          <input
            id={`contact-${key}`}
            type={key === "email" ? "email" : key === "phone" ? "tel" : "text"}
            {...register(key)}
          />
        </Field>
      ))}
      <Field
        id="contact-notes"
        label={t("contactNotes")}
        error={Boolean(errors.notes)}
      >
        <textarea id="contact-notes" rows={4} {...register("notes")} />
      </Field>
      <label className="checkbox-label">
        <input type="checkbox" {...register("archived")} />
        {t("archive")}
      </label>
      <Button disabled={!online || save.isPending}>{t("save")}</Button>
      {save.isError && <Notice kind="error">{t("error")}</Notice>}
    </form>
  );
}

const RecordPlanningTool = lazy(() =>
  import("../json-planning/record-tool").then(({ RecordPlanningTool }) => ({
    default: RecordPlanningTool,
  })),
);

const companyColumns = [
  "name",
  "country",
  "time_zone",
  "industry",
  "city",
  "tags",
  "private_notes",
] as const;
const contactColumns = ["name", "position", "email", "phone", "notes"] as const;

function DirectoryExports({
  session,
  organisation,
  notes,
  contacts,
}: {
  session: Session;
  organisation: Organisation;
  notes: string | undefined;
  contacts: Contact[] | undefined;
}) {
  const { i18n } = useTranslation("operations");
  const de = i18n.language.startsWith("de");
  const active = contacts?.filter(
    (row) => row.organisation_id === organisation.id && !row.archived_at,
  );
  const [selectedPart, setSelectedPart] = useState(0);
  const count = active?.length ?? 0;
  const parts = Math.ceil(count / maxAttendanceImportRows);
  const part = selectedPart < parts ? selectedPart : 0;
  const start = part * maxAttendanceImportRows;
  const download = useMutation({
    mutationFn: async (kind: "company" | "contacts") => {
      await checkedMutationSession(session.user.id, session);
      if (kind === "company" && notes !== undefined) {
        if (organisation.tags.some((tag) => tag.includes(",")))
          throw Object.assign(new Error(), { code: "JSON_TAG_SEPARATOR" });
        const row = orgSchema.parse({
          ...organisation,
          country: organisation.country ?? "",
          tags: organisation.tags.join(", "),
          private_notes: notes,
          archived: false,
        });
        saveBlob(
          tableJsonBlob(companyColumns, [
            companyColumns.map((key) => row[key]),
          ]),
          "company.json",
        );
      } else if (kind === "contacts" && active?.length) {
        const rows = active
          .slice(start, start + maxAttendanceImportRows)
          .map((contact) => {
            const row = contactSchema.parse({ ...contact, archived: false });
            return contactColumns.map((key) => row[key]);
          });
        saveBlob(
          tableJsonBlob(contactColumns, rows),
          parts > 1
            ? `company-contacts-${part + 1}.json`
            : "company-contacts.json",
        );
      }
    },
  });
  return (
    <>
      <Button
        type="button"
        variant="secondary"
        disabled={notes === undefined || download.isPending}
        onClick={() => download.mutate("company")}
      >
        {de ? "Firma als JSON exportieren" : "Export company as JSON"}
      </Button>
      {parts > 1 && (
        <label>
          {de ? "Kontakte pro JSON-Datei" : "Contacts per JSON file"}
          <select
            value={part}
            disabled={download.isPending}
            onChange={(event) => setSelectedPart(Number(event.target.value))}
          >
            {Array.from({ length: parts }, (_, index) => (
              <option key={index} value={index}>
                {index * maxAttendanceImportRows + 1}–
                {Math.min(count, (index + 1) * maxAttendanceImportRows)}{" "}
                {de ? "von" : "of"} {count}
              </option>
            ))}
          </select>
        </label>
      )}
      {!!active?.length && (
        <Button
          type="button"
          variant="secondary"
          disabled={download.isPending}
          onClick={() => download.mutate("contacts")}
        >
          {de
            ? "Aktive Kontakte als JSON exportieren"
            : "Export active contacts as JSON"}
        </Button>
      )}
      <small>
        {de
          ? "Enthält interne Notizen. Der Tabellenimport legt neue Datensätze an."
          : "Includes internal notes. Table import creates new records."}
      </small>
      {download.isError && (
        <Notice kind="error">
          {download.error.message === "account_changed"
            ? de
              ? "Die Sitzung hat sich geändert. Öffne das Unternehmen erneut."
              : "Your session changed. Reopen the company."
            : de
              ? "Prüfe Feldlängen, Kommas in einzelnen Tags und die Dateigrenze von 1 MiB."
              : "Check field lengths, commas within individual tags and the 1 MiB file limit."}
          <TransferDiagnostic error={download.error} stage="export" />
        </Notice>
      )}
    </>
  );
}

function CompanyPlanningActions({
  session,
  organisation,
  notes,
  contacts,
  canPlanLms,
}: {
  session: Session;
  organisation: Organisation;
  notes: string | undefined;
  contacts: Contact[] | undefined;
  canPlanLms: boolean;
}) {
  const { t } = useTranslation("operations");
  const companyId = organisation.id;
  const panelId = useId();
  const [open, setOpen] = useState(false);
  return (
    <DismissiblePanel
      className="company-planning-actions"
      onToggle={({ currentTarget }) => setOpen(currentTarget.open)}
    >
      <summary className="button button-ghost" aria-controls={panelId}>
        {t("courseMoreActions")}
        <ChevronDown size={16} aria-hidden="true" />
      </summary>
      <div id={panelId} className="operations-actions company-planning-options">
        {open && (
          <Suspense fallback={<Loading />}>
            {!organisation.archived_at && (
              <DirectoryExports
                key={companyId}
                session={session}
                organisation={organisation}
                notes={notes}
                contacts={contacts}
              />
            )}
            <RecordPlanningTool
              session={session}
              kind="company"
              id={companyId}
            />
            {canPlanLms && (
              <RecordPlanningTool
                session={session}
                kind="company_lms"
                id={companyId}
              />
            )}
          </Suspense>
        )}
      </div>
    </DismissiblePanel>
  );
}

/** Compose organization details, permitted contacts and separately stored internal notes. */
function ClientWorkspace({
  actor,
  isAdmin,
  canManageLms,
  canManageIntegrations,
  canManageWebhooks,
  canManageExemptions,
  canManageVisibility,
  canSubscribeAccounting,
  canManageCourses,
  canManageContracts,
  canCreateCompanyAccounts,
  canTransferJson,
}: {
  actor: string;
  isAdmin: boolean;
  canManageLms: boolean;
  canManageIntegrations: boolean;
  canManageWebhooks: boolean;
  canManageExemptions: boolean;
  canManageVisibility: boolean;
  canSubscribeAccounting: boolean;
  canManageCourses: boolean;
  canManageContracts: boolean;
  canCreateCompanyAccounts: boolean;
  canTransferJson: boolean;
}) {
  const { t, i18n } = useTranslation("operations");
  const { session } = useAuth();
  const accounts = useTranslation("accounts").t;
  const de = i18n.language.startsWith("de");
  const client = useQueryClient();
  const refresh = () => client.invalidateQueries({ queryKey: ["operations"] });
  const orgs = useQuery(orgQuery(actor));
  const lmsAvailability = useInternalLmsAvailability();
  const lmsAvailable = lmsAvailability !== false;
  const premiums = useQuery({
    ...companyPremiumSettingsQuery(actor),
    enabled: lmsAvailable,
  });
  const [search, setSearch] = useState("");
  const [selected, setSelected] = useState<string>();
  const [requestedSection, setSection] = useState("all");
  const [orgEdit, setOrgEdit] = useState<Organisation | null | undefined>();
  const [contactEdit, setContactEdit] = useState<Contact | null | undefined>();
  const [orgTrigger, setOrgTrigger] = useState<HTMLButtonElement | null>(null);
  const [contactTrigger, setContactTrigger] =
    useState<HTMLButtonElement | null>(null);
  const [saved, setSaved] = useState(false);
  const online = useOnline();
  const visible = (orgs.data ?? []).filter((org) =>
    [org.name, org.city, org.industry, ...org.tags]
      .join(" ")
      .toLowerCase()
      .includes(search.toLowerCase()),
  );
  const organisation = visible.find((org) => org.id === selected) ?? visible[0];
  const sections = [
    { id: "all", label: de ? "Übersicht" : "Overview" },
    ...(canCreateCompanyAccounts
      ? [{ id: "accounts", label: de ? "Konten" : "Accounts" }]
      : []),
    { id: "contacts", label: t("contacts") },
    ...(!organisation?.archived_at || canManageIntegrations
      ? [
          {
            id: "training",
            label: de ? "Kursverwaltung" : "Course administration",
          },
        ]
      : []),
    { id: "notes", label: t("notes") },
  ];
  const section = sections.some(({ id }) => id === requestedSection)
    ? requestedSection
    : "all";
  const contacts = useQuery(contactsQuery(actor, organisation?.id));
  const notes = useQuery(notesQuery(actor, organisation?.id));
  const editNotes = useQuery(notesQuery(actor, orgEdit?.id));
  if (orgs.isPending || (lmsAvailable && premiums.isPending))
    return <Loading />;
  if (orgs.isError || (lmsAvailable && premiums.isError))
    return (
      <ErrorState
        retry={() => {
          void orgs.refetch();
          if (lmsAvailable) void premiums.refetch();
        }}
      />
    );
  const premiumSetting =
    lmsAvailable && organisation
      ? (premiums.data?.find(
          (setting) => setting.organisation_id === organisation.id,
        ) ?? {
          organisation_id: organisation.id,
          enabled: false,
          version: 0,
          updated_at: null,
        })
      : null;
  return (
    <>
      <PageHeading
        title={t("clients")}
        description={t("clientsIntro")}
        action={
          <div className="operations-header-actions">
            <Button
              onClick={(event) => {
                setOrgTrigger(event.currentTarget);
                setSaved(false);
                setOrgEdit(null);
              }}
              disabled={!online}
            >
              <Plus size={18} />
              {t("newClient")}
            </Button>
            {canCreateCompanyAccounts && (
              <Button asChild variant="secondary">
                <Link to="/admin/accounts?company=new">
                  {accounts("newOrganisationWithAccount")}
                </Link>
              </Button>
            )}
            <TableImport
              inDialog
              label={de ? "Firmen importieren" : "Import companies"}
              filename="companies"
              columns={[...companyColumns]}
              example={[
                "Beispielakademie",
                "DE",
                "Europe/Berlin",
                "Training",
                "Hamburg",
                "",
                "",
              ]}
              parse={(row) => orgSchema.parse({ ...row, archived: false })}
              save={(row, key, accessToken) =>
                importTableRow(
                  accessToken,
                  key,
                  "company",
                  organisationPayload(row),
                )
              }
              refresh={refresh}
            />
          </div>
        }
      />
      {saved && <Notice>{t("saved")}</Notice>}
      <div className="operations-layout company-directory-layout">
        <section className="panel operations-directory">
          <Field id="client-search" label={t("search")}>
            <input
              id="client-search"
              type="search"
              value={search}
              onChange={(e) => {
                setSection("all");
                setSearch(e.target.value);
              }}
            />
          </Field>
          <ul>
            {visible.map((org) => (
              <li key={org.id}>
                <button
                  className="operations-select"
                  aria-pressed={organisation?.id === org.id}
                  onClick={() => {
                    setSection("all");
                    setSelected(org.id);
                  }}
                >
                  <Building2 size={19} />
                  <span>
                    {org.name}
                    {org.archived_at && <small> {t("archive")}</small>}
                  </span>
                </button>
              </li>
            ))}
          </ul>
          {!visible.length && <p>{t("empty")}</p>}
        </section>
        {organisation && (
          <section
            key={organisation.id}
            className="panel company-directory-detail"
          >
            <header className="company-detail-header">
              <div className="section-heading">
                <div className="company-identity">
                  <div className="company-name-tags">
                    <h2>{organisation.name}</h2>{" "}
                    {organisation.tags.length > 0 && (
                      <div className="tags">
                        {organisation.tags.map((tag) => (
                          <span className="badge" key={tag}>
                            {tag}
                          </span>
                        ))}
                      </div>
                    )}
                  </div>
                  <p className="muted">
                    {[
                      organisation.industry,
                      organisation.city,
                      organisation.country,
                      organisation.time_zone,
                    ]
                      .filter(Boolean)
                      .join(" · ")}
                  </p>
                </div>
                <Button
                  variant="secondary"
                  onClick={(event) => {
                    setOrgTrigger(event.currentTarget);
                    setSaved(false);
                    setOrgEdit(organisation);
                  }}
                  disabled={!online}
                >
                  {t("editClient")}
                </Button>
              </div>
              {(canManageCourses ||
                canManageContracts ||
                (online && canTransferJson && session)) && (
                <div className="company-header-actions">
                  {canManageContracts && (
                    <CompanyContracts
                      key={organisation.id}
                      actor={actor}
                      organisationId={organisation.id}
                      organisationName={organisation.name}
                      archived={Boolean(organisation.archived_at)}
                    />
                  )}
                  {canManageCourses && (
                    <Button asChild variant="secondary">
                      <Link
                        to={`/courses?company=${encodeURIComponent(organisation.id)}`}
                      >
                        {t("companyCourses")}
                        <ArrowRight size={16} aria-hidden="true" />
                      </Link>
                    </Button>
                  )}
                  {online && canTransferJson && session && (
                    <CompanyPlanningActions
                      session={session}
                      organisation={organisation}
                      contacts={contacts.isSuccess ? contacts.data : undefined}
                      notes={notes.isSuccess ? notes.data : undefined}
                      canPlanLms={
                        lmsAvailability === true && !organisation.archived_at
                      }
                    />
                  )}
                </div>
              )}
              <div
                role="group"
                aria-label={de ? "Unternehmensbereiche" : "Company sections"}
                className="company-sections"
              >
                {sections.map(({ id, label }) => (
                  <Button
                    key={id}
                    type="button"
                    variant="ghost"
                    aria-pressed={section === id}
                    onClick={() => setSection(id)}
                  >
                    {label}
                  </Button>
                ))}
              </div>
            </header>
            <div
              className="company-section"
              hidden={section !== "all" && section !== "training"}
            >
              {__PORTAL_INTERNAL_EDITION__ &&
                (canManageLms && !organisation.archived_at ? (
                  <CompanyLmsActivation
                    actor={actor}
                    organisationId={organisation.id}
                    name={organisation.name}
                    tools={{ participants: canManageCourses }}
                    entitlement={
                      premiumSetting && (
                        <CompanyPremiumControl
                          actor={actor}
                          zone={organisation.time_zone}
                          setting={premiumSetting}
                          isAdmin={isAdmin}
                          canManageEntitlement={canManageLms}
                        />
                      )
                    }
                  />
                ) : (
                  premiumSetting && (
                    <CompanyPremiumControl
                      actor={actor}
                      zone={organisation.time_zone}
                      setting={premiumSetting}
                      isAdmin={isAdmin}
                      canManageEntitlement={canManageLms}
                      archived={Boolean(organisation.archived_at)}
                    />
                  )
                ))}
              {__PORTAL_INTERNAL_EDITION__ &&
                canManageCourses &&
                !organisation.archived_at && (
                  <Suspense fallback={null}>
                    <CompanyOperationalPresets
                      actor={actor}
                      organisation={organisation.id}
                    />
                  </Suspense>
                )}
            </div>
            <div
              className="company-section"
              hidden={section !== "all" && section !== "accounts"}
            >
              {canCreateCompanyAccounts && (
                <CompanyEmployees
                  key={organisation.id}
                  actor={actor}
                  company={organisation.id}
                  companyName={organisation.name}
                  archived={Boolean(organisation.archived_at)}
                />
              )}
            </div>
            <div
              className="company-section"
              hidden={section !== "all" && section !== "contacts"}
            >
              <section className="company-detail-group company-contacts">
                <div className="section-heading">
                  <h3>{t("contacts")}</h3>
                  <div className="operations-header-actions">
                    <Button
                      variant="secondary"
                      onClick={(event) => {
                        setContactTrigger(event.currentTarget);
                        setContactEdit(null);
                      }}
                      disabled={!online}
                    >
                      {t("newContact")}
                    </Button>
                    <TableImport
                      inDialog
                      key={organisation.id}
                      label={
                        de
                          ? "Kontakte dieser Firma importieren"
                          : "Import contacts for this company"
                      }
                      filename="company-contacts"
                      columns={[...contactColumns]}
                      example={[
                        "Alex Example",
                        "Training",
                        "alex@example.invalid",
                        "",
                        "",
                      ]}
                      parse={(row) =>
                        contactSchema.parse({ ...row, archived: false })
                      }
                      save={(row, key, accessToken) =>
                        importTableRow(
                          accessToken,
                          key,
                          "contact",
                          row,
                          organisation.id,
                        )
                      }
                      refresh={async () => {
                        await Promise.all([
                          refresh(),
                          client.invalidateQueries({
                            queryKey: [
                              "company-class-directory",
                              actor,
                              organisation.id,
                            ],
                          }),
                          refreshCourseContactViews(client, actor),
                        ]);
                      }}
                    />
                  </div>
                </div>
                {!organisation.archived_at && (
                  <CompanyDispatchSettings
                    actor={actor}
                    organisations={[organisation]}
                  />
                )}
                <div className="operations-contact-list">
                  {contacts.isPending && <Loading />}
                  {contacts.isError && (
                    <ErrorState retry={() => void contacts.refetch()} />
                  )}
                  {contacts.data?.map((contact) => (
                    <article className="operations-contact" key={contact.id}>
                      <div className="section-heading">
                        <h3>{contact.name}</h3>
                        {contact.archived_at && (
                          <span className="badge">{t("archive")}</span>
                        )}
                      </div>
                      {contact.position && (
                        <p className="muted">{contact.position}</p>
                      )}
                      {(contact.email || contact.phone) && (
                        <div className="company-contact-methods">
                          {contact.email && (
                            <a
                              className="text-link"
                              href={`mailto:${encodeURIComponent(contact.email)}`}
                            >
                              <Mail size={16} />
                              {contact.email}
                            </a>
                          )}
                          {contact.phone && (
                            <a
                              className="text-link"
                              href={`tel:${contact.phone.replace(/[^+0-9]/g, "")}`}
                            >
                              <Phone size={16} />
                              {contact.phone}
                            </a>
                          )}
                        </div>
                      )}
                      {contact.notes && (
                        <p className="preserve-text">{contact.notes}</p>
                      )}
                      <div className="operations-actions">
                        <Button
                          variant="ghost"
                          onClick={(event) => {
                            setContactTrigger(event.currentTarget);
                            setContactEdit(contact);
                          }}
                          disabled={!online}
                        >
                          {t("edit")}
                        </Button>
                        <PermanentDeleteAction
                          shortLabel
                          kind="organisation_contact"
                          id={contact.id}
                          label={contact.name}
                        />
                      </div>
                    </article>
                  ))}
                </div>
              </section>
            </div>
            <div
              className="company-section"
              hidden={section !== "all" && section !== "training"}
            >
              <div className="section-stack company-operation-sections">
                {/* Each panel resets for a new organisation with its own sibling key. */}
                {!organisation.archived_at && canManageVisibility && (
                  <AssignmentCustomerSettings
                    key={`visibility:${organisation.id}`}
                    organisationId={organisation.id}
                  />
                )}
                {!organisation.archived_at && (
                  <CompanyLecturerBlocks
                    key={`lecturer-blocks:${organisation.id}`}
                    actor={actor}
                    organisations={[organisation]}
                  />
                )}
                {!organisation.archived_at && (
                  <CompanyLecturers
                    key={organisation.id}
                    actor={actor}
                    organisations={[organisation]}
                  />
                )}
                {canManageIntegrations && (
                  <CompanyIntegrations
                    key={`integrations:${organisation.id}`}
                    actor={actor}
                    organisation={organisation.id}
                    archived={Boolean(organisation.archived_at)}
                    zone={organisation.time_zone}
                    canSubscribePremium={
                      isAdmin && Boolean(premiumSetting?.enabled)
                    }
                    canSubscribeAccounting={canSubscribeAccounting}
                    showWebhooks={canManageWebhooks}
                  />
                )}
                {!organisation.archived_at && (
                  <CompanyParticipantsPanel
                    actor={actor}
                    organisationId={organisation.id}
                  />
                )}
              </div>
            </div>
            <div
              className="company-section"
              hidden={section !== "all" && section !== "notes"}
            >
              <section className="company-detail-group">
                <h3>{t("notes")}</h3>
                {notes.isPending ? (
                  <Loading />
                ) : notes.isError ? (
                  <ErrorState retry={() => void notes.refetch()} />
                ) : (
                  <p className="preserve-text">{notes.data || "—"}</p>
                )}
                <small className="muted">{t("privateHint")}</small>
              </section>
            </div>
          </section>
        )}
      </div>
      <Dialog
        open={orgEdit !== undefined}
        onOpenChange={(open) => {
          if (!open) setOrgEdit(undefined);
        }}
        title={t(orgEdit ? "editClient" : "newClient")}
        returnFocusTo={orgTrigger}
        description={t("privateHint")}
      >
        {orgEdit && editNotes.isPending ? (
          <Loading />
        ) : orgEdit && editNotes.isError ? (
          <ErrorState retry={() => void editNotes.refetch()} />
        ) : (
          <OrganisationForm
            key={orgEdit?.id ?? "new"}
            original={orgEdit ?? undefined}
            canEnablePremium={canManageLms && lmsAvailable}
            notes={orgEdit ? (editNotes.data ?? "") : ""}
            onDone={(id) => {
              setOrgEdit(undefined);
              setSection("all");
              setSelected(id);
              setSaved(true);
            }}
          />
        )}
        {orgEdit && !orgEdit.archived_at && canManageExemptions && (
          <TakeoverExemption kind="organisation" id={orgEdit.id} />
        )}
        {orgEdit && (
          <div className="operations-actions company-delete-actions">
            <PermanentDeleteAction
              kind="organisation"
              id={orgEdit.id}
              label={orgEdit.name}
            />
          </div>
        )}
      </Dialog>
      <Dialog
        open={contactEdit !== undefined}
        onOpenChange={(open) => {
          if (!open) setContactEdit(undefined);
        }}
        title={t(contactEdit ? "edit" : "newContact")}
        returnFocusTo={contactTrigger}
        description={t("privateHint")}
      >
        {organisation && (
          <ContactForm
            key={contactEdit?.id ?? `new-${organisation.id}`}
            actor={actor}
            original={contactEdit ?? undefined}
            organisation={organisation.id}
            onDone={() => {
              setContactEdit(undefined);
              setSaved(true);
            }}
          />
        )}
      </Dialog>
    </>
  );
}

/** Coordinate search/selection in the authorized organization directory. */
export function ClientsPage() {
  const { t } = useTranslation("operations");
  const { session } = useAuth();
  const permissions = useQuery(permissionsQuery(session!.user.id));
  const roles = useQuery(userRolesQuery(session!.user.id));
  const companyAccountPermission = Boolean(
    permissions.data?.includes("organisations.manage") &&
    permissions.data.includes("users.manage") &&
    permissions.data.includes("users.roles.manage"),
  );
  const companyAccess = useQuery({
    ...commissionAccessQuery(session!.user.id),
    enabled: companyAccountPermission,
  });
  if (permissions.isPending || roles.isPending) return <Loading />;
  if (permissions.isError || roles.isError)
    return (
      <ErrorState
        retry={() => {
          void permissions.refetch();
          void roles.refetch();
        }}
      />
    );
  if (!permissions.data.includes("organisations.manage"))
    return (
      <>
        <PageHeading title={t("clients")} />
        <Notice kind="error">{t("noAccess")}</Notice>
      </>
    );
  return (
    <ClientWorkspace
      actor={session!.user.id}
      canTransferJson={
        __PORTAL_INTERNAL_EDITION__ && hasCourseJsonTransferRole(roles.data)
      }
      isAdmin={roles.data.includes("admin")}
      canManageLms={roles.data.some(
        (role) => role === "admin" || role === "management",
      )}
      canManageIntegrations={roles.data.some(
        (role) => role === "admin" || role === "management",
      )}
      canManageWebhooks={roles.data.includes("admin")}
      canManageExemptions={roles.data.includes("admin")}
      canManageVisibility={permissions.data.includes("jobs.manage")}
      canSubscribeAccounting={permissions.data.includes("finance.gross.read")}
      canManageCourses={permissions.data.includes("courses.manage")}
      canManageContracts={permissions.data.includes("contracts.manage")}
      canCreateCompanyAccounts={
        companyAccountPermission &&
        companyAccess.isSuccess &&
        companyAccess.data.can_manage_client_memberships
      }
    />
  );
}
