/** Exercise the classification boundary independently of migration history. */
import assert from "node:assert/strict";
import {test} from "node:test";
import {
    calculationBaseline,
    compareCalculations,
    inspectCalculations,
    signalsFor,
} from "./sql-calculation-inventory.mjs";

test("formula indicators separate calculations from projections and aggregate-only queries", () => {
    for (const expression of ["amount*factor", "(base + tax)/100", "rate-1", "x%2", "gross::numeric / $1"]) {
        assert.equal(signalsFor(expression).arithmetic, true, expression);
    }
    assert.equal(signalsFor("pg_catalog.round(amount, 2)").numeric, true);
    const projection = signalsFor(`
      -- net * 1.2
      /* tax / 100 */
      declare row private.jobs%rowtype;
      select * into row from private.jobs;
      select count(*), sum(price), payload->>'foo', 'don''t round(total + 1)'
        from records where label like '50%';
    `);
    assert.equal(projection.arithmetic, false);
    assert.equal(projection.numeric, false);
    assert.equal(projection.aggregate, true);
    assert.equal(signalsFor("execute 'select 1'").dynamic, true);
});

test("replay metadata keeps overloads, redacts SQL and detects same-count changes", async () => {
    const catalogue = (price, type) => async () => [
        {kind: "function", identity: "public.total(integer)", definition: "select " + price + " * amount"},
        {kind: "function", identity: "public.total(" + type + ")", definition: "select round(price)"},
        {kind: "view", identity: "private.sums", definition: "select sum(secret) from ledger"},
    ].map((row) => JSON.stringify(row)).join("\n");
    const rows = await inspectCalculations(catalogue(1, "numeric"));
    assert.equal(rows.length, 3);
    assert.doesNotMatch(JSON.stringify(rows), /secret|select|definition/);
    const previous = calculationBaseline(rows);
    assert.equal(Object.keys(previous).length, 2);
    const current = calculationBaseline(await inspectCalculations(catalogue(2, "bigint")));
    assert.deepEqual(compareCalculations(previous, current), {
        added: ["function public.total(bigint)"],
        changed: ["function public.total(integer)"],
        removed: ["function public.total(numeric)"],
    });
    await assert.rejects(inspectCalculations(async () => ""), /Empty application catalogue/);
});
