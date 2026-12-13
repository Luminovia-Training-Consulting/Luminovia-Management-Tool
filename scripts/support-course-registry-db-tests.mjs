/** Automatically discovered optional course-registry contract regressions.
 * No PR17 Git object is required: a clearly labelled minimal private registry
 * is installed BEFORE the real support migration when the course module is absent.
 * When actual course RPCs already exist, these same checks exercise them too.
 */
import assert from "node:assert/strict";
import {migrationNames, readMigrationText} from "./testing/migration-files.mjs";
import {applyPasswordOnlyPermissionPolicy, withTestDatabase,} from "./testing/database.mjs";
import {runSupportCourseAbsenceChecks, runSupportCourseRegistryChecks,} from "./testing/support-course-registry.mjs";
// Stable module suffixes identify the operational boundaries independently of
// CLI regeneration. The optional-module absence case deliberately replays the
// historical 36-migration predecessor, before the real course module existed;
// the registry case below always includes the complete current predecessor.
const migrationFiles = migrationNames();
const readinessFiles = migrationFiles.filter((name) =>
    name.endsWith("_course_readiness.sql"),
);
const supportFiles = migrationFiles.filter((name) =>
    name.endsWith("_internal_support_desk.sql"),
);
assert.equal(readinessFiles.length, 1);
assert.equal(supportFiles.length, 1);
const readinessFile = readinessFiles[0],
    supportFile = supportFiles[0];
const courseAbsentThrough = "20261116080748";
assert.ok(
    migrationFiles.some((name) => name.startsWith(courseAbsentThrough + "_")),
    "The explicit historical course-absent predecessor must be present.",
);
assert.ok(readinessFile < supportFile);
const support = await readMigrationText(supportFile);
await withTestDatabase(
    "support_course_absent",
    async (fixture) => {
        await fixture.sql(await readMigrationText(readinessFile));
        await fixture.sql(support);
        await applyPasswordOnlyPermissionPolicy(fixture.sql);
        await runSupportCourseAbsenceChecks(fixture);
    },
    {migrationsThrough: courseAbsentThrough},
);
await withTestDatabase(
    "support_course_registry",
    async (fixture) => {
        const exists =
            (await fixture.sql(
                "select to_regclass('private.course_resources')is not null",
            )) === "t";
        if (!exists)
            await fixture.sql(
                `create table private.course_resources
                 (
                     id         uuid primary key default gen_random_uuid(),
                     version_id uuid not null references public.document_versions (id),
                     removed_at timestamptz
                 );
                alter table private.course_resources enable row level security;
                revoke all on private.course_resources from public,anon,authenticated,service_role;`,
            );
        else
            assert.equal(
                await fixture.sql(
                    "select to_regprocedure('public.course_workspace_action(uuid,text,jsonb,integer)')is not null and to_regprocedure('public.course_document_access(text,uuid)')is not null",
                ),
                "t",
                "Existing real registry must have its actual public APIs",
            );
        // Replay every migration after the readiness boundary on fresh connections.
        await fixture.upgradeToLatest();
        await applyPasswordOnlyPermissionPolicy(fixture.sql);
        await runSupportCourseRegistryChecks(fixture, {
            label: exists
                ? "current installed course RPCs"
                : "synthetic optional course registry",
            requireRealCourse: exists,
        });
    },
    {migrationsThrough: readinessFile.slice(0, 14)},
);