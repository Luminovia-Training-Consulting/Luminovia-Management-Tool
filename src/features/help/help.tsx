/**
 * Public, authored help with URL-selected articles and search across both languages. Reading,
 * filtering and recovery guidance require no backend data and send no support messages.
 */
import { portalInternalEdition } from "../../lib/installation-brand";
import { useEffect, useRef, useState } from "react";
import { Link, useLocation, useSearchParams } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { ArrowRight, BookOpen, LifeBuoy, Search } from "lucide-react";
import { ResultFilter } from "../../components/result-filter";
import { Button } from "../../components/ui/button";
import { Preferences } from "../../components/preferences";
import { useAcademyBrand } from "../branding/academy-branding";
import { AcademyBrandImage } from "../branding/academy-logo-image";
import helpCatalogue from "@edition-help";
import { type GuideArea, type GuideModule, guideText } from "./guide";
import "./help.css";

const labels = {
  title: { de: "Hilfe & Anleitungen", en: "Help & guides" },
  subtitle: {
    de: "Finde Anleitungen für deine Arbeit im Portal und Lösungen für häufige Probleme.",
    en: "Find guides for working in the portal and solutions to common problems.",
  },
  search: { de: "Suche in der Hilfe", en: "Search help" },
  placeholder: {
    de: "Kurs, Passwort, Webhook",
    en: "Course, password, webhook",
  },
  login: { de: "Zum Portal", en: "Open portal" },
  topics: { de: "Anleitungen", en: "Guides" },
  area: { de: "Themenbereich", en: "Topic area" },
  allAreas: { de: "Alle Themen", en: "All topics" },
  overview: { de: "Zur Übersicht", en: "Back to overview" },
  problems: { de: "Probleme lösen", en: "Solve problems" },
  steps: { de: "So gehst du vor", en: "What to do" },
  wrong: { de: "Wenn etwas nicht funktioniert", en: "If something goes wrong" },
  real: { de: "Bereich im Portal öffnen", en: "Open section in the portal" },
  empty: {
    de: "Keine passende Anleitung gefunden.",
    en: "No matching guide found.",
  },
  reset: { de: "Suche zurücksetzen", en: "Clear search" },
  resetFilter: { de: "Filter zurücksetzen", en: "Clear filters" },
  filter: { de: "Filter", en: "Filters" },
  count: { de: "Gefundene Anleitungen", en: "Matching guides" },
  report: { de: "Problem melden", en: "Report a problem" },
  unknown: {
    de: "Diese Anleitung gibt es nicht. Wähle unten einen Bereich oder die Problemlösung.",
    en: "This guide does not exist. Choose a section below or open troubleshooting.",
  },
  troubleshooting: {
    de: "Probleme Schritt für Schritt lösen",
    en: "Solve problems step by step",
  },
};
const { modules: visibleHelpModules, recovery: visibleRecovery } =
  helpCatalogue;
const areaLabels: Record<GuideArea, { de: string; en: string }> = {
  courses: { de: "Kurse & LMS", en: "Courses & LMS" },
  access: { de: "Anmeldung & Zugang", en: "Sign-in & access" },
  communication: {
    de: "Kommunikation & Support",
    en: "Communication & support",
  },
  finance: { de: "Finanzen & Verträge", en: "Finance & contracts" },
  administration: { de: "Verwaltung", en: "Administration" },
  integrations: { de: "API & Webhooks", en: "API & webhooks" },
  portal: { de: "Portalnutzung", en: "Using the portal" },
};
const areaTones = {
  courses: "blue",
  access: "mint",
  communication: "coral",
  finance: "amber",
  administration: "violet",
  integrations: "amber",
  portal: "peach",
} satisfies Record<GuideArea, string>;

const areas = (Object.keys(areaLabels) as GuideArea[]).filter((area) =>
  visibleHelpModules.some((module) => (module.area ?? "portal") === area),
);
const recoveryArticles = visibleRecovery.flatMap((item) => {
  const module = visibleHelpModules.find(({ id }) => id === item.topic);
  return module ? [{ ...item, module }] : [];
});

function foldSearch(text: string) {
  return text
    .toLowerCase()
    .normalize("NFD")
    .replace(/\p{M}/gu, "")
    .replaceAll("ß", "ss");
}

// Match individual words in either authored language. Punctuation between words
// and accents in the original spelling should not prevent a match.
const searchIndex = visibleHelpModules.map((module: GuideModule) => {
  const title = foldSearch(`${module.title.de} ${module.title.en}`);
  const body = foldSearch(
    [
      module.summary.de,
      module.summary.en,
      module.problem.de,
      module.problem.en,
      ...module.resolution.de,
      ...module.resolution.en,
      ...module.steps.de,
      ...module.steps.en,
      ...module.keywords,
    ].join(" "),
  );
  return { module, title, body };
});

/** Resolve public catalog topics from the URL and keep search/filter state local to this page. */
export function HelpCenter({
  embedded = false,
  canOpenSupport = false,
}: {
  embedded?: boolean;
  canOpenSupport?: boolean;
}) {
  const { i18n } = useTranslation();
  const brand = useAcademyBrand();
  const Content = embedded ? "section" : "main";
  const text = <T,>(value: { de: T; en: T }) => guideText(value, i18n.language);
  const [params, setParams] = useSearchParams();
  const location = useLocation();
  const [query, setQuery] = useState("");
  const searchInput = useRef<HTMLInputElement>(null);
  const articleHeading = useRef<HTMLHeadingElement>(null);
  const requestedTopic = params.get("topic");
  const topic = requestedTopic === "wiki" ? "forum" : requestedTopic;
  const category = areas.find((area) => area === params.get("area")) ?? "";
  const selected = visibleHelpModules.find((module) => module.id === topic);
  const troubleshooting = topic === "troubleshooting";
  useEffect(() => {
    // URL navigation should reveal the chosen instructions to keyboard users too.
    // Reopening the same topic after a search creates a new history key as well.
    if (!location.state?.helpAreaChange) articleHeading.current?.focus();
  }, [location.key, location.state]);
  const words = foldSearch(query).match(/[\p{L}\p{N}]+/gu) ?? [];
  const matches = searchIndex.filter(
    ({ module, title, body }) =>
      (!category || (module.area ?? "portal") === category) &&
      words.every((word) => title.includes(word) || body.includes(word)),
  );
  const titleScore = ({ title }: (typeof matches)[number]) =>
    words.filter((word) => title.includes(word)).length;
  const results = matches.sort((a, b) => titleScore(b) - titleScore(a));
  const searching = words.length > 0;

  function topicParams(id?: string) {
    const next = new URLSearchParams(params);
    if (id) next.set("topic", id);
    else next.delete("topic");
    return next;
  }

  function choose(id?: string) {
    setQuery("");
    setParams(topicParams(id));
  }

  function topicLink(id: string) {
    return { pathname: location.pathname, search: `?${topicParams(id)}` };
  }

  function setCategory(area: string) {
    const next = new URLSearchParams(params);
    if (area) next.set("area", area);
    else next.delete("area");
    setParams(next, {
      preventScrollReset: true,
      state: { helpAreaChange: true },
    });
  }

  return (
    <div className={embedded ? "help-page help-embedded" : "help-page"}>
      <a className="skip-link" href="#help-main">
        {i18n.language.startsWith("de") ? "Zum Inhalt" : "Skip to content"}
      </a>
      {!embedded && (
        <header className="help-header">
          <Link className="help-brand" to="/help">
            {portalInternalEdition ? (
              <>
                <img src={brand.mark} alt="" />
                <span>
                  {brand.shortName} <small>PORTAL</small>
                </span>
              </>
            ) : (
              <>
                <AcademyBrandImage fallback={brand.mark} alt="" />
                <span className="installation-brand-name">
                  {brand.shortName}
                </span>
              </>
            )}
          </Link>
          <div className="help-header-actions">
            <Preferences />
            <Link to="/login">{text(labels.login)}</Link>
          </div>
        </header>
      )}
      <Content id="help-main" className="help-main" tabIndex={-1}>
        <section
          className="help-hero section-banner"
          data-tone="mint"
          aria-labelledby="help-title"
        >
          <h1 id="help-title">{text(labels.title)}</h1>
          <p>
            {text(
              portalInternalEdition
                ? labels.subtitle
                : {
                    de: "Anleitungen für Kurse, Stundenplan, Prüfungen und die Akademieverwaltung.",
                    en: "Guides for courses, timetables, exams and academy administration.",
                  },
            )}
          </p>
        </section>
        <nav className="help-actions" aria-label={text(labels.title)}>
          {topic ? (
            <Button
              type="button"
              variant="secondary"
              onClick={() => {
                choose();
                searchInput.current?.focus();
              }}
            >
              {text(labels.overview)}
            </Button>
          ) : (
            <Button
              type="button"
              variant="secondary"
              onClick={() => choose("troubleshooting")}
            >
              {text(labels.problems)}
            </Button>
          )}
          {canOpenSupport && !troubleshooting && (
            <Button asChild>
              <Link to="/support?new=1">{text(labels.report)}</Link>
            </Button>
          )}
          {!embedded && (
            <Button asChild variant="ghost">
              <Link to="/api">
                {text({ de: "API & Integrationen", en: "API & integrations" })}
              </Link>
            </Button>
          )}
        </nav>
        {topic && !selected && !troubleshooting && (
          <p role="status" className="help-info">
            {text(labels.unknown)}
          </p>
        )}
        {selected && !searching && (
          <article
            className="help-article"
            data-tone={areaTones[selected.area ?? "portal"]}
            aria-labelledby="help-article-title"
          >
            <h2 id="help-article-title" ref={articleHeading} tabIndex={-1}>
              {text(selected.title)}
            </h2>
            <p>{text(selected.summary)}</p>
            <h3>{text(labels.steps)}</h3>
            <ol>
              {text(selected.steps).map((step) => (
                <li key={step}>{step}</li>
              ))}
            </ol>
            <section
              className="help-problem"
              aria-labelledby="help-problem-title"
            >
              <h3 id="help-problem-title">{text(labels.wrong)}</h3>
              <p>
                <strong>{text(selected.problem)}</strong>
              </p>
              <ol>
                {text(selected.resolution).map((step) => (
                  <li key={step}>{step}</li>
                ))}
              </ol>
            </section>
            <div className="help-actions">
              <Button asChild variant="secondary">
                <Link to={selected.path}>{text(labels.real)}</Link>
              </Button>
            </div>
          </article>
        )}
        {troubleshooting && !searching && (
          <section
            className="help-recovery"
            data-tone="amber"
            aria-labelledby="help-recovery-title"
          >
            <h2 id="help-recovery-title" ref={articleHeading} tabIndex={-1}>
              {text(labels.troubleshooting)}
            </h2>
            <p>
              {i18n.language.startsWith("de")
                ? "Bei 401 erneut anmelden. Bei 42501 Konto und Freigabe prüfen. Bei 429 kurz warten. Bei 502, 503 oder 504 die Ansicht neu laden und vor einem erneuten Upload den Dateiverlauf prüfen. Notiere bei wiederholten Fehlern auch die Build-Nummer und den Fehlercode."
                : "Sign in again for 401. Check account permissions for 42501. Wait for 429. For 502, 503 or 504 reload the view and check file history before uploading again. Include the build number and error code if the problem persists."}
            </p>
            <div className="help-recovery-grid">
              {recoveryArticles.map((item) => (
                <article
                  key={item.title.en}
                  className="tone-card"
                  data-tone={areaTones[item.module.area ?? "portal"]}
                >
                  <h3>{text(item.title)}</h3>
                  <p>{text(item.body)}</p>
                  <Link to={topicLink(item.topic)} onClick={() => setQuery("")}>
                    {text(item.module.title)}
                    <ArrowRight size={16} aria-hidden="true" />
                  </Link>
                </article>
              ))}
            </div>
            <aside className="help-support tone-card" data-tone="coral">
              <LifeBuoy size={23} aria-hidden="true" />
              <div>
                <h3>
                  {i18n.language.startsWith("de")
                    ? "Eine Rückfrage vorbereiten"
                    : "Prepare a support request"}
                </h3>
                <p>
                  {i18n.language.startsWith("de")
                    ? "Notiere den betroffenen Bereich, die Uhrzeit mit Zeitzone, den erwarteten Ablauf und die sichtbare Fehlermeldung. Teile keine Passwörter, Schlüssel, privaten Nachrichten oder Vertragsinhalte."
                    : "Note the affected section, the time and time zone, what you expected and the visible error message. Never share passwords, keys, private messages or contract contents."}
                </p>
                <p>
                  {canOpenSupport
                    ? text({
                        de: "Öffne ein Ticket, wenn du Hilfe brauchst. Antworten findest du unter Meine Tickets.",
                        en: "Open a ticket if you need help. Replies appear under My tickets.",
                      })
                    : text({
                        de: "Diese Hilfe sendet keine Nachricht. Bei Anmeldeproblemen erreichst du die zuständige Verwaltung über euren vereinbarten Kontaktweg.",
                        en: "This help page sends no message. For sign-in issues, contact the responsible administrator through your agreed support channel.",
                      })}
                </p>
                {canOpenSupport && (
                  <Button asChild variant="secondary">
                    <Link to="/support?new=1">{text(labels.report)}</Link>
                  </Button>
                )}
              </div>
            </aside>
          </section>
        )}
        <section aria-labelledby="help-sections-title">
          <h2 id="help-sections-title">{text(labels.topics)}</h2>
          <div className="result-tools help-tools">
            <label className="help-search" htmlFor="help-search">
              <span>
                <Search size={18} aria-hidden="true" />
                {text(labels.search)}
              </span>
              <input
                id="help-search"
                ref={searchInput}
                type="search"
                value={query}
                onChange={(event) => setQuery(event.target.value)}
                placeholder={text(labels.placeholder)}
              />
            </label>
            <ResultFilter
              label={text(labels.filter)}
              activeCount={category ? 1 : 0}
            >
              <label className="help-category">
                <span>{text(labels.area)}</span>
                <select
                  value={category}
                  onChange={(event) => setCategory(event.target.value)}
                >
                  <option value="">{text(labels.allAreas)}</option>
                  {areas.map((area) => (
                    <option key={area} value={area}>
                      {text(areaLabels[area])}
                    </option>
                  ))}
                </select>
              </label>
            </ResultFilter>
          </div>
          <p className="help-result-count" role="status">
            {text(labels.count)}: {results.length}
            {category && <> · {text(areaLabels[category])}</>}
          </p>
          {results.length ? (
            <div className="help-grid">
              {results.map(({ module }) => (
                <Link
                  className="help-card navigation-tile tone-card"
                  data-tone={areaTones[module.area ?? "portal"]}
                  key={module.id}
                  to={topicLink(module.id)}
                  onClick={() => setQuery("")}
                >
                  <BookOpen size={21} aria-hidden="true" />
                  <h3>{text(module.title)}</h3>
                  <p>{text(module.summary)}</p>
                  <ArrowRight size={18} aria-hidden="true" />
                </Link>
              ))}
            </div>
          ) : (
            <div className="help-empty">
              <p>{text(labels.empty)}</p>
              <Button
                variant="secondary"
                onClick={() => {
                  setQuery("");
                  if (category) setCategory("");
                  searchInput.current?.focus();
                }}
              >
                {text(category ? labels.resetFilter : labels.reset)}
              </Button>
            </div>
          )}
        </section>
      </Content>
    </div>
  );
}
