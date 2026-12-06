import { assertEquals, assertRejects } from "jsr:@std/assert@1.0.15";
import {
  fileValidationReceipt,
  fileVerification,
} from "./file-validation-receipt.ts";

Deno.test("file verification produces the same format-only receipt without external services", async () => {
  const verify = fileVerification();
  assertEquals(await verify(new Uint8Array([1])), {
    clean: true,
    version: fileValidationReceipt,
  });
  assertEquals(await verify(new Uint8Array([2])), {
    clean: true,
    version: fileValidationReceipt,
  });
});

Deno.test("configured scanner verdicts retain their original result and provenance", async () => {
  const bytes = new Uint8Array([1, 8, 3]);
  const result = { clean: false, version: "ClamAV fictional receipt" };
  const verify = fileVerification(
    { mode: "required", hostname: "portal-clamav", port: "3320" },
    async (received, host, port) => {
      assertEquals(received, bytes);
      assertEquals(host, "portal-clamav");
      assertEquals(port, 3320);
      return result;
    },
  );
  assertEquals(await verify(bytes), result);
});

Deno.test("partial or ambiguous scanner configuration cannot fall back to format checking", async () => {
  for (
    const configuration of [
      { mode: "required" },
      { hostname: "clamav" },
      { mode: "off", hostname: "clamav" },
      { mode: "", hostname: "clamav" },
      { mode: "required", hostname: "https://foreign.example.invalid" },
      { mode: "required", hostname: "clamav", port: "3310x" },
      { mode: "required", hostname: "clamav", port: "65536" },
    ]
  ) {
    const verify = fileVerification(configuration, () => {
      throw new Error("unexpected scanner connection");
    });
    await assertRejects(
      () => verify(new Uint8Array([1])),
      Error,
      "scanner_configuration",
    );
  }
});

Deno.test("an unavailable configured scanner cannot produce a format-only receipt", async () => {
  const verify = fileVerification(
    { mode: "required", hostname: "clamav" },
    async () => {
      throw new Error("scanner_timeout");
    },
  );
  await assertRejects(
    () => verify(new Uint8Array([1])),
    Error,
    "scanner_timeout",
  );
});
