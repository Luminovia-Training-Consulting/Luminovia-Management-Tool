import { computed, ref, type ComputedRef, type Ref } from 'vue'
import { useClipboardCopy } from '~/composables/useClipboardCopy'
import { downloadCsv, downloadJson } from '~/lib/csv-export'
import type { Person } from '~/lib/people-directory'
import { roleNames } from '~/lib/people-management'

export function usePeopleDirectoryExports(opts: {
  accounts: Ref<boolean>
  selectedIds: ComputedRef<readonly string[]>
  sortedRows: ComputedRef<Person[]>
  bulkNotice: Ref<string>
  bulkError: Ref<string>
  loadAllAccountsForCsv: () => Promise<{ rows: Person[]; capped: boolean }>
}) {
  const exportBusy = ref(false)
  const { copiedKey: copiedBulk, copy } = useClipboardCopy()

  const selectedRows = computed(() => {
    const idSet = new Set(opts.selectedIds.value)
    return opts.sortedRows.value.filter((person) => idSet.has(person.id))
  })
  const selectedEmails = computed(() =>
    selectedRows.value.map((person) => person.account?.email?.trim() ?? '').filter(Boolean),
  )

  async function copyBulk(kind: 'emails' | 'ids') {
    const values =
      kind === 'emails'
        ? selectedEmails.value
        : selectedRows.value.map((person) => person.luminovia_user_id ?? person.id)
    if (!values.length) return
    const ok = await copy(values.join('\n'), kind)
    if (!ok) opts.bulkError.value = 'Kopieren nicht möglich. Bitte manuell kopieren.'
  }

  async function exportDirectoryCsv() {
    if (!opts.sortedRows.value.length || exportBusy.value) return
    const selection = selectedRows.value
    if (opts.accounts.value) {
      exportBusy.value = true
      try {
        const result = selection.length
          ? { rows: selection, capped: false }
          : await opts.loadAllAccountsForCsv()
        if (!result.rows.length) return
        downloadCsv(
          'luminovia-accounts.csv',
          [
            'Name',
            'E-Mail',
            'Benutzer-ID',
            'Interne ID',
            'Land',
            'Rollen',
            'Status',
            'E-Mail bestätigt',
            'Einladungsstatus',
            'Zuletzt aktiv',
          ],
          result.rows.map((person) => [
            person.display_name || '',
            person.account?.email ?? '',
            person.id,
            person.luminovia_user_id ?? '',
            person.country ?? '',
            (person.account?.roles ?? []).map((role) => roleNames[role] ?? role).join(', '),
            person.account ? (person.account.active ? 'Aktiv' : 'Gesperrt') : '',
            person.account?.email_confirmed_at ?? '',
            person.account?.invite_status ?? '',
            person.account?.last_sign_in_at ?? '',
          ]),
        )
        if (result.capped) {
          opts.bulkNotice.value = 'Export auf die ersten 1.000 Konten begrenzt. Bitte Suche eingrenzen.'
        }
      } catch {
        opts.bulkError.value = 'Vollständiger CSV-Export fehlgeschlagen. Bitte erneut versuchen.'
      } finally {
        exportBusy.value = false
      }
    } else {
      const targetRows = selection.length ? selection : opts.sortedRows.value
      downloadCsv(
        'luminovia-personen.csv',
        ['Name', 'Benutzer-ID', 'Interne ID', 'Land', 'Zeitzone', 'Sprachen', 'Themen', 'Kurzprofil'],
        targetRows.map((person) => [
          person.display_name || '',
          person.id,
          person.luminovia_user_id ?? '',
          person.country ?? '',
          person.time_zone ?? '',
          (person.languages ?? []).join(', '),
          (person.topics ?? [])
            .filter((topic) => topic.verified)
            .map((topic) => topic.label_de || topic.label_en || topic.id)
            .join(', '),
          person.bio_de?.trim() || person.bio_en?.trim() || '',
        ]),
      )
    }
  }

  async function exportDirectoryJson() {
    if (!opts.sortedRows.value.length || exportBusy.value) return
    const selection = selectedRows.value
    if (opts.accounts.value && !selection.length) {
      exportBusy.value = true
      try {
        const result = await opts.loadAllAccountsForCsv()
        if (!result.rows.length) return
        downloadJson(result.rows, 'luminovia-accounts.json')
        if (result.capped) {
          opts.bulkNotice.value = 'Export auf die ersten 1.000 Konten begrenzt. Bitte Suche eingrenzen.'
        }
      } catch {
        opts.bulkError.value = 'Vollständiger JSON-Export fehlgeschlagen. Bitte erneut versuchen.'
      } finally {
        exportBusy.value = false
      }
      return
    }
    const targetRows = selection.length ? selection : opts.sortedRows.value
    downloadJson(targetRows, opts.accounts.value ? 'luminovia-accounts.json' : 'luminovia-personen.json')
  }

  return {
    exportBusy,
    copiedBulk,
    selectedRows,
    selectedEmails,
    copyBulk,
    exportDirectoryCsv,
    exportDirectoryJson,
  }
}
