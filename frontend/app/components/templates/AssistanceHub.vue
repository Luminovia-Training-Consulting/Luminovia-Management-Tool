<script setup lang="ts">
import { BookOpen, Code2, Inbox, LifeBuoy, ShieldCheck } from 'lucide-vue-next'
import { computed, defineAsyncComponent, watch } from 'vue'
import { useHead, useRoute, useRuntimeConfig } from '#imports'
import PageHeader from '~/components/atoms/PageHeader.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import { useLocale } from '~/composables/useLocale'
import { usePortalAuth } from '~/composables/usePortalAuth'

const HelpCatalog = defineAsyncComponent(() => import('~/components/templates/HelpCatalog.vue'))

const route = useRoute()
const { permissions } = usePortalAuth()
const { locale, hydrateLocale } = useLocale()
const isInternal = useRuntimeConfig().public.installationEdition === 'internal'
const canManageSupport = computed(() => isInternal && permissions.value.includes('support.manage'))
watch(
  () => route.query.lang,
  (value) => {
    if (value === 'de' || value === 'en') hydrateLocale(value)
  },
  { immediate: true },
)
const isEnglish = computed(() => {
  if (route.query.lang === 'en') return true
  if (route.query.lang === 'de') return false
  return locale.value === 'en'
})
const troubleshootingLink = computed(() => ({
  path: '/assistance',
  query: {
    topic: 'troubleshooting',
    ...(route.query.lang === 'de' || route.query.lang === 'en' ? { lang: route.query.lang } : {}),
  },
}))
const word = (de: string, en: string) => (isEnglish.value ? en : de)
useHead(() => ({ title: word('Hilfe & Support', 'Help & support') }))
</script>
<template>
  <section class="grid min-w-0 gap-5">
    <nav
      :aria-label="word('Hilfebereiche', 'Support sections')"
      class="grid gap-3 md:grid-cols-3"
      :class="{ 'xl:grid-cols-4': canManageSupport }"
    >
      <a
        href="#help-catalog"
        class="rounded-2xl focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none"
      >
        <Card
          accent="mint"
          surface="tinted"
          interactive
          class="flex h-full items-start gap-3 rounded-2xl p-4 ring-1 ring-tone/45"
        >
          <span class="grid size-10 shrink-0 place-items-center rounded-xl bg-tone/20 text-tone">
            <BookOpen class="size-5" aria-hidden="true" />
          </span>
          <div class="grid min-w-0 gap-0.5">
            <h2 class="font-display text-base font-semibold tracking-tight">
              {{ word('Hilfe & FAQ', 'Help & FAQ') }}
            </h2>
            <p class="text-sm text-muted-foreground">
              {{ word('Anleitungen und Antworten finden.', 'Find guides and answers.') }}
            </p>
          </div>
        </Card>
      </a>
      <NuxtLink
        :to="isInternal ? '/support' : '/support/access'"
        class="rounded-2xl focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none"
      >
        <Card accent="pink" interactive class="flex h-full items-start gap-3 rounded-2xl p-4">
          <span class="grid size-10 shrink-0 place-items-center rounded-xl bg-tone/15 text-tone">
            <LifeBuoy v-if="isInternal" class="size-5" aria-hidden="true" />
            <ShieldCheck v-else class="size-5" aria-hidden="true" />
          </span>
          <div class="grid min-w-0 gap-0.5">
            <h2 class="font-display text-base font-semibold tracking-tight">
              {{
                isInternal ? word('Meine Tickets', 'My tickets') : word('Supportzugriff', 'Support access')
              }}
            </h2>
            <p class="text-sm text-muted-foreground">
              {{
                isInternal
                  ? word('Tickets erstellen und Antworten verfolgen.', 'Create tickets and track replies.')
                  : word('Freigegebene Zugriffe prüfen.', 'Review authorised access.')
              }}
            </p>
          </div>
        </Card>
      </NuxtLink>
      <NuxtLink
        v-if="canManageSupport"
        to="/admin/platform/support"
        class="rounded-2xl focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none"
      >
        <Card accent="yellow" interactive class="flex h-full items-start gap-3 rounded-2xl p-4">
          <span class="grid size-10 shrink-0 place-items-center rounded-xl bg-tone/15 text-tone">
            <Inbox class="size-5" aria-hidden="true" />
          </span>
          <div class="grid min-w-0 gap-0.5">
            <h2 class="font-display text-base font-semibold tracking-tight">
              {{ word('Support-Posteingang', 'Support inbox') }}
            </h2>
            <p class="text-sm text-muted-foreground">
              {{ word('Tickets des Teams bearbeiten.', 'Handle tickets for the team.') }}
            </p>
          </div>
        </Card>
      </NuxtLink>
      <NuxtLink
        to="/api"
        class="rounded-2xl focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none"
      >
        <Card accent="lilac" interactive class="flex h-full items-start gap-3 rounded-2xl p-4">
          <span class="grid size-10 shrink-0 place-items-center rounded-xl bg-tone/15 text-tone">
            <Code2 class="size-5" aria-hidden="true" />
          </span>
          <div class="grid min-w-0 gap-0.5">
            <h2 class="font-display text-base font-semibold tracking-tight">
              {{ word('API & Integrationen', 'API & integrations') }}
            </h2>
            <p class="text-sm text-muted-foreground">
              {{ word('Dokumentation, Swagger und Downloads.', 'Documentation, Swagger and downloads.') }}
            </p>
          </div>
        </Card>
      </NuxtLink>
    </nav>
    <PageHeader
      accent="mint"
      :level="2"
      :title="word('Hilfe & Support', 'Help & support')"
      :description="
        isInternal
          ? word(
              'Finde Anleitungen für deine Arbeit im Portal und Lösungen für häufige Probleme.',
              'Browse guides for your work in the portal and solutions to common issues.',
            )
          : word(
              'Finde Anleitungen zur Akademie oder prüfe freigegebene Supportzugriffe.',
              'Browse academy guides or review authorised support access.',
            )
      "
    >
      <template #actions>
        <Button variant="outline" shape="pill" as-child>
          <NuxtLink :to="troubleshootingLink">{{ word('Probleme lösen', 'Troubleshooting') }}</NuxtLink>
        </Button>
        <Button v-if="isInternal" shape="pill" as-child>
          <NuxtLink to="/support?new=1">{{ word('Problem melden', 'Report a problem') }}</NuxtLink>
        </Button>
        <Button v-else variant="outline" shape="pill" as-child>
          <NuxtLink to="/support/access">{{ word('Supportzugriff', 'Support access') }}</NuxtLink>
        </Button>
      </template>
    </PageHeader>
    <div id="help-catalog" class="scroll-mt-6">
      <HelpCatalog embedded base-path="/assistance" />
    </div>
  </section>
</template>
