/**
 * node scripts/sql-calculation-db-tests.mjs [--inventory | --baseline]
 *
 * With no arguments, check the reviewed arithmetic/numeric candidate list.
 * --inventory prints all active application routines, views and generated
 * columns with heuristic signals for manual review. --baseline prints only
 * candidate fingerprints. Compare its diff before updating the tracked file.
 * Neither mode modifies the baseline. Aggregate-only and temporal-only
 * operations are reported, not automatically treated as business formulas.
 * Dynamic SQL, indirect callers and invariants need separate review.
 */
import assert from "node:assert/strict";
import {readFile} from "node:fs/promises";
import {withTestDatabase} from "./testing/database.mjs";
import {calculationBaseline, compareCalculations, inspectCalculations} from "./sql-calculation-inventory.mjs";

const args = process.argv.slice(2);
if (args.length > 1 || ![undefined, "--inventory", "--baseline"].includes(args[0]))
    throw new Error("Expected no arguments, --inventory or --baseline.");

await withTestDatabase("sql_calculations", async ({sql}) => {
    const inventory = await inspectCalculations(sql);
    const current = calculationBaseline(inventory);
    if (args.length) {
        console.log(JSON.stringify(args[0] === "--inventory" ? inventory : current, null, 2));
        return;
    }
    const previous = JSON.parse(await readFile(new URL("./sql-calculation-baseline.json", import.meta.url), "utf8"));
    const diff = compareCalculations(previous, current);
    assert.deepEqual(diff, {added: [], changed: [], removed: []},
        "Review SQL formula candidates, shrink retired entries and verify changed definitions before updating scripts/sql-calculation-baseline.json.\n" +
        JSON.stringify(diff, null, 2));
    console.log(`PASS ${Object.keys(current).length} arithmetic/numeric candidates in ${inventory.length} active SQL objects.`);
});
