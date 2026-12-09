/** Review remains explicit even when the file carries a company, publication and lecturer. */
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { Session } from "@supabase/supabase-js";
import {
  cleanup,
  fireEvent,
  render,
  screen,
  within,
} from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import i18n from "../../lib/i18n";
import {
  CourseJsonExportTool,
  CourseJsonImportTool,
} from "./course-json-transfer";

const api = vi.hoisted(() => ({
  importCompanyCourseJsonPackage: vi.fn(),
  importCourseJsonPackage: vi.fn(),
  exportCourseJsonPackage: vi.fn(),
}));
const read = vi.hoisted(() => vi.fn());
const downloadExample = vi.hoisted(() => vi.fn());
vi.mock("./course-json-download", () => ({
  downloadCompanyCourseJsonExample: vi.fn(),
  downloadCourseJsonExample: downloadExample,
  downloadCourseJsonSchema: vi.fn(),
}));
vi.mock("./course-json-api", () => api);
vi.mock("./course-json-package", async (original) => ({
  ...(await original<typeof import("./course-json-package")>()),
  readCourseJsonPackage: read,
}));
vi.mock("../../lib/online", () => ({
  requireOnline() {},
  useOnline: () => true,
}));

const session = { user: { id: "manager" }, access_token: "fixture" } as Session;
const company = { id: "company", name: "Example Learning" };
const packageData = {
  format: "luminovia.course",
  version: 1,
  organisation_name: company.name,
  course: { title: "Illustrative teaching course" },
  run: {
    time_zone: "Europe/Berlin",
    delivery_type: "onsite",
    sessions: [
      { starts_at: "2030-10-10T08:00:00Z", ends_at: "2030-10-10T10:00:00Z" },
    ],
  },
  offer: {
    linked_course: true,
    audience: "company",
    publication: "published",
    assignee: { display_name: "Example Lecturer" },
  },
};

function mount(children: React.ReactNode) {
  const client = new QueryClient();
  return render(
    <QueryClientProvider client={client}>
      <MemoryRouter>{children}</MemoryRouter>
    </QueryClientProvider>,
  );
}

function selectJson() {
  fireEvent.change(screen.getByLabelText("Choose JSON file"), {
    target: {
      files: [new File(["{}"], "course.json", { type: "application/json" })],
    },
  });
}

beforeEach(async () => {
  await i18n.changeLanguage("en");
  vi.resetAllMocks();
  read.mockResolvedValue(packageData);
});
afterEach(cleanup);

it("submits a company's standalone gross request through its own review workflow", async () => {
  const request = "00000000-0000-4000-8000-000000000001";
  read.mockResolvedValue({
    ...packageData,
    offer: {
      linked_course: false,
      audience: "marketplace",
      publication: "published",
      pricing: {
        basis: "gross",
        amount: 175,
        total_amount: 175,
        rate_unit: "fixed_total",
        currency: "EUR",
      },
    },
  });
  api.importCompanyCourseJsonPackage.mockResolvedValue({
    template_id: null,
    course_run_id: null,
    job_id: null,
    client_request_id: request,
    published: false,
  });
  mount(
    <CourseJsonImportTool
      session={session}
      organisations={[company]}
      canManageOffers={false}
      companyOnly
    />,
  );
  fireEvent.click(screen.getByRole("button", { name: "Import JSON" }));
  selectJson();
  const submit = await screen.findByRole("button", {
    name: "Submit assignment request",
  });
  expect(submit).toBeDisabled();
  const confirmation = screen.getByRole("checkbox", {
    name: /I reviewed/i,
  });
  fireEvent.click(confirmation);
  expect(screen.queryAllByRole("checkbox")).toHaveLength(1);
  fireEvent.click(submit);
  expect(
    await screen.findByRole("link", { name: "Open assignment request" }),
  ).toHaveAttribute("href", `/client?request=${request}`);
  expect(api.importCompanyCourseJsonPackage).toHaveBeenCalledWith(
    expect.objectContaining({
      organisationId: company.id,
      publish: false,
      assign: false,
    }),
  );
  expect(api.importCourseJsonPackage).not.toHaveBeenCalled();
});

it("refuses a company upload that contains lecturer assignment or linked work", async () => {
  mount(
    <CourseJsonImportTool
      session={session}
      organisations={[company]}
      canManageOffers={false}
      companyOnly
    />,
  );
  fireEvent.click(screen.getByRole("button", { name: "Import JSON" }));
  selectJson();
  expect(
    await screen.findByText(
      /needs a standalone assignment with a gross budget/i,
    ),
  ).toBeVisible();
  expect(
    screen.getByRole("button", { name: "Submit assignment request" }),
  ).toBeDisabled();
  expect(api.importCompanyCourseJsonPackage).not.toHaveBeenCalled();
});

it("preselects an exact company match but separately confirms publication and lecturer assignment", async () => {
  const onRouteClose = vi.fn();
  api.importCourseJsonPackage
    .mockRejectedValueOnce(new Error("response not delivered"))
    .mockResolvedValueOnce({
      template_id: "new-template",
      course_run_id: "new-course",
      job_id: "new-offer",
      published: true,
    });
  mount(
    <CourseJsonImportTool
      organisations={[
        company,
        {
          id: "archived-company",
          name: company.name,
          archived_at: "2029-01-01",
        },
      ]}
      canManageOffers
      session={session}
      routeOpen
      onRouteClose={onRouteClose}
    />,
  );
  expect(screen.getByRole("dialog")).toBeVisible();
  selectJson();
  expect(await screen.findByText(packageData.course.title)).toBeVisible();
  expect(
    screen.getByRole("combobox", { name: "Destination company" }),
  ).toHaveValue(company.id);
  const publish = screen.getByRole("checkbox", {
    name: /Publish assignment on import/,
  });
  const review = screen.getByRole("checkbox", {
    name: "I reviewed the contents, visibility and destination of this import.",
  });
  expect(publish).not.toBeChecked();
  expect(
    screen.queryByRole("checkbox", { name: /Assign Example Lecturer/ }),
  ).toBeNull();
  expect(
    screen.getByRole("button", { name: "Import as draft" }),
  ).toBeDisabled();
  fireEvent.click(review);
  fireEvent.click(publish);
  const assign = screen.getByRole("checkbox", {
    name: /Assign Example Lecturer directly/,
  });
  expect(assign).not.toBeChecked();
  expect(review).not.toBeChecked();
  fireEvent.click(assign);
  expect(api.importCourseJsonPackage).not.toHaveBeenCalled();
  fireEvent.click(review);
  fireEvent.click(
    screen.getByRole("button", { name: "Import and publish assignment" }),
  );
  const retry = await screen.findByRole("button", { name: "Retry" });
  expect(publish).toBeDisabled();
  fireEvent.click(retry);
  expect(await screen.findByText(/was published and assigned/)).toBeVisible();
  expect(api.importCourseJsonPackage).toHaveBeenCalledTimes(2);
  const first = api.importCourseJsonPackage.mock.calls[0][0];
  const second = api.importCourseJsonPackage.mock.calls[1][0];
  expect(first).toMatchObject({
    organisationId: company.id,
    publish: true,
    assign: true,
    requestId: expect.any(String),
  });
  expect(second.requestId).toBe(first.requestId);
  expect(screen.getByRole("link", { name: "Open assignment" })).toHaveAttribute(
    "href",
    "/jobs/new-offer",
  );
});

it("requires a manual destination when several companies match the source", async () => {
  mount(
    <CourseJsonImportTool
      organisations={[company, { ...company, id: "another" }]}
      canManageOffers
      session={session}
    />,
  );
  fireEvent.click(screen.getByRole("button", { name: "Import JSON" }));
  selectJson();
  expect(
    await screen.findByText(/Several companies match Example Learning/),
  ).toBeVisible();
  const destination = screen.getByRole("combobox", {
    name: "Destination company",
  });
  expect(destination).toHaveValue("");
  fireEvent.click(screen.getByRole("checkbox", { name: /I reviewed/ }));
  expect(
    screen.getByRole("button", { name: "Import as draft" }),
  ).toBeDisabled();
  fireEvent.change(destination, { target: { value: "another" } });
  expect(
    screen.getByRole("checkbox", { name: /I reviewed/ }),
  ).not.toBeChecked();
});

it("exports an authorised course with budget and files excluded by default", async () => {
  api.exportCourseJsonPackage.mockResolvedValue(undefined);
  mount(
    <CourseJsonExportTool
      session={session}
      title="Illustrative teaching course"
      runId="sample-run"
    />,
  );
  fireEvent.click(screen.getByRole("button", { name: "Export JSON" }));
  const dialog = within(screen.getByRole("dialog"));
  expect(
    dialog.getByRole("checkbox", { name: "Include planning budget" }),
  ).not.toBeChecked();
  expect(
    dialog.getByRole("checkbox", { name: "Include shared course files" }),
  ).not.toBeChecked();
  fireEvent.click(dialog.getByRole("button", { name: "Export JSON" }));
  expect(
    await dialog.findByText("The JSON file is ready to download."),
  ).toBeVisible();
  expect(api.exportCourseJsonPackage).toHaveBeenCalledWith(
    expect.objectContaining({
      runId: "sample-run",
      includeBudget: false,
      includeMaterials: false,
    }),
  );
});

it("lets management return to review after a rejected assignment before submitting a draft", async () => {
  api.importCourseJsonPackage
    .mockRejectedValueOnce({
      code: "22023",
      message: "course_json_assignee_unresolved",
    })
    .mockResolvedValueOnce({
      template_id: "new-template",
      course_run_id: "new-course",
      job_id: "new-offer",
      published: false,
    });
  mount(
    <CourseJsonImportTool
      organisations={[company]}
      canManageOffers
      session={session}
      routeOpen
    />,
  );
  selectJson();
  await screen.findByText(packageData.course.title);
  const review = screen.getByRole("checkbox", { name: /I reviewed/ });
  const publish = screen.getByRole("checkbox", {
    name: /Publish assignment on import/,
  });
  fireEvent.click(publish);
  fireEvent.click(
    screen.getByRole("checkbox", { name: /Assign Example Lecturer directly/ }),
  );
  fireEvent.click(review);
  fireEvent.click(
    screen.getByRole("button", { name: "Import and publish assignment" }),
  );
  expect(await screen.findByRole("alert")).toHaveTextContent(
    /does not match exactly one active lecturer account/,
  );
  fireEvent.click(screen.getByRole("button", { name: "Review details again" }));
  expect(review).not.toBeChecked();
  fireEvent.click(publish);
  fireEvent.click(review);
  fireEvent.click(screen.getByRole("button", { name: "Import as draft" }));
  expect(await screen.findByText("JSON import completed.")).toBeVisible();
  expect(screen.getByRole("link", { name: "Open template" })).toHaveAttribute(
    "href",
    "/courses?tab=templates&template=new-template",
  );
  expect(api.importCourseJsonPackage.mock.calls[1][0]).toMatchObject({
    publish: false,
    assign: false,
    requestId: expect.not.stringMatching(
      api.importCourseJsonPackage.mock.calls[0][0].requestId,
    ),
  });
});

it("makes lecturer identity optional separately from assignment price and terms", async () => {
  api.exportCourseJsonPackage.mockResolvedValue(undefined);
  mount(
    <CourseJsonExportTool
      session={session}
      title="Sample assignment"
      jobId="sample-offer"
    />,
  );
  const label = "Export importable assignment";
  fireEvent.click(screen.getByRole("button", { name: label }));
  const dialog = within(screen.getByRole("dialog", { name: label }));
  expect(
    dialog.getByText(/assignment details, terms and pricing/),
  ).toBeVisible();
  const identity = dialog.getByRole("checkbox", {
    name: /Include the assigned lecturer's name/,
  });
  expect(identity).not.toBeChecked();
  expect(
    dialog.getByRole("checkbox", {
      name: "Include shared assignment and course files",
    }),
  ).not.toBeChecked();
  fireEvent.click(identity);
  fireEvent.click(dialog.getByRole("button", { name: "Export JSON" }));
  await dialog.findByText("The JSON file is ready to download.");
  expect(api.exportCourseJsonPackage).toHaveBeenCalledWith(
    expect.objectContaining({
      jobId: "sample-offer",
      includeAssignee: true,
      includeMaterials: false,
    }),
  );
});

it("lets staff choose a standalone marketplace example separately from an assigned course", () => {
  mount(
    <CourseJsonImportTool
      organisations={[company]}
      canManageOffers
      session={session}
      routeOpen
    />,
  );
  const examples = screen.getByRole("combobox", { name: "Choose an example" });
  expect(
    within(examples).getByRole("option", {
      name: "Course template with budget",
    }),
  ).toBeVisible();
  expect(
    within(examples).getByRole("option", {
      name: "Course assignment with a named lecturer",
    }),
  ).toBeVisible();
  fireEvent.change(examples, { target: { value: "marketplace" } });
  fireEvent.click(
    screen.getByRole("button", { name: "Download JSON example" }),
  );
  expect(downloadExample).toHaveBeenLastCalledWith("marketplace");
});

it("flags elapsed offer dates before filing a draft or publishing", async () => {
  read.mockResolvedValue({
    ...packageData,
    run: {
      ...packageData.run,
      sessions: [
        { starts_at: "2020-10-10T08:00:00Z", ends_at: "2020-10-10T10:00:00Z" },
      ],
    },
  });
  mount(
    <CourseJsonImportTool
      organisations={[company]}
      canManageOffers
      session={session}
      routeOpen
    />,
  );
  selectJson();
  expect(await screen.findByRole("alert")).toHaveTextContent(
    /Enter future dates/,
  );
  fireEvent.click(screen.getByRole("checkbox", { name: /I reviewed/ }));
  expect(
    screen.getByRole("button", { name: "Import as draft" }),
  ).toBeDisabled();
  expect(
    screen.getByRole("checkbox", { name: /Publish assignment on import/ }),
  ).toBeDisabled();
  expect(api.importCourseJsonPackage).not.toHaveBeenCalled();
});
