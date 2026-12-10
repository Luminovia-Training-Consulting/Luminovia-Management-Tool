/** Browser downloads for portable course packages, examples and the exchange schema. */
import { saveBlob } from "../../lib/blob-download";
import {
  courseJsonExample,
  courseJsonExampleFilenames,
  courseJsonPortableSchema,
  type CourseJsonExampleKind,
} from "./course-json-package";

/** Save the reviewed JSON with the caller's portable filename. */
export function downloadCourseJson(value: unknown, filename: string) {
  saveBlob(
    new Blob([JSON.stringify(value, null, 2) + "\n"], {
      type: "application/json",
    }),
    filename,
  );
}

/** Generate the file schema from the same shapes used by the import reader. */
export function downloadCourseJsonSchema() {
  downloadCourseJson(
    courseJsonPortableSchema(),
    "luminovia-kurs-v1.schema.json",
  );
}

/** Provide an immediately editable example for each supported exchange kind. */
export function downloadCourseJsonExample(
  kind: CourseJsonExampleKind = "course",
) {
  downloadCourseJson(courseJsonExample(kind), courseJsonExampleFilenames[kind]);
}

/** Use the same format while leaving company-restricted choices out of its examples. */
export function downloadCompanyCourseJsonExample(kind: CourseJsonExampleKind) {
  const example = courseJsonExample(kind);
  delete example.materials;
  if (example.run) {
    example.run = { ...example.run };
    delete example.run.delivery;
  }
  if (example.offer?.pricing) {
    const pricing = { ...example.offer.pricing };
    delete pricing.platform_percent;
    delete pricing.platform_share_per_teaching_day;
    example.offer = { ...example.offer, pricing };
  }
  downloadCourseJson(example, courseJsonExampleFilenames[kind]);
}
