/**
 * Shared fixtures for real Auth/REST/RPC/Storage checks.
 * Only the canonical random test project is allowed; resources are cleaned before their fictional accounts.
 */
import assert from "node:assert/strict";
import { execFile, spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { readFileSync } from "node:fs";
import type { Readable } from "node:stream";
import { StringDecoder } from "node:string_decoder";
import { promisify } from "node:util";
import { createClient, type SupabaseClient } from "@supabase/supabase-js";

const runExecFile = promisify(execFile);

export type TestActor = { id: string; email: string; client: SupabaseClient };
export type RecoveryEndpoints = {
  appOrigin: string;
  mailpitOrigin: string;
  confirmationUrl: string;
};
export type PasswordOnlyAssertion = (client: SupabaseClient) => Promise<void>;
export type CheckedRequest = <R extends { data: unknown; error: unknown }>(
  request: PromiseLike<R>,
  label?: string,
) => Promise<R extends { data: infer T } ? T : never>;

export type ApiFixture = {
  service: SupabaseClient;
  actor: (
    name: string,
    role: string,
    locale?: "de" | "en",
  ) => Promise<TestActor>;
  seedActiveContract: (ownerId: string) => Promise<string>;
  seedCleanCv: (ownerId: string) => Promise<void>;
  passwordOnly: PasswordOnlyAssertion;
  sql: (text: string) => Promise<string>;
  defer: (callback: () => unknown | Promise<unknown>) => void;
  checked: CheckedRequest;
  suffix: string;
  url: string;
  recoveryEndpoints: RecoveryEndpoints;
};

function collectUtf8(stream: Readable): () => string {
  const decoder = new StringDecoder("utf8");
  let output = "";
  stream.on("data", (chunk: Buffer | string) => {
    output += typeof chunk === "string" ? chunk : decoder.write(chunk);
  });
  return () => output + decoder.end();
}

async function assertPasswordOnly(client: SupabaseClient): Promise<void> {
  const { data: assurance, error: assuranceError } =
    await client.auth.mfa.getAuthenticatorAssuranceLevel();
  assert.equal(
    assuranceError,
    null,
    assuranceError?.message ?? "Unexpected MFA assurance error",
  );
  assert.equal(assurance?.currentLevel, "aal1");
  const { data: factors, error: factorsError } =
    await client.auth.mfa.listFactors();
  assert.equal(
    factorsError,
    null,
    factorsError?.message ?? "Unexpected MFA factors error",
  );
  assert.deepEqual(factors, {
    all: [],
    totp: [],
    phone: [],
    webauthn: [],
    recovery_code: [],
  });
}

function projectPorts(config: string) {
  const section = (name: string) =>
    config.match(new RegExp(`\\[${name}\\]([\\s\\S]*?)(?=\\n\\[|$)`))?.[1] ??
    "";
  return {
    api: Number(section("api").match(/^port\s*=\s*(\d+)/m)?.[1]),
    mail: Number(section("local_smtp").match(/^port\s*=\s*(\d+)/m)?.[1]),
    site: section("auth").match(/^site_url\s*=\s*"([^"]+)"/m)?.[1],
  };
}

/** Requires actual SDK success before returning the response data. */
async function checked<R extends { data: unknown; error: unknown }>(
  request: PromiseLike<R>,
  label = "API operation",
): Promise<R extends { data: infer T } ? T : never> {
  const { data, error } = await request;
  assert.equal(
    error,
    null,
    `${label}: ${error instanceof Error ? error.message : String(error)}`,
  );
  return data as R extends { data: infer T } ? T : never;
}

/** Checks test mode, random project and API port before mutation, separating assertion failures from cleanup errors. */
export async function withApiFixture<T>(
  run: (fixture: ApiFixture) => T | Promise<T>,
): Promise<T> {
  assert.equal(
    process.env.PORTAL_TEST_MODE,
    "1",
    "Only ./portal test owns mutating API fixtures.",
  );
  const config = readFileSync("supabase/config.toml", "utf8");
  const project = /^project_id\s*=\s*"(luminovia-portal-test-[a-f0-9]+)"/m.exec(
    config,
  )?.[1];
  assert.ok(
    project,
    "Only the canonical random disposable project is permitted.",
  );
  process.loadEnvFile(".env.test.local");
  const serviceRoleKey = process.env.SUPABASE_SERVICE_ROLE_KEY;
  const apiKey = process.env.SUPABASE_ANON_KEY;
  const fixturePassword = process.env.E2E_PASSWORD;
  assert.ok(
    serviceRoleKey,
    "The isolated API fixture requires its local service key.",
  );
  assert.ok(apiKey, "The isolated API fixture requires its local anon key.");
  assert.ok(
    fixturePassword,
    "The isolated API fixture requires its fictional account password.",
  );
  const url = process.env.SUPABASE_URL;
  assert.ok(
    url && ["127.0.0.1", "localhost", "[::1]"].includes(new URL(url).hostname),
    "Loopback API required.",
  );
  const recoveryEndpoints: RecoveryEndpoints = {
    appOrigin: "http://127.0.0.1:5273",
    mailpitOrigin: "http://127.0.0.1:55324",
    confirmationUrl: new URL("/auth/v1/verify", url).href,
  };
  if (process.env.PORTAL_TEST_RANDOM_SERVICE_PORTS === "1") {
    assert.match(project, /^luminovia-portal-test-[a-f0-9]{8}$/);
    const { api, mail, site } = projectPorts(config);
    assert.equal(site, recoveryEndpoints.appOrigin);
    assert.equal(url, `http://127.0.0.1:${api}`);
    assert.ok(Number.isInteger(mail) && mail > 0 && mail <= 65535);
    const gateway = `supabase_kong_${project}`;
    const { stdout: bound } = await runExecFile(
      "docker",
      ["port", gateway, "8000/tcp"],
      { encoding: "utf8", timeout: 30_000 },
    );
    assert.equal(
      bound.trim(),
      `127.0.0.1:${api}`,
      "The API port must belong to the disposable project gateway.",
    );
    const mailpit = `supabase_inbucket_${project}`;
    const { stdout: mailPorts } = await runExecFile(
      "docker",
      ["port", mailpit],
      {
        encoding: "utf8",
        timeout: 30_000,
      },
    );
    assert.ok(
      mailPorts
        .split("\n")
        .some((line) => line.endsWith(` -> 127.0.0.1:${mail}`)),
      "The mail port must belong to the disposable project.",
    );
    recoveryEndpoints.mailpitOrigin = `http://127.0.0.1:${mail}`;
  } else {
    assert.equal(
      new URL(url).port,
      "55321",
      "Dedicated canonical API port required.",
    );
  }
  const make = (key: string) =>
    createClient(url, key, {
      auth: { persistSession: false, autoRefreshToken: false },
    });
  const service = make(serviceRoleKey);
  const clients: SupabaseClient[] = [];
  const users: string[] = [];
  const cleanups: Array<() => unknown | Promise<unknown>> = [];
  const suffix = randomUUID();

  const sql = (text: string): Promise<string> =>
    new Promise((resolve, reject) => {
      const child = spawn(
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
          "-qAt",
          "-v",
          "ON_ERROR_STOP=1",
        ],
        { stdio: ["pipe", "pipe", "pipe"] },
      );
      const stdout = collectUtf8(child.stdout);
      const stderr = collectUtf8(child.stderr);
      child.on("error", reject);
      child.on("close", (code) => {
        const out = stdout();
        const error = stderr();
        if (code === 0) resolve(out.trim());
        else reject(new Error(error || "Isolated SQL failed"));
      });
      child.stdin.end(text);
    });

  const seedActiveContract = async (ownerId: string): Promise<string> => {
    const id = randomUUID();
    await checked(
      service.from("contracts").insert({
        id,
        user_id: ownerId,
        status: "active",
        effective_from: "2000-01-01T00:00:00Z",
        expires_at: "2100-01-01T00:00:00Z",
        version: 1,
        title: "Fictional isolated API test agreement",
      }),
      "Create disposable active contract fixture",
    );
    cleanups.push(async () => {
      await checked(
        service.from("contracts").delete().eq("id", id),
        "Remove disposable active contract fixture",
      );
    });
    return id;
  };

  const actor = async (
    name: string,
    role: string,
    locale?: "de" | "en",
  ): Promise<TestActor> => {
    assert.match(name, /^[a-z][a-z0-9-]{0,40}$/i);
    const email = `m4-${name}-${suffix}@example.invalid`;
    const result = await checked(
      service.auth.admin.createUser({
        email,
        password: fixturePassword,
        email_confirm: true,
      }),
      "Create fictional API actor",
    );
    assert.ok(
      result.user,
      "The fictional Auth actor must be created successfully.",
    );
    users.push(result.user.id);
    await checked(
      service.from("user_roles").insert({ user_id: result.user.id, role }),
      "Assign fictional role",
    );
    await checked(
      service
        .from("profiles")
        .update({
          display_name: `Fictional ${name}`,
          ...(locale ? { locale } : {}),
        })
        .eq("id", result.user.id),
      "Name fictional actor",
    );
    const client = make(apiKey);
    clients.push(client);
    await checked(
      client.auth.signInWithPassword({
        email,
        password: fixturePassword,
      }),
      "Sign in with actual Auth",
    );
    return { id: result.user.id, email, client };
  };

  const seedCleanCv = async (ownerId: string): Promise<void> => {
    const documentId = randomUUID();
    const versionId = randomUUID();
    const clientId = randomUUID();
    await checked(
      service.from("documents").insert({
        id: documentId,
        owner_id: ownerId,
        uploaded_by: ownerId,
        scope: "personal",
        kind: "cv",
        original_name: "Fictional verified lecturer CV.pdf",
        mime_type: "application/pdf",
        size_bytes: 1,
        status: "clean",
        client_id: clientId,
      }),
      "Create disposable lecturer CV fixture",
    );
    await checked(
      service.from("document_versions").insert({
        id: versionId,
        document_id: documentId,
        uploaded_by: ownerId,
        client_id: clientId,
        version: 1,
        object_path: `test-fixtures/cv/${versionId}.pdf`,
        original_name: "Fictional verified lecturer CV.pdf",
        mime_type: "application/pdf",
        size_bytes: 1,
        sha256: "a".repeat(64),
        scanner_version: "isolated-api-fixture",
        status: "clean",
      }),
      "Create disposable scanned CV version fixture",
    );
    await checked(
      service
        .from("documents")
        .update({ current_version_id: versionId })
        .eq("id", documentId),
      "Set current disposable CV version",
    );
    cleanups.push(async () => {
      await checked(
        service
          .from("documents")
          .update({ current_version_id: null })
          .eq("id", documentId),
        "Release disposable CV version reference",
      );
      await checked(
        service.from("document_versions").delete().eq("id", versionId),
        "Remove disposable CV version",
      );
      await checked(
        service.from("documents").delete().eq("id", documentId),
        "Remove disposable CV fixture",
      );
    });
  };

  const passwordOnly: PasswordOnlyAssertion = assertPasswordOnly;
  let failure: unknown;
  let result: T | undefined;
  const cleanupErrors: unknown[] = [];
  try {
    result = await run({
      service,
      actor,
      seedActiveContract,
      seedCleanCv,
      passwordOnly,
      sql,
      defer: (callback) => cleanups.push(callback),
      checked,
      suffix,
      url,
      recoveryEndpoints,
    });
  } catch (error) {
    failure = error;
  } finally {
    for (const callback of cleanups.reverse())
      try {
        await callback();
      } catch (error) {
        cleanupErrors.push(error);
      }
    for (const client of clients)
      try {
        await client.removeAllChannels();
      } catch (error) {
        cleanupErrors.push(error);
      }
    if (users.length) {
      try {
        await checked(
          service.from("audit_events").delete().in("actor_id", users),
          "Remove own test audit",
        );
      } catch (error) {
        cleanupErrors.push(error);
      }
      for (const id of users)
        try {
          await checked(
            service.auth.admin.deleteUser(id),
            "Remove own fictional account",
          );
        } catch (error) {
          cleanupErrors.push(error);
        }
    }
  }
  if (cleanupErrors.length)
    throw new AggregateError(
      failure ? [failure, ...cleanupErrors] : cleanupErrors,
      "Scoped API cleanup did not fully succeed",
    );
  if (failure) throw failure;
  return result as T;
}
