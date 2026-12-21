import type { Page } from '@playwright/test'
import { signIn } from '../e2e/isolated-login'
export const installationId = '62a54f84-d612-4b2c-a19b-4acd5577d93f'
export const memberId = '80c3c863-458b-44c5-918e-bcb6cd6b7b3a'
export const member = {
  id: memberId,
  display_name: 'Kim Beispiel',
  role: 'lecturer',
  active: true,
  confirmed: true,
  management_delegated: false,
  management_version: 2,
  can_set_management: true,
  can_set_active: true,
}
export async function signInAcademy(page: Page, admin: boolean, grace = false) {
  await page.route('**/backend/**', (route) => {
    const name = new URL(route.request().url()).pathname.split('/').pop()
    const reply = (json: unknown) => route.fulfill({ json })
    switch (name) {
      case 'installation_capabilities':
        return reply({
          edition: 'customer-managed',
          installation_id: installationId,
          marketplace_available: false,
          company_premium_switch_available: false,
          licence_status: grace ? 'grace' : 'active',
        })
      case 'academy_administration':
        return reply(
          admin
            ? { accounts: [member], organisations: [], can_create_management: true, can_write: !grace }
            : null,
        )
      case 'academy_licence_receipt':
        return route.fulfill({ status: 403, json: { code: '42501' } })
      default:
        return route.fallback()
    }
  })
  await signIn(page, [], true, 'Mein Lernbereich')
}
