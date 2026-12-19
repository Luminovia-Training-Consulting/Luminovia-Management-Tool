import { financeWorkspaceAccess } from "../../app/finance-access";

export const administrationAreas = {
  operations: {
    tone: "peach",
    to: "/admin/operations",
    label: "adminOperations",
    description: "adminOperationsDescription",
  },
  directory: {
    tone: "mint",
    to: "/admin/directory",
    label: "adminDirectory",
    description: "adminDirectoryDescription",
  },
  finance: {
    tone: "amber",
    to: "/admin/finance",
    label: "platformFinance",
    description: "platformFinanceDescription",
  },
  files: {
    tone: "coral",
    to: "/admin/files",
    label: "adminFiles",
    description: "adminDestination_files",
  },
  platform: {
    tone: "violet",
    to: "/admin/platform",
    label: "adminPlatform",
    description: "adminPlatformDescription",
  },
} as const;

export type AdministrationArea = keyof typeof administrationAreas;

/** Define which administrative destinations the current account can discover. */
export function administrationLinks(
  roles: readonly string[] | undefined,
  permissions: readonly string[] | undefined,
  active: boolean,
  lmsAvailable = true,
) {
  const administrator = active && roles?.includes("admin");
  const management = administrator || (active && roles?.includes("management"));
  const has = (permission: string) =>
    active && permissions?.includes(permission);

  const links: {
    to: string;
    label: string;
    description: string;
    visible: boolean | undefined;
    area: AdministrationArea;
    end?: boolean;
    placement?: "danger";
  }[] = [
    {
      to: "/admin/assignments",
      label: "adminCoursesAssignments",
      description: "adminDestination_adminCoursesAssignments",
      visible: has("jobs.manage"),
      area: "operations",
      end: true,
    },
    {
      to: "/enquiries",
      label: "adminCourseEnquiries",
      description: "adminDestination_courseEnquiries",
      visible: management && has("organisations.manage"),
      area: "operations",
    },
    {
      to: "/workbench",
      label: "adminCloseoutFollowups",
      description: "adminDestination_closeoutFollowups",
      visible: lmsAvailable && has("courses.manage"),
      area: "operations",
      end: true,
    },
    {
      to: "/control-center",
      label: "controlCenter",
      description: "adminDestination_controlCenter",
      area: "platform",
      visible: has("jobs.manage"),
    },
    {
      to: "/admin/platform/json",
      label: "adminPlatformJson",
      description: "adminPlatformJsonDescription",
      area: "platform",
      visible:
        management &&
        (has("jobs.manage") ||
          has("courses.manage") ||
          has("organisations.manage") ||
          has("taxonomy.manage") ||
          has("finance.gross.read") ||
          has("announcements.manage")),
    },
    {
      to: "/topics",
      label: "topics",
      description: "adminDestination_topics",
      area: "operations",
      visible: has("taxonomy.manage"),
    },
    {
      to: "/changes",
      label: "assignmentChanges",
      description: "adminDestination_assignmentChanges",
      area: "operations",
      visible: management,
    },
    {
      to: "/admin/clients",
      label: "companies",
      description: "adminDestination_companies",
      area: "directory",
      visible: has("organisations.manage"),
    },
    {
      to: "/people",
      label: "staffDirectory",
      description: "adminDestination_staffDirectory",
      area: "directory",
      visible: management,
    },
    {
      to: "/admin/accounts",
      label: "adminAccounts",
      description: "adminDestination_adminAccounts",
      area: "directory",
      visible: has("users.manage"),
    },
    {
      to: "/admin/contracts",
      label: "contracts",
      description: "adminDestination_contracts",
      area: "directory",
      visible: has("contracts.manage"),
    },
    {
      to: "/admin/finance",
      label: "platformFinance",
      description: "adminDestination_platformFinance",
      area: "finance",
      visible:
        active &&
        Object.values(financeWorkspaceAccess(roles, permissions).staff).some(
          Boolean,
        ),
    },
    {
      to: "/admin/announcements",
      label: "announcements",
      description: "adminDestination_announcements",
      area: "platform",
      visible: has("announcements.manage"),
    },
    {
      to: "/admin/platform/support",
      label: "adminSupportTickets",
      description: "adminDestination_supportTickets",
      visible: has("support.manage"),
      area: "platform",
    },
    {
      to: "/admin/platform/lms",
      label: "adminPlatformLms",
      description: "adminDestination_platformLms",
      area: "platform",
      visible: administrator,
    },
    {
      to: administrationAreas.files.to,
      label: administrationAreas.files.label,
      description: administrationAreas.files.description,
      visible: has("jobs.manage") || has("courses.manage"),
      area: "files",
      end: true,
    },
    {
      to: "/admin/assignment-customer",
      label: "assignmentCustomerSettings",
      description: "adminDestination_assignmentCustomerSettings",
      area: "platform",
      visible: has("jobs.manage"),
    },
    {
      to: "/admin/audit",
      label: "auditLog",
      description: "adminDestination_auditLog",
      area: "platform",
      visible: has("audit.read") || has("audit.activity.read"),
    },
    {
      to: "/admin/mail",
      label: "mailSettings",
      description: "adminDestination_mailSettings",
      area: "platform",
      visible: has("mail.settings.manage"),
    },
    {
      to: "/admin/platform/branding",
      label: "adminPlatformBranding",
      description: "adminDestination_platformBranding",
      area: "platform",
      visible: administrator,
      placement: "danger",
    },
    {
      to: "/admin/white-label",
      label: "whiteLabel",
      description: "adminDestination_whiteLabel",
      area: "platform",
      visible: administrator,
      placement: "danger",
    },
    {
      to: "/admin/deletions",
      label: "adminDeletionOperations",
      description: "adminDestination_deletionOperations",
      area: "platform",
      visible: administrator && has("users.manage"),
      placement: "danger",
    },
    {
      to: "/admin/reset",
      label: "fullPlatformReset",
      description: "adminDestination_fullPlatformReset",
      area: "platform",
      visible: administrator && !import.meta.env.PORTAL_STORAGE_ONLY,
      placement: "danger",
    },
  ];
  return links.filter(({ visible }) => visible);
}

/** The original administration URL still accepts these published assignment views. */
export function isAssignmentRequest(params: URLSearchParams) {
  return (
    params.get("create") === "job" ||
    ["jobs", "training-import", "appeals"].includes(params.get("view") ?? "") ||
    params.has("courseRun")
  );
}
