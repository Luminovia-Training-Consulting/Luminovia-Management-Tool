/** Isolated PostgreSQL invoice checks for eligibility, evidence, dates and review routing. */
import assert from "node:assert/strict";
import {randomUUID} from "node:crypto";
import {setTimeout as wait} from "node:timers/promises";
import {quoteSql as q, withTestDatabase} from "./testing/database.mjs";
import {assertLmsResponse as assertRpcResponse} from "./testing/premium-lms-contract.mjs";

let checks = 0;

/** Count one result only after every database assertion in its group succeeds. */
async function check(name, run) {
    await run();
    checks++;
    console.log(`PASS ${name}`);
}

await withTestDatabase("invoice_session_test", async ({sql, actor}) => {
    const lecturer = randomUUID(), otherLecturer = randomUUID(), manager = randomUUID();
    await sql(
        `insert into auth.users(id,email) values('${lecturer}','invoice-owner@example.invalid'),('${otherLecturer}','other-invoice-owner@example.invalid'),('${manager}','invoice-manager@example.invalid');insert into public.user_roles(user_id,role) values('${lecturer}','lecturer'),('${otherLecturer}','lecturer'),('${manager}','management');`,
    );
    /** Invoke a public invoice RPC under the requested identity claim. */
    const rpc = (who, name, args = []) => {
        const inputs = args.map((value) => {
            if (value === null) return "null";
            if (Array.isArray(value)) return q(`{${value.join(",")}}`);
            if (typeof value === "boolean" || typeof value === "number") return String(value);
            return q(typeof value === "object" ? JSON.stringify(value) : value);
        }).join(",");
        const call = `public.${name}(${inputs})`;
        const result = ["invoice_review_cases", "my_invoice_review_candidates"].includes(name)
            ? `select coalesce(jsonb_agg(result), '[]'::jsonb) from ${call} result`
            : `select to_jsonb(${call})`;
        return actor(who, result).then((value) => value ? JSON.parse(value) : null);
    };

    const futureClaim = randomUUID(),
        completedClaim = randomUUID(),
        partialClaim = randomUUID(),
        cancelledClaim = randomUUID(),
        audClaim = randomUUID(),
        otherClaim = randomUUID();
    const futureJob = randomUUID(),
        completedJob = randomUUID(),
        partialJob = randomUUID(),
        cancelledJob = randomUUID(),
        audJob = randomUUID(),
        otherJob = randomUUID();
    const futureSession = randomUUID(),
        completedSession = randomUUID(),
        partialSessionA = randomUUID(),
        partialSessionB = randomUUID(),
        cancelledSession = randomUUID(),
        audSession = randomUUID(),
        otherSession = randomUUID();
    const dates = {
        futureStart: new Date(Date.now() + 86400000).toISOString(),
        futureEnd: new Date(Date.now() + 90000000).toISOString(),
        pastStart: new Date(Date.now() - 4 * 86400000).toISOString(),
        pastEnd: new Date(Date.now() - 4 * 86400000 + 3600000).toISOString(),
        partialStartA: new Date(Date.now() - 3 * 86400000).toISOString(),
        partialEndA: new Date(Date.now() - 3 * 86400000 + 3600000).toISOString(),
        partialStartB: new Date(Date.now() - 2 * 86400000).toISOString(),
        partialEndB: new Date(Date.now() - 2 * 86400000 + 3600000).toISOString(),
        audStart: new Date(Date.now() - 5 * 86400000).toISOString(),
        audEnd: new Date(Date.now() - 5 * 86400000 + 3600000).toISOString(),
    };
    await sql(
        `insert into public.jobs(id, title, customer_name, delivery_type, status, amount, total_amount, currency, rate_unit, terms, created_by)
         values ('${futureJob}', 'Future invoice fixture', 'Fictional academy', 'online', 'filled', 200, 200, 'EUR', 'fixed_total', 'Accepted terms', '${manager}'),
                ('${completedJob}', 'Completed invoice fixture', 'Fictional academy', 'online', 'filled', 200, 200, 'EUR', 'fixed_total', 'Accepted terms', '${manager}'),
                ('${partialJob}', 'Partial invoice fixture', 'Fictional academy', 'online', 'filled', 400, 400, 'EUR', 'fixed_total', 'Accepted terms', '${manager}'),
                ('${cancelledJob}', 'Cancelled invoice fixture', 'Fictional academy', 'online', 'draft', 200, 200, 'EUR', 'fixed_total', 'Accepted terms', '${manager}'),
                ('${audJob}', 'AUD invoice fixture', 'Fictional academy', 'online', 'filled', 200, 200, 'AUD', 'fixed_total', 'Accepted terms', '${manager}'),
                ('${otherJob}', 'Other invoice fixture', 'Fictional academy', 'online', 'filled', 200, 200, 'EUR', 'fixed_total', 'Accepted terms', '${manager}');
        insert into public.job_sessions(id, job_id, starts_at, ends_at)
        values ('${futureSession}', '${futureJob}', '${dates.futureStart}', '${dates.futureEnd}'),
               ('${completedSession}', '${completedJob}', '${dates.pastStart}', '${dates.pastEnd}'),
               ('${partialSessionA}', '${partialJob}', '${dates.partialStartA}', '${dates.partialEndA}'),
               ('${partialSessionB}', '${partialJob}', '${dates.partialStartB}', '${dates.partialEndB}'),
               ('${cancelledSession}', '${cancelledJob}', '${dates.pastStart}', '${dates.pastEnd}'),
               ('${audSession}', '${audJob}', '${dates.audStart}', '${dates.audEnd}'),
               ('${otherSession}', '${otherJob}', '${dates.pastStart}', '${dates.pastEnd}');
        insert into public.job_claims(id, job_id, lecturer_id, idempotency_key, status, amount, currency, rate_unit, total_amount, terms, terms_version)
        values ('${futureClaim}', '${futureJob}', '${lecturer}', '${randomUUID()}', 'confirmed', 200, 'EUR', 'fixed_total', 200, 'Accepted terms', 1),
               ('${completedClaim}', '${completedJob}', '${lecturer}', '${randomUUID()}', 'confirmed', 200, 'EUR', 'fixed_total', 200, 'Accepted terms', 1),
               ('${partialClaim}', '${partialJob}', '${lecturer}', '${randomUUID()}', 'confirmed', 400, 'EUR', 'fixed_total', 400, 'Accepted terms', 1),
               ('${cancelledClaim}', '${cancelledJob}', '${lecturer}', '${randomUUID()}', 'cancelled', 200, 'EUR', 'fixed_total', 200, 'Accepted terms', 1),
               ('${audClaim}', '${audJob}', '${lecturer}', '${randomUUID()}', 'confirmed', 200, 'AUD', 'fixed_total', 200, 'Accepted terms', 1),
               ('${otherClaim}', '${otherJob}', '${otherLecturer}', '${randomUUID()}', 'confirmed', 200, 'EUR', 'fixed_total', 200, 'Accepted terms', 1);
        insert into public.assignment_sessions(id, claim_id, lecturer_id, starts_at, ends_at, released_at)
        values ('${futureSession}', '${futureClaim}', '${lecturer}', '${dates.futureStart}', '${dates.futureEnd}', null),
               ('${completedSession}', '${completedClaim}', '${lecturer}', '${dates.pastStart}', '${dates.pastEnd}', null),
               ('${partialSessionA}', '${partialClaim}', '${lecturer}', '${dates.partialStartA}', '${dates.partialEndA}', null),
               ('${partialSessionB}', '${partialClaim}', '${lecturer}', '${dates.partialStartB}', '${dates.partialEndB}', now()),
               ('${audSession}', '${audClaim}', '${lecturer}', '${dates.audStart}', '${dates.audEnd}', null),
               ('${otherSession}', '${otherClaim}', '${otherLecturer}', '${dates.pastStart}', '${dates.pastEnd}', null);`,
    );
    const makeInvoicePdf = async () => {
        const document = randomUUID(), version = randomUUID(), client = randomUUID();
        await sql(
            `insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id) values('${document}','${lecturer}','${lecturer}','personal','invoice','Fictional invoice.pdf','application/pdf',100,'clean','${client}');
            insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,sha256,status) values('${version}','${document}','${lecturer}','${client}',1,'${lecturer}/${document}/${version}','Fictional invoice.pdf','application/pdf',100,'${"a".repeat(64)}','clean');
            update public.documents set current_version_id='${version}' where id='${document}'`,
        );
        return {document, version};
    };
    const {document, version} = await makeInvoicePdf();
    const issueTime = Date.now(),
        issued = new Date(issueTime).toISOString().slice(0, 10),
        defaultDue = new Date(issueTime + 30 * 86400000).toISOString().slice(0, 10);

    await check(
        "Invoice submission waits for an evidence archive and leaves no invoice when archive commits first",
        async () => {
            const draft = await makeInvoicePdf();
            const archiveTag = randomUUID(), submitTag = randomUUID(), request = randomUUID();
            const archive = actor(lecturer, `set local application_name=${q(archiveTag)};
              select public.rename_document(${q(draft.document)},'Fictional invoice.pdf',true);
              reset role;
              do $barrier$ declare deadline timestamptz := clock_timestamp()+interval '10 seconds'; begin loop
                perform pg_stat_clear_snapshot();
                exit when exists(select 1 from pg_stat_activity waiter where waiter.datname=current_database()
                  and waiter.application_name=${q(submitTag)} and pg_backend_pid()=any(pg_blocking_pids(waiter.pid)));
                if clock_timestamp()>deadline then raise exception 'Invoice submission must wait for the evidence archive'; end if;
                perform pg_sleep(0.03);
              end loop; end;$barrier$`).then(() => null, (error) => error);
            const readinessDeadline = Date.now() + 5_000;
            while (await sql(`select exists(select 1 from pg_stat_activity where datname=current_database()
              and application_name=${q(archiveTag)} and wait_event='PgSleep')`) !== "t") {
                assert.ok(Date.now() < readinessDeadline, "Evidence archive did not reach its transaction barrier");
                await wait(25);
            }
            await assert.rejects(actor(lecturer, `set local application_name=${q(submitTag)};set local statement_timeout='15s';
              select public.submit_invoice('ARCHIVED-EVIDENCE',array[${q(completedClaim)}::uuid],${q(draft.version)},${q(issued)},null,${q(request)})`),
            /42501: Own clean invoice PDF required/);
            const archiveError = await archive;
            if (archiveError) throw archiveError;
            assert.equal(await sql(`select deleted_at is not null from public.documents where id=${q(draft.document)}`), "t");
            assert.equal(await sql(`select count(*) from public.invoices where client_id=${q(request)}`), "0");
        },
    );

    await check(
        "Invoice eligibility uses the final scheduled assignment session, not attendance or quizzes",
        async () => {
            await assert.rejects(
                rpc(lecturer, "submit_invoice", [
                    "FUTURE-1",
                    [futureClaim],
                    version,
                    issued,
                    null,
                    randomUUID(),
                ]),
                /invoice_not_ready/,
            );
            await assert.rejects(
                rpc(lecturer, "submit_invoice", [
                    "MIXED-1", [completedClaim, audClaim], version, issued, null, randomUUID(),
                ]),
                /22023: Invoice must use one original currency/,
            );
            const submission = [
                "COMPLETED-1",
                [completedClaim],
                version,
                issued,
                null,
                randomUUID(),
            ];
            const invoice = await rpc(lecturer, "submit_invoice", submission);
            assertRpcResponse("submit_invoice", invoice);
            await assert.rejects(
                rpc(lecturer, "rename_document", [document, "Fictional invoice.pdf", true]),
                /23514: This file is retained by a contract or invoice record/,
            );
            assert.equal(
                await rpc(lecturer, "submit_invoice", [
                    ...submission.slice(0, 4), defaultDue, submission[5],
                ]),
                invoice,
            );
            await assert.rejects(
                rpc(lecturer, "submit_invoice", [
                    "ALTERED-1", ...submission.slice(1),
                ]),
                /22023: Invoice idempotency conflict/,
            );
            await assert.rejects(
                rpc(lecturer, "submit_invoice", [
                    ...submission.slice(0, 5), randomUUID(),
                ]),
                /23505: A claim already has an active invoice/,
            );
            const dates = await sql(
                `select issued_on::text||'|'||due_on::text from public.invoices where id='${invoice}'`,
            );
            assert.equal(dates, `${issued}|${defaultDue}`);
            assert.equal(
                await sql(`select count(*) from public.invoice_items where claim_id='${completedClaim}'`),
                "1",
            );
            assert.equal(
                await sql(`select count(*) from public.invoice_items where claim_id='${audClaim}'`),
                "0",
            );
        },
    );

    await check(
        "Lecturer invoices and payments reject infinite dates and retain exact finite receipts",
        async () => {
            const evidence = await makeInvoicePdf();
            const submission = ["FINITE-AUD", [audClaim], evidence.version, issued, null, randomUUID()];
            for (const [invalidIssue, invalidDue] of [[issued, "infinity"], ["-infinity", null], ["infinity", "infinity"]]) {
                await assert.rejects(rpc(lecturer, "submit_invoice", [
                    ...submission.slice(0, 3), invalidIssue, invalidDue, submission[5],
                ]), /22023: Invalid invoice metadata/);
            }
            assert.equal(await sql(`select count(*) from public.invoices where client_id=${q(submission[5])}`), "0");
            const invoice = await rpc(lecturer, "submit_invoice", submission);
            assert.equal(await rpc(lecturer, "submit_invoice", submission), invoice);
            await rpc(manager, "review_invoice", [invoice, "approved", "Fictional review"]);
            const paidAt = await sql("select (clock_timestamp()-interval '5 minutes')::text");
            const payment = [invoice, 200, paidAt, "Fictional transfer", randomUUID()];
            for (const invalidPaidAt of ["-infinity", "infinity"]) {
                await assert.rejects(rpc(manager, "record_invoice_payment", [
                    ...payment.slice(0, 2), invalidPaidAt, ...payment.slice(3),
                ]), /22023: Invalid payment record/);
            }
            assert.equal(await sql(`select status from public.invoices where id=${q(invoice)}`), "approved");
            assert.equal(await sql(`select count(*) from public.payment_records where invoice_id=${q(invoice)}`), "0");
            const partial = [invoice, 75, paidAt, "Bank transfer AUD-T103", randomUUID()];
            const partialReceipt = await rpc(manager, "record_invoice_payment", partial);
            assert.equal(await rpc(manager, "record_invoice_payment", partial), partialReceipt);
            await assert.rejects(rpc(manager, "record_invoice_payment", [
                ...partial.slice(0, 3), " bank transfer AUD-t103 ", randomUUID(),
            ]), /PT409.*payment_already_recorded/);
            const balance = [invoice, 125, paidAt, "Separate AUD transfer", randomUUID()];
            const receipt = await rpc(manager, "record_invoice_payment", balance);
            assert.equal(await rpc(manager, "record_invoice_payment", balance), receipt);
            const secondManager = randomUUID();
            await sql(`insert into auth.users(id,email)
                values(${q(secondManager)},'second-finance@example.invalid');
              insert into public.user_roles(user_id,role) values(${q(secondManager)},'management')`);
            const reason = "The original transfer reference was corrected";
            await rpc(manager, "void_invoice_payment", [partialReceipt, reason]);
            await rpc(manager, "void_invoice_payment", [partialReceipt, " " + reason + " "]);
            await assert.rejects(rpc(manager, "void_invoice_payment", [
                partialReceipt, "Different proposed correction",
            ]), /PT409.*payment_already_voided/);
            await assert.rejects(rpc(secondManager, "void_invoice_payment", [
                partialReceipt, reason,
            ]), /PT409.*payment_already_voided/);
            assert.equal(await sql(`select count(*) from public.audit_events
              where action='invoice.payment_voided' and resource_id=${q(partialReceipt)}`), "1");
            assert.equal(await sql(`select void_reason from public.payment_records
              where id=${q(partialReceipt)}`), reason);
            assert.equal(await sql(`select status from public.invoices where id=${q(invoice)}`), "approved");
            const reentered = await rpc(secondManager, "record_invoice_payment", [
                ...partial.slice(0, 4), randomUUID(),
            ]);
            assert.notEqual(reentered, partialReceipt);
            assert.equal(await sql(`select status from public.invoices where id=${q(invoice)}`), "paid");
        },
    );

    await check(
        "Cancelled and partial blocks require a scoped human review, never a direct invoice",
        async () => {
            await assert.rejects(
                rpc(lecturer, "submit_invoice", [
                    "PARTIAL-1",
                    [partialClaim],
                    version,
                    issued,
                    null,
                    randomUUID(),
                ]),
                /invoice_review_required/,
            );
            await assert.rejects(
                rpc(lecturer, "submit_invoice", [
                    "CANCELLED-1",
                    [cancelledClaim],
                    version,
                    issued,
                    null,
                    randomUUID(),
                ]),
                /invoice_review_required/,
            );
            await assert.rejects(
                rpc(lecturer, "submit_invoice", [
                    "FOREIGN-1",
                    [otherClaim],
                    version,
                    issued,
                    null,
                    randomUUID(),
                ]),
                /42501/,
            );
            assert.equal(
                await sql(
                    `select count(*) from public.invoice_items where claim_id in ('${partialClaim}','${cancelledClaim}','${otherClaim}')`,
                ),
                "0",
            );
        },
    );

    await check(
        "Invoice review requests are idempotent, lecturer-scoped and separately resolved by finance",
        async () => {
            const requestId = randomUUID(),
                reviewId = await rpc(lecturer, "request_invoice_review", [
                    partialClaim,
                    requestId,
                ]);
            assertRpcResponse("request_invoice_review", reviewId);
            assert.equal(
                await rpc(lecturer, "request_invoice_review", [partialClaim, requestId]),
                reviewId,
            );
            await assert.rejects(
                rpc(otherLecturer, "request_invoice_review", [partialClaim, randomUUID()]),
                /Own accepted claim required/,
            );
            await assert.rejects(rpc(lecturer, "invoice_review_cases"), /42501/);
            const managerCases = await rpc(manager, "invoice_review_cases");
            assert.equal(managerCases.length, 1);
            assert.equal(managerCases[0].id, reviewId);
            assert.equal(managerCases[0].reason, "partial_delivery");
            await rpc(manager, "resolve_invoice_review_request", [
                reviewId,
                "Fictional finance review recorded for this accepted block.",
            ]);
            const requester = await rpc(lecturer, "my_invoice_review_candidates");
            assert.equal(
                requester.find((item) => item.claim_id === partialClaim).review_status,
                "resolved",
            );
            assert.equal(await rpc(manager, "invoice_review_cases").then((rows) => rows.length), 0);
            assert.equal(
                await sql(
                    `select count(*) from public.invoice_items where claim_id in ('${partialClaim}','${cancelledClaim}')`,
                ),
                "0",
            );
        },
    );
});

console.log(`PASS: ${checks} isolated invoice session/review database groups.`);
