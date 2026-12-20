// @vitest-environment node
import { expect, it } from "vitest";
import {
  isDatabasePermissionDenied,
  readFailure,
  readRequestId,
  retryRead,
} from "./database-errors";

it("accepts the database denial code without treating session, transport or validation errors as access denial", () => {
  expect(isDatabasePermissionDenied({ code: "42501" })).toBe(true);
  expect(
    isDatabasePermissionDenied(
      Object.assign(new Error("response"), { code: "42501" }),
    ),
  ).toBe(true);
  for (const error of [
    null,
    undefined,
    "42501",
    { code: 42501 },
    { code: "PGRST301" },
    new Error("42501"),
  ]) {
    expect(isDatabasePermissionDenied(error)).toBe(false);
  }
});

it("limits retries and only displays public error codes", () => {
  for (const error of [
    { code: "42501" },
    { status: 401 },
    { status: 403 },
    { code: "PT429" },
  ]) {
    expect(retryRead(0, error)).toBe(false);
  }
  expect(
    readFailure({ code: "private-data", message: "private" }),
  ).toBeUndefined();
  expect(readFailure({ status: 503, message: "sensitive" })).toEqual({
    key: "readService",
    code: 503,
  });
  expect(retryRead(0, { status: 504 })).toBe(true);
  expect(retryRead(1, { status: 504 })).toBe(false);
});

it("only displays numeric server request IDs", () => {
  expect(readRequestId({ request_id: 72 })).toBe(72);
  expect(readRequestId({ request_id: "private" })).toBeUndefined();
});
