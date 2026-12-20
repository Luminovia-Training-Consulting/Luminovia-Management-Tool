// @vitest-environment node
/** Preserve repeated attachment bytes as distinct reviewed versions on exact retries. */
import { createHash } from "node:crypto";
import type { Session } from "@supabase/supabase-js";
import { beforeEach, expect, it, vi } from "vitest";
import { importCourseJsonPackage } from "./course-json-api";
import { courseJsonExample } from "./course-json-package";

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
