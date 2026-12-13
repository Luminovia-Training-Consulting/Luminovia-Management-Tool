// @vitest-environment node
/**
 * Regressions for Berlin/Brisbane zones, DST gaps and ambiguous local times. Pure date tests do
 * not establish database scheduling behavior.
 */
import { describe, expect, it, vi } from "vitest";
import { DateTime } from "luxon";
import {
  compareScheduleInstants,
  dateTime,
  dateTimeOrNull,
  dateTimeRange,
  firstLocalInstant,
  formatUtcDate,
  money,
  resolveScheduleWindow,
  validScheduleIntervals,
  validZone,
  zonedInstant,
  zonedInstantForEdit,
  zonedInstantForScheduleEdit,
} from "./dates";

describe("calendar instants and DST safety", () => {
  it("maps the same Berlin teaching time across winter and summer offsets", () => {
    expect(zonedInstant("2027-01-18T09:00", "Europe/Berlin")).toBe(
      "2027-01-18T08:00:00.000Z",
    );
    expect(zonedInstant("2027-07-19T09:00", "Europe/Berlin")).toBe(
      "2027-07-19T07:00:00.000Z",
    );
  });
  it("uses Brisbane UTC+10 without a seasonal offset", () => {
    expect(zonedInstant("2027-01-18T09:00", "Australia/Brisbane")).toBe(
      "2027-01-17T23:00:00.000Z",
    );
    expect(zonedInstant("2027-07-19T09:00", "Australia/Brisbane")).toBe(
      "2027-07-18T23:00:00.000Z",
    );
  });
  it("rejects nonexistent spring-forward times instead of normalising", () => {
    expect(zonedInstant("2027-03-28T02:30", "Europe/Berlin")).toBeNull();
  });
  it("rejects ambiguous fall-back times rather than choosing an offset silently", () => {
    expect(zonedInstant("2027-10-31T02:30", "Europe/Berlin")).toBeNull();
  });
  it("chooses the earlier repeated local instant regardless of offset order", () => {
    const zone = "Europe/Berlin";
    const earlier = DateTime.fromISO("2027-10-31T02:30:00+02:00", { zone });
    const later = DateTime.fromISO("2027-10-31T02:30:00+01:00", { zone });
    if (!earlier.isValid || !later.isValid)
      throw new Error("Invalid Berlin fixture");
    const offsets = vi
      .spyOn(later, "getPossibleOffsets")
      .mockReturnValueOnce([later, earlier])
      .mockReturnValueOnce([earlier, later]);
    try {
      expect(firstLocalInstant(later)).toBe(earlier);
      expect(firstLocalInstant(later)).toBe(earlier);
    } finally {
      offsets.mockRestore();
    }
  });
  it("preserves an already fixed offset or invalid calendar boundary", () => {
    const fixed = DateTime.fromISO("2027-10-31T02:30:00+01:00", {
      setZone: true,
    });
    const invalid = DateTime.invalid("unreadable boundary");
    expect(firstLocalInstant(fixed)).toBe(fixed);
    expect(firstLocalInstant(invalid)).toBe(invalid);
  });
  it("preserves an unchanged ambiguous deadline's exact instant while keeping edits strict", () => {
    const original = "2026-10-25T00:30:00Z";
    expect(
      zonedInstantForEdit(
        "2026-10-25T02:30",
        "Europe/Berlin",
        "2026-10-25T02:30",
        original,
      ),
    ).toBe(original);
    expect(
      zonedInstantForEdit(
        "2026-10-25T02:45",
        "Europe/Berlin",
        "2026-10-25T02:30",
        original,
      ),
    ).toBeNull();
    expect(
      zonedInstantForEdit("", "Europe/Berlin", "2026-10-25T02:30", original),
    ).toBeNull();
  });
  it("rejects invalid zones and dates", () => {
    expect(zonedInstant("2027-02-31T09:00", "Europe/Berlin")).toBeNull();
    expect(zonedInstant("2027-01-18T09:00", "Invalid/Zone")).toBeNull();
  });
  it("formats original currencies and local time without changing the instant", () => {
    expect(money(2000, "EUR", "de")).toContain("2.000,00");
    expect(money(2000, "AUD", "en")).toContain("2,000.00");
    expect(
      dateTime("2027-01-18T08:00:00Z", "de", "Australia/Brisbane"),
    ).toContain("18:00");
  });
});

it("formats ledger dates in UTC instead of the device or recorded offset", () => {
  expect(formatUtcDate("2026-11-23T06:00:00+10:00", "en-US")).toBe(
    "Nov 22, 2026",
  );
  expect(formatUtcDate("2026-11-23", "de-DE")).toBe("23. Nov. 2026");
});

it("preserves an exact saved instant only for the same displayed minute and zone", () => {
  const original = "2026-10-25T02:30:37.123456+01:00";
  const berlin = "Europe/Berlin";
  const brisbane = "Australia/Brisbane";
  expect(
    zonedInstantForScheduleEdit("2026-10-25T02:30", berlin, original, berlin),
  ).toBe(original);
  expect(
    zonedInstantForScheduleEdit("2026-10-25T02:31", berlin, original, berlin),
  ).toBeNull();
  expect(
    zonedInstantForScheduleEdit("2026-10-25T02:30", brisbane, original, berlin),
  ).toBe("2026-10-24T16:30:00.000Z");
  expect(
    zonedInstantForScheduleEdit("2026-10-25T04:00", berlin, "invalid", berlin),
  ).toBe("2026-10-25T03:00:00.000Z");
  expect(zonedInstantForScheduleEdit("2026-10-25T02:30", berlin)).toBeNull();
});

it("requires a positive published window with valid endpoints", () => {
  const window = {
    starts_at: "2026-11-23T09:00",
    ends_at: "2026-11-23T10:30",
    time_zone: "Australia/Brisbane",
  };
  expect(resolveScheduleWindow(window)).toEqual({
    starts_at: "2026-11-22T23:00:00.000Z",
    ends_at: "2026-11-23T00:30:00.000Z",
  });
  expect(resolveScheduleWindow({ ...window, starts_at: "invalid" })).toBeNull();
  expect(resolveScheduleWindow({ ...window, ends_at: "invalid" })).toBeNull();
  expect(
    resolveScheduleWindow({ ...window, ends_at: window.starts_at }),
  ).toBeNull();
});

it("preserves an unchanged positive window entirely within one millisecond", () => {
  const original = {
    starts_at: "2030-07-10T08:00:00.000001Z",
    ends_at: "2030-07-10T08:00:00.000002Z",
    time_zone: "Europe/Berlin",
  };
  const draft = {
    starts_at: "2030-07-10T10:00",
    ends_at: "2030-07-10T10:00",
    time_zone: original.time_zone,
  };
  expect(resolveScheduleWindow(draft, original)).toEqual({
    starts_at: original.starts_at,
    ends_at: original.ends_at,
  });
  expect(
    resolveScheduleWindow(draft, { ...original, ends_at: original.starts_at }),
  ).toBeNull();
});

it("parses each schedule endpoint once even when sorting an unordered series", () => {
  const rows = Array.from({ length: 60 }, (_, index) => {
    const starts = Date.UTC(2030, 0, ((index * 37) % 60) + 1);
    return {
      starts_at: new Date(starts).toISOString(),
      ends_at: new Date(starts + 60_000).toISOString(),
    };
  });
  const parse = vi.spyOn(Date, "parse");
  try {
    expect(validScheduleIntervals(rows)).toBe(true);
    expect(parse).toHaveBeenCalledTimes(rows.length * 2);
  } finally {
    parse.mockRestore();
  }
});

it("renders a placeholder for an unreadable date or unsupported display zone", () => {
  expect(dateTime("infinity", "en", "UTC")).toBe("–");
  expect(dateTime("2027-01-18T20:00:00Z", "en", "Legacy/Zone")).toBe("–");
  expect(
    dateTimeRange(
      "2027-01-18T20:00:00Z",
      "2027-01-18T21:00:00Z",
      "en",
      "Legacy/Zone",
    ),
  ).toBe("–");
});

it("leaves reversed and incomplete date ranges as placeholders", () => {
  const start = "2027-01-18T20:00:00Z";
  const end = "2027-01-18T21:00:00Z";
  expect(dateTimeRange(end, start, "en", "UTC")).toBe("–");
  expect(dateTimeRange(start, "", "en", "UTC")).toBe("–");
  expect(dateTimeRange("", end, "en", "UTC")).toBe("–");
});

it("keeps affected rows readable when a numeric instant, finance date or currency cannot be formatted", () => {
  expect(dateTimeOrNull(8_640_000_000_000_001, "en", "UTC")).toBeNull();
  expect(dateTimeOrNull(-8_640_000_000_000_001, "en", "UTC")).toBeNull();
  expect(dateTimeOrNull(8_640_000_000_000_000, "en", "UTC")).not.toBeNull();
  expect(formatUtcDate("2026-02-31", "de")).toBe("–");
  expect(money(Number.NaN, "EUR", "en")).toBe("–");
  expect(money(Infinity, "EUR", "en")).toBe("–");
  expect(money(10, "unknown", "en")).toBe("–");
  expect(money(0, "EUR", "en")).toBe("€0.00");
});

it("rethrows unexpected formatter failures", () => {
  const constructor = vi
    .spyOn(Intl, "DateTimeFormat")
    .mockImplementation(function () {
      throw new Error("unexpected formatter failure");
    });
  try {
    expect(() => dateTime("2027-01-18T20:00:00Z", "en-x-throw", "UTC")).toThrow(
      "unexpected formatter failure",
    );
  } finally {
    constructor.mockRestore();
  }
});

it("reuses the exact display formatter across long lists and varies it by language, zone and style", () => {
  const constructor = vi.spyOn(Intl, "DateTimeFormat");
  try {
    const fixtures = [
      ["en-NZ", "Pacific/Auckland", "short"],
      ["en-NZ", "Pacific/Auckland", "medium"],
      ["en-NZ", "America/Sao_Paulo", "short"],
      ["fr", "Pacific/Auckland", "short"],
    ] as const;
    const instant = "2027-01-18T20:00:00Z";
    const result = fixtures.map(([language, zone, style]) =>
      dateTime(instant, language, zone, style),
    );
    expect(new Set(result).size).toBe(fixtures.length);
    for (let index = 0; index < 400; index++)
      expect(
        fixtures.map(([language, zone, style]) =>
          dateTime(instant, language, zone, style),
        ),
      ).toEqual(result);
    expect(constructor).toHaveBeenCalledTimes(fixtures.length);
  } finally {
    constructor.mockRestore();
  }
});

it("bounds the formatter cache as the display locale changes", () => {
  const instant = "2027-01-18T20:00:00Z";
  const oldest = "en-x-test-oldest";
  const format = (locale: string) => dateTime(instant, locale, "UTC");
  const original = format(oldest);
  for (let index = 0; index < 32; index++) format(`en-x-test-${index}`);
  const constructor = vi.spyOn(Intl, "DateTimeFormat");
  try {
    expect(format(oldest)).toBe(original);
    expect(constructor).toHaveBeenCalledTimes(1);
    expect(format(oldest)).toBe(original);
    expect(constructor).toHaveBeenCalledTimes(1);
  } finally {
    constructor.mockRestore();
  }
});

it("rethrows unexpected currency formatter failures", () => {
  const failure = new Error("unexpected currency formatter failure");
  const constructor = vi
    .spyOn(Intl, "NumberFormat")
    .mockImplementation(function () {
      throw failure;
    });
  try {
    expect(() => money(20, "NOK", "en-x-money-error")).toThrow(failure);
  } finally {
    constructor.mockRestore();
  }
});

it("reuses currency formatters across rows while retaining locale and currency", () => {
  const formats = [
    ["CAD", "en-CA"],
    ["EUR", "en-CA"],
    ["EUR", "fr-CA"],
  ] as const;
  const amount = -1234.5;
  const expected = formats.map(([currency, language]) =>
    new Intl.NumberFormat(language, { style: "currency", currency }).format(
      amount,
    ),
  );
  const constructor = vi.spyOn(Intl, "NumberFormat");
  try {
    for (let index = 0; index < 500; index++)
      expect(
        formats.map(([currency, language]) =>
          money(amount, currency, language),
        ),
      ).toEqual(expected);
    expect(constructor).toHaveBeenCalledTimes(3);
  } finally {
    constructor.mockRestore();
  }
});

it("bounds the currency formatter cache as the display locale changes", () => {
  const oldest = "en-x-test-oldest";
  const format = (locale: string) => money(1, "CAD", locale);
  const original = format(oldest);
  for (let index = 0; index < 32; index++) format(`en-x-test-money-${index}`);
  const constructor = vi.spyOn(Intl, "NumberFormat");
  try {
    expect(format(oldest)).toBe(original);
    expect(constructor).toHaveBeenCalledTimes(1);
    expect(format(oldest)).toBe(original);
    expect(constructor).toHaveBeenCalledTimes(1);
  } finally {
    constructor.mockRestore();
  }
});

it("accepts an IANA display zone and rejects an invalid zone", () => {
  expect(validZone("Europe/Berlin")).toBe(true);
  expect(validZone("Invalid/Zone")).toBe(false);
});

it("reuses currency formatters without mixing currencies or languages", () => {
  const native = Intl.NumberFormat;
  const fixtures = [
    ["de-CH", "CHF"],
    ["de-CH", "EUR"],
    ["en-AU", "CHF"],
  ] as const;
  const expected = fixtures.map(([language, currency]) =>
    new native(language, { style: "currency", currency }).format(-1234.56),
  );
  const constructor = vi.spyOn(Intl, "NumberFormat");
  try {
    for (let index = 0; index < 50; index++)
      expect(
        fixtures.map(([language, currency]) =>
          money(-1234.56, currency, language),
        ),
      ).toEqual(expected);
    expect(constructor).toHaveBeenCalledTimes(fixtures.length);
  } finally {
    constructor.mockRestore();
  }
});

describe("precise schedule intervals", () => {
  const start = "2027-01-18T08:00:00Z";
  const split = "2027-01-18T08:00:00.000001Z";
  const end = "2027-01-18T08:00:00.000002Z";

  it("compares sub-millisecond instants across offsets and rejects invalid endpoints", () => {
    expect(compareScheduleInstants(split, start)).toBe(1);
    expect(compareScheduleInstants("2027-01-18T08:00:01Z", start)).toBe(1000);
    expect(
      compareScheduleInstants(split, "2027-01-18T09:00:00.000001+01:00"),
    ).toBe(0);
    expect(compareScheduleInstants("invalid", start)).toBeNull();
    expect(compareScheduleInstants(start, "invalid")).toBeNull();
  });

  it("accepts adjacent unsorted intervals and rejects overlaps and incomplete windows", () => {
    const later = { starts_at: split, ends_at: end };
    const earlier = { starts_at: start, ends_at: split };
    expect(validScheduleIntervals([later, earlier])).toBe(true);
    expect(validScheduleIntervals([later, { ...earlier, ends_at: end }])).toBe(
      false,
    );
    expect(validScheduleIntervals([{ ...later, starts_at: null }])).toBe(false);
    expect(validScheduleIntervals([{ ...later, ends_at: null }])).toBe(false);
    expect(
      validScheduleIntervals([{ starts_at: start, ends_at: "invalid" }]),
    ).toBe(false);
    expect(validScheduleIntervals([{ starts_at: end, ends_at: start }])).toBe(
      false,
    );
  });
});
