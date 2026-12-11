/** Browser downloads for portable course packages, examples and the exchange schema. */
import { downloadCourseJson } from "./course-json-save";
import {
  courseJsonExample,
  courseJsonExampleFilenames,
  courseJsonPortableSchema,
  type CourseJsonExampleKind,
} from "./course-json-package";

export { downloadCourseJson };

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
    delete pricing.platform_share_fixed_total;
    example.offer = { ...example.offer, pricing };
  }
  downloadCourseJson(example, courseJsonExampleFilenames[kind]);
}
