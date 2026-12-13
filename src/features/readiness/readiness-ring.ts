/** Keep the colour cue secondary to the visible percentage and accessible progress value. */
export function readinessRingTone(value: number) {
  if (value >= 67) return "readiness-ring--green";
  if (value >= 34) return "readiness-ring--amber";
  return "readiness-ring--red";
}
