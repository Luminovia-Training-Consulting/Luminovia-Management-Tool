// @vitest-environment node
/** Preserve repeated attachment bytes as distinct reviewed versions on exact retries. */
import { createHash } from "node:crypto";
import type { Session } from "@supabase/supabase-js";
import { beforeEach, expect, it, vi } from "vitest";
import { importCourseJsonPackage } from "./course-json-api";
import { courseJsonExample } from "./course-json-package";

const fixture = vi.hoisted(() => ({
  upload: vi.fn(),
  rpc: vi.fn(),
  from: vi.fn(),
}));
vi.mock("../files/api", () => ({ uploadDocument: fixture.upload }));
vi.mock("../learning/api", () => ({}));
vi.mock("../auth/mutation-session", () => ({
  checkedMutationSession: async (_actor: string, session: Session) => ({
    client: fixture,
    session,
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
  fixture.rpc.mockReturnValue({
    setHeader: async () => ({ data: receipt, error: null }),
  });
  const lookup = {
    select: () => lookup,
    eq: () => lookup,
    is: () => lookup,
    setHeader: () => lookup,
    maybeSingle: async () => ({ data: null, error: null }),
  };
  fixture.from.mockReturnValue(lookup);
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
