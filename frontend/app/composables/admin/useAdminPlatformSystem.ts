import type { TableColumn } from '@nuxt/ui'
import { computed, onScopeDispose, ref, type Ref } from 'vue'
import { downloadCsv } from '~/lib/csv-export'
import { saveBlob } from '~/lib/document-download'
import {
  documentKindLabel,
  documentStatusLabel,
  formatBytes,
  type PlatformSystemOverview,
} from '~/lib/platform-system'

export type StorageSortKey = 'label' | 'document_count' | 'total_bytes' | 'share'
export type StorageKindRow = PlatformSystemOverview['storage']['by_kind'][number] & {
  label: string
  share: number
}
export type HealthProbeResult = {
  ok: boolean
  status: number
  durationMs: number
  message: string
}

export const formatSystemDateTime = (value: string | null) =>
  value ? new Date(value).toLocaleString('de-DE') : 'Noch keine Einträge'

export const shortSystemCommit = (value: string | null) => (value ? value.slice(0, 12) : 'Nicht gesetzt')

export const formatSystemCount = (value: number) => value.toLocaleString('de-DE')

export const storageTableColumns: TableColumn<StorageKindRow>[] = [
  {
    accessorKey: 'label',
    header: 'Dokumenttyp',
    enableSorting: true,
    meta: {
      class: {
        th: 'px-4 py-2.5 text-left',
        td: 'px-4 py-2.5 text-left font-medium text-default',
      },
    },
  },
  {
    accessorKey: 'document_count',
    header: 'Anzahl',
    enableSorting: true,
    meta: {
      class: {
        th: 'px-4 py-2.5 text-right',
        td: 'px-4 py-2.5 text-right tabular-nums text-default',
      },
    },
  },
  {
    accessorKey: 'total_bytes',
    header: 'Volumen',
    enableSorting: true,
    meta: {
      class: {
        th: 'px-4 py-2.5 text-right',
        td: 'px-4 py-2.5 text-right tabular-nums text-default',
      },
    },
  },
  {
    accessorKey: 'share',
    header: 'Anteil',
    enableSorting: true,
    meta: {
      class: {
        th: 'px-4 py-2.5 text-right',
        td: 'px-4 py-2.5 text-right tabular-nums text-default',
      },
    },
  },
]

export const storageTableUi = {
  root: 'w-full min-w-0 overflow-x-auto rounded-2xl border border-hairline bg-default shadow-2xs',
  base: 'w-full border-collapse text-left text-sm',
  thead: 'bg-surface-muted/60',
  tbody: 'divide-y divide-hairline/70 [&>tr]:transition-colors [&>tr:hover]:bg-surface-muted/40',
  th: 'px-4 py-2.5 font-display text-xs font-semibold tracking-wider text-muted uppercase',
  td: 'px-4 py-2.5 text-sm text-default',
}

export function useAdminPlatformSystem(overview: Ref<PlatformSystemOverview | undefined>) {
  const copiedKey = ref('')
  const storageSortKey = ref<StorageSortKey>('total_bytes')
  const storageSortDir = ref<'asc' | 'desc'>('desc')
  let copyTimer: ReturnType<typeof setTimeout> | undefined

  onScopeDispose(() => {
    clearTimeout(copyTimer)
  })

  async function copyField(key: string, value: string | null) {
    if (!value) return
    try {
      await navigator.clipboard.writeText(value)
      copiedKey.value = key
      clearTimeout(copyTimer)
      copyTimer = setTimeout(() => {
        if (copiedKey.value === key) copiedKey.value = ''
      }, 2000)
    } catch {
      copiedKey.value = ''
    }
  }

  function toggleStorageSort(key: StorageSortKey) {
    if (storageSortKey.value === key) {
      storageSortDir.value = storageSortDir.value === 'asc' ? 'desc' : 'asc'
    } else {
      storageSortKey.value = key
      storageSortDir.value = key === 'label' ? 'asc' : 'desc'
    }
  }

  const hasReleaseDrift = computed(() => {
    const installed = overview.value?.installation.installed_release
    const licensed = overview.value?.installation.licensed_release
    return Boolean(installed && licensed && installed !== licensed)
  })

  const donutEntries = computed(() =>
    (overview.value?.storage.by_kind ?? []).map((entry) => ({
      label: documentKindLabel(entry.kind),
      value: entry.total_bytes,
    })),
  )

  const statusLabels = computed(() =>
    (overview.value?.storage.by_status ?? []).map((entry) => documentStatusLabel(entry.status)),
  )

  const statusSeries = computed(() => [
    {
      key: 'documents',
      label: 'Dokumente',
      values: (overview.value?.storage.by_status ?? []).map((entry) => entry.document_count),
    },
  ])

  const kindRows = computed<StorageKindRow[]>(() => {
    const totalBytes = overview.value?.storage.total_bytes ?? 0
    const list = (overview.value?.storage.by_kind ?? []).map((entry) => ({
      ...entry,
      label: documentKindLabel(entry.kind),
      share: totalBytes > 0 ? Math.round((entry.total_bytes / totalBytes) * 1000) / 10 : 0,
    }))
    const dir = storageSortDir.value === 'asc' ? 1 : -1
    return [...list].sort((a, b) => {
      if (storageSortKey.value === 'label') return dir * a.label.localeCompare(b.label, 'de')
      return dir * (a[storageSortKey.value] - b[storageSortKey.value])
    })
  })

  const storageSorting = computed(() => [{ id: storageSortKey.value, desc: storageSortDir.value === 'desc' }])

  function exportStorageCsv() {
    if (!kindRows.value.length) return
    downloadCsv(
      'luminovia-speicheraufschluesselung.csv',
      ['Dokumenttyp', 'Schlüssel', 'Anzahl', 'Bytes', 'Größe', 'Anteil (%)'],
      kindRows.value.map((row) => [
        row.label,
        row.kind,
        row.document_count,
        row.total_bytes,
        formatBytes(row.total_bytes),
        row.share,
      ]),
    )
  }

  function exportDiagnosticsJson() {
    if (!overview.value) return
    saveBlob(
      new Blob([JSON.stringify(overview.value, null, 2)], { type: 'application/json' }),
      `luminovia-system-diagnose-${new Date().toISOString().slice(0, 10)}.json`,
    )
  }

  return {
    copiedKey,
    storageSortKey,
    storageSortDir,
    copyField,
    toggleStorageSort,
    hasReleaseDrift,
    donutEntries,
    statusLabels,
    statusSeries,
    kindRows,
    storageSorting,
    exportStorageCsv,
    exportDiagnosticsJson,
  }
}
