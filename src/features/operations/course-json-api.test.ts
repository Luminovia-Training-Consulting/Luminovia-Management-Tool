// @vitest-environment node
/** Preserve repeated attachment bytes as distinct reviewed versions on exact retries. */
import { createHash } from "node:crypto";
import type { Session } from "@supabase/supabase-js";
import { beforeEach, expect, it, vi } from "vitest";
import { importCourseJsonPackage } from "./course-json-api";
import { courseJsonContext } from "./course-json-context";
import {
  courseJsonExample,
  readCourseJsonPackage,
} from "./course-json-package";

const fixture = vi.hoisted(() => ({
  auth: { refreshSession: vi.fn() },
  current: vi.fn(),
  upload: vi.fn(),
  rpc: vi.fn(),
  indexRpc: vi.fn(),
  from: vi.fn(),
}));
vi.mock("../../lib/supabase", () => ({
  db: () => ({ rpc: fixture.indexRpc }),
}));
vi.mock("../files/api", () => ({ uploadDocument: fixture.upload }));
vi.mock("../learning/api", () => ({}));
vi.mock("../auth/mutation-session", () => ({
  checkedMutationSession: async (_actor: string, session: Session) => ({
    client: fixture,
    session: fixture.current() ?? session,
  }),
}));

const actor = "934d9c2c-cdd7-44f2-b814-ac9237ca8afb";
const requestId = "934d9c2c-cdd7-44f2-b814-ac9237ca8afc";
const firstVersion = "934d9c2c-cdd7-44f2-b814-ac9237ca8afd";
const secondVersion = "934d9c2c-cdd7-44f2-b814-ac9237ca8afe";
const session = { user: { id: actor }, access_token: "fixture" } as Session;
const receipt = {
  template_id: actor,
  course_run_id: actor,
  job_id: actor,
  published: false,
};

beforeEach(() => {
  vi.clearAllMocks();
  fixture.current.mockReset();
  fixture.auth.refreshSession.mockReset();
  const makeRequest = <T>(data: T) => {
    const request = {
      setHeader: vi.fn(() => request),
      abortSignal: vi.fn(() => request),
      then: (resolve: (value: { data: T; error: null }) => unknown) =>
        Promise.resolve({ data, error: null }).then(resolve),
    };
    return request;
  };
  fixture.rpc.mockImplementation(() => makeRequest(receipt));
  fixture.indexRpc.mockImplementation(() => makeRequest(null));
  const lookup = {
    select: () => lookup,
    eq: () => lookup,
    is: () => lookup,
    setHeader: () => lookup,
    maybeSingle: async () => ({ data: null, error: null }),
  };
  fixture.from.mockReturnValue(lookup);
});

it.each([401, 403])(
  "only replays a rejected import after a 401 (%i)",
  async (status) => {
    const error = { code: status === 401 ? "PGRST301" : "42501" };
    const setHeader = vi.fn(() =>
      Promise.resolve({ status, error, data: null }),
    );
    fixture.rpc.mockReturnValueOnce({ setHeader });
    fixture.auth.refreshSession.mockImplementation(async () => {
      fixture.current.mockReturnValue({ ...session, access_token: "rotated" });
      return { error: null };
    });
    const run = importCourseJsonPackage({
      session,
      requestId,
      organisationId: actor,
      publish: false,
      assign: false,
      createCopy: false,
      packageData: { ...courseJsonExample("offer"), materials: [] },
    });
    if (status === 403) {
      await expect(run).rejects.toEqual(error);
      expect(fixture.auth.refreshSession).not.toHaveBeenCalled();
      expect(fixture.rpc).toHaveBeenCalledTimes(1);
      return;
    }
    await expect(run).resolves.toEqual(receipt);
    expect(fixture.auth.refreshSession).toHaveBeenCalledTimes(1);
    expect(fixture.rpc).toHaveBeenCalledTimes(2);
    expect(fixture.rpc.mock.calls[1]).toEqual(fixture.rpc.mock.calls[0]);
    expect(fixture.rpc.mock.results[1].value.setHeader).toHaveBeenCalledWith(
      "Authorization",
      "Bearer rotated",
    );
  },
);

it("stages a staff PDF privately and preserves nine sessions and gross pricing in a marketplace batch draft", async () => {
  const course = courseJsonExample("course");
  const pdf = Buffer.from("%PDF-1.4\n% Fictional course outline\n%%EOF");
  const sha256 = createHash("sha256").update(pdf).digest("hex");
  const sessions = Array.from({ length: 9 }, (_, index) => ({
    starts_at: `2031-02-${10 + index}T09:00:00+01:00`,
    ends_at: `2031-02-${10 + index}T12:00:00+01:00`,
  }));
  const offer = {
    linked_course: true,
    title: course.course.title,
    description: course.course.description,
    topics: [],
    audience: "marketplace",
    terms: "Fiktiver Kurs",
    requires_contract: true,
    publication: "draft",
    pricing: {
      basis: "gross",
      amount: 1200,
      total_amount: 1200,
      currency: "EUR",
      rate_unit: "fixed_total",
      platform_share_fixed_total: 200,
    },
  };
  const input = {
    ...course,
    run: {
      ...course.run,
      sessions,
      delivery: {
        defaults: { mode: "online" },
        overrides_enabled: false,
        overrides: [],
      },
    },
    offer,
    materials: [
      {
        name: "outline.pdf",
        mime_type: "application/pdf",
        sha256,
        size_bytes: pdf.length,
        audience: "staff",
        category: "material",
        content_base64: pdf.toString("base64"),
      },
    ],
  };
  const packageData = await readCourseJsonPackage(
    new File([JSON.stringify(input)], "course.json"),
  );
  fixture.upload.mockResolvedValueOnce({
    status: "clean",
    current_version_id: firstVersion,
  });
  await importCourseJsonPackage({
    session,
    packageData,
    requestId,
    organisationId: actor,
    publish: false,
    assign: false,
    createCopy: false,
  });
  expect(fixture.upload).toHaveBeenCalledWith(
    expect.objectContaining({ name: "outline.pdf", type: "application/pdf" }),
    expect.objectContaining({
      scope: "personal",
      kind: "material",
      expectedActor: actor,
    }),
  );
  expect(fixture.rpc).toHaveBeenCalledWith("import_course_json_batch_item", {
    p_request_id: requestId,
    p_organisation_id: actor,
    p_create_copy: false,
    p_publish: false,
    p_payload: expect.objectContaining({
      run: expect.objectContaining({ sessions }),
      offer,
      materials: [
        {
          version_id: firstVersion,
          sha256,
          audience: "staff",
          category: "material",
        },
      ],
    }),
  });
});

it("reuses the private upload reservation after the scanner recovers", async () => {
  const course = courseJsonExample("offer");
  const input = {
    session,
    requestId,
    organisationId: actor,
    publish: false,
    assign: false,
    packageData: {
      ...course,
      materials: [{ ...course.materials![0], audience: "staff" as const }],
    },
  };
  const error = Object.assign(new Error("scanner_unavailable"), {
    status: 503,
  });
  fixture.upload
    .mockRejectedValueOnce(error)
    .mockResolvedValueOnce({
      status: "clean",
      current_version_id: firstVersion,
    });
  await expect(importCourseJsonPackage(input)).rejects.toBe(error);
  expect(courseJsonContext(error)).toEqual({
    material: 1,
    step: "upload",
    status: 503,
  });
  expect(fixture.rpc).not.toHaveBeenCalled();
  await expect(importCourseJsonPackage(input)).resolves.toEqual(receipt);
  expect(fixture.upload.mock.calls[0][1].clientId).toBe(
    fixture.upload.mock.calls[1][1].clientId,
  );
  expect(fixture.rpc).toHaveBeenCalledTimes(1);
});

it.each(["staff", "job_before"] as const)(
  "reuses two different deterministic IDs for identical %s uploads",
  async (audience) => {
    const course = courseJsonExample("offer");
    const file = { ...course.materials![0], audience };
    const expected = (version: 1 | 2) => {
      const fields = [
        `course-json-material-v${version}`,
        requestId,
        audience,
        file.name,
        file.mime_type,
        file.sha256,
      ];
      if (version === 2) fields.push("2");
      const bytes = createHash("sha256")
        .update(fields.join("\0"))
        .digest()
        .subarray(0, 16);
      bytes[6] = 0x80 | (bytes[6] & 15);
      bytes[8] = 0x80 | (bytes[8] & 63);
      const hex = bytes.toString("hex");
      return [
        hex.slice(0, 8),
        hex.slice(8, 12),
        hex.slice(12, 16),
        hex.slice(16, 20),
        hex.slice(20),
      ].join("-");
    };
    fixture.upload.mockImplementation(async (_file, { clientId }) => ({
      status: "clean",
      current_version_id:
        clientId === expected(1) ? firstVersion : secondVersion,
    }));
    const input = {
      session,
      requestId,
      organisationId: actor,
      publish: false,
      assign: false,
      packageData: { ...course, materials: [file, { ...file }] },
    };
    await expect(importCourseJsonPackage(input)).resolves.toEqual(receipt);
    await expect(importCourseJsonPackage(input)).resolves.toEqual(receipt);
    expect(
      fixture.upload.mock.calls.map(([, options]) => options.clientId),
    ).toEqual([expected(1), expected(2), expected(1), expected(2)]);
    expect(
      fixture.rpc.mock.calls[0][1].p_payload.materials.map(
        ({ version_id }: { version_id: string }) => version_id,
      ),
    ).toEqual([firstVersion, secondVersion]);
    expect(fixture.rpc.mock.calls[0]).toEqual(fixture.rpc.mock.calls[1]);
  },
);

it("binds a reviewed existing job only to the staff request and refuses file-supplied overrides", async () => {
  const base = courseJsonExample("company");
  const offer = {
    ...base.offer!,
    publication: "published" as const,
    internal_customer_price: 5500,
    assignee: { display_name: "Test", account_id: actor },
  };
  const packageData = { ...base, materials: [], offer };
  const input = {
    session,
    requestId,
    packageData,
    organisationId: actor,
    publish: true,
    assign: true,
    createCopy: false,
    existingJobId: firstVersion,
  };
  await importCourseJsonPackage(input);
  expect(fixture.rpc).toHaveBeenCalledWith(
    "import_course_json_batch_item",
    expect.objectContaining({
      p_create_copy: false,
      p_payload: expect.objectContaining({
        offer: expect.objectContaining({ existing_job_id: firstVersion }),
      }),
    }),
  );
  expect(offer).not.toHaveProperty("existing_job_id");
  await expect(
    importCourseJsonPackage({ ...input, createCopy: true }),
  ).rejects.toThrow("course_json_existing_match");
  await expect(
    importCourseJsonPackage({
      ...input,
      packageData: {
        ...packageData,
        offer: { ...offer, existing_job_id: secondVersion },
      },
    } as typeof input),
  ).rejects.toThrow();
  expect(fixture.rpc).toHaveBeenCalledTimes(1);
});
