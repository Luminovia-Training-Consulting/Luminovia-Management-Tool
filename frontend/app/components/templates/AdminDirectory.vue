<script setup lang="ts">
import { computed } from 'vue'
import { useRoute, useRouter } from '#app'
import {
  ArrowRight,
  BriefcaseBusiness,
  FolderOpen,
  LayoutGrid,
  ServerCog,
  UsersRound,
  Wallet,
} from 'lucide-vue-next'
import type { Component } from 'vue'
import Card from '~/components/ui/Card.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import SectionNav, { type SectionNavItem } from '~/components/molecules/SectionNav.vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import { adminLinks, areas, type AdminContext } from '~/lib/admin'
import type { Tone } from '~/lib/tones'
import { useInstallation } from '~/composables/useInstallation'
const { capabilities } = useInstallation()
const props = defineProps<{ ctx: AdminContext }>()
const route = useRoute()
const routes = new Set(
  useRouter()
    .getRoutes()
    .map((row) => row.path),
)
type AreaId = keyof typeof areas
const look: Record<AreaId, { icon: Component; tone: Tone; description: string }> = {
  operations: {
    icon: BriefcaseBusiness,
    tone: 'peach',
    description: 'Aufträge, Kurse, Vorlagen, Themen und Änderungsanträge',
  },
  directory: {
    icon: UsersRound,
    tone: 'mint',
    description: 'Unternehmen, Personen, Benutzerkonten und Verträge',
  },
  finance: {
    icon: Wallet,
    tone: 'yellow',
    description: 'Finanzübersicht, Rechnungseingang und Auswertungen der Plattform',
  },
  files: {
    icon: FolderOpen,
    tone: 'pink',
    description: 'Auftragsdateien und andere freigegebene Dokumente durchsuchen',
  },
  platform: {
    icon: ServerCog,
    tone: 'lilac',
    description: 'Leitstelle, Support, Ankündigungen und Systemeinstellungen',
  },
}
const areaPath = (id: string) => (routes.has('/admin/' + id) ? '/admin/' + id : undefined)
const overview = computed(() => route.path === '/admin')
const links = computed(() =>
  adminLinks(props.ctx.roles, props.ctx.permissions).filter(
    (link) => routes.has(link.to) && (link.to !== '/workbench' || capabilities.value?.lms),
  ),
)
const allSections = computed(() =>
  (Object.entries(areas) as [AreaId, string][])
    .map(([id, title]) => ({
      id,
      title,
      ...look[id],
      to: areaPath(id),
      links: links.value.filter((link) => link.area === id),
    }))
    .filter((item) => item.links.length),
)
const sections = computed(() =>
  allSections.value.filter((item) => overview.value || route.path === '/admin/' + item.id),
)
const nav = computed<SectionNavItem[]>(() => [
  { key: 'all', label: 'Übersicht', to: '/admin', icon: LayoutGrid, tone: 'blue', current: overview.value },
  ...allSections.value.flatMap((item) =>
    item.to
      ? [
          {
            key: item.id,
            label: item.title,
            to: item.to,
            icon: item.icon,
            tone: item.tone,
            current: route.path === item.to,
            count: item.links.length,
          },
        ]
      : [],
  ),
])
</script>
<template>
  <AsyncState v-if="!sections.length" state="denied" />
  <div v-else class="grid min-w-0 gap-5">
    <PageHeader
      :level="2"
      :title="overview ? 'Verwaltung' : (sections[0]?.title ?? 'Verwaltung')"
      :description="overview ? 'Alle Verwaltungsbereiche auf einen Blick.' : sections[0]?.description"
      :accent="overview ? 'blue' : sections[0]?.tone"
    />
    <SectionNav v-if="nav.length > 2" label="Verwaltungsbereiche" :items="nav" />
    <div class="grid min-w-0 items-start gap-4 md:grid-cols-2 xl:grid-cols-3">
      <Card
        v-for="group in sections"
        :key="group.id"
        :accent="group.tone"
        class="grid min-w-0 gap-4 rounded-2xl p-5"
        :class="!overview && 'md:col-span-2 xl:col-span-3'"
      >
        <header class="flex min-w-0 items-start gap-3">
          <span class="grid size-11 shrink-0 place-items-center rounded-2xl bg-tone/15 text-tone"
            ><component :is="group.icon" class="size-5" aria-hidden="true"
          /></span>
          <div class="grid min-w-0 flex-1 gap-0.5">
            <h3 class="font-display text-lg leading-tight font-semibold tracking-tight wrap-anywhere">
              <NuxtLink
                v-if="overview && group.to"
                :to="group.to"
                class="rounded-sm hover:text-tone focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none"
                >{{ group.title }}</NuxtLink
              >
              <template v-else>{{ group.title }}</template>
            </h3>
            <p class="text-sm text-muted-foreground wrap-anywhere">{{ group.description }}</p>
          </div>
        </header>
        <ul class="grid gap-1.5" :class="!overview && 'sm:grid-cols-2 xl:grid-cols-3'">
          <li v-for="link in group.links" :key="link.to">
            <NuxtLink
              :to="link.to"
              class="group flex min-h-11 items-center justify-between gap-3 rounded-xl border border-hairline/70 bg-surface-muted/40 px-3.5 py-2.5 text-sm font-medium transition-colors hover:border-tone/50 hover:bg-tone/10 focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none"
              ><span class="wrap-anywhere">{{ link.title }}</span
              ><ArrowRight
                aria-hidden="true"
                class="size-4 shrink-0 text-muted-foreground transition-transform group-hover:translate-x-0.5 group-hover:text-tone"
            /></NuxtLink>
          </li>
        </ul>
      </Card>
    </div>
  </div>
</template>
