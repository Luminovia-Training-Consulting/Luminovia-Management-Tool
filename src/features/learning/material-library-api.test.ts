import type { Session } from "@supabase/supabase-js";
import { afterEach, expect, it, vi } from "vitest";
import {
  changeCourseMaterialMetadata,
  readAllCourseMaterials,
  removeCourseMaterialShare,
  type CourseMaterial,
} from "./material-library-api";

const requests = vi.hoisted(() => ({ rpc: vi.fn(), session: vi.fn() }));
vi.mock("../auth/mutation-session", () => ({
  checkedMutationSession: requests.session,
}));
vi.mock("../../lib/supabase", () => ({
  db: () => ({ rpc: requests.rpc }),
}));

const actor = "fictional-actor";
const session = { access_token: "fixture", user: { id: actor } } as Session;
const identity = { actor, session };
const filters = { courseId: "", search: "slides", category: "material" };

afterEach(() => vi.resetAllMocks());

it("reads every authorized page under the same actor without duplicating look-ahead rows", async () => {
  const authorize = vi.fn();
  const controller = new AbortController();
  requests.session.mockResolvedValue({
    client: { rpc: requests.rpc },
    session,
  });
  requests.rpc.mockImplementation(
    (_name, { p_offset }: { p_offset: number }) => ({
      abortSignal: (signal: AbortSignal) => {
        expect(signal).toBe(controller.signal);
        return {
          setHeader: (...header: string[]) => {
            authorize(...header);
            return Promise.resolve({
              data: Array.from({ length: p_offset ? 3 : 25 }, (_, index) => ({
                id: `row-${p_offset + index}`,
              })),
              error: null,
            });
          },
        };
      },
    }),
  );
  const rows = await readAllCourseMaterials(
    filters,
    identity,
    controller.signal,
  );
  expect(rows.map(({ id }) => id)).toEqual(
    Array.from({ length: 27 }, (_, index) => `row-${index}`),
  );
  expect(
    requests.rpc.mock.calls.map(([, options]) => options.p_offset),
  ).toEqual([0, 24]);
  expect(requests.rpc.mock.calls[0]).toEqual([
    "search_course_materials",
    {
      p_course_id: null,
      p_search: "slides",
      p_category: "material",
      p_offset: 0,
    },
  ]);
  expect(authorize.mock.calls).toEqual([
    ["Authorization", "Bearer fixture"],
    ["Authorization", "Bearer fixture"],
  ]);
});

it("does not return a partial selection when the remaining page loses permission", async () => {
  requests.session.mockResolvedValue({
    client: { rpc: requests.rpc },
    session,
  });
  requests.rpc.mockImplementation(
    (_name, { p_offset }: { p_offset: number }) => ({
      abortSignal: () => ({
        setHeader: () =>
          Promise.resolve(
            p_offset
              ? { status: 403, error: { code: "42501" } }
              : {
                  data: Array.from({ length: 25 }, (_, index) => ({
                    id: String(index),
                  })),
                  error: null,
                },
          ),
      }),
    }),
  );
  await expect(
    readAllCourseMaterials(filters, identity, new AbortController().signal),
  ).rejects.toMatchObject({ code: "42501" });
});

it.each([false, true])(
  "withdraws only the exact share and verifies the receipt (Academy: %s)",
  async (academy) => {
    requests.session.mockResolvedValue({
      client: { rpc: requests.rpc },
      session,
    });
    const authorize = vi
      .fn()
      .mockResolvedValueOnce({ data: { id: "course-share" }, error: null })
      .mockResolvedValueOnce({ data: { id: "different-share" }, error: null });
    requests.rpc.mockReturnValue({ setHeader: authorize });
    await removeCourseMaterialShare(
      "course",
      "course-share",
      academy,
      identity,
    );
    expect(authorize).toHaveBeenCalledWith("Authorization", "Bearer fixture");
    expect(requests.rpc).toHaveBeenNthCalledWith(
      1,
      academy ? "academy_course_material_action" : "course_workspace_action",
      academy
        ? {
            p_run_id: "course",
            p_action: "resource_remove",
            p_id: "course-share",
          }
        : {
            p_run_id: "course",
            p_action: "resource_remove",
            p_payload: { id: "course-share" },
            p_expected_version: 0,
          },
    );
    await expect(
      removeCourseMaterialShare("course", "course-share", academy, identity),
    ).rejects.toThrow("unconfirmed");
  },
);

it("preserves other catalogue fields and adds a tag to the exact reviewed revision", async () => {
  requests.session.mockResolvedValue({
    client: { rpc: requests.rpc },
    session,
  });
  const authorize = vi.fn().mockResolvedValue({ data: 4, error: null });
  requests.rpc.mockReturnValue({ setHeader: authorize });
  const material: CourseMaterial = {
    id: "course-share",
    course_id: "course",
    course_title: "Fictional course",
    name: "Slides.pdf",
    version: 1,
    category: "material",
    audience: "all",
    organisation_name: null,
    can_upload: true,
    can_edit_metadata: true,
    metadata_revision: 3,
    metadata: {
      title: "Reviewed title",
      description: "",
      subject: "Subject",
      licence: "",
      language: "en",
      library_archived: true,
      tags: ["existing"],
    },
  };
  await changeCourseMaterialMetadata(material, { tag: "new" }, identity);
  expect(requests.rpc).toHaveBeenCalledWith("set_course_material_metadata", {
    p_resource_id: "course-share",
    p_expected_revision: 3,
    p_metadata: { ...material.metadata, tags: ["existing", "new"] },
  });
  expect(authorize).toHaveBeenCalledWith("Authorization", "Bearer fixture");
});
