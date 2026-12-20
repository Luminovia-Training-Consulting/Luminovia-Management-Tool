// @vitest-environment node
import { BlobReader, BlobWriter, TextReader, ZipWriter } from "@zip.js/zip.js";
import { describe, expect, it } from "vitest";
import {
  parseTrainingBlockPackage,
  readTrainingBlockPackage,
  verifyTrainingBlockFiles,
} from "./package";
import templateJson from "./template.json";

const start = "2027-03-19T08:00:00+01:00";
const finish = "2027-03-19T11:15:00+01:00";
const afterChange = "2027-04-05T08:00:00+02:00";
const afterChangeFinish = "2027-04-05T13:00:00+02:00";

function source() {
  const block = {
    source_key: "fictional-block-a",
    calendar_title_at_intake: "Fictional group",
    module_code: "DEMO",
    provisional_calendar_code: null,
    title: "Fictional module",
    category: "it",
    first_teaching_date: "2027-03-19",
    last_teaching_date: "2027-04-05",
    timezone: "Europe/Berlin",
    teaching_days: 2,
    scheduled_minutes: 495,
    sessions: [
      { start_at: start, end_at: finish, scheduled_minutes: 195 },
      {
        start_at: afterChange,
        end_at: afterChangeFinish,
        scheduled_minutes: 300,
      },
    ],
    planning_status: "conditional",
    condition_internal: "Fictional approval pending",
    instructor_assignment: null,
    publication_state: "draft",
    content: {
      source_status: "module_description_unconfirmed",
      derived_notes: [],
      notes_kind: "not_available",
      release_requires_current_cbw_outline: true,
      portal_description_draft: "Fictional text awaiting approval",
      description_status: "draft",
      download: null as null | {
        archive_path: string;
        sha256: string;
        bytes: number;
        access: string;
        download_status: string;
        current_version_verified: boolean;
      },
    },
    commercial_internal: {
      currency: "EUR",
      planned_client_revenue_cents: 400_000,
      target_contribution_cents: 200_000,
      derived_instructor_budget_cents: 200_000,
      approved_instructor_offer_cents: null,
      unclassified_condition_amount_cents: null,
      standard_trainer_fee_per_module_cents: 200_000,
      standard_fee_basis: "module",
      exception_review_required: false,
    },
    staffing: {
      assigned_trainer: null,
      course_assistant: null,
      contact_role: "Management",
    },
  };
  return {
    schema_version: 2,
    snapshot_date: "2026-12-08",
    source_count: 2,
    session_count: 4,
    jobs: [
      block,
      { ...structuredClone(block), source_key: "fictional-block-b" },
    ],
    internal_schedule_2027: [],
  };
}

describe("training block package", () => {
  it("opens the downloadable fictional template under the production v2 input schema", async () => {
    const file = new File(
      [JSON.stringify(templateJson, null, 2) + "\n"],
      "luminovia-unterrichtsbloecke-v2-vorlage.json",
      {
        type: "application/json",
      },
    );
    const { payload, files, manifest } = await readTrainingBlockPackage(file);
    expect(await manifest.text()).toEqual(await file.text());
    expect(payload.schema_version).toBe(2);
    expect(payload.jobs).toEqual([
      expect.objectContaining({
        external_id: "fiktives-beispiel-ersetzen",
        title: "Fiktiver Beispielkurs zur Dateiorganisation",
        documents: [],
        customer_fee_cents: null,
        lecturer_budget_cents: null,
        standard_fee_cents: null,
        sessions: [
          {
            starts_at: "2027-01-12T09:00:00+01:00",
            ends_at: "2027-01-12T12:00:00+01:00",
          },
        ],
      }),
    ]);
    expect(payload.internal_schedule).toEqual([]);
    expect(files.size).toBe(0);
  });

  it("preserves explicitly supplied sessions, DST offsets and separate parallel jobs", () => {
    const payload = parseTrainingBlockPackage(source());
    expect(payload.jobs.map((block) => block.external_id)).toEqual([
      "fictional-block-a",
      "fictional-block-b",
    ]);
    expect(payload.jobs[0]).toMatchObject({
      standard_fee_cents: 200_000,
      provisional: true,
      sessions: [
        { starts_at: start, ends_at: finish },
        { starts_at: afterChange, ends_at: afterChangeFinish },
      ],
    });
    expect(payload.jobs[0]).not.toHaveProperty(
      "approved_instructor_offer_cents",
    );
  });

  it("rejects duplicated block identity, wrong Berlin offsets and inconsistent durations", () => {
    const duplicate = source();
    duplicate.jobs[1].source_key = duplicate.jobs[0].source_key;
    expect(() => parseTrainingBlockPackage(duplicate)).toThrow(
      "duplicate_block",
    );

    const mismatch = source();
    mismatch.jobs[0].sessions[1].start_at = "2027-04-05T08:00:00+01:00";
    expect(() => parseTrainingBlockPackage(mismatch)).toThrow(
      "invalid_sessions",
    );

    const duration = source();
    duration.jobs[0].scheduled_minutes = 496;
    expect(() => parseTrainingBlockPackage(duration)).toThrow(
      "invalid_sessions",
    );
  });

  it("verifies PDFs from ZIP and file selection by byte count, path and SHA-256", async () => {
    const file = new File(["%PDF-1.0\nFictional test bytes"], "Fixture.pdf");
    const sha256 = Buffer.from(
      await crypto.subtle.digest("SHA-256", await file.arrayBuffer()),
    ).toString("hex");
    const archive_path = "Building Blocks/Fixture.pdf";
    const raw = source();
    raw.jobs[0].content.download = {
      archive_path,
      sha256,
      bytes: file.size,
      access: "admin_only_until_rights_and_release_confirmed",
      download_status: "private",
      current_version_verified: false,
    };
    raw.jobs[1].content.download = raw.jobs[0].content.download;
    const zip = new ZipWriter(new BlobWriter(), { useWebWorkers: false });
    await zip.add("package.json", new TextReader(JSON.stringify(raw)));
    await zip.add(archive_path, new BlobReader(file));
    const input = new File([await zip.close()], "fictional.zip");
    const read = await readTrainingBlockPackage(input);
    expect([...read.files.keys()]).toEqual([sha256]);
    const exported = await readTrainingBlockPackage(
      new File([read.manifest], "export.json"),
    );
    expect(exported.payload).toEqual(read.payload);
    expect(await read.manifest.text()).toEqual(JSON.stringify(raw));
    expect(
      [...(await verifyTrainingBlockFiles(read.payload, [file]))].map(
        ([id]) => id,
      ),
    ).toEqual([sha256]);
    const bad = new File(["%PDF-1.0\nFictional test bytez"], "Fixture.pdf");
    await expect(verifyTrainingBlockFiles(read.payload, [bad])).rejects.toThrow(
      "invalid_document",
    );
  });
});
