import { test } from '@playwright/test'
import { runAdminRoleCheck } from './roles/admin'
import { runCompanyRoleCheck } from './roles/company'
import { runLecturerRoleCheck } from './roles/lecturer'
import { runManagementRoleCheck } from './roles/management'
import { runParticipantRoleCheck } from './roles/participant'

// Compatibility entrypoint kept for backend/src/bin/ops/mod.rs (roles.spec.ts)
// and collect_e2e_files / browser_plan, which require every *.spec.ts under
// frontend/e2e-live/ (except static-preview.spec.ts) to own discovered tests.
test('admin can load core portal, finance, file, help and lecturer-block routes', async ({ page }) => {
  await runAdminRoleCheck(page)
})

test('management can load dashboard, calendar, courses, lecturer-blocks, finance and help', async ({
  page,
}) => {
  await runManagementRoleCheck(page)
})

test('lecturer can load personal finance, invoice form and non-staff help topics only', async ({ page }) => {
  await runLecturerRoleCheck(page)
})

test('company can load dashboard, calendar, courses, client finance and help', async ({ page }) => {
  await runCompanyRoleCheck(page)
})

test('participant can load dashboard, calendar, lms and help', async ({ page }) => {
  await runParticipantRoleCheck(page)
})
