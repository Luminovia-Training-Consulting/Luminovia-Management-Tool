/** Use a distinct loopback port per isolated checkout. No credentials or external endpoints. */
export function acceptanceServer(academy = false) {
  const port = Number(
    academy ? (process.env.LV_ACADEMY_PORT ?? 39147) : (process.env.LV_PORTAL_PORT ?? 39127),
  )
  if (!Number.isSafeInteger(port) || port < 1024 || port > 65535)
    throw new Error('Invalid local browser test port')
  const url = 'http://127.0.0.1:' + port
  const env: Record<string, string> = {
    NUXT_PUBLIC_SUPABASE_URL: url + '/backend',
    NUXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY: 'sb_publishable_isolated_web_acceptance',
    NUXT_PUBLIC_BUILD_ID: 'test',
    NUXT_PUBLIC_INSTALLATION_EDITION: academy ? 'customer-managed' : 'internal',
    NUXT_PUBLIC_INSTALLATION_ID: academy ? '62a54f84-d612-4b2c-a19b-4acd5577d93f' : '',
    NUXT_IGNORE_LOCK: '1',
    NUXT_BUILD_DIR: academy ? '.nuxt-acceptance-academy' : '.nuxt-acceptance-portal',
  }
  return {
    command:
      process.env.LV_STATIC_TEST === '1'
        ? 'npm run build && npm run preview -- --port ' + port
        : 'npm run dev -- --host 127.0.0.1 --port ' + port,
    url,
    timeout: 120_000,
    env,
  }
}
