// @vitest-environment node
/** Check the downloadable examples against the real file reader and transfer schema. */
import { readFile } from "node:fs/promises";
import { describe, expect, it } from "vitest";
import {
  courseJsonExample,
  courseJsonPackageSchema,
  courseJsonPortableSchema,
  decodeCourseJsonBytes,
  encodeCourseJsonBytes,
  readCourseJsonPackage,
} from "./course-json-package";

/** Use the same JSON serialization as the download and a real File as input. */
function jsonFile(payload: unknown) {
  return new File([JSON.stringify(payload)], "beispiel.json", {
    type: "application/json",
  });
}

describe("portable course JSON", () => {
  it("keeps the documented example and schema in sync with the app downloads", async () => {
    const docs = new URL(
      "../../../scripts/examples/course-json/",
      import.meta.url,
    );
    const [example, schema] = await Promise.all([
      readFile(new URL("luminovia-auftrag-beispiel.json", docs), "utf8"),
      readFile(new URL("luminovia-kurs-v1.schema.json", docs), "utf8"),
    ]);
    expect(JSON.parse(example)).toEqual(courseJsonExample("offer"));
    expect(JSON.parse(schema)).toEqual(courseJsonPortableSchema());
  });

  it.each(["template", "course", "offer"] as const)(
    "accepts the downloadable %s example",
    async (kind) => {
      const payload = courseJsonExample(kind);
      await expect(readCourseJsonPackage(jsonFile(payload))).resolves.toEqual(
        payload,
      );
      const file = payload.materials?.[0];
      if (file) {
        const bytes = decodeCourseJsonBytes(file);
        expect(new TextDecoder().decode(bytes)).toBe(
          "Material zur Beispielschulung.\n",
        );
        expect(encodeCourseJsonBytes(bytes)).toBe(file.content_base64);
      }
    },
  );

  it("rejects adjusted material bytes even when metadata and length are valid", async () => {
    const payload = courseJsonExample("course");
    const [file] = payload.materials!;
    payload.materials = [{ ...file, sha256: "f".repeat(64) }];
    await expect(
      readCourseJsonPackage(jsonFile(payload)),
    ).rejects.toMatchObject({
      issues: [expect.objectContaining({ path: "materials.0.sha256" })],
    });
  });

  it("requires a complete non-overlapping schedule and marketplace terms", () => {
    const payload = courseJsonExample("offer");
    expect(
      courseJsonPackageSchema.safeParse({ ...payload, run: null }).success,
    ).toBe(false);
    const run = payload.run!;
    expect(
      courseJsonPackageSchema.safeParse({
        ...payload,
        run: { ...run, sessions: [run.sessions[0], run.sessions[0]] },
      }).success,
    ).toBe(false);
    expect(
      courseJsonPackageSchema.safeParse({
        ...payload,
        offer: { ...payload.offer, terms: undefined },
      }).success,
    ).toBe(false);
  });
});
