# Luminovia frontend

This Nuxt 4 client is a parallel migration in the same repository. The root application remains the production entry point until all workflows, roles, translations and offline behavior have passed acceptance. Do not copy the existing service worker or deploy two clients under the same origin during testing.

## Development

The root client and Nuxt both consume the browser-only TypeScript modules in
`shared/`. Keep their TypeScript configuration independent of the generated
`.nuxt/` directory. A clean release checkout builds the root client first,
with only the root dependencies installed. Run `npx tsc -p shared` from this
directory to check that the shared modules have no framework dependencies.

Use the repository Node version. Run `npm ci` here. Configure only public values in the build environment.

- `NUXT_PUBLIC_SUPABASE_URL` is the isolated portal API origin including /backend.
- `NUXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY` is the matching public key.
- `NUXT_PUBLIC_BUILD_ID` is the reviewed commit identifier.

Run `npm run dev` for development. Run `npm run check`, `npm run typecheck`, `npm test`, and `npm run build` for acceptance. Install the Playwright Chromium binary or set CHROME_CHANNEL to chrome and run `npm run e2e`. Browser tests intercept backend calls with synthetic responses. They do not prove live mail delivery, database mutations or role parity.

## Shared UI

The central theme is app/assets/main.css. The early theme script uses the same storage key as useTheme. Keep the script on the same origin. Use semantic Tailwind utilities, Lucide icons, shared shadcn-vue primitives, typed variants and cn for class merging. Extend the existing components before adding new ones. Feature data belongs in page models or domain templates. Lower layers exchange data and events and must not read the session or fetch data.

## Release boundary

The static client in .output/public requires SPA fallback, public callback routes and the same Rust services as the production client. The setup action requires the staff account reader projection and matching API. Template removal requires the scoped removal worker. Do not enable a feature based solely on a client flag. The Rust service remains responsible for authorization and state changes.


## Local course import preview check

To validate a real JSON or ZIP sample without submitting it, set
`COURSE_IMPORT_SAMPLE` to its local path and run the focused Vitest test
from `frontend/`.

```powershell
$env:COURSE_IMPORT_SAMPLE = "C:/path/to/course.zip"
npm test -- tests/course-import-sample.test.ts
Remove-Item Env:COURSE_IMPORT_SAMPLE
```

The check is skipped when the variable is absent. It reports package
positions and readiness only. A successful preview does not verify a
production transfer or database write.
