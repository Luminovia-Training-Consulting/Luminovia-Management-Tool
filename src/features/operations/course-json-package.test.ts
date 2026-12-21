// @vitest-environment node
/** Check the downloadable examples against the real file reader and transfer schema. */
import { readFile } from "node:fs/promises";
import Ajv2020 from "ajv/dist/2020";
import { describe, expect, it, vi } from "vitest";
import { saveBlob } from "../../lib/blob-download";
import { downloadCompanyCourseJsonExample } from "./course-json-download";
import {
  companyCourseJsonRejection,
  courseJsonExample,
  courseJsonExampleFilenames,
  courseJsonExampleKinds,
  courseJsonExportResponseSchema,
  courseJsonOfferTotal,
  courseJsonPublicationIssue,
  courseJsonPackageSchema,
  courseJsonPortableSchema,
  courseJsonRequiresCompany,
  decodeCourseJsonBytes,
  encodeCourseJsonBytes,
  isCourseJsonPdfMaterial,
  readCourseJsonPackage,
} from "./course-json-package";

vi.mock("../../lib/blob-download", () => ({ saveBlob: vi.fn() }));

it("keeps a Teams draft importable and checks the effective modes before publishing", () => {
  const source = structuredClone(courseJsonExample("offer"));
  if (!source.run) throw new Error("Missing scheduled example");
  const run = source.run;
  run.delivery = {
    defaults: { mode: "online", meeting_platform: "teams" },
    overrides_enabled: false,
  };
  expect(courseJsonPublicationIssue(source)).toBe("publishNeedsMeeting");
  run.delivery.overrides = run.sessions.map((session) => ({
    ...session,
    config: { mode: "onsite" },
  }));
  expect(courseJsonPublicationIssue(source)).toBe("publishNeedsMeeting");
  run.delivery.overrides_enabled = true;
  expect(courseJsonPublicationIssue(source)).toBeUndefined();
  run.delivery.overrides.pop();
  expect(courseJsonPublicationIssue(source)).toBe("publishNeedsMeeting");
  run.delivery = null;
  expect(courseJsonPublicationIssue(source)).toBeUndefined();
});

/** Use the same JSON serialization as the download and a real File as input. */
function jsonFile(payload: unknown) {
  return new File([JSON.stringify(payload)], "beispiel.json", {
    type: "application/json",
  });
}

/** Start with the export-shaped example and omit just the total the import can calculate. */
function unitPricedPackage(
  rate_unit: "per_day" | "per_hour" | "per_teaching_unit",
  amount: number,
) {
  const base = courseJsonExample("marketplace");
  return {
    ...base,
    run: {
      ...base.run!,
      sessions: [
        { starts_at: "2030-10-10T08:00:00Z", ends_at: "2030-10-10T10:00:00Z" },
      ],
    },
    offer: {
      ...base.offer!,
      pricing: {
        ...base.offer!.pricing!,
        amount,
        rate_unit,
        total_amount: undefined,
      },
    },
  };
}

describe("portable course JSON", () => {
  it("accepts the downloadable examples with a draft 2020-12 validator", async () => {
    // The portal also checks formats and cross-field business rules at import time.
    const validator = new Ajv2020({
      strict: false,
      validateFormats: false,
      allErrors: true,
    });
    const schema = await readFile(
      new URL(
        "../../../scripts/examples/course-json/luminovia-kurs-v1.schema.json",
        import.meta.url,
      ),
      "utf8",
    );
    const validate = validator.compile(JSON.parse(schema));
    for (const kind of courseJsonExampleKinds) {
      expect(
        validate(courseJsonExample(kind)),
        JSON.stringify(validate.errors),
      ).toBe(true);
    }
    const invalid = {
      ...courseJsonExample(courseJsonExampleKinds[0]),
      version: 2,
    };
    expect(validate(invalid)).toBe(false);
  });

  it("keeps the documented example and schema in sync with the app downloads", async () => {
    const docs = new URL(
      "../../../scripts/examples/course-json/",
      import.meta.url,
    );
    await Promise.all(
      courseJsonExampleKinds.map(async (kind) => {
        const file = await readFile(
          new URL(courseJsonExampleFilenames[kind], docs),
          "utf8",
        );
        expect(JSON.parse(file)).toEqual(courseJsonExample(kind));
      }),
    );
    const schema = await readFile(
      new URL("luminovia-kurs-v1.schema.json", docs),
      "utf8",
    );
    expect(JSON.parse(schema)).toEqual(courseJsonPortableSchema());
  });

  it.each(courseJsonExampleKinds)(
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

  it("reads a reviewed account UUID on a priced marketplace package and refuses company-side staffing", async () => {
    const example = courseJsonExample("marketplace");
    const assignee = {
      display_name: "Fictional lecturer",
      account_id: "00000000-0000-4000-8000-000000000075",
    };
    const payload = { ...example, offer: { ...example.offer!, assignee } };
    const parsed = await readCourseJsonPackage(jsonFile(payload));
    expect(parsed.offer?.assignee).toEqual(assignee);
    expect(parsed.offer?.pricing).toEqual(example.offer?.pricing);
    expect(companyCourseJsonRejection(parsed)).toBe("companyOfferOptions");
  });

  it.each(["course", "template", "marketplace"] as const)(
    "accepts the actual company %s download in the company importer",
    async (kind) => {
      downloadCompanyCourseJsonExample(kind);
      const lastDownload = vi.mocked(saveBlob).mock.lastCall;
      expect(lastDownload).toBeDefined();
      const [blob, filename] = lastDownload!;
      const reopened = await readCourseJsonPackage(new File([blob], filename));
      expect(companyCourseJsonRejection(reopened)).toBeUndefined();
      expect(reopened.materials).toBeUndefined();
      expect(reopened.run?.delivery).toBeUndefined();
      expect(reopened.offer?.pricing?.platform_percent).toBeUndefined();
    },
  );

  it("calculates one price per distinct local teaching date, excluding exact end-midnight", async () => {
    const packageData = unitPricedPackage("per_day", 125.01);
    packageData.run.time_zone = "Europe/Berlin";
    packageData.run.sessions = [
      { starts_at: "2030-10-10T20:00:00Z", ends_at: "2030-10-10T22:00:00Z" },
      { starts_at: "2030-10-11T08:00:00Z", ends_at: "2030-10-11T10:00:00Z" },
      { starts_at: "2030-10-11T11:00:00Z", ends_at: "2030-10-11T12:00:00Z" },
    ];
    const read = await readCourseJsonPackage(jsonFile(packageData));
    expect(read.offer?.pricing).not.toHaveProperty("total_amount");
    expect(courseJsonOfferTotal(read)).toMatchObject({
      total: 250.02,
      derived: true,
    });
    packageData.run.sessions = [
      {
        starts_at: "2030-10-10T21:59:59.999999Z",
        ends_at: "2030-10-10T22:00:00.000001Z",
      },
    ];
    expect(
      courseJsonOfferTotal(courseJsonPackageSchema.parse(packageData)),
    ).toMatchObject({ total: 250.02 });
  });

  it("uses elapsed hours across a DST change and rounds the full quote once", () => {
    const packageData = unitPricedPackage("per_hour", 100.01);
    packageData.run.sessions = [
      {
        starts_at: "2030-03-31T01:30:00+01:00",
        ends_at: "2030-03-31T04:00:00+02:00",
      },
    ];
    expect(
      courseJsonOfferTotal(courseJsonPackageSchema.parse(packageData)),
    ).toMatchObject({ total: 150.02 });
  });

  it("uses 45-minute units by default and respects exact breaks and configured unit minutes", () => {
    const packageData = unitPricedPackage("per_teaching_unit", 10.01);
    expect(
      courseJsonOfferTotal(courseJsonPackageSchema.parse(packageData)),
    ).toMatchObject({ total: 26.69 });
    const withPlan = {
      ...packageData,
      offer: {
        ...packageData.offer,
        training_components: {
          configuration: {
            ...courseJsonExample("priced").offer!.training_components!
              .configuration,
            unit_minutes: 30,
          },
          unpaid_breaks: [
            {
              starts_at: "2030-10-10T10:00:00+02:00",
              ends_at: "2030-10-10T12:00:00+02:00",
              minutes: 15,
            },
          ],
          physical_sessions: [],
        },
      },
    };
    expect(
      courseJsonOfferTotal(courseJsonPackageSchema.parse(withPlan)),
    ).toMatchObject({ total: 35.04 });
    expect(
      courseJsonOfferTotal(
        courseJsonPackageSchema.parse({
          ...withPlan,
          offer: {
            ...withPlan.offer,
            pricing: { ...withPlan.offer.pricing, rate_unit: "per_hour" },
          },
        }),
      ),
    ).toMatchObject({ total: 17.52 });
    const misplaced = structuredClone(withPlan);
    misplaced.offer.training_components.unpaid_breaks[0].ends_at =
      "2030-10-10T12:00:01+02:00";
    expect(courseJsonPackageSchema.safeParse(misplaced).success).toBe(false);
    const duplicate = structuredClone(withPlan);
    duplicate.offer.training_components.unpaid_breaks.push({
      ...withPlan.run.sessions[0],
      minutes: 5,
    });
    expect(courseJsonPackageSchema.safeParse(duplicate).success).toBe(false);
    withPlan.offer.training_components.unpaid_breaks[0].minutes = 120;
    expect(courseJsonPackageSchema.safeParse(withPlan).success).toBe(false);
  });

  it("rejects unpriceable derived fields and keeps exact authored and exported totals", async () => {
    const derived = unitPricedPackage("per_hour", 0.01);
    derived.run.sessions[0].ends_at = "2030-10-10T08:00:00.000001Z";
    await expect(
      readCourseJsonPackage(jsonFile(derived)),
    ).rejects.toMatchObject({
      issues: [
        expect.objectContaining({
          path: "offer.pricing.total_amount",
          pricingIssue: "invalidPriceTotal",
        }),
      ],
    });
    const excessive = unitPricedPackage("per_day", 9999999999.99);
    excessive.run.sessions[0].ends_at = "2030-10-11T10:00:00Z";
    expect(courseJsonPackageSchema.safeParse(excessive).success).toBe(false);
    const tooPrecise = unitPricedPackage("per_hour", 100);
    tooPrecise.run.sessions[0].starts_at = "2030-10-10T08:00:00.0000001Z";
    await expect(
      readCourseJsonPackage(jsonFile(tooPrecise)),
    ).rejects.toMatchObject({
      issues: [
        expect.objectContaining({
          path: "offer.pricing.total_amount",
          pricingIssue: "invalidPriceQuantity",
        }),
      ],
    });
    const recorded = {
      ...tooPrecise,
      offer: {
        ...tooPrecise.offer,
        pricing: { ...tooPrecise.offer.pricing, total_amount: 250 },
      },
    };
    expect(
      courseJsonOfferTotal(courseJsonPackageSchema.parse(recorded)),
    ).toMatchObject({ total: 250, derived: false });
    expect(
      courseJsonExportResponseSchema.parse(recorded).offer?.pricing
        ?.total_amount,
    ).toBe(250);
    const omitted = unitPricedPackage("per_hour", 100);
    expect(courseJsonPackageSchema.safeParse(omitted).success).toBe(true);
    expect(courseJsonExportResponseSchema.safeParse(omitted).success).toBe(
      false,
    );
    expect(
      courseJsonPackageSchema.safeParse({
        ...omitted,
        offer: {
          ...omitted.offer,
          pricing: { ...omitted.offer.pricing, total_amount: null },
        },
      }).success,
    ).toBe(false);
    expect(
      courseJsonPackageSchema.safeParse({
        ...omitted,
        offer: {
          ...omitted.offer,
          pricing: { ...omitted.offer.pricing, rate_unit: "fixed_total" },
        },
      }).success,
    ).toBe(false);
  });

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

  it("accepts embedded PDFs without hashing them and ignores them in company checks", async () => {
    const pdf = {
      name: "brochure.pdf",
      mime_type: "application/pdf" as const,
      sha256: "0".repeat(64),
      size_bytes: 14,
      audience: "staff" as const,
      category: "material" as const,
      content_base64: Buffer.from("%PDF-1.4\n%%EOF").toString("base64"),
    };
    const payload = {
      ...courseJsonExample("course"),
      offer: null,
      materials: [pdf],
    };
    const parsed = await readCourseJsonPackage(jsonFile(payload));
    expect(isCourseJsonPdfMaterial(pdf)).toBe(true);
    expect(
      isCourseJsonPdfMaterial({ mime_type: "text/plain", name: "Handout.PDF" }),
    ).toBe(true);
    expect(
      isCourseJsonPdfMaterial({ mime_type: "text/plain", name: "notes.txt" }),
    ).toBe(false);
    expect(courseJsonRequiresCompany(parsed)).toBe(false);
    expect(
      companyCourseJsonRejection({
        ...parsed,
        run: parsed.run ? { ...parsed.run, delivery: undefined } : null,
      }),
    ).toBeUndefined();
  });

  it("keeps a distinct public assignment venue but rejects access details", () => {
    const linked = courseJsonExample("offer");
    const onsite = {
      ...linked,
      run: { ...linked.run!, delivery_type: "onsite", venue: "Raum A" },
    };
    expect(
      courseJsonPackageSchema.parse({
        ...onsite,
        offer: { ...linked.offer, location: "Raum B" },
      }).offer?.location,
    ).toBe("Raum B");
    expect(
      courseJsonPackageSchema.parse({
        ...onsite,
        offer: { ...linked.offer, location: "" },
      }).offer?.location,
    ).toBe("");
    for (const location of [
      "https://example.invalid/meet",
      "Passwort: Beispiel",
      "Meeting ID 9876",
    ]) {
      expect(
        courseJsonPackageSchema.safeParse({
          ...onsite,
          offer: { ...linked.offer, location },
        }).success,
      ).toBe(false);
    }
    const standalone = courseJsonExample("marketplace");
    expect(
      courseJsonPackageSchema.safeParse({
        ...standalone,
        offer: { ...standalone.offer, location: "Raum B" },
      }).success,
    ).toBe(false);
  });

  it("accepts portable compensation settings only for gross-priced offers", () => {
    const assignment = courseJsonExample("offer");
    const [session] = assignment.run!.sessions;
    const training_components = {
      configuration: {
        unit_minutes: 45,
        components: [
          {
            kind: "on_site",
            label: "Anfahrt",
            basis: "physical_session",
            treatment: "pass_through",
            customer_rate: "25.00",
            reason: "Weitere Anfahrt",
            session_rates: [{ ...session, rate: "32.50" }],
          },
        ],
      },
      unpaid_breaks: [{ ...session, minutes: 15 }],
      physical_sessions: [session],
    };
    const offer = { ...assignment.offer!, training_components };
    expect(
      courseJsonPackageSchema.parse({ ...assignment, offer }).offer
        ?.training_components,
    ).toEqual(training_components);
    expect(
      courseJsonPackageSchema.safeParse({
        ...assignment,
        offer: { ...offer, pricing: { ...offer.pricing, basis: "net" } },
      }).success,
    ).toBe(false);
  });

  it("round-trips an exact daily platform share in staff packages and rejects it in company packages", async () => {
    const payload = courseJsonExample("marketplace");
    const offer = payload.offer!;
    const pricing = {
      ...offer.pricing!,
      platform_share_per_teaching_day: 137.13,
    };
    delete pricing.platform_percent;
    const reopened = await readCourseJsonPackage(
      jsonFile({ ...payload, offer: { ...offer, pricing } }),
    );
    expect(reopened.offer?.pricing).toEqual(pricing);
    expect(companyCourseJsonRejection(reopened)).toBe("companyOfferOptions");
    for (const invalid of [
      { ...pricing, platform_percent: 50 },
      { ...pricing, basis: "net" },
      { ...pricing, platform_share_per_teaching_day: 13.123 },
    ])
      expect(
        courseJsonPackageSchema.safeParse({
          ...payload,
          offer: { ...offer, pricing: invalid },
        }).success,
      ).toBe(false);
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

it("accepts bounded internal revenue only for named, assigned company courses", async () => {
  const base = courseJsonExample("company");
  const offer = {
    ...base.offer!,
    publication: "recorded",
    internal_customer_price: 5250.75,
    assignee: { display_name: "Example Lecturer" },
  };
  for (const publication of ["recorded", "published"]) {
    const data = await readCourseJsonPackage(
      jsonFile({ ...base, offer: { ...offer, publication } }),
    );
    expect(data.offer?.internal_customer_price).toBe(5250.75);
    expect(
      companyCourseJsonRejection({
        ...data,
        run: { ...data.run!, delivery: undefined },
        materials: [],
      }),
    ).toBe("companyOfferOptions");
  }
  for (const override of [
    { publication: "draft" },
    { assignee: null },
    { linked_course: false },
    { audience: "marketplace" },
    { pricing: courseJsonExample("marketplace").offer!.pricing },
    ...[0, -1, 0.001, 1000000.01, "100"].map((internal_customer_price) => ({
      internal_customer_price,
    })),
  ]) {
    expect(
      courseJsonPackageSchema.safeParse({
        ...base,
        offer: { ...offer, ...override },
      }).success,
    ).toBe(false);
  }
});
