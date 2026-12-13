// @vitest-environment node
import { it, expect } from "vitest";
import { readinessRingTone } from "./readiness-ring";

it.each([
  [0, "readiness-ring--red"],
  [33, "readiness-ring--red"],
  [34, "readiness-ring--amber"],
  [66, "readiness-ring--amber"],
  [67, "readiness-ring--green"],
  [100, "readiness-ring--green"],
] as const)("maps %i%% course readiness to %s", (value, tone) => {
  expect(readinessRingTone(value)).toBe(tone);
});
