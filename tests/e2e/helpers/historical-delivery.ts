import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";

/** Seed a legacy draft with content that predates the new class log workflow. */
export function seedHistoricalDeliveryDraft(
  session: string,
  start: string,
  end: string,
) {
  const project = /^project_id\s*=\s*"(luminovia-portal-test-[a-f0-9]+)"/m.exec(
    readFileSync("supabase/config.toml", "utf8"),
  )?.[1];
  if (
    process.env.PORTAL_TEST_MODE !== "1" ||
    !project ||
    !/^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$/.test(session)
  ) {
    throw new Error(
      "Historical delivery fixtures require an isolated test project and session ID",
    );
  }
  execFileSync(
    "docker",
    [
      "exec",
      "-i",
      `supabase_db_${project}`,
      "psql",
      "-U",
      "postgres",
      "-d",
      "postgres",
      "-X",
      "-q",
      "-v",
      "ON_ERROR_STOP=1",
      "-v",
      `session=${session}`,
      "-v",
      `start=${new Date(start).toISOString()}`,
      "-v",
      `end=${new Date(end).toISOString()}`,
    ],
    {
      input: `insert into private.delivery_records(session_id,status,version,draft)
          values (:'session','draft',1,jsonb_build_object('outcome','completed',
            'actual_start',:'start','actual_end',:'end','time_zone','Europe/Berlin',
            'notes','Fictional original evidence','correction_reason',''));`,
      stdio: ["pipe", "pipe", "pipe"],
      timeout: 20_000,
    },
  );
}
