<script setup lang="ts">
import type { Component } from 'vue'
import { computed } from 'vue'
import {
  ArrowRight,
  BookMarked,
  BookOpen,
  BriefcaseBusiness,
  Building2,
  CalendarDays,
  ChartColumn,
  Columns3,
  FileJson,
  FileSignature,
  Inbox,
  LifeBuoy,
  ListChecks,
  ReceiptText,
  ServerCog,
  SlidersHorizontal,
  Star,
  UserCog,
  UserRound,
  Users,
  Wallet,
} from 'lucide-vue-next'
import Card from '~/components/ui/Card.vue'
import { toneAt, toneClass } from '~/lib/tones'
import { cn } from '~/lib/utils'

type QuickAction = {
  to: string
  label: string
  shortLabel?: string
  description: string
  icon: Component
}

const props = withDefaults(
  defineProps<{
    company: boolean
    teaching: boolean
    manage?: boolean
    lms?: boolean
  }>(),
  { manage: false, lms: true },
)

const companyActions = computed<QuickAction[]>(() => {
  const list: QuickAction[] = [
    {
      to: '/courses',
      label: 'Kurse & Planung',
      description: 'Durchführungen und Termine verwalten',
      icon: BookOpen,
    },
    {
      to: '/courses/exchange',
      label: 'ZIP/JSON Import & Export',
      description: 'Kurspakete sicher übertragen',
      icon: FileJson,
    },
    {
      to: '/companies',
      label: 'Unternehmensverwaltung',
      shortLabel: 'Unternehmen',
      description: 'Dozenten, Sperren, Klassen und Teilnehmende',
      icon: Building2,
    },
    {
      to: '/delivery?view=evidence',
      label: 'Leistungsnachweise',
      shortLabel: 'Nachweise',
      description: 'Durchführungen und Nachweise einsehen',
      icon: BookMarked,
    },
    {
      to: '/profile/contracts',
      label: 'Verträge',
      description: 'Rahmenverträge einsehen und hochladen',
      icon: FileSignature,
    },
    {
      to: '/client/finance/accounting',
      label: 'Finanzen',
      description: 'Abrechnungen und Auswertungen prüfen',
      icon: Wallet,
    },
    {
      to: '/people',
      label: 'Dozenten & Bewertungen',
      description: 'Qualifikationen und Rückmeldungen ansehen',
      icon: Users,
    },
  ]
  if (props.lms) {
    list.push({
      to: '/my-reviews',
      label: 'Meine Bewertungen',
      description: 'Eigene Kursbewertungen verwalten',
      icon: Star,
    })
  }
  list.push({
    to: '/settings',
    label: 'Einstellungen',
    description: 'Konto, Ansicht und Benachrichtigungen',
    icon: SlidersHorizontal,
  })
  return list
})

const teachingActions = computed<QuickAction[]>(() => [
  {
    to: '/jobs',
    label: 'Stellenbörse',
    description: 'Offene Lehraufträge entdecken',
    icon: BriefcaseBusiness,
  },
  {
    to: '/finance?invoice=new',
    label: 'Rechnung einreichen',
    description: 'Neue Honorarrechnung erstellen',
    icon: ReceiptText,
  },
  {
    to: '/readiness',
    label: 'Kursvorbereitung',
    description: 'Materialien und Checklisten prüfen',
    icon: ListChecks,
  },
  {
    to: props.lms ? '/delivery' : '/delivery?view=evidence',
    label: props.lms ? 'Klassenbuch' : 'Leistungsnachweise',
    shortLabel: props.lms ? undefined : 'Nachweise',
    description: props.lms ? 'Unterrichtsprotokolle signieren' : 'Durchführungen und Nachweise einsehen',
    icon: BookMarked,
  },
  {
    to: '/calendar',
    label: 'Kalender',
    description: 'Einsätze und Termine planen',
    icon: CalendarDays,
  },
  {
    to: '/profile',
    label: 'Profil & Lebenslauf',
    description: 'Expertisen und Nachweise pflegen',
    icon: UserRound,
  },
  {
    to: '/settings',
    label: 'Einstellungen',
    description: 'Konto, Ansicht und Benachrichtigungen',
    icon: SlidersHorizontal,
  },
])

const staffActions = computed<QuickAction[]>(() => [
  {
    to: '/admin',
    label: 'Verwaltungsübersicht',
    shortLabel: 'Verwaltung',
    description: 'Zentrale Steuerung für Betrieb und Verzeichnis',
    icon: SlidersHorizontal,
  },
  {
    to: '/job-board',
    label: 'Auftragsverwaltung',
    shortLabel: 'Aufträge',
    description: 'Offene, geplante und überfällige Aufträge steuern',
    icon: Columns3,
  },
  {
    to: '/enquiries',
    label: 'Kundenanfragen',
    shortLabel: 'Anfragen',
    description: 'Neue Schulungsanfragen sichten und zuweisen',
    icon: Inbox,
  },
  {
    to: '/admin/accounts',
    label: 'Benutzerkonten',
    shortLabel: 'Konten',
    description: 'Rollen, Einladungen und Zugriffe pflegen',
    icon: UserCog,
  },
  {
    to: '/admin/finance',
    label: 'Finanzverwaltung',
    shortLabel: 'Finanzen',
    description: 'Rechnungen, Auszahlungen und Berichte prüfen',
    icon: ChartColumn,
  },
  {
    to: '/admin/platform/support',
    label: 'Support-Posteingang',
    shortLabel: 'Support',
    description: 'Support-Tickets bearbeiten und zuweisen',
    icon: LifeBuoy,
  },
  {
    to: '/admin/platform',
    label: 'Plattform & E-Mail',
    shortLabel: 'Plattform',
    description: 'Zustellung, Branding und Systemstatus',
    icon: ServerCog,
  },
])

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
    <Card accent="blue" class="grid min-w-0 gap-3.5 p-4 sm:gap-4 sm:p-5">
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
            <component :is="item.icon" class="size-4" aria-hidden="true" />
          </span>
          <span class="grid min-w-0 flex-1 gap-0.5">
            <span class="flex min-w-0 items-center justify-between gap-1.5 sm:gap-2">
              <span class="min-w-0 text-xs leading-snug font-semibold wrap-break-word sm:text-sm">
                <span v-if="item.shortLabel" aria-hidden="true" class="sm:hidden">{{ item.shortLabel }}</span>
                <span :class="item.shortLabel && 'max-sm:sr-only'">{{ item.label }}</span>
              </span>
              <ArrowRight
                class="size-3.5 shrink-0 text-muted-foreground transition-transform duration-150 group-hover:translate-x-0.5 group-hover:text-tone sm:size-4"
                aria-hidden="true"
              />
            </span>
            <span class="hidden text-xs text-muted-foreground wrap-anywhere sm:block">{{
              item.description
            }}</span>
          </span>
        </NuxtLink>
      </div>
    </Card>
  </section>
</template>
