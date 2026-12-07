/** Account administration copy for staff working with the employees of one company. */
import i18n from "../../lib/i18n";

const copy = {
  title: ["Mitarbeitendenkonten", "Employee accounts"],
  intro: [
    "Jede Person meldet sich mit ihrem eigenen Konto an. Hier verwaltest du den Zugang zu diesem Unternehmen.",
    "Each employee signs in with their own account. Manage access to this company here.",
  ],
  add: ["Mitarbeitendenkonto anlegen", "Create employee account"],
  empty: [
    "Diesem Unternehmen sind noch keine Mitarbeitendenkonten zugeordnet.",
    "No employee accounts are linked to this company yet.",
  ],
  active: ["Konto aktiv", "Account active"],
  suspended: ["Konto deaktiviert", "Account disabled"],
  settings: ["Kontoeinstellungen", "Account settings"],
  settingsFor: [
    "Kontoeinstellungen für {{name}}",
    "Account settings for {{name}}",
  ],
  remove: ["Unternehmenszugang entfernen", "Remove company access"],
  removeFor: [
    "Unternehmenszugang für {{name}} entfernen",
    "Remove company access for {{name}}",
  ],
  confirm: [
    "{{name}} verliert den Zugang zu {{company}}.",
    "{{name}} will lose access to {{company}}.",
  ],
  removed: [
    "Der Unternehmenszugang wurde entfernt.",
    "The company access was removed.",
  ],
  failed: [
    "Der Unternehmenszugang konnte nicht entfernt werden.",
    "The company access could not be removed.",
  ],
  more: ["Weitere Mitarbeitende", "More employees"],
  offline: [
    "Verbinde dich mit dem Internet, um Mitarbeitendenkonten zu verwalten.",
    "Connect to the internet to manage employee accounts.",
  ],
} as const;

for (const [index, language] of ["de", "en"].entries()) {
  i18n.addResourceBundle(
    language,
    "companyEmployees",
    Object.fromEntries(
      Object.entries(copy).map(([key, text]) => [key, text[index]]),
    ),
  );
}
