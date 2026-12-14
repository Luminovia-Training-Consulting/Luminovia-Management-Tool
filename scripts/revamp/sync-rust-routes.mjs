/** Keep the optional Rust ingress synchronized with the RPC dispatcher.
 * Only explicit POST paths are emitted. Never proxy arbitrary Supabase RPCs.
 */
import { readFileSync, writeFileSync } from "node:fs";

const root = new URL("../../", import.meta.url);
const file = new URL("deploy/hostinger/Caddyfile", root);
const names = new Map();
const protectedModules = new Set(["chat_write", "chat_history", "discussions", "archives", "search"]);
const registry = readFileSync(
  new URL("backend/src/invoice_repository/registry.rs", root),
  "utf8",
).match(/modules!\s*\{([^}]+)\}/)?.[1];
if (!registry) throw new Error("Missing Rust module registry");
for (const entry of registry.split(";")) {
  if (!entry.trim()) continue;
  const module = entry.trim().split(",")[0].trim();
  if (!/^[a-z_]+$/.test(module)) throw new Error("Invalid Rust module name");
  const source = readFileSync(
    new URL(`backend/src/invoice_repository/${module}.rs`, root),
    "utf8",
  );
  if (module === "deletion_review" || module === "handover") {
    const paths = module === "deletion_review" ? ["company_jobs_for_deletion","preview_course_deletions"] :
      ["reassign_organisation_contact","organisation_contract_download","company_monthly_accepted_spending"];
    for(const name of paths) {
      if(names.has(name) || !source.includes(`"/rest/v1/rpc/${name}"`)) throw new Error("Review route mismatch");
      names.set(name, ["preview_course_deletions", "reassign_organisation_contact"].includes(name) ? "rustDeletion" : "rustFinance");
    }
    continue;
  }
  const routes = source.match(/api_routes!\s*\{([^}]+)\}/)?.[1];
  if (!routes) throw new Error(`Missing route table in ${module}`);
  for (const entry of routes.split(";").slice(1)) {
    if (!entry.trim()) continue;
    const match = entry.match(/\)\s*,\s*"([a-z0-9_]+)"\s*,\s*(true|false)\s*,/);
    if (!match || names.has(match[1])) throw new Error(`Invalid RPC entry ${entry}`);
    if (module === "pwa") continue; // GET/HEAD + POST with public apikey via rustBootstrap
    const write = match[2] === "true";
    const label = match[1] === "course_xapi_statements" ? "rustXapi" : module === "mail_settings" ? "rustMailWriter" : module === "plan" ? "rustPlans" : protectedModules.has(module)
      ? write ? "rustChatWrite" : "rustChatRead"
      : write ? "rustPricing" : "rustFinance";
    names.set(match[1], label);
  }
}

let source = readFileSync(file, "utf8");
for (const label of ["rustFinance", "rustXapi", "rustPricing", "rustChatRead", "rustChatWrite", "rustPlans", "rustDeletion", "rustMailWriter"]) {
  const section = new RegExp(`(@${label} \\{[^\\n]*\\n[^\\n]*\\n[^\\n]*\\n\\s+path )([^\\n]+)`);
  if (!section.test(source)) throw new Error(`Missing @${label} matcher`);
  source = source.replace(section, (_, prefix, paths) => {
    const rest = paths.split(/\s+/).filter((path) => !names.has(path.split("/").at(-1)));
    const owned = Array.from(names)
      .filter(([, group]) => group === label)
      .map(([name]) => `/rest/v1/rpc/${name}`)
      .sort();
    return prefix + [...owned, ...rest].join(" ");
  });
}
writeFileSync(file, source);
