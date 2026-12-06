/** Optional real API measurement after the canonical runner has started its owned QA stack. */
if (process.env.LUMINOVIA_QA_LOAD_SESSIONS === undefined) {
  console.log(
    "QA load exercise disabled. Set LUMINOVIA_QA_LOAD_SESSIONS to 15 or 25 to measure the owned stack.",
  );
} else {
  const { runLoadCli } =
    await import("../deploy/hostinger/monitoring/qa-load.mjs");
  await runLoadCli();
}
