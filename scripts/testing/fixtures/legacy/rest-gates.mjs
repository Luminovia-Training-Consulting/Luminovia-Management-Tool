import assert from "node:assert/strict";
import {randomUUID} from "node:crypto";
import {quoteSql} from "../../database.mjs";

/**
 * Exercise the same migrated pre-request entry point PostgREST calls. This
 * covers additive/delegating wrappers without inferring permissions from SQL
 * text. The fictional profiles and probe helper are rolled back.
 */
export async function probeRestGates(sql, names) {
    const sources = names.map((name) => quoteSql(name)).join(",");
    const roles = ["participant", "guest"];
    const fixtures = roles.map((role) => ({role, id: randomUUID()}));
    const statements = fixtures.map(({role,id}) => `
        set local request.jwt.claims=${quoteSql(JSON.stringify({sub: id, role: "authenticated"}))};
        select jsonb_build_object('role', ${quoteSql(role)}, 'allowed', coalesce(jsonb_agg(name), '[]'::jsonb))
          from unnest(array[${sources}]::text[]) as rpc(name)
          where private.native_rpc_catalogue_probe('/rpc/' || name);
    `);
    const result = await sql(`
        begin;
        insert into auth.users(id,email,email_confirmed_at) values ${fixtures.map(({id}) =>
            `(${quoteSql(id)},${quoteSql(id + "@rpc-probe.example.invalid")},now())`).join(",")};
        delete from public.user_roles where user_id in (${fixtures.map(({id}) => quoteSql(id)).join(",")});
        insert into public.user_roles(user_id,role) values ${fixtures.map(({id,role}) =>
            `(${quoteSql(id)},${quoteSql(role)})`).join(",")};
        create function private.native_rpc_catalogue_probe(path text) returns boolean
        language plpgsql security invoker set search_path='' as $probe$
        begin
            perform set_config('request.path',path,true);
            perform set_config('request.method','POST',true);
            perform public.require_portal_access();
            return true;
        exception when insufficient_privilege then return false;
        end;
        $probe$;
        grant execute on function private.native_rpc_catalogue_probe(text) to authenticated;
        set local role authenticated;
        ${statements.join("\n")}
        rollback;
    `);
    const gates = Object.fromEntries(result.split("\n").map((line) => {
        const {role, allowed} = JSON.parse(line);
        return [role, new Set(allowed)];
    }));
    for (const role of roles) {
        assert.ok(gates[role]?.has("portal_access"), `REST gate probe could not authenticate a ${role} fixture`);
    }
    return gates;
}
