/** Preserve M7's credential-isolation regressions against the accepted PR-based
 * maintenance publisher. Network fixtures cannot grant live GitHub privileges. */
import assert from "node:assert/strict";
import test from "node:test";
import {readFileSync} from "node:fs";

const read = (path) =>
    readFileSync(new URL("../" + path, import.meta.url), "utf8");
const workflow = read(".github/workflows/daily-maintenance.yml");
const jobs = Object.fromEntries(
    [
        ...workflow
            .slice(workflow.indexOf("\njobs:\n") + 7)
            .matchAll(/^ {2}([a-z-]+):\n([\s\S]*?)(?=^ {2}[a-z-]+:\n|$(?![\s\S]))/gm),
    ].map((m) => [m[1], m[2]]),
);
test("only Carina has the PR-only review exception and signing plus all 14 CI checks have no bypass", () => {
    const history = JSON.parse(read(".github/rulesets/history.json")),
        review = JSON.parse(read(".github/rulesets/review.json")),
        checks = JSON.parse(read(".github/rulesets/checks.json"));
    assert.equal(history.enforcement, "active");
    assert.deepEqual(history.bypass_actors, []);
    assert.ok(history.rules.some((r) => r.type === "required_signatures"));
    assert.ok(history.rules.some((r) => r.type === "non_fast_forward"));
    assert.ok(history.rules.some((r) => r.type === "deletion"));
    assert.equal(review.enforcement, "active");
    assert.equal(checks.enforcement, "active");
    assert.deepEqual(review.bypass_actors, [
        {actor_id: 29256704, actor_type: "User", bypass_mode: "pull_request"},
    ]);
    assert.deepEqual(checks.bypass_actors, []);
    const required = review.rules.find(
        (r) => r.type === "pull_request",
    ).parameters;
    assert.equal(required.required_approving_review_count, 1);
    assert.equal(required.dismiss_stale_reviews_on_push, true);
    assert.equal(required.require_last_push_approval, true);
    assert.equal(required.required_review_thread_resolution, true);
    const statuses = checks.rules.find(
        (r) => r.type === "required_status_checks",
    ).parameters;
    assert.equal(statuses.strict_required_status_checks_policy, true);
    assert.deepEqual(statuses.required_status_checks, [
        {context: "Build", integration_id: 15368},
        {context: "Typecheck", integration_id: 15368},
        {context: "Lint", integration_id: 15368},
        {context: "Formatting", integration_id: 15368},
        {context: "Code quality", integration_id: 15368},
        {context: "Tests and coverage", integration_id: 15368},
        {context: "verify", integration_id: 15368},
        {
            context: "Actual isolated selfhost image compatibility",
            integration_id: 15368,
        },
        {context: "PR metadata", integration_id: 15368},
        {context: "CodeQL (javascript-typescript)", integration_id: 15368},
        {context: "CodeQL (actions)", integration_id: 15368},
        {context: "Dependency review", integration_id: 15368},
        {context: "CodeQL", integration_id: 57789},
        {context: "PR preview package", integration_id: 15368},
    ]);
    for (const policy of [history, review, checks])
        assert.deepEqual(policy.conditions.ref_name, {
            include: ["~DEFAULT_BRANCH"],
            exclude: [],
        });
});
test("App credentials stay in main-only privileged jobs, exact repository tokens, automatic revocation and no personal token fallback", () => {
    assert.deepEqual(Object.keys(jobs), [
        "signature-probe",
        "discover",
        "candidates",
        "combined",
        "fallback",
        "promote",
    ]);
    assert.match(workflow, /^permissions:\n {2}contents: read\n/m);
    for (const [name, source] of Object.entries(jobs)) {
        if (!["signature-probe", "promote"].includes(name)) {
            assert.doesNotMatch(
                source,
                /secrets\.|MAINTENANCE_APP_PRIVATE_KEY|create-github-app-token|environment: maintenance-signing/,
            );
            continue;
        }
        assert.match(
            source,
            /^ {4}if:.*github\.repository == 'Luminovia-Training-Consulting\/Luminovia-Management-Tool'.*github\.ref == 'refs\/heads\/main'/m,
        );
        assert.match(source, /^ {4}environment: maintenance-signing$/m);
        assert.match(source, /^ {4}permissions:\n {6}contents: read$/m);
        assert.match(source, /test "\$APP_ID" = "5776881"/);
        assert.match(source, /test "\$APP_SLUG" = "luminovia-portal-maintenance"/);
        assert.match(
            source,
            /uses: actions\/create-github-app-token@f418cff399f7aef4c2f0ad47e25ca7a6abbdd6fc/,
        );
        assert.match(
            source,
            /private-key: \$\{\{ secrets\.MAINTENANCE_APP_PRIVATE_KEY \}\}/,
        );
        assert.match(source, /owner: \$\{\{ github\.repository_owner \}\}/);
        assert.match(
            source,
            /repositories: \$\{\{ github\.event\.repository\.name \}\}/,
        );
        assert.doesNotMatch(
            source,
            /skip-token-revoke|permission-(administration|actions|workflows|secrets|members|checks):/,
        );
        assert.equal((source.match(/permission-contents: write/g) ?? []).length, 1);
        assert.equal((source.match(/permission-actions: write/g) ?? []).length, 0);
        assert.equal(
            (source.match(/permission-pull-requests: write/g) ?? []).length,
            1,
        );
        const promoteCommand =
            name === "signature-probe"
                ? "run: cargo run --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api --bin luminovia-maintenance -- --daily-updates signature-probe"
                : 'run: cargo run --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api --bin luminovia-maintenance -- --daily-updates promote "$RUNNER_TEMP/maintenance-selected/result.json"';
        const promoteIndex = source.indexOf(promoteCommand);
        assert.ok(promoteIndex >= 0);
        assert.ok(source.indexOf("APP_SLUG") < promoteIndex);
        for (const match of source.matchAll(/GH_TOKEN: (.+)$/gm))
            assert.equal(
                match[1],
                "${{ steps.maintenance-app-token.outputs.token }}",
            );
        assert.doesNotMatch(
            source,
            /GH_TOKEN:.*github\.token|persist-credentials: true|secrets\.(?:PAT|GITHUB_TOKEN)/,
        );
    }
});