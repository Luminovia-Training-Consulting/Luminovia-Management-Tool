/** Validate and normalize a post-login return path to a safe same-origin relative URL. */
export function safeReturnTo(raw: unknown): string {
  if (typeof raw !== 'string') return '/'
  const trimmed = raw.trim()
  if (
    !trimmed.startsWith('/') ||
    trimmed.startsWith('//') ||
    trimmed.includes('\\') ||
    /\p{Cc}/u.test(trimmed) ||
    trimmed === '/login' ||
    trimmed.startsWith('/login?') ||
    trimmed.startsWith('/login/') ||
    trimmed.startsWith('/login#')
  ) {
    return '/'
  }
  try {
    const resolved = new URL(trimmed, 'http://portal.local')
    if (
      resolved.origin !== 'http://portal.local' ||
      !resolved.pathname.startsWith('/') ||
      resolved.pathname.startsWith('//') ||
      resolved.pathname === '/login' ||
      resolved.pathname.startsWith('/login/') ||
      resolved.pathname === '/auth/callback' ||
      resolved.pathname.startsWith('/auth/callback/')
    ) {
      return '/'
    }
    return resolved.pathname + resolved.search + resolved.hash
  } catch {
    return '/'
  }
}
