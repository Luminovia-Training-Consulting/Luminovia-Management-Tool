// @vitest-environment node
/** Validate collection parsing and the browser's use of stable native request identities. */
import { describe, expect, it, vi } from "vitest";
import { TextReader, Uint8ArrayWriter, ZipWriter } from "@zip.js/zip.js";
import { z } from "zod";
import {
  applyCourseJsonBatch,
  courseJsonParallelGroups,
  createCourseJsonBatchPlan,
  maxCourseJsonBatchBytes,
  maxCourseJsonBatchFiles,
  readCourseJsonBatch,
  type CourseJsonBatchAttempt,
  type CourseJsonBatchReadyEntry,
  type CourseJsonBatchSelection,
} from "./course-json-batch";
import { courseJsonExample } from "./course-json-package";
import { courseJsonFailure } from "./course-json-context";

const actor = "b7f914fb-5ed0-4715-a433-cf5f52dd5339";
const otherActor = "f4573bbd-ab98-4384-bee5-b2e05a62a8b7";
const company = "bc71ad30-e75b-470b-a9e1-9ae0936d25ac";
const otherCompany = "7b8aff91-f229-4923-9eb3-13bd3d9d80dd";

function template(title: string, extra = {}) {
  return {
    format: "luminovia.course",
    version: 1,
    course: { title },
    ...extra,
  };
}

function file(name: string, payload: unknown) {
  return new File([JSON.stringify(payload)], name, {
    type: "application/json",
  });
}

/** Build actual nested ZIP bytes without relying on filename extensions in the reader fixtures. */
async function archive(name: string, entries: Record<string, string>) {
  const zip = new ZipWriter(new Uint8ArrayWriter(), { useWebWorkers: false });
  for (const [path, content] of Object.entries(entries))
    await zip.add(path, new TextReader(content));
  return new File([await zip.close()], name);
}

async function offers() {
  const entries = await readCourseJsonBatch([
    file("Unveröffentlicht.json", template("Fiktiver Kurs")),
    file("Auftrag.json", courseJsonExample("offer")),
  ]);
  return entries.filter((entry) => entry.status === "ready");
}

function selection(entry: CourseJsonBatchReadyEntry): CourseJsonBatchSelection {
  return {
    entry,
    organisationId: company,
    publish: Boolean(entry.packageData.offer),
    assign: Boolean(entry.packageData.offer?.assignee),
  };
}

describe("batch portable course JSON preview", () => {
  it("verifies every file, accepts distinct payloads with the same filename and identifies renamed copies", async () => {
    const broken = structuredClone(courseJsonExample("course"));
    broken.materials![0].sha256 = "f".repeat(64);
    const entries = await readCourseJsonBatch([
      file("Kurs.json", template("Erster Kurs")),
      new File(["{"], "Defekt.json"),
      file("Kurs.json", template("Zweiter Kurs")),
      new File(
        [
          '{ "version": 1, "materials": [], "format":"luminovia.course","course": { "title": "Erster Kurs" }, "run": null}',
        ],
        "Umbenannte Kopie.json",
      ),
      file("Nicht verifiziert.json", broken),
      file("Datei mit anderem Format.json", {
        format: "luminovia.record.change",
        version: 1,
      }),
    ]);
    expect(entries).toMatchObject([
      {
        key: "0",
        name: "Kurs.json",
        status: "ready",
        packageData: { course: { title: "Erster Kurs" } },
      },
      {
        key: "1",
        name: "Defekt.json",
        status: "invalid",
        error: { issues: [{ path: "$" }] },
      },
      {
        key: "2",
        name: "Kurs.json",
        status: "ready",
        packageData: { course: { title: "Zweiter Kurs" } },
      },
      {
        key: "3",
        name: "Umbenannte Kopie.json",
        status: "duplicate",
        firstFilename: "Kurs.json",
      },
      {
        key: "4",
        name: "Nicht verifiziert.json",
        status: "invalid",
        error: { issues: [{ path: "materials.0.sha256" }] },
      },
      {
        key: "5",
        name: "Datei mit anderem Format.json",
        status: "invalid",
        error: {
          issues: expect.arrayContaining([
            expect.objectContaining({ path: "format" }),
          ]),
        },
      },
    ]);
  });

  it("accepts one selection of 105 structurally valid course packages", async () => {
    const files = Array.from({ length: 105 }, (_, index) =>
      file(`Kurs-${index}.json`, template(`Fiktiver Kurs ${index}`)),
    );
    const previews = await readCourseJsonBatch(files);
    expect(previews.filter(({ status }) => status === "ready")).toHaveLength(
      105,
    );
  });

  it("expands a nested ZIP and deduplicates its course JSON against separately chosen files", async () => {
    const bundle = await archive("Planung.ZIP", {
      "Ausschreibungen/Kurs.json": JSON.stringify(template("Fiktiver Kurs")),
      "Planung/Kurs.json": JSON.stringify(template("Zweiter Kurs")),
      "Prüfung/schema.json": JSON.stringify({
        $schema: "https://json-schema.org/draft/2020-12/schema",
      }),
      "Prüfung/Abgleich.csv": "Fiktiver Prüfbericht",
      "Planung/Defekt.json": "{",
    });
    const entries = await readCourseJsonBatch([
      file("Einzeln.json", template("Fiktiver Kurs")),
      bundle,
    ]);
    expect(entries).toMatchObject([
      { name: "Einzeln.json", status: "ready" },
      {
        name: "Planung.ZIP / Ausschreibungen/Kurs.json",
        status: "duplicate",
        firstFilename: "Einzeln.json",
      },
      {
        name: "Planung.ZIP / Planung/Kurs.json",
        status: "ready",
        packageData: { course: { title: "Zweiter Kurs" } },
      },
      { name: "Planung.ZIP / Planung/Defekt.json", status: "invalid" },
    ]);
  });

  it("reports unusable and damaged ZIP archives separately", async () => {
    const report = await archive("Bericht.zip", {
      "Plan.json": '{"format":"luminovia.platform.plan"}',
    });
    await expect(readCourseJsonBatch([report])).rejects.toThrow(
      "course_json_archive_empty",
    );
    const invalid = new File(["this is not a ZIP"], "Defekt.zip");
    await expect(readCourseJsonBatch([invalid])).rejects.toMatchObject({
      filename: "Defekt.zip",
    });
  });

  it("stops after the JSON selection limit even inside a ZIP", async () => {
    const bundle = await archive(
      "Zu viele.zip",
      Object.fromEntries(
        Array.from({ length: maxCourseJsonBatchFiles + 1 }, (_, index) => [
          `Berichte/${index}.json`,
          "{}",
        ]),
      ),
    );
    await expect(readCourseJsonBatch([bundle])).rejects.toThrow(
      "course_json_batch_file_count",
    );
  });

  it("checks aggregate bounds before reading any file", async () => {
    const input = file("Fiktiv.json", template("Kurs"));
    const read = vi.spyOn(input, "text");
    await expect(
      readCourseJsonBatch(
        Array.from({ length: maxCourseJsonBatchFiles + 1 }, () => input),
      ),
    ).rejects.toThrow("course_json_batch_file_count");
    Object.defineProperty(input, "size", {
      value: maxCourseJsonBatchBytes + 1,
    });
    await expect(readCourseJsonBatch([input])).rejects.toThrow(
      "course_json_batch_bytes",
    );
    expect(read).not.toHaveBeenCalled();
  });
});

describe("batch native import requests", () => {
  it("uses the same reviewed command after renaming, reordering or reselecting files", async () => {
    const [draft, offer] = await offers();
    const first = await createCourseJsonBatchPlan(
      [selection(draft), selection(offer)],
      actor,
    );
    const reparsed = await readCourseJsonBatch([
      file("Anderer Name.json", courseJsonExample("offer")),
      file(
        "Gleicher Inhalt.json",
        template("Fiktiver Kurs", {
          run: null,
          organisation_name: null,
          offer: null,
          materials: [],
        }),
      ),
    ]);
    const next = await createCourseJsonBatchPlan(
      reparsed.filter((entry) => entry.status === "ready").map(selection),
      actor,
    );
    expect(next.map(({ requestId }) => requestId)).toEqual(
      first.map(({ requestId }) => requestId).reverse(),
    );
    expect(next.map(({ packageData }) => packageData)).toEqual(
      first.map(({ packageData }) => packageData).reverse(),
    );
    expect(first[1]).toMatchObject({
      organisationId: company,
      publish: true,
      assign: true,
    });
    expect(
      first.every(({ requestId }) => z.uuid().safeParse(requestId).success),
    ).toBe(true);

    const [differentActor] = await createCourseJsonBatchPlan(
      [selection(offer)],
      otherActor,
    );
    const resolutions = await Promise.all([
      createCourseJsonBatchPlan(
        [{ ...selection(offer), organisationId: otherCompany }],
        actor,
      ),
      createCourseJsonBatchPlan(
        [{ ...selection(offer), assign: false }],
        actor,
      ),
      createCourseJsonBatchPlan(
        [{ ...selection(offer), publish: false, assign: false }],
        actor,
      ),
    ]);
    const requestKeys = [first[1], differentActor, ...resolutions.flat()].map(
      ({ requestId }) => requestId,
    );
    expect(new Set(requestKeys).size).toBe(5);
  });

  it("copies reviewed values and checks destination, publication, assignment and duplicate selection before execution", async () => {
    const [draft, offer] = await offers();
    await expect(
      createCourseJsonBatchPlan(
        [selection(draft), { ...selection(offer), organisationId: null }],
        actor,
      ),
    ).rejects.toThrow("course_json_batch_destination");
    await expect(
      createCourseJsonBatchPlan(
        [{ ...selection(draft), publish: true }],
        actor,
      ),
    ).rejects.toThrow("course_json_offer_required");
    await expect(
      createCourseJsonBatchPlan(
        [{ ...selection(offer), publish: false }],
        actor,
      ),
    ).rejects.toThrow("course_json_assignment_requires_publication");
    await expect(
      createCourseJsonBatchPlan([selection(draft), selection(draft)], actor),
    ).rejects.toThrow("course_json_batch_duplicate_selection");

    const [attempt] = await createCourseJsonBatchPlan(
      [selection(draft)],
      actor,
    );
    draft.packageData.course.title = "Geänderter Titel";
    expect(attempt.packageData.course.title).toBe("Fiktiver Kurs");
  });

  it("keeps recorded destinations and explicit copies distinct after two rows select the same account", async () => {
    const [otherRow, entry] = await offers();
    const first = selection(entry);
    const second = selection({ ...otherRow, packageData: entry.packageData });
    const duplicatePlan = await createCourseJsonBatchPlan(
      [first, second],
      actor,
    );
    const importOne = vi.fn().mockResolvedValue("imported");
    const outcomes = await applyCourseJsonBatch(duplicatePlan, importOne);
    expect(outcomes.map(({ status }) => status)).toEqual([
      "imported",
      "failed",
    ]);
    expect(outcomes[1]).toHaveProperty(
      "error.message",
      "course_json_duplicate_reviewed_item",
    );
    expect(importOne).toHaveBeenCalledTimes(1);

    const differentCompany = { ...second, organisationId: otherCompany };
    const scoped = await createCourseJsonBatchPlan(
      [first, differentCompany],
      actor,
    );
    expect(scoped.map(({ organisationId }) => organisationId)).toEqual([
      company,
      otherCompany,
    ]);
    expect(scoped[0].requestId).not.toBe(scoped[1].requestId);
    const repeat = await createCourseJsonBatchPlan(
      [differentCompany, first],
      actor,
    );
    expect(repeat.map(({ requestId }) => requestId)).toEqual(
      scoped.map(({ requestId }) => requestId).reverse(),
    );

    const copy = { ...second, createCopy: true, parallelBaseKey: entry.key };
    const [base, sibling] = await createCourseJsonBatchPlan(
      [first, copy],
      actor,
    );
    expect(sibling).toMatchObject({
      createCopy: true,
      parallelBaseKey: entry.key,
    });
    expect(sibling.requestId).not.toBe(base.requestId);
  });

  it("replays a transient failure once with the same request and never retries a refused assignment automatically", async () => {
    const [draft, offer] = await offers();
    const attempts = await createCourseJsonBatchPlan(
      [selection(draft), selection(offer)],
      actor,
    );
    const refused = {
      code: "22023",
      message: "course_json_assignee_ineligible",
    };
    const importer = vi
      .fn()
      .mockRejectedValueOnce(new TypeError("Failed to fetch"))
      .mockResolvedValueOnce("committed")
      .mockRejectedValueOnce(refused);
    const outcomes = await applyCourseJsonBatch(attempts, importer);
    expect(outcomes.map(({ status }) => status)).toEqual([
      "imported",
      "failed",
    ]);
    expect(importer.mock.calls.map(([attempt]) => attempt.requestId)).toEqual([
      attempts[0].requestId,
      attempts[0].requestId,
      attempts[1].requestId,
    ]);
  });

  it.each([408, 503])(
    "pauses the remaining batch after one exact upload replay (HTTP %i)",
    async (status) => {
      const attempts = await createCourseJsonBatchPlan(
        (await offers()).map(selection),
        actor,
      );
      const importer = vi.fn(async (attempt: CourseJsonBatchAttempt) => {
        expect(attempt.requestId).toBe(attempts[0].requestId);
        return courseJsonFailure(
          new Error(status === 408 ? "upload_failed" : "scanner_unavailable"),
          {
            status,
            material: 1,
            step: "upload",
          },
        );
      });
      const outcomes = await applyCourseJsonBatch(attempts, importer);
      expect(outcomes).toMatchObject([
        { status: "failed", key: attempts[0].key },
      ]);
      expect(importer.mock.calls.map(([attempt]) => attempt.requestId)).toEqual(
        [attempts[0].requestId, attempts[0].requestId],
      );
    },
  );

  it("keeps company and staff requests separate for the same dual-role account", async () => {
    const [draft, offer] = await offers();
    const [companyDraft] = await createCourseJsonBatchPlan(
      [selection(draft)],
      actor,
      "company",
    );
    const [staffDraft] = await createCourseJsonBatchPlan(
      [selection(draft)],
      actor,
      "staff",
    );
    expect(companyDraft.requestId).not.toBe(staffDraft.requestId);
    await expect(
      createCourseJsonBatchPlan([selection(offer)], actor, "company"),
    ).rejects.toThrow("company_course_json_package");
  });

  it("creates a distinct plan only for an explicitly reviewed additional copy and keeps its retry key", async () => {
    const [entry] = await offers();
    const request = selection(entry);
    const [original] = await createCourseJsonBatchPlan([request], actor);
    const [copy] = await createCourseJsonBatchPlan(
      [{ ...request, createCopy: true }],
      actor,
    );
    const [anotherCopy] = await createCourseJsonBatchPlan(
      [{ ...request, createCopy: true }],
      actor,
    );
    expect(copy.createCopy).toBe(true);
    expect(
      new Set([original.requestId, copy.requestId, anotherCopy.requestId]).size,
    ).toBe(3);

    const importer = vi
      .fn()
      .mockRejectedValueOnce(new Error("No reply"))
      .mockResolvedValueOnce({});
    await applyCourseJsonBatch([copy], importer);
    await applyCourseJsonBatch([copy], importer);
    expect(importer.mock.calls.map(([attempt]) => attempt.requestId)).toEqual([
      copy.requestId,
      copy.requestId,
    ]);
  });

  it("groups only candidates with the same destination, title and full schedule", () => {
    const kind = "course_run" as const;
    const sessions = [
      { starts_at: "2030-10-10T08:00:00Z", ends_at: "2030-10-10T10:00:00Z" },
    ];
    const first = {
      key: "a:course_run",
      kind,
      organisation_id: company,
      title: " Kurs ",
      sessions,
    };
    const second = {
      ...first,
      key: "b:course_run",
      title: "kurs",
      sessions: [
        {
          starts_at: "2030-10-10T10:00:00+02:00",
          ends_at: "2030-10-10T12:00:00+02:00",
        },
      ],
    };
    expect(
      courseJsonParallelGroups([
        { key: "a", candidates: [first] },
        { key: "b", candidates: [second] },
        {
          key: "other-company",
          candidates: [{ ...second, organisation_id: otherCompany }],
        },
        {
          key: "other-schedule",
          candidates: [
            {
              ...second,
              sessions: [
                ...sessions,
                {
                  starts_at: "2030-10-11T08:00:00Z",
                  ends_at: "2030-10-11T10:00:00Z",
                },
              ],
            },
          ],
        },
      ]),
    ).toEqual([["a", "b"]]);
  });

  it("waits for the first parallel delivery and only replays the reviewed copy after confirmation", async () => {
    const [base, sibling] = await offers();
    const reviewedCopy = {
      ...selection(sibling),
      createCopy: true,
      parallelBaseKey: base.key,
    };
    await expect(
      createCourseJsonBatchPlan([reviewedCopy, selection(base)], actor),
    ).rejects.toThrow("course_json_parallel_plan_invalid");
    const attempts = await createCourseJsonBatchPlan(
      [selection(base), reviewedCopy],
      actor,
    );
    const importer = vi
      .fn()
      .mockRejectedValueOnce(new Error("No reply"))
      .mockResolvedValue({});
    const [failure, pending] = await applyCourseJsonBatch(attempts, importer);
    expect(failure.status).toBe("failed");
    expect(pending).toMatchObject({
      status: "failed",
      error: new Error("course_json_parallel_base_not_imported"),
    });
    expect(importer).toHaveBeenCalledTimes(1);
    await expect(
      applyCourseJsonBatch(attempts.slice(0, 1), importer),
    ).resolves.toMatchObject([{ status: "imported" }]);
    await expect(
      applyCourseJsonBatch(attempts.slice(1), importer, {
        importedKeys: [base.key],
      }),
    ).resolves.toMatchObject([{ status: "imported" }]);
    expect(importer.mock.calls.map(([attempt]) => attempt.requestId)).toEqual([
      attempts[0].requestId,
      attempts[0].requestId,
      attempts[1].requestId,
    ]);
  });

  it("executes serially, recovers a lost response and safely reselects an already committed batch", async () => {
    const ready = await offers();
    const initial = await createCourseJsonBatchPlan(
      ready.map(selection),
      actor,
    );
    const commits = new Map<string, { course: string }>();
    let active = 0;
    let peak = 0;
    const importer = vi.fn(
      async ({ requestId, packageData }: CourseJsonBatchAttempt) => {
        active += 1;
        peak = Math.max(peak, active);
        await Promise.resolve();
        active -= 1;
        const previous = commits.get(requestId);
        if (previous) return previous;
        const receipt = { course: packageData.course.title };
        commits.set(requestId, receipt);
        if (commits.size === 1) throw new Error("Lost reply after commit");
        return receipt;
      },
    );
    const progress = vi.fn();
    const outcomes = await applyCourseJsonBatch(initial, importer, {
      onOutcome: progress,
    });
    expect(outcomes.map(({ status }) => status)).toEqual([
      "failed",
      "imported",
    ]);
    expect(progress.mock.calls.flat()).toEqual(outcomes);
    const [retry] = await createCourseJsonBatchPlan(
      [selection(ready[0])],
      actor,
    );
    expect(retry.requestId).toBe(initial[0].requestId);
    await expect(
      applyCourseJsonBatch([retry], importer),
    ).resolves.toMatchObject([
      { status: "imported", receipt: { course: "Fiktiver Kurs" } },
    ]);
    const reopened = await createCourseJsonBatchPlan(
      ready.map(selection),
      actor,
    );
    expect(
      (await applyCourseJsonBatch(reopened, importer)).map(
        ({ status }) => status,
      ),
    ).toEqual(["imported", "imported"]);
    expect(commits.size).toBe(2);
    expect(peak).toBe(1);
  });

  it.each([
    new Error("account_changed"),
    { code: "PT401", message: "Unauthorized" },
    { code: "PGRST301", message: "Expired" },
    { code: "PGRST302", message: "Missing session" },
  ])("stops after losing the initiating account (%o)", async (denied) => {
    const initial = await createCourseJsonBatchPlan(
      (await offers()).map(selection),
      actor,
    );
    const importer = vi.fn().mockRejectedValue(denied);
    const outcomes = await applyCourseJsonBatch(initial, importer);
    expect(outcomes).toEqual([
      {
        key: initial[0].key,
        name: initial[0].name,
        status: "failed",
        error: denied,
      },
    ]);
    expect(importer).toHaveBeenCalledTimes(1);
  });
});

it("keeps a stable distinct receipt for each explicitly reviewed existing job", async () => {
  const base = courseJsonExample("company");
  const entry = {
    key: "0",
    name: "priced.json",
    status: "ready" as const,
    packageData: {
      ...base,
      offer: {
        ...base.offer!,
        publication: "published" as const,
        internal_customer_price: 5500,
        assignee: { account_id: actor, display_name: "Test" },
      },
    },
  };
  const selection = {
    entry,
    organisationId: company,
    publish: true,
    assign: true,
  };
  const plan = (existingJobId?: string) =>
    createCourseJsonBatchPlan([{ ...selection, existingJobId }], actor).then(
      ([row]) => row,
    );
  const a = await plan(otherCompany);
  expect(a.existingJobId).toBe(otherCompany);
  expect((await plan(otherCompany)).requestId).toBe(a.requestId);
  expect((await plan(otherActor)).requestId).not.toBe(a.requestId);
  expect((await plan()).requestId).not.toBe(a.requestId);
  await expect(
    createCourseJsonBatchPlan(
      [{ ...selection, createCopy: true, existingJobId: otherActor }],
      actor,
    ),
  ).rejects.toThrow("course_json_existing_match");
});
