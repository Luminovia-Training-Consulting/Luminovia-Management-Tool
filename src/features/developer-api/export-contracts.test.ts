// @vitest-environment node
/** Export or verify compiled OpenAPI and Zod JSON Schema snapshots for Rust QA tests. */
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { describe, expect, it } from "vitest";
import { z } from "zod";
import { internalInstallationBrand } from "../../lib/installation-brand.ts";
import {
  accountingAccessSchema,
  accountingClaimPageSchema,
  accountingClaimsSchema,
  accountingCurrency,
  accountingDecimal,
  accountingExportSchema,
  accountingInvoiceSchema,
  accountingPageSchema,
  accountingReceiptSchema,
  accountingRequestSourceSchema,
  accountingSourceSchema,
  customerCreditNoteInputSchema,
  customerCreditNotePageSchema,
  customerSettlementSchema,
} from "../accounting/schema.ts";
import {
  academySupportReply,
  academySupportRequest,
} from "../accounts/academy-support-schema.ts";
import {
  learningAnalyticsAccessSchema,
  learningAnalyticsReportSchema,
  learningCourseStatus,
  learningReportStatus,
} from "../analytics/learning-schema.ts";
import {
  academyBrandLinkRequest,
  academyBrandLinksSchema,
  academyBrandLinkSettings,
} from "../branding/academy-brand-links-schema.ts";
import {
  academyBrandColor,
  academyBrandingRequest,
  academyBrandingSettings,
  academyBrandName,
  academyBrandShortName,
} from "../branding/academy-branding-schema.ts";
import {
  academyLogoVersionRequest,
  academyPublicLogo,
} from "../branding/academy-logo-schema.ts";
import {
  academyTimetableRequestSchema,
  academyTimetableSchema,
} from "../learning/academy-timetable-schema.ts";
import {
  courseParticipationReportRequest,
  courseParticipationReportSchema,
} from "../learning/course-participation-report-schema.ts";
import { courseQuestionPage } from "../learning/course-questions-schema.ts";
import {
  courseAttendanceFilter,
  courseStatisticsSchema,
} from "../learning/course-statistics-schema.ts";
import { courseWithdrawalWindowSchema } from "../learning/course-withdrawal-schema.ts";
import { courseWorkspaceNavigationSchema } from "../learning/course-workspace-navigation-schema.ts";
import {
  configureProgrammeCurriculumRequest,
  enrolLearningProgramRequest,
  learningProgramClassPlacementRequest,
  learningProgramClassProgressResult,
  learningProgramCohortGrades,
  learningProgramGradeReport,
  learningProgramProgress,
  learningProgramsResult,
  programmeCurriculum,
  programmePathExceptionRequest,
  programmePrerequisiteRequest,
  readLearningProgramsRequest,
  saveLearningProgramRequest,
  startLearningProgramCourseRequest,
} from "../learning/learning-program-schema.ts";
import {
  courseXapiArchiveSchema,
  courseXapiDeliveryReport,
  courseXapiDeliveryStatus,
} from "../learning/xapi-schema.ts";
import {
  attentionPayloadSchema,
  attentionSchema,
  attentionWireSchema,
  deliveryPayloadSchema,
  deliveryPreferencesSchema,
  deliveryWireSchema,
  inboxPageSchema,
  inboxWindowSchema,
  inboxWindowWireSchema,
  inboxWireSchema,
  notificationPreferencesPayloadSchema,
  notificationPreferencesSchema,
  pushDevicesSchema,
  pushDevicesWireSchema,
  savedAttentionSchema,
} from "../notifications/schema.ts";
import { academyOpenApi } from "./academy-contract.ts";
import { portalOpenApi } from "./contract.ts";

const contractsDir = resolve(process.cwd(), "backend/src/contracts");

function syncGeneratedJson(filename: string, payload: unknown): void {
  const path = resolve(contractsDir, filename);
  const serialized = JSON.stringify(payload) + "\n";
  if (process.env.EXPORT_CONTRACTS === "1" || !existsSync(path)) {
    mkdirSync(dirname(path), { recursive: true });
    writeFileSync(path, serialized, "utf8");
    return;
  }
  const existing = readFileSync(path, "utf8");
  expect(JSON.parse(existing)).toEqual(JSON.parse(serialized));
}

describe("backend JSON contract snapshots", () => {
  it("exports or verifies portal-openapi.generated.json", () => {
    const doc = portalOpenApi(
      "https://portal.example.invalid",
      true,
      internalInstallationBrand,
    );
    syncGeneratedJson("portal-openapi.generated.json", doc);
    expect(Object.keys(doc.paths).length).toBeGreaterThan(50);
  });

  it("exports or verifies academy-openapi.generated.json", () => {
    const doc = academyOpenApi("https://academy.example.invalid", {
      name: "Luminovia Academy",
      installationId: null,
      edition: "customer-self-hosted",
    });
    syncGeneratedJson("academy-openapi.generated.json", doc);
    expect(Object.keys(doc.paths).length).toBeGreaterThan(30);
  });

  it("exports or verifies zod-schemas.generated.json", () => {
    const registry: Record<string, z.ZodType> = {
      academyBrandName,
      academyBrandShortName,
      academyBrandColor,
      academyBrandingSettings,
      academyBrandingRequest,
      academyBrandLinksSchema,
      academyBrandLinkSettings,
      academyBrandLinkRequest,
      academyPublicLogo,
      academyLogoVersionRequest,
      courseWithdrawalWindowSchema,
      academyTimetableRequestSchema,
      academyTimetableSchema,
      academySupportReply,
      academySupportRequest,
      courseXapiArchiveSchema,
      courseXapiDeliveryStatus,
      courseXapiDeliveryReport,
      courseParticipationReportRequest,
      courseParticipationReportSchema,
      courseAttendanceFilter,
      courseStatisticsSchema,
      courseQuestionPage,
      courseWorkspaceNavigationSchema,
      learningCourseStatus,
      learningReportStatus,
      learningAnalyticsAccessSchema,
      learningAnalyticsReportSchema,
      programmePrerequisiteRequest,
      programmePathExceptionRequest,
      programmeCurriculum,
      configureProgrammeCurriculumRequest,
      learningProgramProgress,
      learningProgramsResult,
      learningProgramClassProgressResult,
      learningProgramGradeReport,
      learningProgramCohortGrades,
      readLearningProgramsRequest,
      saveLearningProgramRequest,
      enrolLearningProgramRequest,
      startLearningProgramCourseRequest,
      learningProgramClassPlacementRequest,
      accountingDecimal,
      accountingCurrency,
      accountingSourceSchema,
      accountingRequestSourceSchema,
      accountingInvoiceSchema,
      accountingPageSchema,
      accountingExportSchema,
      accountingAccessSchema,
      accountingClaimsSchema,
      accountingClaimPageSchema,
      accountingReceiptSchema,
      customerCreditNoteInputSchema,
      customerCreditNotePageSchema,
      customerSettlementSchema,
      inboxWireSchema,
      inboxWindowWireSchema,
      inboxPageSchema,
      inboxWindowSchema,
      notificationPreferencesPayloadSchema,
      notificationPreferencesSchema,
      attentionPayloadSchema,
      attentionSchema,
      savedAttentionSchema,
      attentionWireSchema,
      deliveryPayloadSchema,
      deliveryWireSchema,
      deliveryPreferencesSchema,
      pushDevicesSchema,
      pushDevicesWireSchema,
    };

    const jsonSchemas = Object.fromEntries(
      Object.entries(registry).map(([name, schema]) => [
        name,
        z.toJSONSchema(schema, { unrepresentable: "any" }),
      ]),
    );
    syncGeneratedJson("zod-schemas.generated.json", jsonSchemas);
    expect(Object.keys(jsonSchemas).length).toBe(Object.keys(registry).length);
  });
});
