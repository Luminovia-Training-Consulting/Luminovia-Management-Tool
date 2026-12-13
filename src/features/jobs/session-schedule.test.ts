// @vitest-environment node
import { expect, it } from "vitest";
import { resolveJobSessions } from "./session-schedule";

const retained = {
  starts_at: "2042-01-03T11:30",
  ends_at: "2042-01-03T13:00",
};

it("resolves exact Berlin and Brisbane instants and rejects overlap and DST gaps", () => {
  expect(
    resolveJobSessions([retained], "Europe/Berlin", [], 0)?.[0].starts_at,
  ).toBe("2042-01-03T10:30:00.000Z");
  expect(
    resolveJobSessions([retained], "Australia/Brisbane", [], 0)?.[0].starts_at,
  ).toBe("2042-01-03T01:30:00.000Z");
  expect(
    resolveJobSessions([retained, retained], "Europe/Berlin", [], 0),
  ).toBeNull();
  expect(
    resolveJobSessions(
      [{ starts_at: "2026-03-29T02:15", ends_at: "2026-03-29T05:00" }],
      "Europe/Berlin",
      [],
      0,
    ),
  ).toBeNull();
  const original = {
    starts_at: "2026-10-25T00:15:12Z",
    ends_at: "2026-10-25T02:15:00Z",
  };
  expect(
    resolveJobSessions(
      [
        {
          id: "retained",
          starts_at: "2026-10-25T02:15",
          ends_at: "2026-10-25T03:15",
        },
      ],
      "Europe/Berlin",
      [{ id: "retained", ...original }],
      0,
    ),
  ).toEqual([original]);
});

it("keeps reordered rows exact, allowing touching intervals but rejecting a one-microsecond overlap", () => {
  const first = {
    starts_at: "2042-01-03T08:00:00Z",
    ends_at: "2042-01-03T09:00:00.123456Z",
  };
  const second = {
    starts_at: first.ends_at,
    ends_at: "2042-01-03T10:00:00Z",
  };
  const rows = [
    {
      id: "second",
      starts_at: "2042-01-03T09:00",
      ends_at: "2042-01-03T10:00",
    },
    { id: "first", starts_at: "2042-01-03T08:00", ends_at: "2042-01-03T09:00" },
  ];
  const originals = [
    { id: "first", ...first },
    { id: "second", ...second },
  ];
  expect(resolveJobSessions(rows, "UTC", originals, 0)).toEqual([
    first,
    second,
  ]);
  expect(
    resolveJobSessions(
      rows,
      "UTC",
      [
        originals[0],
        { ...originals[1], starts_at: "2042-01-03T09:00:00.123455Z" },
      ],
      0,
    ),
  ).toBeNull();
});
