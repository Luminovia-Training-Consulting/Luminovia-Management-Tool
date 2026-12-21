// Optional local acceptance check for a real course JSON or ZIP sample.
// The sample stays outside the repository and no import is submitted.
import { readFile, stat } from "node:fs/promises";
import { basename } from "node:path";
import { expect, it } from "vitest";
import {
  maxCourseJsonBatchBytes,
  readCourseJsonBatch,
} from "../shared/courses/course-json-batch";

import { prepareCourseJsonImport } from "../shared/courses/prepare";

const sample = process.env.COURSE_IMPORT_SAMPLE;

it.skipIf(!sample)(
  "previews every package in the local course import sample",
  async () => {
    const size = (await stat(sample!)).size;
    expect(size).toBeLessThanOrEqual(maxCourseJsonBatchBytes);
    const bytes = await readFile(sample!);
    const rows = await readCourseJsonBatch([
      new File([new Uint8Array(bytes)], basename(sample!)),
    ]);
    // Keep personal data and file names out of test reports.
    const results = rows.map((row, index) => ({
      index: index + 1,
      status: row.status,
    }));
    expect(results.length).toBeGreaterThan(0);
    expect(results.filter((row) => row.status !== "ready")).toEqual([]);
    for (const row of rows) {
      if (row.status !== "ready") continue;
      let prepared = 0;
      const command = await prepareCourseJsonImport(
        {
          packageData: row.packageData,
          organisationId: crypto.randomUUID(),
          requestId: crypto.randomUUID(),
          publish: false,
          assign: false,
        },
        async () => {
          prepared++;
          return crypto.randomUUID();
        },
      );
      const expected = (row.packageData.materials ?? []).filter(
        (item) => item.mime_type !== "application/pdf",
      ).length;
      expect(prepared).toBe(expected);
      expect(command.p_payload.materials.length).toBe(prepared);
    }
  },
  60_000,
);
