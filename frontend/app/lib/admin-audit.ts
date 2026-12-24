import { z } from 'zod'
import {
  addCalendarDays,
  diffCalendarDays,
  parseCivilDate,
  startOfLocalDayEpochMs,
  validZone,
} from '../../shared/courses/instants'
import { getDateTimeFormatter } from './format-cache'
import { ensureProgress, type DocumentCursor } from './profile'
import { requireAdminRoute, type AdminContext } from './admin'
import { scopedRpc } from './scoped-rpc'
import { assertCurrent } from './portal-setup'
const instant = z.iso.datetime({ offset: true })
const event = z.object({
  id: z.guid(),
  actor_name: z.string(),
  action: z.string(),
  created_at: instant,
  resource_id: z.guid().nullable(),
  resource_kind: z.string().optional(),
  changed_fields: z.array(z.string().nullable()).optional(),
  payment: z.object({ amount: z.string(), currency: z.string() }).optional(),
})
const windowShape = { from: instant, to: instant }
const page = z.object({
  ...windowShape,
  items: z.array(event).max(40),
  next_cursor: z.object({ at: instant, id: z.guid() }).nullable(),
  actions: z.array(z.string()),
  has_more: z.boolean(),
  can_clear: z.boolean().default(false),
})
const clearReceipt = z.object({
  removed: z.int().nonnegative(),
})
const exported = z.object({
  ...windowShape,
  format: z.literal('luminovia.audit.export'),
  version: z.literal(1),
  items: z.array(event).max(1000),
})
export type AuditPage = z.infer<typeof page>
export type AuditBadgeVariant =
  | 'default'
  | 'secondary'
  | 'outline'
  | 'neutral'
  | 'success'
  | 'warning'
  | 'info'
  | 'danger'

export function initialFilter(zone: string) {
  const safeZone = validZone(zone) ? zone : 'UTC'
  const parts = getDateTimeFormatter('en-US', {
    timeZone: safeZone,
    year: 'numeric',
    month: '2-digit',
    day: '2-digit',
  }).formatToParts(Date.now())
  let year = ''
  let month = ''
  let day = ''
  for (const part of parts) {
    if (part.type === 'year') year = part.value
    else if (part.type === 'month') month = part.value
    else if (part.type === 'day') day = part.value
  }
  const today = `${year}-${month}-${day}`
  return {
    from: addCalendarDays(today, -30),
    to: today,
    zone: safeZone,
    action: '',
    search: '',
  }
}
export function auditRange(draft: ReturnType<typeof initialFilter>) {
  const { zone } = draft
  if (!validZone(zone) || !parseCivilDate(draft.from) || !parseCivilDate(draft.to)) throw new Error('range')
  const startMs = startOfLocalDayEpochMs(draft.from, zone)
  const endIso = addCalendarDays(draft.to, 1)
  const endMs = startOfLocalDayEpochMs(endIso, zone)
  if (startMs === null || endMs === null || endMs <= startMs || diffCalendarDays(draft.from, endIso) > 93)
    throw new Error('range')
  return {
    p_from: new Date(startMs).toISOString(),
    p_to: new Date(endMs).toISOString(),
    p_search: z.string().trim().max(160).parse(draft.search),
    p_action: draft.action,
  }
}
type Window = ReturnType<typeof auditRange>
function checkWindow(
  data: { from: string; to: string; items: AuditPage['items'] },
  filter: Window,
  before?: DocumentCursor,
) {
  const from = Date.parse(filter.p_from),
    to = Date.parse(filter.p_to)
  if (Date.parse(data.from) !== from || Date.parse(data.to) !== to) throw new Error('window')
  let last = before
  for (const item of data.items) {
    if (
      Date.parse(item.created_at) < from ||
      Date.parse(item.created_at) >= to ||
      (filter.p_action && item.action !== filter.p_action)
    )
      throw new Error('window')
    const current = { at: item.created_at, id: item.id }
    ensureProgress(last, current)
    last = current
  }
  return last
}
export async function auditPage(ctx: AdminContext, filter: Window, before?: DocumentCursor) {
  requireAdminRoute(ctx, '/admin/audit')
  const data = page.parse(
    await scopedRpc(ctx, 'admin_audit_events', {
      ...filter,
      p_limit: 40,
      p_before_at: before?.at ?? null,
      p_before_id: before?.id ?? null,
    }),
  )
  const last = checkWindow(data, filter, before)
  const cursor = data.next_cursor
  if (
    !!cursor !== data.has_more ||
    (cursor && (!data.items.length || cursor.id !== last?.id || cursor.at !== last.at))
  )
    throw new Error('cursor')
  return data
}
export async function auditExport(ctx: AdminContext, filter: Window) {
  requireAdminRoute(ctx, '/admin/audit')
  const data = exported.parse(await scopedRpc(ctx, 'export_admin_audit_events', filter))
  checkWindow(data, filter)
  await assertCurrent(ctx.client, ctx.session)
  ctx.signal.throwIfAborted()
  return data
}
export async function clearAuditActivity(ctx: AdminContext) {
  requireAdminRoute(ctx, '/admin/audit')
  const result = clearReceipt.parse(
    await scopedRpc(ctx, 'clear_administration_activity', { p_confirm: true }),
  )
  await assertCurrent(ctx.client, ctx.session)
  ctx.signal.throwIfAborted()
  return result
}

const RESOURCE_KIND_LABELS: Record<string, string> = {
  academy_course_instructors: 'Kurslehrende (Akademie)',
  academy_customer_settings: 'Kundeneinstellungen (Akademie)',
  academy_management_delegations: 'Management-Delegation',
  announcement_publications: 'Ankündigungs-Veröffentlichung',
  announcement_revisions: 'Ankündigungs-Revision',
  assignment_amendments: 'Einsatzänderung',
  assignment_change_requests: 'Änderungsantrag',
  assignment_withdrawals: 'Einsatzrückzug',
  building_block_sources: 'Baustein-Quelle',
  building_blocks: 'Baustein',
  client_course_requests: 'Kursanfrage',
  client_organisation_memberships: 'Kundenmitgliedschaft',
  company_dispatch_settings: 'Dispositionseinstellungen',
  company_lecturers: 'Unternehmensdozierende',
  company_participant_memberships: 'Teilnehmenden-Mitgliedschaft',
  company_premium_settings: 'Premium-Einstellungen',
  course_class_assignments: 'Klassen-Zuordnung',
  course_classes: 'Kursklasse',
  course_completion_records: 'Kursabschluss',
  course_enrolments: 'Kurseinschreibung',
  course_exam_settings: 'Prüfungseinstellungen',
  course_meeting_links: 'Meeting-Link',
  course_readiness_tasks: 'Vorbereitungsaufgabe',
  course_runs: 'Kursdurchführung',
  course_run: 'Kursdurchführung',
  course_sessions: 'Unterrichtstermin',
  course_session: 'Unterrichtstermin',
  course_submission_settings: 'Abgabeeinstellungen',
  course_submissions: 'Kursabgabe',
  course_templates: 'Kursvorlage',
  course_template: 'Kursvorlage',
  course_timed_exams: 'Zeitbegrenzte Prüfung',
  course_workspace_settings: 'Kursbereichs-Einstellungen',
  delivery_records: 'Durchführungsnachweis',
  delivery_submissions: 'Nachweis-Einreichung',
  document_storage_limits: 'Speicherlimit',
  documents: 'Dokument',
  document: 'Dokument',
  forum_posts: 'Forenbeitrag',
  forum_post: 'Forenbeitrag',
  forum_threads: 'Forenthema',
  forum_thread: 'Forenthema',
  global_event_invitations: 'Termineinladung',
  global_events: 'Globaler Termin',
  global_event: 'Globaler Termin',
  invoice_items: 'Rechnungsposition',
  invoices: 'Rechnung',
  invoice: 'Rechnung',
  job_briefings: 'Auftrags-Briefing',
  job_claims: 'Auftragsannahme',
  job_dispatch: 'Auftragsdisposition',
  job_sessions: 'Auftragstermin',
  job_substitutions: 'Auftragsvertretung',
  jobs: 'Auftrag',
  job: 'Auftrag',
  knowledge_categories: 'Wissenskategorie',
  learning_program_courses: 'Lernprogramm-Kurs',
  learning_program_members: 'Lernprogramm-Mitglied',
  learning_programs: 'Lernprogramm',
  organisation_contacts: 'Ansprechperson',
  organisation_contact: 'Ansprechperson',
  organisation_private_details: 'Interne Unternehmensdaten',
  organisations: 'Unternehmen',
  organisation: 'Unternehmen',
  portal_announcements: 'Ankündigung',
  profile_details: 'Profildetails',
  profiles: 'Benutzerprofil',
  profile: 'Benutzerprofil',
  qualification_states: 'Qualifikationsstatus',
  replacement_offers: 'Vertretungsangebot',
  support_messages: 'Support-Nachricht',
  support_tickets: 'Support-Ticket',
  support_ticket: 'Support-Ticket',
  teaching_timesheets: 'Stundennachweis',
  topics: 'Thema',
  topic: 'Thema',
  user_roles: 'Benutzerrolle',
  user: 'Benutzerkonto',
  account: 'Konto',
  website_enquiries: 'Website-Anfrage',
  wiki_pages: 'Wikiseite',
  wiki_page: 'Wikiseite',
  wiki_revisions: 'Wiki-Revision',
  work_task_templates: 'Aufgabenvorlage',
  work_tasks: 'Aufgabe',
  contract: 'Vertrag',
  chat_room: 'Chatraum',
  payment: 'Zahlung',
}

const OPERATION_LABELS: Record<string, { verb: string; variant: AuditBadgeVariant }> = {
  created: { verb: 'erstellt', variant: 'success' },
  updated: { verb: 'aktualisiert', variant: 'info' },
  deleted: { verb: 'gelöscht', variant: 'danger' },
}

const CATEGORY_META: Record<string, { category: string; variant: AuditBadgeVariant }> = {
  academy: { category: 'Akademie', variant: 'info' },
  account: { category: 'Konten', variant: 'secondary' },
  accounting: { category: 'Finanzen', variant: 'warning' },
  announcement: { category: 'Ankündigungen', variant: 'info' },
  assignment: { category: 'Einsätze', variant: 'secondary' },
  calendar: { category: 'Kalender', variant: 'info' },
  claim: { category: 'Bewerbungen', variant: 'secondary' },
  client: { category: 'Kunden', variant: 'secondary' },
  company: { category: 'Unternehmen', variant: 'secondary' },
  compensation: { category: 'Vergütung', variant: 'warning' },
  course: { category: 'Kurse', variant: 'info' },
  course_chat: { category: 'Kurse', variant: 'info' },
  course_exam: { category: 'Prüfungen', variant: 'info' },
  course_submissions: { category: 'Abgaben', variant: 'info' },
  document: { category: 'Dokumente', variant: 'secondary' },
  enquiry: { category: 'Anfragen', variant: 'secondary' },
  forum: { category: 'Forum', variant: 'neutral' },
  import: { category: 'Import', variant: 'warning' },
  integration: { category: 'Integrationen', variant: 'warning' },
  invitation: { category: 'Einladungen', variant: 'info' },
  invoice: { category: 'Rechnungen', variant: 'warning' },
  job: { category: 'Aufträge', variant: 'secondary' },
  knowledge: { category: 'Wissen', variant: 'neutral' },
  learning: { category: 'Lernprogramme', variant: 'info' },
  lecturer: { category: 'Dozierende', variant: 'warning' },
  mail: { category: 'E-Mail', variant: 'info' },
  organisation: { category: 'Unternehmen', variant: 'secondary' },
  platform: { category: 'Plattform', variant: 'warning' },
  push: { category: 'Push', variant: 'neutral' },
  qualification: { category: 'Qualifikation', variant: 'secondary' },
  replacement: { category: 'Vertretung', variant: 'warning' },
  resource: { category: 'Löschung', variant: 'danger' },
  support: { category: 'Support', variant: 'info' },
  taxonomy: { category: 'Themen', variant: 'neutral' },
  timesheet: { category: 'Zeiten', variant: 'secondary' },
  user: { category: 'Konten', variant: 'secondary' },
  webhook: { category: 'Webhooks', variant: 'warning' },
  wiki: { category: 'Wiki', variant: 'neutral' },
}

const EXPLICIT_ACTION_LABELS: Record<string, string> = {
  'account.created': 'Konto erstellt',
  'account.profile_updated': 'Profil aktualisiert',
  'account.roles_changed': 'Rollen geändert',
  'account.username_changed': 'Benutzername geändert',
  'account.creation_failed': 'Kontoerstellung fehlgeschlagen',
  'account.invitation.sent': 'Einladung versendet',
  'account.invitation.failed': 'Einladung fehlgeschlagen',
  'account.invitation.duplicate': 'Doppelte Einladung abgefangen',
  'account.invitation.reserved': 'Einladung reserviert',
  'account.access_mail_requested': 'Zugangs-E-Mail angefordert',
  'account.access_mail_failed': 'Zugangs-E-Mail fehlgeschlagen',
  'account.auth.created': 'Anmeldekonto angelegt',
  'account.auth.deleted': 'Anmeldekonto gelöscht',
  'account.auth.invited': 'Anmeldeeinladung gesendet',
  'account.auth.password_updated': 'Passwort aktualisiert',
  'account.auth.updated': 'Anmeldedaten aktualisiert',
  'accounting.company_invoice_approved': 'Unternehmensrechnung freigegeben',
  'accounting.company_invoice_rejected': 'Unternehmensrechnung abgelehnt',
  'accounting.company_invoice_submitted': 'Unternehmensrechnung eingereicht',
  'accounting.customer_invoice_registered': 'Kundenrechnung erfasst',
  'accounting.customer_credit_note_registered': 'Gutschrift erfasst',
  'accounting.customer_payment_recorded': 'Kundenzahlung gebucht',
  'accounting.customer_payment_reversed': 'Kundenzahlung storniert',
  'accounting.customer_refund_recorded': 'Erstattung gebucht',
  'accounting.customer_refund_reversed': 'Erstattung storniert',
  'accounting.export_created': 'Buchhaltungsexport erstellt',
  'announcement.archived': 'Ankündigung archiviert',
  'announcement.draft_saved': 'Ankündigungsentwurf gespeichert',
  'announcement.published': 'Ankündigung veröffentlicht',
  'announcement.recovered': 'Ankündigung wiederhergestellt',
  'assignment.change.accept': 'Änderungsantrag angenommen',
  'assignment.change.apply': 'Änderungsantrag angewendet',
  'assignment.change.coordinate': 'Änderungsantrag abgestimmt',
  'assignment.change.reject': 'Änderungsantrag abgelehnt',
  'assignment.change.submit': 'Änderungsantrag eingereicht',
  'assignment.change.withdraw': 'Änderungsantrag zurückgezogen',
  'assignment.deletion.applied': 'Einsatzlöschung ausgeführt',
  'assignment.emergency_day_released': 'Notfalltag freigegeben',
  'assignment.lecturer_replaced': 'Dozierende ersetzt',
  'assignment.manually_confirmed': 'Einsatz manuell bestätigt',
  'assignment.substitution_accepted': 'Vertretung angenommen',
  'assignment.substitution_proposed': 'Vertretung vorgeschlagen',
  'claim.cancelled': 'Bewerbung storniert',
  'claim.confirmed': 'Bewerbung bestätigt',
  'company.lecturer_added': 'Dozierende zugeordnet',
  'company.lecturer_blocked': 'Dozierende gesperrt',
  'company.lecturer_removed': 'Dozierende entfernt',
  'company.lecturer_unblocked': 'Dozierendensperre aufgehoben',
  'compensation.policy_changed': 'Vergütungsstandards geändert',
  'course.chat_inspected': 'Kurschat eingesehen',
  'course.chat_protection_changed': 'Kurschat-Schutz geändert',
  'course_chat.protection_changed': 'Kurschat-Schutz geändert',
  'course.run.saved': 'Kursdurchführung gespeichert',
  'course.run.duplicated': 'Kursdurchführung dupliziert',
  'course.template.saved': 'Kursvorlage gespeichert',
  'course.template.duplicated': 'Kursvorlage dupliziert',
  'course.visibility.changed': 'Kurssichtbarkeit geändert',
  'document.deleted': 'Dokument gelöscht',
  'document.file_downloaded': 'Dokument heruntergeladen',
  'document.renamed': 'Dokument umbenannt',
  'document.uploaded': 'Dokument hochgeladen',
  'enquiry.assign': 'Anfrage zugewiesen',
  'enquiry.convert': 'Anfrage umgewandelt',
  'enquiry.create_customer': 'Kunde aus Anfrage erstellt',
  'enquiry.link_customer': 'Kunde mit Anfrage verknüpft',
  'enquiry.note': 'Notiz zur Anfrage gespeichert',
  'enquiry.received': 'Anfrage eingegangen',
  'enquiry.status': 'Anfragestatus geändert',
  'invoice.payment_recorded': 'Zahlung erfasst',
  'invoice.payment_voided': 'Zahlung storniert',
  'invoice.reviewed': 'Rechnung geprüft',
  'invoice.submitted': 'Rechnung eingereicht',
  'invoice.exception_approved': 'Rechnungsausnahme genehmigt',
  'invoice.exception_revoked': 'Rechnungsausnahme widerrufen',
  'job.commission_configured': 'Provision konfiguriert',
  'job.company_assigned': 'Unternehmen zugewiesen',
  'job.created.draft': 'Auftrag als Entwurf erstellt',
  'job.created.published': 'Auftrag veröffentlicht erstellt',
  'job.created.archived': 'Auftrag archiviert erstellt',
  'job.lifecycle.published': 'Auftrag veröffentlicht',
  'job.lifecycle.archived': 'Auftrag archiviert',
  'job.lifecycle.reopen': 'Auftrag wieder geöffnet',
  'job.lifecycle.duplicate': 'Auftrag dupliziert',
  'lecturer.compensation_changed': 'Dozierendenvergütung geändert',
  'mail.saved': 'E-Mail-Einstellungen gespeichert',
  'mail.smtp_tested': 'SMTP-Verbindung getestet',
  'mail.imap_tested': 'IMAP-Verbindung getestet',
  'mail.delivery_accepted': 'E-Mail angenommen',
  'mail.delivery_failed': 'E-Mail-Zustellung fehlgeschlagen',
  'mail.delivery_suppressed': 'E-Mail unterdrückt',
  'mail.delivery_uncertain': 'E-Mail-Zustellung unklar',
  'organisation.saved': 'Unternehmen gespeichert',
  'organisation.contact.saved': 'Ansprechperson gespeichert',
  'platform.lms_changed': 'Lernplattform-Einstellung geändert',
  'resource.deletion.confirmed': 'Löschung bestätigt',
  'resource.deletion.completed': 'Löschung abgeschlossen',
  'taxonomy.created': 'Thema erstellt',
  'taxonomy.updated': 'Thema aktualisiert',
  'taxonomy.archived': 'Thema archiviert',
  'taxonomy.restored': 'Thema wiederhergestellt',
  'timesheet.saved': 'Stundennachweis gespeichert',
  'user.activated': 'Benutzerkonto aktiviert',
  'user.deactivated': 'Benutzerkonto deaktiviert',
}

function humanizeSegment(segment: string): string {
  const words = segment.replaceAll('_', ' ').trim()
  if (!words) return segment
  return words.charAt(0).toUpperCase() + words.slice(1)
}

export function formatResourceKind(kind?: string): string {
  if (!kind) return ''
  return RESOURCE_KIND_LABELS[kind] ?? humanizeSegment(kind)
}

export function formatAuditAction(action: string): {
  label: string
  category: string
  variant: AuditBadgeVariant
} {
  if (action.startsWith('activity.')) {
    const [, table = '', op = ''] = action.split('.')
    const entity = RESOURCE_KIND_LABELS[table] ?? humanizeSegment(table)
    const opMeta = OPERATION_LABELS[op]
    if (opMeta) {
      return {
        label: `${entity} ${opMeta.verb}`,
        category: op === 'deleted' ? 'Löschung' : 'Aktivität',
        variant: opMeta.variant,
      }
    }
    return {
      label: `${entity}: ${humanizeSegment(op)}`,
      category: 'Aktivität',
      variant: 'neutral',
    }
  }
  const explicit = EXPLICIT_ACTION_LABELS[action]
  const [prefix = '', ...rest] = action.split('.')
  const meta = CATEGORY_META[prefix] ?? { category: humanizeSegment(prefix), variant: 'neutral' as const }
  if (explicit) {
    const variant: AuditBadgeVariant =
      action.includes('failed') ||
      action.includes('deleted') ||
      action.includes('rejected') ||
      action.includes('revoked') ||
      action.includes('blocked') ||
      action.includes('deactivated')
        ? 'danger'
        : meta.variant
    return { label: explicit, category: meta.category, variant }
  }
  const detail = rest.map(humanizeSegment).join(' · ')
  return {
    label: detail ? `${meta.category}: ${detail}` : humanizeSegment(action),
    category: meta.category,
    variant:
      action.includes('failed') ||
      action.includes('deleted') ||
      action.includes('voided') ||
      action.includes('revoked')
        ? 'danger'
        : meta.variant,
  }
}
