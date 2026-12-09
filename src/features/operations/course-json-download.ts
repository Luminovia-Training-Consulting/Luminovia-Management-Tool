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
