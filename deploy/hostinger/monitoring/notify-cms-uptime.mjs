/** Optional delivery to the Slack channel approved by the repository operator. */
import { fileURLToPath } from "node:url";
import { approvedCmsOrigin } from "./cms-uptime.mjs";

const slackWebhook =
  /^https:\/\/hooks\.slack\.com\/services\/[A-Z0-9]{2,40}\/[A-Z0-9]{2,40}\/[A-Za-z0-9]{8,100}$/;
const repositoryUrl =
  "https://github.com/Luminovia-Training-Consulting/Luminovia-Management-Tool";

/** Transmit the fixed service label and run link. Return no webhook or response data. */
export async function alertCmsFailure({
  origin,
  webhook,
  runId,
  request = fetch,
}) {
  if (
    !approvedCmsOrigin(origin) ||
    process.env.NODE_TLS_REJECT_UNAUTHORIZED === "0" ||
    typeof webhook !== "string" ||
    !slackWebhook.test(webhook) ||
    new URL(webhook).href !== webhook ||
    typeof runId !== "string" ||
    !/^[1-9]\d{0,29}$/.test(runId) ||
    runId.trim() !== runId
  )
    return "invalid_alert_configuration";
  try {
    const response = await request(webhook, {
      method: "POST",
      redirect: "manual",
      signal: AbortSignal.timeout(6000),
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        text: `Luminovia development CMS uptime check failed. Review ${repositoryUrl}/actions/runs/${runId}`,
        unfurl_links: false,
        unfurl_media: false,
      }),
    });
    await response.body?.cancel().catch(() => undefined);
    return response.status === 200 ? "provider_accepted" : "provider_rejected";
  } catch {
    return "provider_unreachable";
  }
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const outcome = await alertCmsFailure({
    origin: process.env.CMS_UPTIME_ORIGIN,
    webhook: process.env.CMS_UPTIME_ALERT_WEBHOOK,
    runId: process.env.GITHUB_RUN_ID,
  });
  console.log(outcome);
  if (outcome !== "provider_accepted") process.exitCode = 1;
}
