/** Review remains explicit even when the file carries a company, publication and lecturer. */
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { Session } from "@supabase/supabase-js";
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import i18n from "../../lib/i18n";
import { CourseJsonValidationError } from "./course-json-package";
import { courseJsonFailure } from "./course-json-context";
import { CourseJsonDiagnostic } from "./course-json-diagnostic";
import {
  CourseJsonExportTool,
  CourseJsonImportTool,
} from "./course-json-transfer";

const parallelGrouping = vi.hoisted(() => vi.fn());
vi.mock("./course-json-batch", async (original) => {
  const actual = await original<typeof import("./course-json-batch")>();
  return {
    ...actual,
    courseJsonParallelGroups: (
      ...args: Parameters<typeof actual.courseJsonParallelGroups>
    ) => {
      parallelGrouping(...args);
      return actual.courseJsonParallelGroups(...args);
    },
  };
});

const api = vi.hoisted(() => ({
  importCompanyCourseJsonPackage: vi.fn(),
  importCourseJsonPackage: vi.fn(),
  exportCourseJsonPackage: vi.fn(),
}));
const read = vi.hoisted(() => vi.fn());
const downloadExample = vi.hoisted(() => vi.fn());
const matching = vi.hoisted(() => vi.fn());
const marketplaceLecturers = vi.hoisted(() => vi.fn());
vi.mock("./course-json-lecturer-candidates", () => ({
  courseJsonLecturerCandidateLimit: 30,
  courseJsonLecturerCandidatesQuery: (
    actor: string,
    internal: string[],
    marketplace: string[],
    search: string,
  ) => ({
    queryKey: ["course-json-roster", actor, internal, marketplace, search],
    queryFn: async () => {
      return marketplaceLecturers([...internal, ...marketplace], search);
    },
  }),
}));
vi.mock("./course-json-batch-existing", () => ({
  previewExistingCourseJsonItems: matching,
}));
vi.mock("./course-json-download", () => ({
  downloadCompanyCourseJsonExample: vi.fn(),
  downloadCourseJsonExample: downloadExample,
  downloadCourseJsonSchema: vi.fn(),
}));
vi.mock("./course-json-api", () => api);
vi.mock(
  "../../../frontend/shared/courses/course-json-package",
  async (original) => ({
    ...(await original<typeof import("./course-json-package")>()),
    readCourseJsonPackage: read,
  }),
);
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
  fireEvent.change(screen.getByLabelText("Choose JSON or ZIP files"), {
    target: {
      files: [new File(["{}"], "course.json", { type: "application/json" })],
    },
  });
}

beforeEach(async () => {
  await i18n.changeLanguage("en");
  vi.resetAllMocks();
  read.mockResolvedValue(packageData);
  matching.mockResolvedValue({});
  marketplaceLecturers.mockResolvedValue([selectedLecturer, detailLecturer]);
});
afterEach(cleanup);

it("reports the rejected field without echoing private validation data", async () => {
  read.mockRejectedValueOnce(
    new CourseJsonValidationError([
      {
        path: "materials.2.sha256",
        code: "digest",
        message: "private-file.pdf",
      },
    ]),
  );
  mount(
    <CourseJsonImportTool
      session={session}
      organisations={[company]}
      canManageOffers
    />,
  );
  fireEvent.click(screen.getByRole("button", { name: "Import JSON" }));
  selectJson();
  const alert = await screen.findByRole("alert");
  expect(alert).toHaveTextContent("materials.2.sha256");
  expect(alert).toHaveTextContent("attachment checksum");
  expect(alert).not.toHaveTextContent("private-file.pdf");
});

it.each([
  ["scanner_unavailable", "JSON_SCANNER_UNAVAILABLE", "virus scanner"],
  ["upload_failed", "JSON_UPLOAD_FAILED", "file service"],
  ["private-detail", "HTTP_503", "file service"],
])(
  "explains an attachment failure without printing raw messages (%s)",
  (message, code, hint) => {
    const error = new Error(message);
    expect(() =>
      courseJsonFailure(error, { status: 503, material: 1, step: "upload" }),
    ).toThrow();
    const { container } = mount(
      <CourseJsonDiagnostic error={error} stage="import" />,
    );
    expect(container).toHaveTextContent(code);
    expect(container).toHaveTextContent(hint);
    expect(container).toHaveTextContent("Attachment 1");
    expect(container).not.toHaveTextContent(/private-detail|TRANSFER_FAILED/);
  },
);

it.each(["e91bde04-48b2-48bd-b578-56fa6fc973cf", "731"])(
  "shows only safe attachment context, error code and import identifiers for %s",
  async (trace) => {
    read.mockResolvedValueOnce({ ...packageData, offer: null });
    api.importCourseJsonPackage.mockImplementationOnce(async () =>
      courseJsonFailure(
        Object.freeze({
          code: "42501",
          message: "Bearer private-value",
          details: "hidden-contact",
          ...(trace === "731"
            ? { hint: "request_id=731" }
            : { correlation_id: trace }),
        }),
        { status: 403, material: 2 },
      ),
    );
    mount(
      <CourseJsonImportTool
        session={session}
        organisations={[company]}
        canManageOffers
      />,
    );
    fireEvent.click(screen.getByRole("button", { name: "Import JSON" }));
    selectJson();
    fireEvent.click(
      await screen.findByRole("checkbox", { name: /I reviewed the contents/ }),
    );
    const submit = screen.getByRole("button", { name: "Import as draft" });
    await waitFor(() => expect(submit).toBeEnabled());
    fireEvent.click(submit);
    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("42501");
    expect(alert).toHaveTextContent("HTTP 403");
    expect(alert).toHaveTextContent("Attachment 2");
    expect(alert).toHaveTextContent("Server ID " + trace);
    expect(alert).toHaveTextContent(
      api.importCourseJsonPackage.mock.calls[0][0].requestId,
    );
    expect(alert).not.toHaveTextContent(/private-value|hidden-contact|sign in/);
  },
);

it("previews a run explicitly overriding the required exam on its template", async () => {
  read.mockResolvedValue({
    ...packageData,
    course: { ...packageData.course, exam_required: true },
    run: { ...packageData.run, exam_required: false },
    offer: null,
  });
  mount(
    <CourseJsonImportTool
      session={session}
      organisations={[company]}
      canManageOffers
    />,
  );
  fireEvent.click(screen.getByRole("button", { name: "Import JSON" }));
  selectJson();
  expect(
    (await screen.findByText("Exam required")).nextElementSibling,
  ).toHaveTextContent("No");
});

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
  ).toHaveAttribute("href", "/courses");
  expect(api.importCompanyCourseJsonPackage).toHaveBeenCalledWith(
    expect.objectContaining({
      organisationId: company.id,
      publish: false,
      assign: false,
    }),
  );
  expect(api.importCourseJsonPackage).not.toHaveBeenCalled();
});

it("checks a single file against existing records and copies it only after an explicit choice", async () => {
  const existingId = "00000000-0000-4000-8000-000000000033";
  read.mockResolvedValue({ ...packageData, offer: null });
  matching.mockImplementation(async (candidates) => ({
    [candidates[0].key]: [
      { kind: "course_run", id: existingId, label: "Existing course" },
    ],
  }));
  api.importCourseJsonPackage.mockResolvedValue({
    template_id: null,
    course_run_id: "new-course",
    job_id: null,
    published: false,
  });
  mount(
    <CourseJsonImportTool
      session={session}
      organisations={[company]}
      canManageOffers
    />,
  );
  fireEvent.click(screen.getByRole("button", { name: "Import JSON" }));
  selectJson();
  expect(
    await screen.findByRole("link", { name: "Existing course" }),
  ).toHaveAttribute("href", `/courses?run=${existingId}`);
  fireEvent.click(screen.getByRole("checkbox", { name: /I reviewed/i }));
  const submit = screen.getByRole("button", { name: "Import as draft" });
  expect(submit).toBeDisabled();
  fireEvent.click(
    screen.getByRole("checkbox", { name: "Import another copy" }),
  );
  fireEvent.click(submit);
  await waitFor(() =>
    expect(api.importCourseJsonPackage).toHaveBeenCalledWith(
      expect.objectContaining({ createCopy: true, organisationId: company.id }),
    ),
  );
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
  const account = screen.getByLabelText("Destination lecturer account");
  await within(account).findByRole("option", {
    name: selectedLecturer.display_name,
  });
  fireEvent.change(account, { target: { value: selectedLecturer.id } });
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
    name: /Assign Selected Lecturer directly/,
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
    packageData: {
      offer: {
        assignee: {
          account_id: selectedLecturer.id,
          display_name: selectedLecturer.display_name,
        },
      },
    },
  });
  expect(second).toMatchObject({
    requestId: first.requestId,
    packageData: first.packageData,
  });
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
  const submit = screen.getByRole("button", { name: "Import as draft" });
  await waitFor(() => expect(submit).toBeEnabled());
  fireEvent.click(submit);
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

const batchCompany = { ...company, id: "00000000-0000-4000-8000-000000000022" };
const anotherBatchCompany = {
  id: "00000000-0000-4000-8000-000000000033",
  name: "Another fictional company",
};
const batchSuccess = {
  template_id: null,
  course_run_id: "imported-run",
  job_id: "imported-job",
  published: true,
};

const selectedLecturer = {
  id: "00000000-0000-4000-8000-000000000044",
  display_name: "Selected Lecturer",
};
const detailLecturer = {
  id: "00000000-0000-4000-8000-000000000055",
  display_name: "Detail Lecturer",
};

const marketplaceOffer = {
  ...packageData.offer,
  audience: "marketplace",
  terms: "Fictional paid teaching order.",
  pricing: {
    basis: "gross",
    amount: 3000,
    total_amount: 3000,
    currency: "EUR",
    rate_unit: "fixed_total",
  },
};

/** Use fictional accounts to prove selection on a priced offer is separate from making it public. */
it("keeps pricing on a single marketplace file when staff explicitly assign an independent lecturer", async () => {
  read.mockResolvedValue({
    ...packageData,
    offer: { ...marketplaceOffer, assignee: null },
  });
  marketplaceLecturers.mockImplementation(
    async (_organisations: string[], search: string) =>
      search === "Detail" ? [detailLecturer] : [selectedLecturer],
  );
  api.importCourseJsonPackage.mockResolvedValue(batchSuccess);
  mount(
    <CourseJsonImportTool
      session={session}
      organisations={[batchCompany]}
      canManageOffers
      routeOpen
    />,
  );
  selectJson();
  const account = await screen.findByLabelText("Destination lecturer account");
  await within(account).findByRole("option", {
    name: selectedLecturer.display_name,
  });
  expect(account).toHaveValue("");
  fireEvent.change(screen.getByLabelText("Search lecturers"), {
    target: { value: "Detail" },
  });
  expect(account).toBeDisabled();
  expect(marketplaceLecturers).toHaveBeenLastCalledWith([], "");
  await within(account).findByRole("option", {
    name: detailLecturer.display_name,
  });
  expect(marketplaceLecturers).toHaveBeenLastCalledWith([], "Detail");
  fireEvent.change(account, { target: { value: detailLecturer.id } });
  fireEvent.click(
    screen.getByRole("checkbox", { name: /Publish assignment on import/ }),
  );
  const assign = screen.getByRole("checkbox", {
    name: /Assign Detail Lecturer directly/,
  });
  expect(assign).not.toBeChecked();
  fireEvent.click(assign);
  fireEvent.click(screen.getByRole("checkbox", { name: /I reviewed/ }));
  fireEvent.click(
    screen.getByRole("button", { name: "Import and publish assignment" }),
  );

  await waitFor(() =>
    expect(api.importCourseJsonPackage).toHaveBeenCalledTimes(1),
  );
  expect(api.importCourseJsonPackage.mock.calls[0][0]).toMatchObject({
    organisationId: batchCompany.id,
    publish: true,
    assign: true,
    packageData: {
      offer: {
        ...marketplaceOffer,
        assignee: {
          account_id: detailLecturer.id,
          display_name: detailLecturer.display_name,
        },
      },
    },
  });
});

it("applies a shared group account, lets a priced row pick an independent lecturer, and leaves open listings unassigned", async () => {
  marketplaceLecturers.mockResolvedValue([selectedLecturer, detailLecturer]);
  read.mockImplementation(async (file: File) => ({
    ...packageData,
    course: { title: file.name },
    offer:
      file.name === "internal.json"
        ? packageData.offer
        : {
            ...marketplaceOffer,
            assignee:
              file.name === "priced.json" ? packageData.offer.assignee : null,
          },
  }));
  api.importCourseJsonPackage.mockResolvedValue(batchSuccess);
  mount(
    <CourseJsonImportTool
      session={session}
      organisations={[batchCompany]}
      canManageOffers
      routeOpen
    />,
  );
  selectBatch("internal.json", "priced.json", "open.json");
  const picker = await screen.findByLabelText(
    "Destination lecturer account for multiple files",
  );
  await within(picker).findByRole("option", {
    name: selectedLecturer.display_name,
  });
  fireEvent.change(picker, { target: { value: selectedLecturer.id } });
  fireEvent.click(
    screen.getByRole("button", { name: "Apply account to selected files (2)" }),
  );
  const priced = within(screen.getByRole("listitem", { name: "priced.json" }));
  fireEvent.click(priced.getByRole("button", { name: "Review file details" }));
  const rowAccount = priced.getByLabelText("Destination lecturer account");
  await within(rowAccount).findByRole("option", {
    name: detailLecturer.display_name,
  });
  expect(rowAccount).toHaveValue(selectedLecturer.id);
  fireEvent.change(rowAccount, { target: { value: detailLecturer.id } });
  fireEvent.click(
    await screen.findByRole("button", {
      name: "Import and publish assignments",
    }),
  );
  await waitFor(() =>
    expect(api.importCourseJsonPackage).toHaveBeenCalledTimes(3),
  );

  const offers = Object.fromEntries(
    api.importCourseJsonPackage.mock.calls.map(([input]) => [
      input.packageData.course.title,
      input,
    ]),
  );
  for (const [name, account] of [
    ["internal.json", selectedLecturer],
    ["priced.json", detailLecturer],
  ] as const)
    expect(offers[name]).toMatchObject({
      publish: true,
      assign: true,
      packageData: { offer: { assignee: { account_id: account.id } } },
    });
  expect(offers["priced.json"].packageData.offer.pricing).toEqual(
    marketplaceOffer.pricing,
  );
  expect(offers["open.json"]).toMatchObject({
    publish: true,
    assign: false,
    packageData: { offer: { assignee: null } },
  });
});

it("offers the same platform accounts for a company-specific file group", async () => {
  read.mockImplementation(async (file: File) => ({
    ...packageData,
    organisation_name:
      file.name === "unmatched.json"
        ? "Unknown company"
        : file.name === "second.json"
          ? anotherBatchCompany.name
          : batchCompany.name,
    course: { title: file.name },
  }));
  mount(
    <CourseJsonImportTool
      session={session}
      organisations={[batchCompany, anotherBatchCompany]}
      canManageOffers
    />,
  );
  fireEvent.click(screen.getByRole("button", { name: "Import JSON" }));
  selectBatch("first.json", "second.json", "unmatched.json");
  const groups = await screen.findByLabelText("Files for lecturer assignment");
  fireEvent.change(groups, { target: { value: `company:${batchCompany.id}` } });
  const picker = screen.getByLabelText(
    "Destination lecturer account for multiple files",
  );
  await within(picker).findByRole("option", {
    name: selectedLecturer.display_name,
  });
  expect(picker).toBeEnabled();
  fireEvent.change(picker, { target: { value: selectedLecturer.id } });
  const apply = screen.getByRole("button", {
    name: "Apply account to selected files (1)",
  });
  expect(apply).toBeEnabled();
  fireEvent.click(apply);
  const first = within(screen.getByRole("listitem", { name: "first.json" }));
  fireEvent.click(first.getByRole("button", { name: "Review file details" }));
  await waitFor(() =>
    expect(first.getByLabelText("Destination lecturer account")).toHaveValue(
      selectedLecturer.id,
    ),
  );
});

it("applies a destination to unresolved files and selects an account common to the group", async () => {
  read.mockImplementation(async (file: File) => ({
    ...packageData,
    organisation_name:
      file.name === "unmatched.json" ? "Unknown company" : company.name,
    course: { title: file.name },
  }));
  api.importCourseJsonPackage.mockResolvedValue(batchSuccess);
  mount(
    <CourseJsonImportTool
      session={session}
      organisations={[batchCompany, anotherBatchCompany]}
      canManageOffers
    />,
  );
  fireEvent.click(screen.getByRole("button", { name: "Import JSON" }));
  selectBatch("matched.json", "unmatched.json");
  const companyTarget = await screen.findByLabelText(
    "Destination company for multiple files",
  );
  const picker = screen.getByLabelText(
    "Destination lecturer account for multiple files",
  );
  await within(picker).findByRole("option", {
    name: selectedLecturer.display_name,
  });
  expect(picker).toBeEnabled();
  fireEvent.change(picker, { target: { value: selectedLecturer.id } });
  fireEvent.click(
    screen.getByRole("button", { name: "Apply account to selected files (2)" }),
  );
  fireEvent.change(companyTarget, {
    target: { value: anotherBatchCompany.id },
  });
  fireEvent.click(
    screen.getByRole("button", {
      name: "Apply to files without a destination",
    }),
  );
  const assign = await screen.findByRole("button", {
    name: "Import and assign lecturers",
  });
  await waitFor(() => expect(assign).toBeEnabled());
  fireEvent.click(assign);
  await waitFor(() =>
    expect(api.importCourseJsonPackage).toHaveBeenCalledTimes(2),
  );
  const requests = api.importCourseJsonPackage.mock.calls.map(
    ([input]) => input,
  );
  expect(requests.map((input) => input.organisationId).sort()).toEqual(
    [batchCompany.id, anotherBatchCompany.id].sort(),
  );
  expect(
    requests.every(
      (input) =>
        input.assign &&
        input.packageData.offer.assignee.display_name ===
          selectedLecturer.display_name &&
        input.packageData.offer.assignee.account_id === selectedLecturer.id,
    ),
  ).toBe(true);
});

/** Review the moved file independently while preserving the original company assignment. */
it("preserves the selected platform account when the destination company changes", async () => {
  read.mockImplementation(async (file: File) => ({
    ...packageData,
    course: { title: file.name },
  }));
  api.importCourseJsonPackage.mockResolvedValue(batchSuccess);
  mount(
    <CourseJsonImportTool
      session={session}
      organisations={[batchCompany, anotherBatchCompany]}
      canManageOffers
    />,
  );
  fireEvent.click(screen.getByRole("button", { name: "Import JSON" }));
  selectBatch("moved.json", "unchanged.json");
  const groupAccount = await screen.findByLabelText(
    "Destination lecturer account for multiple files",
  );
  await within(groupAccount).findByRole("option", {
    name: selectedLecturer.display_name,
  });
  fireEvent.change(groupAccount, { target: { value: selectedLecturer.id } });
  fireEvent.click(
    screen.getByRole("button", { name: "Apply account to selected files (2)" }),
  );

  const moved = within(screen.getByRole("listitem", { name: "moved.json" }));
  fireEvent.change(moved.getByLabelText("Destination company"), {
    target: { value: anotherBatchCompany.id },
  });
  fireEvent.click(moved.getByRole("button", { name: "Review file details" }));
  const rowAccount = moved.getByLabelText("Destination lecturer account");
  await within(rowAccount).findByRole("option", {
    name: detailLecturer.display_name,
  });
  expect(rowAccount).toHaveValue(selectedLecturer.id);
  fireEvent.click(
    await screen.findByRole("button", { name: "Import and assign lecturers" }),
  );
  await waitFor(() =>
    expect(api.importCourseJsonPackage).toHaveBeenCalledTimes(2),
  );
  const movedRequest = api.importCourseJsonPackage.mock.calls
    .map(([input]) => input)
    .find((input) => input.packageData.course.title === "moved.json");
  expect(movedRequest).toMatchObject({
    organisationId: anotherBatchCompany.id,
    packageData: { offer: { assignee: { account_id: selectedLecturer.id } } },
  });
});

it("keeps independent lecturer groups and applies a different account in one file's details", async () => {
  read.mockImplementation(async (file: File) => ({
    ...packageData,
    course: { title: file.name },
    offer: {
      ...packageData.offer,
      assignee: {
        display_name:
          file.name === "person-b.json" ? "Other Lecturer" : "Example Lecturer",
      },
    },
  }));
  api.importCourseJsonPackage.mockResolvedValue(batchSuccess);
  mount(
    <CourseJsonImportTool
      session={session}
      organisations={[batchCompany]}
      canManageOffers
    />,
  );
  fireEvent.click(screen.getByRole("button", { name: "Import JSON" }));
  selectBatch("person-a-first.json", "person-a-second.json", "person-b.json");
  const groups = await screen.findByLabelText("Files for lecturer assignment");
  const pendingAccount = screen.getByLabelText(
    "Destination lecturer account for multiple files",
  );
  expect(pendingAccount).toBeVisible();
  expect(pendingAccount).toBeDisabled();
  expect(pendingAccount).toHaveAccessibleDescription(
    "Choose a file group for the lecturer assignment first.",
  );
  expect(
    screen.getByRole("button", { name: "Apply lecturer account" }),
  ).toBeDisabled();
  fireEvent.change(groups, { target: { value: "file:Example Lecturer" } });
  const groupAccount = screen.getByLabelText(
    "Destination lecturer account for multiple files",
  );
  await within(groupAccount).findByRole("option", {
    name: selectedLecturer.display_name,
  });
  fireEvent.change(groupAccount, { target: { value: selectedLecturer.id } });
  fireEvent.click(
    screen.getByRole("button", { name: "Apply account to selected files (2)" }),
  );

  const secondFile = within(
    screen.getByRole("listitem", { name: "person-a-second.json" }),
  );
  fireEvent.click(
    secondFile.getByRole("button", { name: "Review file details" }),
  );
  const rowAccount = secondFile.getByLabelText("Destination lecturer account");
  await within(rowAccount).findByRole("option", {
    name: detailLecturer.display_name,
  });
  expect(rowAccount).toHaveValue(selectedLecturer.id);
  fireEvent.change(rowAccount, { target: { value: detailLecturer.id } });
  expect(
    secondFile.getByText(
      `Selected lecturer account · ${detailLecturer.display_name}`,
    ),
  ).toBeVisible();

  fireEvent.click(
    screen.getByRole("button", { name: "Import and assign lecturers" }),
  );
  await waitFor(() =>
    expect(api.importCourseJsonPackage).toHaveBeenCalledTimes(3),
  );
  expect(
    api.importCourseJsonPackage.mock.calls.map(
      ([input]) => input.packageData.offer.assignee,
    ),
  ).toEqual([
    {
      display_name: selectedLecturer.display_name,
      account_id: selectedLecturer.id,
    },
    {
      display_name: detailLecturer.display_name,
      account_id: detailLecturer.id,
    },
    { display_name: "Other Lecturer" },
  ]);
});

/** Use fictional explicit accounts to cover shared names and package-local UUID spelling. */
it("keeps original account groups distinct when lecturers share a display name", async () => {
  const firstAccount = "00000000-0000-4000-8000-0000000000aa";
  const secondAccount = "00000000-0000-4000-8000-0000000000bb";
  const sharedName = "Example Lecturer";
  const sourceAccounts = new Map([
    ["first-account.json", firstAccount],
    ["first-account-uppercase.json", firstAccount.toUpperCase()],
    ["second-account.json", secondAccount],
  ]);
  read.mockImplementation(async (file: File) => ({
    ...packageData,
    course: { title: file.name },
    offer: {
      ...packageData.offer,
      assignee: {
        display_name: sharedName,
        account_id: sourceAccounts.get(file.name),
      },
    },
  }));
  api.importCourseJsonPackage.mockResolvedValue(batchSuccess);
  mount(
    <CourseJsonImportTool
      session={session}
      organisations={[batchCompany]}
      canManageOffers
    />,
  );
  fireEvent.click(screen.getByRole("button", { name: "Import JSON" }));
  selectBatch(
    "first-account.json",
    "first-account-uppercase.json",
    "second-account.json",
    "name-only.json",
  );
  const groups = await screen.findByLabelText("Files for lecturer assignment");
  const firstGroup = within(groups).getByRole<HTMLOptionElement>("option", {
    name: `${sharedName} · Account ${firstAccount} (2)`,
  });
  expect(
    within(groups).getByRole("option", {
      name: `${sharedName} · Account ${secondAccount} (1)`,
    }),
  ).toBeVisible();
  expect(
    within(groups).getByRole("option", { name: `${sharedName} (1)` }),
  ).toBeVisible();
  fireEvent.change(groups, { target: { value: firstGroup.value } });
  const picker = screen.getByLabelText(
    "Destination lecturer account for multiple files",
  );
  await within(picker).findByRole("option", {
    name: selectedLecturer.display_name,
  });
  fireEvent.change(picker, { target: { value: selectedLecturer.id } });
  fireEvent.click(
    screen.getByRole("button", { name: "Apply account to selected files (2)" }),
  );
  fireEvent.click(
    screen.getByRole("button", { name: "Import and assign lecturers" }),
  );

  await waitFor(() =>
    expect(api.importCourseJsonPackage).toHaveBeenCalledTimes(4),
  );
  expect(
    Object.fromEntries(
      api.importCourseJsonPackage.mock.calls.map(([input]) => [
        input.packageData.course.title,
        input.packageData.offer.assignee.account_id,
      ]),
    ),
  ).toEqual({
    "first-account.json": selectedLecturer.id,
    "first-account-uppercase.json": selectedLecturer.id,
    "second-account.json": secondAccount,
    "name-only.json": undefined,
  });
});

it("reopens a rolled-back assignment for an explicit account without replaying successful rows", async () => {
  read.mockImplementation(async (file: File) => ({
    ...packageData,
    course: { title: file.name },
    offer: {
      ...packageData.offer,
      assignee: {
        display_name:
          file.name === "unresolved.json"
            ? "Unresolved Lecturer"
            : "Example Lecturer",
      },
    },
  }));
  api.importCourseJsonPackage.mockImplementation(async (input) => {
    if (
      input.packageData.course.title === "unresolved.json" &&
      !input.packageData.offer.assignee.account_id
    )
      throw { code: "22023", message: "course_json_assignee_unresolved" };
    return batchSuccess;
  });
  mount(
    <CourseJsonImportTool
      session={session}
      organisations={[batchCompany]}
      canManageOffers
    />,
  );
  fireEvent.click(screen.getByRole("button", { name: "Import JSON" }));
  selectBatch("assigned.json", "unresolved.json");
  const button = await screen.findByRole("button", {
    name: "Import and assign lecturers",
  });
  fireEvent.click(button);
  const file = within(
    screen.getByRole("listitem", { name: "unresolved.json" }),
  );
  await file.findByText(
    /The name does not match exactly one active lecturer account/,
  );
  expect(file.queryByLabelText("Destination lecturer account")).toBeNull();
  fireEvent.click(
    file.getByRole("button", { name: "Choose a lecturer account" }),
  );
  const picker = file.getByLabelText("Destination lecturer account");
  await within(picker).findByRole("option", {
    name: selectedLecturer.display_name,
  });
  fireEvent.change(picker, { target: { value: selectedLecturer.id } });
  const retry = await screen.findByRole("button", {
    name: "Import and assign lecturers",
  });
  fireEvent.click(retry);
  await waitFor(() =>
    expect(api.importCourseJsonPackage).toHaveBeenCalledTimes(3),
  );
  const submitted = api.importCourseJsonPackage.mock.calls.map(
    ([input]) => input,
  );
  expect(submitted.map((input) => input.packageData.course.title)).toEqual([
    "assigned.json",
    "unresolved.json",
    "unresolved.json",
  ]);
  expect(submitted[2].requestId).not.toBe(submitted[1].requestId);
  expect(submitted[2].packageData.offer.assignee).toEqual({
    display_name: selectedLecturer.display_name,
    account_id: selectedLecturer.id,
  });
});

it("imports a started internal block as recorded staffing with a named lecturer", async () => {
  read.mockResolvedValue({
    ...packageData,
    run: {
      ...packageData.run,
      sessions: [
        { starts_at: "2020-01-02T09:00:00Z", ends_at: "2020-01-02T12:00:00Z" },
      ],
    },
    offer: {
      ...packageData.offer,
      publication: "recorded",
      terms: "Previously assigned internal course.",
    },
  });
  api.importCourseJsonPackage.mockResolvedValue(batchSuccess);
  mount(
    <CourseJsonImportTool
      session={session}
      organisations={[batchCompany]}
      canManageOffers
    />,
  );
  fireEvent.click(screen.getByRole("button", { name: "Import JSON" }));
  selectJson();
  const submit = await screen.findByRole("button", {
    name: "Record existing assignment",
  });
  fireEvent.click(screen.getByRole("checkbox", { name: /I reviewed/i }));
  await waitFor(() => expect(submit).toBeEnabled());
  fireEvent.click(submit);
  await waitFor(() =>
    expect(api.importCourseJsonPackage).toHaveBeenCalledWith(
      expect.objectContaining({
        assign: true,
        publish: true,
        createCopy: false,
      }),
    ),
  );
});

/** Feed the browser's multiple selection without changing the existing single-file cases. */
function selectBatch(...names: string[]) {
  const input = screen.getByLabelText("Choose JSON or ZIP files");
  expect(input).toHaveAttribute("multiple");
  fireEvent.change(input, {
    target: {
      files: names.map(
        (name) => new File(["{}"], name, { type: "application/json" }),
      ),
    },
  });
}

it("reimports only deleted destinations with new protected request IDs", async () => {
  read.mockImplementation(async (file: File) => ({
    ...packageData,
    course: { title: file.name },
  }));
  api.importCourseJsonPackage
    .mockRejectedValueOnce({
      code: "PT410",
      message: "course_json_targets_removed",
    })
    .mockResolvedValue(batchSuccess);
  mount(
    <CourseJsonImportTool
      session={session}
      organisations={[batchCompany]}
      canManageOffers
    />,
  );
  fireEvent.click(screen.getByRole("button", { name: "Import JSON" }));
  selectBatch("deleted.json", "other.json");
  fireEvent.click(
    await screen.findByRole("button", { name: "Import and assign lecturers" }),
  );
  const restore = await screen.findByRole("button", {
    name: "Import deleted destinations again (1)",
  });
  await waitFor(() => expect(restore).toBeEnabled());
  fireEvent.click(restore);
  expect(await screen.findByText(/2 imported/)).toBeVisible();
  const [original, other, restored] =
    api.importCourseJsonPackage.mock.calls.map(([input]) => input);
  expect(other.packageData.course.title).toBe("other.json");
  expect(restored).toMatchObject({
    packageData: original.packageData,
    createCopy: false,
    assign: true,
    organisationId: original.organisationId,
  });
  expect(restored.requestId).not.toBe(original.requestId);
});

it("runs publication once for valid files and retains each retry identity and known staffing decision", async () => {
  read.mockImplementation(async (file: File) => {
    if (file.name === "invalid.json")
      throw new Error("private malformed contents");
    return { ...packageData, course: { title: file.name } };
  });
  const operations = new Map<string, number>();
  api.importCourseJsonPackage.mockImplementation(async (input) => {
    const title = input.packageData.course.title as string;
    const attempt = operations.get(title) ?? 0;
    operations.set(title, attempt + 1);
    if (title === "retry.json" && attempt === 0)
      throw new Error("unconfirmed fixture");
    if (title === "unknown-lecturer.json" && input.assign)
      throw { code: "22023", message: "course_json_assignee_unresolved" };
    return batchSuccess;
  });
  mount(
    <CourseJsonImportTool
      session={session}
      organisations={[batchCompany]}
      canManageOffers
    />,
  );
  fireEvent.click(screen.getByRole("button", { name: "Import JSON" }));
  selectBatch(
    "valid.json",
    "retry.json",
    "unknown-lecturer.json",
    "invalid.json",
  );
  const publish = await screen.findByRole("button", {
    name: "Import and assign lecturers",
  });
  expect(
    await screen.findByText(/This file is not a valid Luminovia package/),
  ).toBeVisible();
  expect(api.importCourseJsonPackage).not.toHaveBeenCalled();
  fireEvent.click(publish);
  const retry = await screen.findByRole("button", {
    name: /Retry unfinished imports/,
  });
  await waitFor(() => expect(retry).toBeEnabled());
  expect(api.importCourseJsonPackage).toHaveBeenCalledTimes(3);
  expect(api.importCourseJsonPackage).toHaveBeenCalledWith(
    expect.objectContaining({
      publish: true,
      assign: true,
      organisationId: batchCompany.id,
    }),
  );
  fireEvent.click(retry);
  await waitFor(() =>
    expect(api.importCourseJsonPackage).toHaveBeenCalledTimes(5),
  );
  const [first, repeated] = api.importCourseJsonPackage.mock.calls
    .map(([input]) => input)
    .filter((input) => input.packageData.course.title === "retry.json");
  expect(repeated.requestId).toBe(first.requestId);
  const fallback = screen.getByRole("button", {
    name: "Publish without direct assignment",
  });
  await waitFor(() => expect(fallback).toBeEnabled());
  fireEvent.click(fallback);
  await waitFor(() =>
    expect(api.importCourseJsonPackage).toHaveBeenCalledTimes(6),
  );
  const [assigned, , published] = api.importCourseJsonPackage.mock.calls
    .map(([input]) => input)
    .filter(
      (input) => input.packageData.course.title === "unknown-lecturer.json",
    );
  expect(published).toMatchObject({ publish: true, assign: false });
  expect(published.requestId).not.toBe(assigned.requestId);
  expect(operations.get("valid.json")).toBe(1);
  expect(await screen.findByText(/3 imported/)).toBeVisible();
});

it("asks for one review of parallel files and only requests a copy after the first import", async () => {
  read.mockImplementation(async (file: File) => ({
    ...packageData,
    offer: {
      ...packageData.offer,
      assignee: {
        display_name:
          file.name === "group-a.json" ? "First Lecturer" : "Second Lecturer",
      },
    },
  }));
  api.importCourseJsonPackage.mockResolvedValue(batchSuccess);
  mount(
    <CourseJsonImportTool
      session={session}
      organisations={[batchCompany]}
      canManageOffers
    />,
  );
  fireEvent.click(screen.getByRole("button", { name: "Import JSON" }));
  selectBatch("group-a.json", "group-b.json");
  const confirm = await screen.findByRole("checkbox", {
    name: "The listed files are separate parallel groups",
  });
  expect(
    screen.queryByRole("button", { name: "Import and assign lecturers" }),
  ).toBeNull();
  fireEvent.click(confirm);
  fireEvent.click(
    screen.getByRole("button", { name: "Import and assign lecturers" }),
  );
  await waitFor(() =>
    expect(api.importCourseJsonPackage).toHaveBeenCalledTimes(2),
  );
  expect(
    api.importCourseJsonPackage.mock.calls.map(([input]) => ({
      createCopy: input.createCopy,
      lecturer: input.packageData.offer.assignee.display_name,
    })),
  ).toEqual([
    { createCopy: false, lecturer: "First Lecturer" },
    { createCopy: true, lecturer: "Second Lecturer" },
  ]);
});

it("skips a matching target until the operator explicitly opts into another copy", async () => {
  read.mockImplementation(async (file: File) => ({
    ...packageData,
    course: { title: file.name },
  }));
  matching.mockResolvedValue({
    "0:course_run": [
      {
        id: "existing-run",
        kind: "course_run",
        label: "Existing fictional course",
      },
    ],
  });
  api.importCourseJsonPackage.mockResolvedValue(batchSuccess);
  mount(
    <CourseJsonImportTool
      session={session}
      organisations={[batchCompany]}
      canManageOffers
    />,
  );
  fireEvent.click(screen.getByRole("button", { name: "Import JSON" }));
  selectBatch("known.json", "new.json");
  expect(
    await screen.findByRole("link", { name: "Existing fictional course" }),
  ).toHaveAttribute("href", "/courses?run=existing-run");
  fireEvent.click(
    screen.getByRole("button", { name: "Import and assign lecturers" }),
  );
  await waitFor(() =>
    expect(api.importCourseJsonPackage).toHaveBeenCalledTimes(1),
  );
  expect(
    api.importCourseJsonPackage.mock.calls[0][0].packageData.course.title,
  ).toBe("new.json");
  const copy = screen.getByRole("checkbox", { name: "Import another copy" });
  await waitFor(() => expect(copy).toBeEnabled());
  fireEvent.click(copy);
  fireEvent.click(
    screen.getByRole("button", { name: "Import and assign lecturers" }),
  );
  await waitFor(() =>
    expect(api.importCourseJsonPackage).toHaveBeenCalledTimes(2),
  );
  expect(api.importCourseJsonPackage.mock.calls[1][0]).toMatchObject({
    createCopy: true,
    packageData: { course: { title: "known.json" } },
  });
});

it("checks the changed destination and rejects superseded match responses", async () => {
  read.mockImplementation(async (file: File) => ({
    ...packageData,
    course: { title: file.name },
  }));
  let finishOldMatch!: (result: unknown) => void;
  matching
    .mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          finishOldMatch = resolve;
        }),
    )
    .mockResolvedValueOnce({});
  mount(
    <CourseJsonImportTool
      session={session}
      organisations={[batchCompany, anotherBatchCompany]}
      canManageOffers
    />,
  );
  fireEvent.click(screen.getByRole("button", { name: "Import JSON" }));
  selectBatch("changed.json", "other.json");
  const row = await screen.findByRole("listitem", { name: "changed.json" });
  await waitFor(() => expect(matching).toHaveBeenCalledTimes(1));
  expect(
    screen.queryByRole("button", { name: "Import and assign lecturers" }),
  ).not.toBeInTheDocument();
  fireEvent.change(within(row).getByRole("combobox"), {
    target: { value: anotherBatchCompany.id },
  });
  await screen.findByRole("button", { name: "Import and assign lecturers" });
  expect(matching.mock.calls[1][0]).toEqual(
    expect.arrayContaining([
      expect.objectContaining({
        key: "0:course_run",
        organisation_id: anotherBatchCompany.id,
      }),
    ]),
  );
  expect(matching.mock.calls[0][2].aborted).toBe(true);
  finishOldMatch({
    "0:course_run": [
      { id: "obsolete", kind: "course_run", label: "Superseded record" },
    ],
  });
  expect(screen.queryByText("Superseded record")).not.toBeInTheDocument();
});

it("keeps multi-file company intake in its own draft and request workflow", async () => {
  read.mockImplementation(async (file: File) => ({
    ...packageData,
    course: { title: file.name },
    offer: file.name === "blocked.json" ? packageData.offer : null,
  }));
  api.importCompanyCourseJsonPackage.mockResolvedValue({
    ...batchSuccess,
    job_id: null,
    published: false,
  });
  mount(
    <CourseJsonImportTool
      session={session}
      organisations={[batchCompany]}
      canManageOffers={false}
      companyOnly
    />,
  );
  fireEvent.click(screen.getByRole("button", { name: "Import JSON" }));
  selectBatch("own-course.json", "blocked.json");
  const submit = await screen.findByRole("button", {
    name: "Import courses and submit assignments",
  });
  expect(
    screen.queryByRole("button", { name: "Import and assign lecturers" }),
  ).not.toBeInTheDocument();
  fireEvent.click(submit);
  expect(
    await screen.findByRole("link", { name: "Open course" }),
  ).toBeVisible();
  expect(api.importCompanyCourseJsonPackage).toHaveBeenCalledTimes(1);
  expect(api.importCompanyCourseJsonPackage).toHaveBeenCalledWith(
    expect.objectContaining({
      organisationId: batchCompany.id,
      publish: false,
      assign: false,
    }),
  );
  expect(api.importCourseJsonPackage).not.toHaveBeenCalled();
});

it("returns a concurrent existing match to review without retrying a confirmed refusal", async () => {
  read.mockImplementation(async (file: File) => ({
    ...packageData,
    course: { title: file.name },
  }));
  matching.mockResolvedValueOnce({}).mockResolvedValueOnce({
    "0:course_run": [
      {
        id: "concurrent-run",
        kind: "course_run",
        label: "New matching course",
      },
    ],
  });
  api.importCourseJsonPackage.mockImplementation(async (input) => {
    if (input.packageData.course.title === "concurrent.json")
      throw { code: "PT409", message: "course_json_existing_match" };
    return batchSuccess;
  });
  mount(
    <CourseJsonImportTool
      session={session}
      organisations={[batchCompany]}
      canManageOffers
    />,
  );
  fireEvent.click(screen.getByRole("button", { name: "Import JSON" }));
  selectBatch("concurrent.json", "valid.json");
  fireEvent.click(
    await screen.findByRole("button", {
      name: "Import and assign lecturers",
    }),
  );
  const review = await screen.findByRole("button", {
    name: "Review current match",
  });
  expect(screen.getByText("PT409")).toBeVisible();
  expect(screen.getByText(/Item 1 · Import ID/)).toBeVisible();
  await waitFor(() => expect(review).toBeEnabled());
  expect(
    screen.queryByRole("button", { name: /Retry unfinished imports/ }),
  ).not.toBeInTheDocument();
  fireEvent.click(review);
  expect(
    await screen.findByRole("link", { name: "New matching course" }),
  ).toHaveAttribute("href", "/courses?run=concurrent-run");
  expect(screen.getByRole("link", { name: "Open assignment" })).toHaveAttribute(
    "href",
    "/jobs/imported-job",
  );
  expect(api.importCourseJsonPackage).toHaveBeenCalledTimes(2);
});

const rateOnlyOffer = {
  ...packageData,
  offer: {
    ...packageData.offer,
    audience: "marketplace",
    assignee: null,
    terms: "Fictional terms",
    pricing: {
      basis: "gross",
      amount: 125.01,
      currency: "EUR",
      rate_unit: "per_hour",
    },
  },
};

it("shows the calculated single-file amount and lets the server derive it on import", async () => {
  read.mockResolvedValue(rateOnlyOffer);
  api.importCourseJsonPackage.mockResolvedValue(batchSuccess);
  mount(
    <CourseJsonImportTool
      session={session}
      organisations={[batchCompany]}
      canManageOffers
    />,
  );
  fireEvent.click(screen.getByRole("button", { name: "Import JSON" }));
  selectJson();
  expect(
    await screen.findByText("Total calculated from sessions"),
  ).toBeVisible();
  expect(screen.getByText("€250.02")).toBeVisible();
  fireEvent.click(screen.getByRole("checkbox", { name: /I reviewed/i }));
  const submit = screen.getByRole("button", { name: "Import as draft" });
  await waitFor(() => expect(submit).toBeEnabled());
  fireEvent.click(submit);
  await waitFor(() =>
    expect(api.importCourseJsonPackage).toHaveBeenCalledTimes(1),
  );
  expect(
    api.importCourseJsonPackage.mock.calls[0][0].packageData.offer.pricing,
  ).not.toHaveProperty("total_amount");
});

it("shows a derived total for each prepared file without expanding the batch rows", async () => {
  read.mockImplementation(async (file: File) => ({
    ...rateOnlyOffer,
    course: { title: file.name },
  }));
  mount(
    <CourseJsonImportTool
      session={session}
      organisations={[batchCompany]}
      canManageOffers
    />,
  );
  fireEvent.click(screen.getByRole("button", { name: "Import JSON" }));
  selectBatch("rate-a.json", "rate-b.json");
  const row = await screen.findByRole("listitem", { name: "rate-b.json" });
  expect(
    within(row).getByText("Total calculated from sessions · €250.02"),
  ).toBeVisible();
  expect(
    within(row).getByRole("button", { name: "Review file details" }),
  ).toHaveAttribute("aria-expanded", "false");
});

it("keeps the existing parallel-group review while selecting a company to apply later", async () => {
  const secondCompany = {
    ...batchCompany,
    id: "00000000-0000-4000-8000-000000000033",
    name: "Synthetic other company",
  };
  read.mockImplementation(async (file: File) => ({
    ...packageData,
    course: { title: file.name },
  }));
  mount(
    <CourseJsonImportTool
      session={session}
      organisations={[batchCompany, secondCompany]}
      canManageOffers
    />,
  );
  fireEvent.click(screen.getByRole("button", { name: "Import JSON" }));
  selectBatch("synthetic-one.json", "synthetic-two.json");
  expect(
    await screen.findByRole("button", { name: "Import and assign lecturers" }),
  ).toBeVisible();
  expect(parallelGrouping.mock.lastCall?.[0]).toHaveLength(2);
  const groupingCalls = parallelGrouping.mock.calls.length;
  const checks = matching.mock.calls.length;
  fireEvent.change(
    screen.getByRole("combobox", {
      name: "Destination company for multiple files",
    }),
    {
      target: { value: secondCompany.id },
    },
  );
  expect(parallelGrouping).toHaveBeenCalledTimes(groupingCalls);
  expect(matching).toHaveBeenCalledTimes(checks);
});
it("requires a fresh match when returning to the previous destination", async () => {
  const otherCompany = {
    ...batchCompany,
    id: "00000000-0000-4000-8000-000000000033",
    name: "Synthetic other company",
  };
  read.mockImplementation(async (file: File) => ({
    ...packageData,
    course: { title: file.name },
  }));
  mount(
    <CourseJsonImportTool
      session={session}
      organisations={[batchCompany, otherCompany]}
      canManageOffers
    />,
  );
  fireEvent.click(screen.getByRole("button", { name: "Import JSON" }));
  selectBatch("synthetic-one.json", "synthetic-two.json");
  const submit = { name: "Import and assign lecturers" };
  expect(await screen.findByRole("button", submit)).toBeVisible();
  expect(matching).toHaveBeenCalledTimes(1);
  let finishMatch!: (data: Record<string, []>) => void;
  const waiting = new Promise<Record<string, []>>((resolve) => {
    finishMatch = resolve;
  });
  matching.mockImplementation(() => waiting);
  const picker = screen.getByRole("combobox", {
    name: "Destination company for multiple files",
  });
  const switchCompany = async (value: string, count: number) => {
    fireEvent.change(picker, { target: { value } });
    fireEvent.click(
      screen.getByRole("button", { name: "Apply to all remaining files" }),
    );
    await waitFor(() => expect(matching).toHaveBeenCalledTimes(count));
  };
  try {
    await switchCompany(otherCompany.id, 2);
    expect(screen.queryByRole("button", submit)).not.toBeInTheDocument();
    await switchCompany(batchCompany.id, 3);
    expect(screen.queryByRole("button", submit)).not.toBeInTheDocument();
  } finally {
    finishMatch({});
  }
  expect(await screen.findByRole("button", submit)).toBeEnabled();
});

const internalOffer = {
  ...packageData.offer,
  internal_customer_price: 5500,
  terms: "Fictional internal teaching order.",
  assignee: { display_name: selectedLecturer.display_name },
};

it("confirms two companies and one uniquely matched platform account in a single priced import without copies", async () => {
  read.mockImplementation(async (file: File) =>
    file.name === "past.json"
      ? {
          ...packageData,
          run: {
            ...packageData.run,
            sessions: [
              {
                starts_at: "2020-03-16T08:00:00Z",
                ends_at: "2020-03-16T13:00:00Z",
              },
            ],
          },
          offer: {
            ...internalOffer,
            publication: "recorded",
            internal_customer_price: 9460,
          },
        }
      : {
          ...packageData,
          organisation_name: anotherBatchCompany.name,
          offer: internalOffer,
        },
  );
  matching.mockResolvedValue({
    "0:course_run": [
      {
        id: "existing-run",
        kind: "course_run",
        label: "Existing fictional course",
      },
    ],
  });
  api.importCourseJsonPackage.mockResolvedValue(batchSuccess);
  mount(
    <CourseJsonImportTool
      session={session}
      organisations={[batchCompany, anotherBatchCompany]}
      canManageOffers
      canImportInternalPrices
      routeOpen
    />,
  );
  selectBatch("past.json", "future.json");
  const submit = await screen.findByRole("button", {
    name: "Confirm assignment and prices and import",
  });
  expect(screen.getByText("2 orders · Selected Lecturer")).toBeVisible();
  expect(screen.getByText(/14,960.00/)).toHaveTextContent(/100% platform/);
  expect(screen.getByText(/Only a missing price can be added/)).toBeVisible();
  expect(
    screen.queryByRole("checkbox", { name: "Import another copy" }),
  ).toBeNull();
  expect(
    screen.queryByRole("button", { name: "Import all as drafts" }),
  ).toBeNull();
  expect(api.importCourseJsonPackage).not.toHaveBeenCalled();
  fireEvent.click(submit);
  await waitFor(() =>
    expect(api.importCourseJsonPackage).toHaveBeenCalledTimes(2),
  );
  for (const [organisationId, internal_customer_price] of [
    [batchCompany.id, 9460],
    [anotherBatchCompany.id, 5500],
  ]) {
    expect(api.importCourseJsonPackage).toHaveBeenCalledWith(
      expect.objectContaining({
        organisationId,
        publish: true,
        assign: true,
        createCopy: false,
        packageData: expect.objectContaining({
          offer: expect.objectContaining({
            internal_customer_price,
            assignee: {
              display_name: selectedLecturer.display_name,
              account_id: selectedLecturer.id,
            },
          }),
        }),
      }),
    );
  }
});

it("requires a manual selection for conflicting account names before importing a priced internal file", async () => {
  read.mockResolvedValue({ ...packageData, offer: internalOffer });
  marketplaceLecturers.mockResolvedValue([
    selectedLecturer,
    { ...detailLecturer, display_name: selectedLecturer.display_name },
  ]);
  api.importCourseJsonPackage.mockResolvedValue(batchSuccess);
  mount(
    <CourseJsonImportTool
      session={session}
      organisations={[batchCompany]}
      canManageOffers
      canImportInternalPrices
      routeOpen
    />,
  );
  selectJson();
  expect(
    await screen.findByText(/could not be matched uniquely/),
  ).toBeVisible();
  const submit = screen.getByRole("button", {
    name: "Confirm assignment and prices and import",
  });
  expect(submit).toBeDisabled();
  fireEvent.change(screen.getByLabelText("Destination lecturer account"), {
    target: { value: detailLecturer.id },
  });
  fireEvent.click(screen.getByRole("checkbox", { name: /I reviewed/ }));
  await waitFor(() => expect(submit).toBeEnabled());
  fireEvent.click(submit);
  await waitFor(() =>
    expect(api.importCourseJsonPackage).toHaveBeenCalledTimes(1),
  );
  expect(api.importCourseJsonPackage.mock.calls[0][0]).toMatchObject({
    publish: true,
    assign: true,
    createCopy: false,
    packageData: {
      offer: {
        internal_customer_price: 5500,
        assignee: { account_id: detailLecturer.id },
      },
    },
  });
});

function openPricedBatch(...names: string[]) {
  api.importCourseJsonPackage.mockResolvedValue(batchSuccess);
  mount(
    <CourseJsonImportTool
      session={session}
      organisations={[batchCompany, anotherBatchCompany]}
      canManageOffers
      canImportInternalPrices
      routeOpen
    />,
  );
  selectBatch(...names);
}

const confirmPrices = { name: "Confirm assignment and prices and import" };

it("leaves an identical file skipped until separately reviewed, staffed and confirmed as a parallel delivery", async () => {
  read.mockResolvedValue({ ...packageData, offer: internalOffer });
  openPricedBatch("base.json", "second.json");
  expect(
    await screen.findByText(/1 ready · 0 imported · 0 failed · 1 skipped/),
  ).toBeVisible();
  fireEvent.click(
    screen.getByRole("button", { name: "Review as a separate course" }),
  );
  const approval = await screen.findByRole("checkbox", {
    name: "The listed files are separate parallel groups",
  });
  expect(screen.queryByRole("button", confirmPrices)).toBeNull();
  const second = within(screen.getByRole("listitem", { name: "second.json" }));
  fireEvent.click(second.getByRole("button", { name: "Review file details" }));
  const account = second.getByLabelText("Destination lecturer account");
  await within(account).findByRole("option", {
    name: detailLecturer.display_name,
  });
  fireEvent.change(account, { target: { value: detailLecturer.id } });
  expect(api.importCourseJsonPackage).not.toHaveBeenCalled();
  fireEvent.click(approval);
  fireEvent.click(screen.getByRole("button", confirmPrices));
  await waitFor(() =>
    expect(api.importCourseJsonPackage).toHaveBeenCalledTimes(2),
  );
  expect(
    api.importCourseJsonPackage.mock.calls.map(([r]) => [
      r.packageData.offer.assignee.account_id,
      r.createCopy,
      r.parallelBaseKey,
    ]),
  ).toEqual([
    [selectedLecturer.id, false, undefined],
    [detailLecturer.id, true, "0"],
  ]);
});

it("keeps explicitly selected matching orders distinct and rejects using one target twice", async () => {
  read.mockImplementation(async (file: File) => ({
    ...packageData,
    offer: { ...internalOffer, terms: file.name },
  }));
  const jobs = [
    {
      id: "aaaaaaaa-0000-4000-8000-000000000001",
      kind: "job",
      label: "Fictional group",
    },
    {
      id: "bbbbbbbb-0000-4000-8000-000000000002",
      kind: "job",
      label: "Fictional group",
    },
  ];
  matching.mockResolvedValue({ "0:job": jobs, "1:job": jobs });
  openPricedBatch("first.json", "other.json");
  const [first, other] = await screen.findAllByLabelText(
    "Choose existing assignment",
  );
  expect(
    within(first).getByRole("option", { name: /Fictional group · aaaaaaaa/ }),
  ).toBeInTheDocument();
  fireEvent.change(first, { target: { value: jobs[0].id } });
  fireEvent.change(other, { target: { value: jobs[0].id } });
  expect(screen.getAllByText(/Another file already targets/)).toHaveLength(2);
  expect(screen.queryByRole("button", confirmPrices)).toBeNull();
  fireEvent.change(other, { target: { value: jobs[1].id } });
  fireEvent.click(screen.getByRole("button", confirmPrices));
  await waitFor(() =>
    expect(api.importCourseJsonPackage).toHaveBeenCalledTimes(2),
  );
  expect(
    api.importCourseJsonPackage.mock.calls.map(([r]) => [
      r.existingJobId,
      r.createCopy,
    ]),
  ).toEqual(jobs.map((job) => [job.id, false]));
});

it("skips matching files together, restores the review and explicitly copies only the selected priced row", async () => {
  read.mockImplementation(async (file: File) => ({
    ...packageData,
    course: { title: file.name },
    offer: internalOffer,
  }));
  matching.mockResolvedValue({
    "0:course_run": [{ id: "old", kind: "course_run", label: "Known course" }],
  });
  openPricedBatch("parallel.json", "other.json");
  const submit = await screen.findByRole("button", confirmPrices);
  const known = within(screen.getByRole("listitem", { name: "parallel.json" }));
  const copy = known.getByRole("checkbox", {
    name: "Import as a separate parallel course",
  });
  fireEvent.click(screen.getByRole("button", { name: "Skip all matches" }));
  expect(copy).toBeDisabled();
  expect(screen.getByText("1 order · Selected Lecturer")).toBeVisible();
  fireEvent.click(screen.getByRole("button", { name: "Reset match choices" }));
  expect(copy).not.toBeChecked();
  fireEvent.click(copy);
  fireEvent.click(
    within(screen.getByRole("listitem", { name: "other.json" })).getByLabelText(
      "Skip this file",
    ),
  );
  fireEvent.click(submit);
  await waitFor(() =>
    expect(api.importCourseJsonPackage).toHaveBeenCalledTimes(1),
  );
  expect(api.importCourseJsonPackage.mock.calls[0][0]).toMatchObject({
    name: "parallel.json",
    createCopy: true,
    assign: true,
    publish: true,
  });
});

it.each([false, true])(
  "keeps an existing priced target mutually exclusive with a parallel copy (%s)",
  async (copy) => {
    read.mockResolvedValue({ ...packageData, offer: internalOffer });
    const existingId = "00000000-0000-4000-8000-000000000066";
    matching.mockResolvedValue({
      "single:job": [{ kind: "job", id: existingId, label: "Internal run" }],
    });
    api.importCourseJsonPackage.mockResolvedValue(batchSuccess);
    mount(
      <CourseJsonImportTool
        session={session}
        organisations={[batchCompany]}
        canManageOffers
        canImportInternalPrices
        routeOpen
      />,
    );
    selectJson();
    const select = await screen.findByLabelText("Choose existing assignment");
    fireEvent.change(select, { target: { value: existingId } });
    if (copy) {
      fireEvent.click(
        screen.getByRole("checkbox", {
          name: "Import as a separate parallel course",
        }),
      );
      expect(select).not.toBeInTheDocument();
    }
    expect(api.importCourseJsonPackage).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("checkbox", { name: /I reviewed/i }));
    fireEvent.click(screen.getByRole("button", confirmPrices));
    await waitFor(() =>
      expect(api.importCourseJsonPackage).toHaveBeenCalledTimes(1),
    );
    const [submitted] = api.importCourseJsonPackage.mock.calls[0];
    expect(submitted.createCopy).toBe(copy);
    expect(submitted.existingJobId).toBe(copy ? undefined : existingId);
  },
);

it("distinguishes an upload HTTP 408 from a rejected JSON file", () => {
  const error = new Error("upload_failed");
  expect(() =>
    courseJsonFailure(error, { status: 408, material: 1, step: "upload" }),
  ).toThrow();
  const { container } = mount(
    <CourseJsonDiagnostic error={error} stage="import" />,
  );
  expect(container).toHaveTextContent("JSON_UPLOAD_TIMEOUT");
  expect(container).toHaveTextContent("JSON validation passed");
  expect(container).toHaveTextContent("HTTP 408");
});
