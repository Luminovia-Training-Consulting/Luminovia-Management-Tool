import { assertEquals } from "jsr:@std/assert@1.0.15";
import { academyLogoVersion } from "./asset-query-legacy.ts";
import { logoMaxBytes, verifyAcademyLogo } from "./academy-logo.ts";
import { fileValidationReceipt } from "./file-validation-receipt.ts";

const fixture = Uint8Array.from(
  atob(
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGOQTDkBAAHfAUZ76qvRAAAAAElFTkSuQmCC",
  ),
  (value) => value.charCodeAt(0),
);

Deno.test("academy logo requires an exact single revision and fixed intake mode", () => {
  assertEquals(
    academyLogoVersion(
      new URLSearchParams("mode=academy-logo&expected_version=0"),
    ),
    0,
  );
  for (
    const query of [
      "mode=academy-logo",
      "mode=academy-logo&expected_version=01",
      "mode=academy-logo&expected_version=0&expected_version=1",
      "mode=academy-logo&expected_version=2147483648",
    ]
  ) {
    assertEquals(academyLogoVersion(new URLSearchParams(query)), null);
  }
});

Deno.test("academy logo validates PNG structure and produces a format-validation receipt", async () => {
  const corrupted = fixture.slice();
  corrupted[45] ^= 1;
  assertEquals(await verifyAcademyLogo(corrupted), 415);
  assertEquals(
    await verifyAcademyLogo(new Uint8Array(logoMaxBytes + 1)),
    415,
  );
  assertEquals(await verifyAcademyLogo(fixture), {
    version: fileValidationReceipt,
  });
});
