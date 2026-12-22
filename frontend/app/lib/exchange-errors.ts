import { z } from 'zod'
import { courseJsonContext } from '../../shared/courses/course-json-context'
import { CourseJsonValidationError } from '../../shared/courses/course-json-package'
import {
  courseJsonExportReason,
  getCourseJsonRejection,
} from '../../shared/courses/course-json-import-review'
import { labels } from '../../shared/courses/labels'

export interface ExchangeDiagnostic {
  code: string
  message: string
  path?: string
  material?: number
  status?: number
}
const reasons: Record<string, string> = {
  course_json_batch_bytes: 'Die Auswahl ist zu groß. Wähle insgesamt höchstens 128 MiB.',
  course_json_batch_file_count: 'Wähle höchstens 120 Kursdateien aus.',
  course_json_batch_destination: 'Wähle ein freigeschaltetes Unternehmen.',
  course_json_material_changed: 'Die Prüfsumme oder Größe des Anhangs stimmt nicht mit dem Original überein.',
  course_json_material_pending: 'Der Anhang wurde noch nicht freigegeben. Prüfe den Dateistatus.',
  course_json_material_limit: 'Die Anhänge dürfen zusammen höchstens 24 MiB groß sein.',
  course_json_existing_match:
    'Prüfe die bereits vorhandenen Einträge. Eine zweite Kopie erfordert eine Bestätigung.',
  course_json_duplicate_reviewed_item: 'Der gleiche Eintrag ist in der Auswahl schon vorhanden.',
  course_json_parallel_base_not_imported:
    'Der erste Eintrag wurde nicht übernommen. Prüfe ihn vor der Kopie.',
  session_changed: 'Die Anmeldung hat sich geändert. Prüfe das aktive Konto und versuche es erneut.',
  DOCUMENT_MISMATCH: 'Die verknüpfte Dateiversion hat sich geändert. Lade die Daten erneut.',
  DOCUMENT_SIZE: 'Die empfangene Dateigröße stimmt nicht mit der freigegebenen Version überein.',
  DOCUMENT_UNAVAILABLE: 'Die verknüpfte Datei ist nicht verfügbar. Prüfe Freigabe und Zugriff.',
  file_type: 'Dieses Dateiformat wird vom Dateidienst nicht akzeptiert.',
  file_size: 'Die Dateigröße liegt außerhalb des erlaubten Bereichs.',
  archive_worker: 'Die Archivprüfung konnte im Hintergrund nicht abgeschlossen werden. Prüfe das ZIP-Archiv.',
  archive_worker_timeout:
    'Die Archivprüfung hat das Zeitlimit überschritten. Teile große ZIP-Archive in kleinere Pakete auf.',
}
export function exchangeError(
  error: unknown,
  operation: 'read' | 'check' | 'import' | 'export' = 'import',
): ExchangeDiagnostic {
  if (error instanceof CourseJsonValidationError || error instanceof z.ZodError) {
    const issue = error.issues[0]
    const path = typeof issue?.path === 'string' ? issue.path : issue?.path.join('.')
    return {
      code: issue?.code?.toUpperCase() || 'INVALID_JSON',
      path: path || '$',
      message:
        error instanceof CourseJsonValidationError && error.syntax
          ? 'Die JSON-Syntax ist ungültig. Prüfe Klammern, Kommas und Anführungszeichen.'
          : 'Das angegebene Feld entspricht nicht dem Kursschema. Prüfe Datentyp und Pflichtfelder.',
    }
  }
  const detail = courseJsonContext(error)
  const data = error && typeof error === 'object' ? (error as Record<string, unknown>) : {}
  const http =
    detail.status ??
    (error instanceof Error && /^HTTP [1-5]\d\d$/.test(error.message)
      ? Number(error.message.slice(-3))
      : undefined)
  const reason = typeof data.message === 'string' ? data.message : ''
  const native = typeof data.code === 'string' && /^[A-Z0-9_]{2,45}$/.test(data.code) ? data.code : undefined
  const key = operation === 'export' ? courseJsonExportReason(error) : getCourseJsonRejection(error)
  const known = Object.hasOwn(reasons, reason) ? reasons[reason] : undefined
  const fallback =
    operation === 'read'
      ? 'Prüfe das JSON- oder ZIP-Format und die Dateigröße.'
      : operation === 'check'
        ? 'Der Abgleich ist fehlgeschlagen. Es wurden keine Kursdaten gespeichert.'
        : 'Der Server hat die Übernahme nicht bestätigt. Wiederhole denselben Vorgang, um Duplikate zu vermeiden.'
  const advice =
    http === 401
      ? 'Die Anmeldung ist abgelaufen. Melde dich erneut an.'
      : http === 403
        ? 'Der Zugriff auf diese Aktion wurde abgelehnt. Prüfe Rolle und Unternehmenszugriff.'
        : http === 413
          ? 'Die Datei überschreitet die Größe für diesen Upload.'
          : http === 408 || http === 504
            ? 'Die Zeit für die Anfrage ist abgelaufen. Wiederhole denselben Vorgang.'
            : undefined
  const transport = detail.step === 'upload' ? data.transport : undefined
  const transferAdvice =
    detail.step !== 'upload'
      ? undefined
      : transport === 'timeout' || http === 408 || http === 504
        ? 'Die Übertragung des Anhangs hat das Zeitlimit erreicht. Wiederhole denselben Import.'
        : transport === 'network'
          ? 'Die Verbindung zum Dateidienst wurde unterbrochen. Wiederhole denselben Import.'
          : http === 502 || http === 503
            ? 'Der Dateidienst ist vorübergehend nicht erreichbar. Wiederhole denselben Import später.'
            : undefined
  const locator = /^course_json_[a-z_]{1,68}$/.test(reason) ? reason : undefined
  const message =
    known ??
    transferAdvice ??
    (key && key !== 'exportError' ? labels[key][0] : undefined) ??
    advice ??
    (detail.step === 'upload'
      ? 'Der Dateidienst hat den Anhang nicht bestätigt. Prüfe Freigabe und Dateiformat.'
      : key === 'exportError'
        ? labels.exportError[0]
        : fallback)
  return {
    code:
      (detail.step === 'upload' && native === 'TRANSFER_FAILED' && http ? 'HTTP_' + http : native) ??
      (transport === 'timeout'
        ? 'TRANSFER_TIMEOUT'
        : transport === 'network'
          ? 'TRANSFER_NETWORK'
          : undefined) ??
      locator?.toUpperCase() ??
      (http
        ? 'HTTP_' + http
        : error instanceof Error && error.name === 'TimeoutError'
          ? 'TIMEOUT'
          : operation.toUpperCase() + '_FAILED'),
    message,
    status: http,
    material: detail.material,
    path: locator,
  }
}
