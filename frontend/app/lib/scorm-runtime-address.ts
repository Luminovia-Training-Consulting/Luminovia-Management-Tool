/** Runtime launches use a fresh HTTPS origin that cannot equal the portal origin. */
export interface ScormRuntimeConfig {
  domain?: string
  testOrigin?: string
  isDev?: boolean
}

export function scormRuntimeAddress(
  launch: string,
  parent: URL,
  config: ScormRuntimeConfig = {},
): URL | null {
  const domain = config.domain?.trim().toLowerCase()
  const local = config.isDev ? config.testOrigin?.trim() : undefined
  if (
    local &&
    /^http:\/\/127\.0\.0\.1:\d+$/.test(local) &&
    parent.hostname === '127.0.0.1' &&
    local !== parent.origin
  ) {
    return new URL('/launch#' + launch, local)
  }
  if (
    !domain ||
    !/^(?:[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?\.)+[a-z]{2,63}$/.test(domain) ||
    parent.hostname.split('.').slice(-2).join('.') === domain.split('.').slice(-2).join('.')
  ) {
    return null
  }
  const label = launch.replaceAll('-', '')
  if (!label) {
    return new URL('https://' + domain + '/launch#')
  }
  return new URL('https://' + label + '.' + domain + '/launch#' + launch)
}
