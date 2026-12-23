import { accessDenied } from './scoped-rpc'
import { getDateTimeFormatter } from './format-cache'

// A transport error may follow a commit. Tie retries to the exact reviewed
// operation including the record identity and optimistic-lock version.
export function requestKey(generate = () => crypto.randomUUID()) {
  let prior: { signature: string; id: string } | undefined
  return (input: unknown) => {
    const signature = JSON.stringify(input)
    if (!prior || prior.signature !== signature) prior = { signature, id: generate() }
    return prior.id
  }
}
export function commandFailure(error: unknown) {
  if (accessDenied(error))
    return { key: 'denied', text: 'Kein Zugriff. Berechtigungen erneut prüfen.' } as const
  const code = typeof error === 'object' && error !== null && 'code' in error ? String(error.code) : ''
  if (['PT409', '40001', '23505', 'P0002'].includes(code))
    return {
      key: 'conflict',
      text: 'Der Stand hat sich geändert. Aktualisiere die Ansicht und prüfe die Änderungen erneut.',
    } as const
  if (['22023', '23514', 'PT400', '22P02'].includes(code))
    return {
      key: 'invalid',
      text: 'Die Angaben wurden abgelehnt. Bitte prüfe alle markierten Felder und die zulässigen Aktionen.',
    } as const
  return {
    key: 'uncertain',
    text: 'Die Antwort fehlt. Wiederholen verwendet dieselbe Vorgangs-ID. Alternativ kannst du den Stand neu laden.',
  } as const
}
export function shortInstant(stamp: string, timeZone?: string) {
  const date = new Date(stamp)
  if (!Number.isFinite(date.valueOf())) return '–'
  try {
    return getDateTimeFormatter('de-DE', { dateStyle: 'medium', timeStyle: 'short', timeZone }).format(date)
  } catch {
    return date.toISOString()
  }
}
