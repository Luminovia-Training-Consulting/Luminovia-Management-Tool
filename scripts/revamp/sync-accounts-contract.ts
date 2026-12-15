// deno run scripts/revamp/sync-accounts-contract.ts > backend/src/contracts/accounts.json
import { accountOpenApi } from "../../supabase/functions/accounts/openapi.ts";

console.log(JSON.stringify(accountOpenApi));
