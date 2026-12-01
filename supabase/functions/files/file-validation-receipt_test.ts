import { assertEquals } from "jsr:@std/assert@1.0.15";
import {
  fileValidationReceipt,
  fileVerification,
} from "./file-validation-receipt.ts";

Deno.test("file verification produces the same format-only receipt without external services", async () => {
  const verify = fileVerification();
  assertEquals(await verify(new Uint8Array([1])), {
    accepted: true,
    version: fileValidationReceipt,
  });
  assertEquals(await verify(new Uint8Array([2])), {
    accepted: true,
    version: fileValidationReceipt,
  });
});
