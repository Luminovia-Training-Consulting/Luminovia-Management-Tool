import { describe, expect, it } from "vitest";
import { taskFields, taskPayload } from "../app/lib/course-assignments";

describe("course assignment editor", () => {
  it("converts the deadline from the course time zone and preserves rubric levels", () => {
    const fields = taskFields("Europe/Berlin");
    fields.title = "Projektaufgabe";
    fields.instructions = "Erstelle eine Auswertung.";
    fields.due_at = "2027-01-18T10:00";
    fields.rubric[0]!.label = "Auswertung";
    fields.rubric[0]!.levels[0]!.label = "Teilweise";
    fields.rubric[0]!.levels[1]!.label = "Vollständig";
    const result = taskPayload(fields, "Europe/Berlin");
    expect(result.due_at).toBe("2027-01-18T09:00:00.000Z");
    expect(result.rubric[0]?.levels.map((level) => level.points)).toEqual([
      0, 1,
    ]);
  });

  it("rejects repeated rubric scores", () => {
    const fields = taskFields("Europe/Berlin");
    fields.title = "Projektaufgabe";
    fields.instructions = "Erstelle eine Auswertung.";
    fields.due_at = "2027-01-18T10:00";
    fields.rubric[0]!.label = "Auswertung";
    fields.rubric[0]!.levels[0]!.label = "Teilweise";
    fields.rubric[0]!.levels[1]!.label = "Vollständig";
    fields.rubric[0]!.levels[1]!.points = 0;
    expect(() => taskPayload(fields, "Europe/Berlin")).toThrow();
  });
});
