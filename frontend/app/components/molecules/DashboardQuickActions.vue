<script setup lang="ts">
import { computed } from 'vue'
import { portalCardClass, toneAt, toneClass } from '~/lib/tones'
import { cn } from '~/lib/utils'

type QuickAction = {
  to: string
  label: string
  shortLabel?: string
  description: string
  icon: string
}

const props = withDefaults(
  defineProps<{
    company: boolean
    teaching: boolean
    manage?: boolean
    lms?: boolean
    permissions?: readonly string[]
  }>(),
  { manage: false, lms: true },
)

const companyActions = computed<QuickAction[]>(() => {
  const list: QuickAction[] = [
    {
      to: '/courses',
      label: 'Kurse & Planung',
      description: 'Durchführungen und Termine verwalten',
      icon: 'i-lucide-book-open',
    },
    {
      to: '/courses/exchange',
      label: 'ZIP/JSON Import & Export',
      description: 'Kurspakete sicher übertragen',
      icon: 'i-lucide-file-json',
    },
    {
      to: '/companies',
      label: 'Unternehmensverwaltung',
      shortLabel: 'Unternehmen',
      description: 'Dozenten, Sperren, Klassen und Teilnehmende',
      icon: 'i-lucide-building-2',
    },
    {
      to: '/delivery?view=evidence',
      label: 'Leistungsnachweise',
      shortLabel: 'Nachweise',
      description: 'Durchführungen und Nachweise einsehen',
      icon: 'i-lucide-book-marked',
    },
    {
      to: '/profile/contracts',
      label: 'Verträge',
      description: 'Rahmenverträge einsehen und hochladen',
      icon: 'i-lucide-file-signature',
    },
    {
      to: '/client/finance/accounting',
      label: 'Finanzen',
      description: 'Abrechnungen und Auswertungen prüfen',
      icon: 'i-lucide-wallet',
    },
    {
      to: '/my-reviews',
      label: 'Meine Bewertungen',
      description: 'Eigene Kursbewertungen verwalten',
      icon: 'i-lucide-star',
    },
    {
      to: '/settings',
      label: 'Einstellungen',
      description: 'Konto, Ansicht und Benachrichtigungen',
      icon: 'i-lucide-sliders-horizontal',
    },
  ]
  return list
})

const teachingActions = computed<QuickAction[]>(() => [
  {
    to: '/jobs',
    label: 'Stellenbörse',
    description: 'Offene Lehraufträge entdecken',
    icon: 'i-lucide-briefcase-business',
  },
  {
    to: '/finance?invoice=new',
    label: 'Rechnung einreichen',
    description: 'Neue Honorarrechnung erstellen',
    icon: 'i-lucide-receipt-text',
  },
  {
    to: '/readiness',
    label: 'Kursvorbereitung',
    description: 'Materialien und Checklisten prüfen',
    icon: 'i-lucide-list-checks',
  },
  {
    to: props.lms ? '/delivery' : '/delivery?view=evidence',
    label: props.lms ? 'Klassenbuch' : 'Leistungsnachweise',
    shortLabel: props.lms ? undefined : 'Nachweise',
    description: props.lms ? 'Unterrichtsprotokolle signieren' : 'Durchführungen und Nachweise einsehen',
    icon: 'i-lucide-book-marked',
  },
  {
    to: '/calendar',
    label: 'Kalender',
    description: 'Einsätze und Termine planen',
    icon: 'i-lucide-calendar-days',
  },
  {
    to: '/profile',
    label: 'Profil & Lebenslauf',
    description: 'Expertisen und Nachweise pflegen',
    icon: 'i-lucide-user-round',
  },
  {
    to: '/settings',
    label: 'Einstellungen',
    description: 'Konto, Ansicht und Benachrichtigungen',
    icon: 'i-lucide-sliders-horizontal',
  },
])

const staffPlatformAccess = [
  'mail.settings.manage',
  'announcements.manage',
  'support.manage',
  'audit.read',
  'audit.activity.read',
  'users.manage',
] as const

const staffActions = computed<QuickAction[]>(() => {
  const perms = props.permissions
  const has = (p: string) => !perms || perms.includes(p)
  const list: QuickAction[] = []
  if (
    has('jobs.manage') ||
    has('courses.manage') ||
    has('users.manage') ||
    has('organisations.manage') ||
    has('finance.manage') ||
    has('finance.gross.read') ||
    staffPlatformAccess.some(has)
  ) {
    list.push({
      to: '/admin',
      label: 'Verwaltungsübersicht',
      shortLabel: 'Verwaltung',
      description: 'Zentrale Steuerung für Betrieb und Verzeichnis',
      icon: 'i-lucide-sliders-horizontal',
    })
  }
  if (has('jobs.manage')) {
    list.push({
      to: '/job-board',
      label: 'Auftragsverwaltung',
      shortLabel: 'Aufträge',
      description: 'Offene, geplante und überfällige Aufträge steuern',
      icon: 'i-lucide-columns-3',
    })
  }
  if (has('organisations.manage')) {
    list.push({
      to: '/enquiries',
      label: 'Kundenanfragen',
      shortLabel: 'Anfragen',
      description: 'Neue Schulungsanfragen sichten und zuweisen',
      icon: 'i-lucide-inbox',
    })
  }
  if (has('users.manage')) {
    list.push({
      to: '/admin/accounts',
      label: 'Benutzerkonten',
      shortLabel: 'Konten',
      description: 'Rollen, Einladungen und Zugriffe pflegen',
      icon: 'i-lucide-user-cog',
    })
  }
  if (has('finance.manage') || has('finance.gross.read')) {
    list.push({
      to: '/admin/finance',
      label: 'Finanzverwaltung',
      shortLabel: 'Finanzen',
      description: 'Rechnungen, Auszahlungen und Berichte prüfen',
      icon: 'i-lucide-chart-column',
    })
  }
  if (has('support.manage')) {
    list.push({
      to: '/admin/platform/support',
      label: 'Support-Posteingang',
      shortLabel: 'Support',
      description: 'Support-Tickets bearbeiten und zuweisen',
      icon: 'i-lucide-life-buoy',
    })
  }
  if (staffPlatformAccess.some(has)) {
    list.push({
      to: '/admin/platform',
      label: 'Plattform & E-Mail',
      shortLabel: 'Plattform',
      description: 'Zustellung, Branding und Systemstatus',
      icon: 'i-lucide-server-cog',
    })
  }
  return list
})

const actions = computed<QuickAction[]>(() => {
  const seen = new Set<string>()
  const list: QuickAction[] = []
  const sources = [
    ...(props.company ? companyActions.value : []),
    ...(props.teaching ? teachingActions.value : []),
    ...(props.manage ? staffActions.value : []),
  ]
  for (const item of sources) {
    if (seen.has(item.to)) continue
    seen.add(item.to)
    list.push(item)
  }
  return list
})
</script>

<template>
  <section v-if="actions.length" aria-label="Schnellzugriffe" class="min-w-0">
    <UCard
      :class="portalCardClass({ accent: 'blue' })"
      :ui="{ body: 'grid min-w-0 gap-3.5 p-4 sm:gap-4 sm:p-5' }"
    >
      <h3 class="font-display text-lg font-semibold tracking-tight">Direkt weiter</h3>
      <div class="grid min-w-0 grid-cols-2 gap-2.5 sm:gap-3 lg:grid-cols-3">
        <NuxtLink
          v-for="(item, index) in actions"
          :key="item.to"
          :to="item.to"
          :class="
            cn(
              'group flex min-w-0 items-center justify-between gap-2 rounded-2xl border border-hairline/90 border-t-[3px] border-t-tone bg-surface-muted/40 px-3 py-3 text-left shadow-2xs transition-all duration-150 hover:-translate-y-0.5 hover:border-tone/50 hover:bg-tone/10 hover:shadow-sm motion-reduce:hover:translate-y-0 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring max-lg:last:odd:col-span-2 sm:items-start sm:gap-3 sm:p-3.5',
              toneClass[toneAt(index)],
            )
          "
        >
          <span
            class="hidden size-9 shrink-0 place-items-center rounded-xl bg-tone/15 text-tone transition-transform duration-150 group-hover:scale-105 sm:grid"
          >
            <UIcon :name="item.icon" class="size-4" aria-hidden="true" />
          </span>
          <span class="grid min-w-0 flex-1 gap-0.5">
            <span class="flex min-w-0 items-center justify-between gap-1.5 sm:gap-2">
              <span class="min-w-0 text-xs leading-snug font-semibold wrap-break-word sm:text-sm">
                <span v-if="item.shortLabel" aria-hidden="true" class="sm:hidden">{{ item.shortLabel }}</span>
                <span :class="item.shortLabel && 'max-sm:sr-only'">{{ item.label }}</span>
              </span>
              <UIcon
                name="i-lucide-arrow-right"
                class="size-3.5 shrink-0 text-muted transition-transform duration-150 group-hover:translate-x-0.5 group-hover:text-tone sm:size-4"
                aria-hidden="true"
              />
            </span>
            <span class="hidden text-xs text-muted wrap-anywhere sm:block">{{ item.description }}</span>
          </span>
        </NuxtLink>
      </div>
    </UCard>
  </section>
</template>
