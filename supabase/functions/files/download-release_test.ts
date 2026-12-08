/** The receipt cannot grant access, and a failed receipt stops release. */
import { assertEquals, assertRejects } from "jsr:@std/assert@1.0.15";
import { finishAuditedDownload } from "./download-release.ts";

Deno.test("audited downloads check the grant before issuing a receipt and after it succeeds", async () => {
  const calls: string[] = [];
  let allowed = false;
  let receiptSucceeds = true;
  const confirm = () => finishAuditedDownload(
    () => {
      calls.push("authorize");
      return Promise.resolve(allowed);
    },
    () => {
      calls.push("receipt");
      return Promise.resolve(receiptSucceeds);
    },
  );
  await assertRejects(confirm, Error, "access_denied");
  assertEquals(calls.splice(0), ["authorize"]);

  allowed = true;
  receiptSucceeds = false;
  await assertRejects(confirm, Error, "download_unavailable");
  assertEquals(calls.splice(0), ["authorize", "receipt"]);

  receiptSucceeds = true;
  await confirm();
  assertEquals(calls, ["authorize", "receipt", "authorize"]);
});
