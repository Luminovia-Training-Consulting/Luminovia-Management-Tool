/**
 * DE/EN UI resources for the courseOffer namespace. Module import registers these strings with
 * i18next; authored business content is not translated.
 */
import i18n from "../../lib/i18n";

const en = {
  fromCourse: "Teaching offer from this course",
  creationSteps: "Assignment creation",
  detailsStep: "Assignment details",
  scheduleCount: "Enter between 1 and 60 sessions.",
  scheduleOverlap: "Sessions must not overlap. Check the start and end times.",
  scheduleStart: "Choose an unambiguous start time in the selected time zone.",
  scheduleEnd: "Choose an unambiguous end time in the selected time zone.",
  scheduleOrder: "Choose an end time after the start time.",
  scheduleFuture: "Choose a start time in the future.",
  compensationStep: "Staffing and compensation",
  reviewStep: "Review and save",
  reviewPublication: "Review publication",
  guidedSourceHelp:
    "The company and sessions come from the course. You can edit the marketplace listing below.",
  calculatedPrice:
    "Calculated total {{amount}} · {{quantity}} {{basis}} × {{rate}}",
  scheduledPriceHint:
    "The total is calculated from the unit price and scheduled sessions.",
  missingPricingSchedule:
    "Add valid start and end times to calculate the total, or select a fixed price.",
  missingPricingPreset:
    "Reapply the company preset or remove it to calculate the teaching units.",
  quantity_per_day_one: "teaching day",
  quantity_per_day_other: "teaching days",
  quantity_per_hour_one: "hour",
  quantity_per_hour_other: "hours",
  quantity_per_teaching_unit: "teaching units ({{minutes}} min)",
  lecturerPerDay: "Lecturer fee per teaching day",
  lecturerPerDayHint:
    "Multiplied by the number of teaching days and saved as a fixed total.",
  lecturerPercent: "Lecturer share (%)",
  validCompensation: "Enter an amount between 0 and 1,000,000.",
  templateBudget:
    "Template budget: {{amount}} {{basis}}. You can edit the price for this assignment below.",
  scheduledCount_one: "{{count}} session",
  scheduledCount_other: "{{count}} sessions",
  grossPricing: "Customer price and lecturer compensation",
  lecturerPricing: "Lecturer compensation",
  grossPricingHint:
    "Enter the full customer price. The preview shows the lecturer compensation calculated from this price.",
  lecturerPricingHint:
    "Enter the fee payable to the lecturer. The full customer price is hidden in this view.",
  listingHeading: "Marketplace listing",
  listingTitle: "Listing title",
  listingDescription: "Listing description",
  plan: "Open course planning",
  returnToCourse: "Back to the course",
  openJob: "Open created teaching offer",
  publishOffer: "Publish in the marketplace",
  saveOfferDraft: "Save assignment draft",
  publishedOffer: "Offer published in the marketplace.",
  savedOfferDraft:
    "Saved as a draft. Open the saved offer or review it for publication.",
  openOfferDraft: "Open draft",
  draftExists:
    "A draft already exists for this course. Open it to edit or publish it.",
  sourceChanged:
    "The course changed since this preview. Review the current course and reopen its teaching-offer form.",
  schedule: "Scheduled course sessions",
  optionalTerms: "Terms (optional)",
  addAnother: "Create another offer for this course",
  offerSetup: "Offer setup",
  company: "Company assignment",
  companyAssignment:
    "Select a company to use its existing account links, or name a new company to assign when you save.",
  companyOnly: "List for company lecturers only",
  companyAudienceHelp:
    "Only lecturers on this company’s roster can claim an internal offer.",
  companyAudiencePreconfigured:
    "This course is already configured for the company’s own lecturers.",
  claimDeadlineHelp:
    "Time zone: {{zone}}. The default is seven days before the first session, or today for short-notice offers. You can change it or clear it.",
  claimDeadlineInvalid:
    "Enter an unambiguous future time before the first session.",
  companyRosterNeeded:
    "Add an active lecturer to the company roster to use internal staffing.",
  publishedCompanyOffer: "Internal teaching offer published.",
  reviewOffer: "Review teaching offer",
  reviewOfferHint:
    "Check the audience, billing and current availability for the entire schedule.",
  reviewStandaloneHint:
    "Confirm that eligible lecturers should be able to see this assignment in the marketplace.",
  reviewReady: "This assignment is ready to publish.",
  reviewAudience: "Audience",
  reviewCompany: "Company lecturers",
  reviewMarketplace: "Eligible marketplace lecturers",
  reviewStaffedAudience: "Assigned lecturers and authorised course users",
  reviewBilling: "Billing",
  reviewPaid: "Billable teaching assignment",
  reviewNoBilling: "No fee or invoice in the portal",
  reviewStaffing: "Availability",
  reviewEligible: "At least one lecturer can currently take all sessions.",
  reviewNoEligible:
    "The preview found no available match for all sessions. You can publish now and review individual lecturers when assigning the course.",
  reviewAlreadyStaffed:
    "All places have a confirmed lecturer. Publication keeps those assignments.",
  publishStaffedOffer: "Publish staffed assignment",
  reviewBlocked:
    "This draft cannot be published. Check the roster, course dates and claim deadline.",
  reviewRefreshRequired:
    "Publication could not be confirmed. Retry the same submission or reload the preview.",
  companyOfferContentRequired:
    "Add a course description, a teaching building block or shared teaching materials before publishing.",
  publishCompanyOffer: "Publish internal teaching offer",
  customerRequired:
    "Assign an active company to the course before creating its teaching offer.",
};
const de: typeof en = {
  fromCourse: "Auftrag aus diesem Kurs",
  creationSteps: "Auftrag erstellen",
  detailsStep: "Auftragsdaten",
  scheduleCount: "Gib zwischen 1 und 60 Termine an.",
  scheduleOverlap:
    "Termine dürfen sich nicht überschneiden. Prüfe Beginn und Ende.",
  scheduleStart: "Wähle einen eindeutigen Beginn in der gewählten Zeitzone.",
  scheduleEnd: "Wähle ein eindeutiges Ende in der gewählten Zeitzone.",
  scheduleOrder: "Wähle ein Ende nach dem Beginn.",
  scheduleFuture: "Wähle einen Beginn in der Zukunft.",
  compensationStep: "Besetzung und Vergütung",
  reviewStep: "Prüfen und speichern",
  reviewPublication: "Veröffentlichung prüfen",
  guidedSourceHelp:
    "Unternehmen und Termine stammen aus dem Kurs. Den Anzeigentext für die Stellenbörse kannst du hier bearbeiten.",
  calculatedPrice:
    "Berechneter Gesamtbetrag {{amount}} · {{quantity}} {{basis}} × {{rate}}",
  scheduledPriceHint:
    "Der Gesamtbetrag ergibt sich aus dem Einheitspreis und den geplanten Terminen.",
  missingPricingSchedule:
    "Ergänze gültige Beginn- und Endzeiten oder wähle einen Pauschalpreis.",
  missingPricingPreset:
    "Übernimm die Kundenvorlage erneut oder entferne sie, damit die Unterrichtseinheiten berechnet werden können.",
  quantity_per_day_one: "Unterrichtstag",
  quantity_per_day_other: "Unterrichtstage",
  quantity_per_hour_one: "Stunde",
  quantity_per_hour_other: "Stunden",
  quantity_per_teaching_unit: "UE ({{minutes}} Min.)",
  lecturerPerDay: "Dozierendenhonorar je Unterrichtstag",
  lecturerPerDayHint:
    "Wird mit der Anzahl der Unterrichtstage multipliziert und als fester Gesamtbetrag gespeichert.",
  lecturerPercent: "Dozierendenanteil (%)",
  validCompensation: "Gib einen Betrag zwischen 0 und 1.000.000 ein.",
  templateBudget:
    "Budget aus der Vorlage: {{amount}} {{basis}}. Den Preis für diesen Auftrag kannst du hier ändern.",
  scheduledCount_one: "{{count}} Termin",
  scheduledCount_other: "{{count}} Termine",
  grossPricing: "Kundenpreis und Dozierendenhonorar",
  lecturerPricing: "Dozierendenhonorar",
  grossPricingHint:
    "Trage den vollen Kundenpreis ein. Die Vorschau zeigt das daraus berechnete Dozierendenhonorar.",
  lecturerPricingHint:
    "Trage das Honorar für die Lehrkraft ein. Der volle Kundenpreis ist in dieser Ansicht ausgeblendet.",
  listingHeading: "Stellenanzeige",
  listingTitle: "Titel der Stellenanzeige",
  listingDescription: "Beschreibung der Stellenanzeige",
  plan: "Kursplanung öffnen",
  returnToCourse: "Zurück zum Kurs",
  openJob: "Erstellten Auftrag öffnen",
  publishOffer: "In der Stellenbörse veröffentlichen",
  saveOfferDraft: "Auftragsentwurf speichern",
  publishedOffer: "Auftrag in der Stellenbörse veröffentlicht.",
  savedOfferDraft:
    "Als Entwurf gespeichert. Du kannst den gespeicherten Auftrag jetzt öffnen oder zur Veröffentlichung prüfen.",
  openOfferDraft: "Entwurf öffnen",
  draftExists:
    "Für diesen Kurs gibt es bereits einen Entwurf. Öffne ihn zum Bearbeiten oder Veröffentlichen.",
  sourceChanged:
    "Der Kurs wurde seit dieser Vorschau geändert. Prüfe den aktuellen Kurs und öffne sein Auftragsformular erneut.",
  schedule: "Geplante Kurstermine",
  optionalTerms: "Konditionen (optional)",
  addAnother: "Weiteren Auftrag für diesen Kurs erstellen",
  offerSetup: "Auftrag konfigurieren",
  company: "Unternehmenszuordnung",
  companyAssignment:
    "Wähle ein Unternehmen mit seiner bestehenden Kontozuordnung oder gib den Namen eines neuen Unternehmens ein, das beim Speichern zugeordnet wird.",
  companyOnly: "Nur für eigene Dozierende ausschreiben",
  companyAudienceHelp:
    "Einen internen Auftrag können nur Dozierende aus dem Lehrteam dieses Unternehmens übernehmen.",
  companyAudiencePreconfigured:
    "Dieser Kurs ist bereits für die eigenen Dozierenden des Unternehmens konfiguriert.",
  claimDeadlineHelp:
    "Zeitzone: {{zone}}. Vorgeschlagen werden sieben Tage vor dem ersten Termin oder bei kurzfristigen Aufträgen der heutige Tag. Die Frist lässt sich ändern oder leeren.",
  claimDeadlineInvalid:
    "Gib eine eindeutige Frist ein, die in der Zukunft und vor dem ersten Termin liegt.",
  companyRosterNeeded:
    "Ordne dem Unternehmen mindestens eine aktive Lehrkraft zu, um intern auszuschreiben.",
  publishedCompanyOffer: "Interne Ausschreibung veröffentlicht.",
  reviewOffer: "Ausschreibung prüfen",
  reviewOfferHint:
    "Prüfe Zielgruppe, Abrechnung und aktuelle Verfügbarkeit für den gesamten Terminblock.",
  reviewStandaloneHint:
    "Bestätige, dass berechtigte Dozierende den Auftrag in der Stellenbörse sehen sollen.",
  reviewReady: "Der Auftrag kann veröffentlicht werden.",
  reviewAudience: "Zielgruppe",
  reviewCompany: "Eigene Dozierende des Unternehmens",
  reviewMarketplace: "Berechtigte Dozierende der Stellenbörse",
  reviewStaffedAudience: "Zugewiesene Dozierende und berechtigte Kurskonten",
  reviewBilling: "Abrechnung",
  reviewPaid: "Lehrauftrag mit Abrechnung",
  reviewNoBilling: "Kein Honorar und keine Rechnung im Portal",
  reviewStaffing: "Verfügbarkeit",
  reviewEligible:
    "Mindestens eine geeignete Lehrkraft kann aktuell alle Termine übernehmen.",
  reviewNoEligible:
    "Die Vorschau hat für den gesamten Zeitraum keine verfügbare Lehrkraft gefunden. Du kannst jetzt veröffentlichen und bei der Zuweisung einzelne Lehrkräfte prüfen.",
  reviewAlreadyStaffed:
    "Alle Plätze sind verbindlich besetzt. Die bestätigten Zuweisungen bleiben bestehen.",
  publishStaffedOffer: "Besetzten Auftrag veröffentlichen",
  reviewBlocked:
    "Dieser Entwurf kann noch nicht veröffentlicht werden. Prüfe Lehrteam, Kurstermine und Annahmefrist.",
  reviewRefreshRequired:
    "Die Veröffentlichung wurde nicht bestätigt. Wiederhole denselben Versuch oder lade die Vorschau neu.",
  companyOfferContentRequired:
    "Ergänze vor der Veröffentlichung eine Kursbeschreibung, einen Kursbaustein oder freigegebene Lehrmaterialien.",
  publishCompanyOffer: "Interne Ausschreibung veröffentlichen",
  customerRequired:
    "Ordne dem Kurs vor der Auftragserstellung ein aktives Unternehmen zu.",
};
i18n.addResourceBundle("de", "courseOffer", de, true, true);
i18n.addResourceBundle("en", "courseOffer", en, true, true);
