/** Admin-only Danger Zone editor for global platform branding and logo settings. */
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  type ChangeEvent,
  type FormEvent,
  useId,
  useRef,
  useState,
} from "react";
import { useTranslation } from "react-i18next";
import {
  ErrorState,
  Field,
  Loading,
  Notice,
  PageHeading,
} from "../../components/common";
import { PageNotFound } from "../../components/page-not-found";
import { Button } from "../../components/ui/button";
import { validateAvatar } from "../../lib/canonical-png";
import { isDatabasePermissionDenied } from "../../lib/database-errors";
import { installationBrand } from "../../lib/installation-brand";
import { requireOnline, useOnline } from "../../lib/online";
import { profileQuery, userRolesQuery } from "../../lib/queries";
import { db } from "../../lib/supabase";
import { useAuth } from "../auth/auth-context";
import {
  useAcademyBrandingQuery,
  verifyAcademyBranding,
} from "../branding/academy-branding";
import {
  academyBrandColor,
  academyBrandName,
  academyBrandShortName,
  academyBrandingRequest,
  type AcademyBrandingSettings,
} from "../branding/academy-branding-schema";
import { saveAcademyLogo, useAcademyLogoQuery } from "../branding/academy-logo";
import { AcademyLogoImage } from "../branding/academy-logo-image";
import { academyLogoMaxBytes } from "../branding/academy-logo-schema";

type Word = (de: string, en: string) => string;
type BrandDraft = { name: string; short_name: string; theme_color: string };

const toValues = (
  data: AcademyBrandingSettings | null | undefined,
): BrandDraft => ({
  name: data?.name ?? installationBrand.name,
  short_name: data?.short_name ?? installationBrand.shortName,
  theme_color: data?.theme_color ?? installationBrand.themeColor,
});

export function PlatformBrandingPage() {
  const { session } = useAuth();
  const { t, i18n } = useTranslation();
  const word: Word = (de, en) => (i18n.language.startsWith("de") ? de : en);
  const online = useOnline();
  const actor = session?.user.id;
  const roles = useQuery({
    ...userRolesQuery(actor ?? ""),
    enabled: Boolean(actor),
  });
  const profile = useQuery({
    ...profileQuery(actor ?? ""),
    enabled: Boolean(actor),
  });
  const brandOpts = useAcademyBrandingQuery();
  const logoOpts = useAcademyLogoQuery();
  const isAdmin =
    Boolean(actor) &&
    profile.data?.active === true &&
    roles.data?.includes("admin") === true;
  const branding = useQuery({ ...brandOpts, enabled: online && isAdmin });
  const logo = useQuery({ ...logoOpts, enabled: online && isAdmin });

  if (
    !actor ||
    isDatabasePermissionDenied(roles.error) ||
    isDatabasePermissionDenied(profile.error)
  )
    return <PageNotFound />;
  if (roles.isError || profile.isError)
    return (
      <ErrorState
        retry={() => void Promise.all([roles.refetch(), profile.refetch()])}
      />
    );
  if (roles.isPending || profile.isPending) return <Loading />;
  if (!isAdmin) return <PageNotFound />;

  return (
    <div className="stack">
      <PageHeading
        title={word("Plattformname & Logo", "Platform name & logo")}
        description={word(
          "Plattformnamen, Kurzname, Akzentfarbe und Logo für das gesamte Portal ändern",
          "Change the platform name, short name, accent colour and logo across the portal",
        )}
      />
      {!online ? (
        <Notice>{t("offline")}</Notice>
      ) : branding.isPending || logo.isPending ? (
        <Loading />
      ) : branding.isError || logo.isError ? (
        <ErrorState
          retry={() => void Promise.all([branding.refetch(), logo.refetch()])}
        />
      ) : (
        <PlatformBrandingEditor
          word={word}
          branding={branding.data ?? null}
          logoVersion={logo.data?.version ?? 0}
          logoBase64={logo.data?.png_base64 ?? null}
          brandKey={brandOpts.queryKey}
          logoKey={logoOpts.queryKey}
          reloadBrand={() => branding.refetch()}
          reloadLogo={() => logo.refetch()}
        />
      )}
    </div>
  );
}

function PlatformBrandingEditor({
  word,
  branding,
  logoVersion,
  logoBase64,
  brandKey,
  logoKey,
  reloadBrand,
  reloadLogo,
}: {
  word: Word;
  branding: AcademyBrandingSettings | null;
  logoVersion: number;
  logoBase64: string | null;
  brandKey: readonly unknown[];
  logoKey: readonly unknown[];
  reloadBrand: () => Promise<unknown>;
  reloadLogo: () => Promise<unknown>;
}) {
  const id = useId();
  const cache = useQueryClient();
  const check = useRef(0);
  const initial = toValues(branding);
  const [draft, setDraft] = useState<BrandDraft | null>(null);
  const [acknowledged, setAcknowledged] = useState(false);
  const [confirmText, setConfirmText] = useState("");
  const [logoDraft, setLogoDraft] = useState<File | null>(null);
  const [logoInvalid, setLogoInvalid] = useState(false);
  const [validating, setValidating] = useState(false);

  const active = draft ?? initial;
  const entered = {
    name: active.name.trim(),
    short_name: active.short_name.trim(),
    theme_color: active.theme_color.toLowerCase(),
  };
  const isDirty =
    entered.name !== initial.name ||
    entered.short_name !== initial.short_name ||
    entered.theme_color !== initial.theme_color.toLowerCase();
  const isRenaming =
    entered.name !== initial.name || entered.short_name !== initial.short_name;
  const valid =
    academyBrandName.safeParse(entered.name).success &&
    academyBrandShortName.safeParse(entered.short_name).success &&
    academyBrandColor.safeParse(entered.theme_color).success;
  const confirmed =
    !isRenaming || (acknowledged && confirmText === entered.name);

  const saveBrand = useMutation({
    mutationFn: async (values: BrandDraft) => {
      requireOnline();
      const req = academyBrandingRequest.parse({
        p_expected_version: branding?.version ?? 0,
        p_name: values.name,
        p_short_name: values.short_name,
        p_theme_color: values.theme_color,
      });
      const { data, error } = await db().rpc(
        "save_academy_public_branding",
        req,
      );
      if (error) throw error;
      return verifyAcademyBranding(data);
    },
    onSuccess: (saved) => {
      cache.setQueryData(brandKey, saved);
      setDraft(null);
      setAcknowledged(false);
      setConfirmText("");
    },
  });

  const saveLogo = useMutation({
    mutationFn: (file: File | null) => saveAcademyLogo(logoVersion, file),
    onSuccess: (saved) => {
      cache.setQueryData(logoKey, saved);
      setLogoDraft(null);
    },
  });

  const brandConflict =
    (saveBrand.error as { code?: string } | null)?.code === "PT409";
  const logoConflict =
    (saveLogo.error as { code?: string } | null)?.code === "PT409";
  const previewSrc = logoBase64
    ? `data:image/png;base64,${logoBase64}`
    : installationBrand.mark;
  const previewName = entered.name || initial.name;
  const previewShort = entered.short_name || initial.short_name;

  async function onSelectLogo(event: ChangeEvent<HTMLInputElement>) {
    const file = event.currentTarget.files?.[0];
    event.currentTarget.value = "";
    if (!file || saveLogo.isPending || logoConflict) return;
    setLogoInvalid(false);
    setLogoDraft(null);
    saveLogo.reset();
    const token = ++check.current;
    setValidating(true);
    try {
      if (file.type !== "image/png" || file.size > academyLogoMaxBytes)
        throw new Error("invalid_logo");
      await validateAvatar(
        new Uint8Array(await file.arrayBuffer()),
        academyLogoMaxBytes + 1,
      );
      if (token === check.current) setLogoDraft(file);
    } catch {
      if (token === check.current) setLogoInvalid(true);
    } finally {
      if (token === check.current) setValidating(false);
    }
  }

  function updateField(field: keyof BrandDraft, value: string) {
    setDraft({ ...active, [field]: value });
    if (field !== "theme_color") {
      setAcknowledged(false);
      setConfirmText("");
    }
    saveBrand.reset();
  }

  function onSubmitBrand(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (
      !isDirty ||
      !valid ||
      !confirmed ||
      saveBrand.isPending ||
      brandConflict
    )
      return;
    saveBrand.mutate(entered);
  }

  return (
    <>
      <section
        className="panel stack"
        aria-label={word("Live-Vorschau", "Live preview")}
      >
        <h2>{word("Live-Vorschau", "Live preview")}</h2>
        <div
          style={{
            borderTop: `4px solid ${entered.theme_color}`,
            paddingTop: "0.75rem",
          }}
        >
          <p>
            <strong>{word("Seitenleiste:", "Sidebar:")}</strong>{" "}
            <span
              style={{
                display: "inline-flex",
                alignItems: "center",
                gap: "0.5rem",
              }}
            >
              <AcademyLogoImage
                blob={logoDraft ?? undefined}
                fallback={previewSrc}
                alt={previewShort}
              />
              <span>
                {previewShort}
                {previewName === `${previewShort} Portal` ? " Portal" : ""}
              </span>
            </span>
          </p>
          <p>
            <strong>{word("Anmeldekopfzeile:", "Login header:")}</strong>{" "}
            {previewName}
          </p>
          <p>
            <strong>{word("Browser-Tab:", "Browser tab:")}</strong>{" "}
            {previewName}
          </p>
          <p>
            <strong>{word("E-Mail-Absender:", "Email sender:")}</strong>{" "}
            {`${previewShort} <noreply@…>`}
          </p>
        </div>
      </section>

      <section className="panel stack" aria-labelledby={`${id}-form`}>
        <h2 id={`${id}-form`}>
          {word("Plattformname & Akzentfarbe", "Platform name & accent colour")}
        </h2>
        <form className="stack" onSubmit={onSubmitBrand}>
          <Field
            id={`${id}-name`}
            label={word("Plattformname", "Platform name")}
          >
            <input
              type="text"
              required
              maxLength={72}
              value={active.name}
              disabled={saveBrand.isPending || brandConflict}
              onChange={(e) => updateField("name", e.currentTarget.value)}
            />
          </Field>
          <Field id={`${id}-short`} label={word("Kurzname", "Short name")}>
            <input
              type="text"
              required
              maxLength={20}
              value={active.short_name}
              disabled={saveBrand.isPending || brandConflict}
              onChange={(e) => updateField("short_name", e.currentTarget.value)}
            />
          </Field>
          <Field
            id={`${id}-color`}
            label={word("Akzentfarbe", "Accent colour")}
          >
            <input
              type="color"
              required
              value={active.theme_color}
              disabled={saveBrand.isPending || brandConflict}
              onChange={(e) =>
                updateField("theme_color", e.currentTarget.value)
              }
            />
          </Field>
          {isRenaming && (
            <Notice kind="error">
              <div className="stack">
                <label className="checkbox-row" htmlFor={`${id}-ack`}>
                  <input
                    id={`${id}-ack`}
                    type="checkbox"
                    checked={acknowledged}
                    onChange={(e) => setAcknowledged(e.currentTarget.checked)}
                  />
                  <span>
                    {word(
                      "Ich verstehe, dass diese Umbenennung global in Oberfläche, E-Mails und PDFs gilt.",
                      "I understand this rename applies globally across the UI, emails and PDFs.",
                    )}
                  </span>
                </label>
                <Field
                  id={`${id}-confirm`}
                  label={word(
                    `Zur Bestätigung „${entered.name}“ eingeben`,
                    `Type "${entered.name}" to confirm`,
                  )}
                >
                  <input
                    type="text"
                    autoComplete="off"
                    value={confirmText}
                    onChange={(e) => setConfirmText(e.currentTarget.value)}
                  />
                </Field>
              </div>
            </Notice>
          )}
          <div className="actions">
            <Button
              type="submit"
              disabled={
                !isDirty ||
                !valid ||
                !confirmed ||
                saveBrand.isPending ||
                brandConflict
              }
            >
              {word("Speichern", "Save")}
            </Button>
          </div>
          {brandConflict ? (
            <Notice kind="error">
              {word(
                "Die Einstellungen wurden inzwischen geändert.",
                "Settings changed elsewhere.",
              )}{" "}
              <Button
                type="button"
                variant="secondary"
                onClick={() =>
                  void reloadBrand().then(() => {
                    setDraft(null);
                    setAcknowledged(false);
                    setConfirmText("");
                    saveBrand.reset();
                  })
                }
              >
                {word("Neu laden", "Reload")}
              </Button>
            </Notice>
          ) : saveBrand.isError ? (
            <Notice kind="error">
              {word(
                "Plattformname konnte nicht gespeichert werden.",
                "Could not save platform branding.",
              )}
            </Notice>
          ) : saveBrand.isSuccess ? (
            <Notice>
              {word("Einstellungen gespeichert.", "Settings saved.")}
            </Notice>
          ) : null}
        </form>
      </section>

      <section className="panel stack" aria-labelledby={`${id}-logo`}>
        <h2 id={`${id}-logo`}>{word("Logo", "Logo")}</h2>
        <Field id={`${id}-logo-file`} label={word("PNG-Datei", "PNG file")}>
          <input
            type="file"
            accept="image/png,.png"
            disabled={validating || saveLogo.isPending || logoConflict}
            onChange={(e) => void onSelectLogo(e)}
          />
        </Field>
        {logoDraft && (
          <AcademyLogoImage
            blob={logoDraft}
            className="academy-logo-preview"
            alt={word("Logo-Vorschau", "Logo preview")}
          />
        )}
        {logoInvalid && (
          <Notice kind="error">
            {word(
              "Ungültige PNG-Datei (max. 512 × 512 px, 256 KiB).",
              "Invalid PNG file (max 512 × 512 px, 256 KiB).",
            )}
          </Notice>
        )}
        <div className="actions">
          <Button
            type="button"
            disabled={
              !logoDraft || validating || saveLogo.isPending || logoConflict
            }
            onClick={() => logoDraft && saveLogo.mutate(logoDraft)}
          >
            {word("Logo speichern", "Save logo")}
          </Button>
          {logoBase64 && (
            <Button
              type="button"
              variant="secondary"
              disabled={validating || saveLogo.isPending || logoConflict}
              onClick={() => saveLogo.mutate(null)}
            >
              {word("Auf Standard-Logo zurücksetzen", "Reset to default logo")}
            </Button>
          )}
        </div>
        {logoConflict ? (
          <Notice kind="error">
            {word(
              "Das Logo wurde inzwischen geändert.",
              "Logo changed elsewhere.",
            )}{" "}
            <Button
              type="button"
              variant="secondary"
              onClick={() =>
                void reloadLogo().then(() => {
                  setLogoDraft(null);
                  saveLogo.reset();
                })
              }
            >
              {word("Neu laden", "Reload")}
            </Button>
          </Notice>
        ) : saveLogo.isError ? (
          <Notice kind="error">
            {word(
              "Logo konnte nicht gespeichert werden.",
              "Could not save logo.",
            )}
          </Notice>
        ) : saveLogo.isSuccess ? (
          <Notice>{word("Logo aktualisiert.", "Logo updated.")}</Notice>
        ) : null}
      </section>
    </>
  );
}
