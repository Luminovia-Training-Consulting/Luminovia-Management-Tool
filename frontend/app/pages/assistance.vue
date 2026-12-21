<script setup lang="ts">
import { computed } from 'vue'
import { useHead, useRoute, useRuntimeConfig } from '#imports'
import PageHeader from '~/components/atoms/PageHeader.vue'
import HelpCatalog from '~/components/templates/HelpCatalog.vue'
import Button from '~/components/ui/Button.vue'

definePageMeta({ path: '/assistance' })
const route = useRoute()
const isInternal = useRuntimeConfig().public.installationEdition === 'internal'
const isEnglish = computed(() => {
  if (route.query.lang === 'en') return true
  if (route.query.lang === 'de') return false
  try {
    return typeof localStorage !== 'undefined' && localStorage.getItem('luminovia.language') === 'en'
  } catch {
    return false
  }
})
const word = (de: string, en: string) => (isEnglish.value ? en : de)
useHead(() => ({ title: word('Hilfe & Support', 'Help & support') }))
</script>
<template>
  <section class="grid min-w-0 gap-5">
    <PageHeader
      :level="1"
      :title="word('Hilfe & Support', 'Help & support')"
      :description="
        isInternal
          ? word(
              'Finde Anleitungen im Hilfekatalog oder verwalte deine Supportanfragen.',
              'Browse the help catalogue or manage your support tickets.',
            )
          : word(
              'Finde Anleitungen zur Akademie oder prüfe freigegebene Supportzugriffe.',
              'Browse academy guides or review authorised support access.',
            )
      "
    >
      <template #actions>
        <template v-if="isInternal">
          <Button variant="outline" as-child>
            <NuxtLink to="/support">{{ word('Meine Tickets', 'My tickets') }}</NuxtLink>
          </Button>
          <Button as-child>
            <NuxtLink to="/support?new=1">{{ word('Problem melden', 'Report a problem') }}</NuxtLink>
          </Button>
        </template>
        <Button v-else variant="outline" as-child>
          <NuxtLink to="/support/access">{{ word('Supportzugriff', 'Support access') }}</NuxtLink>
        </Button>
        <Button variant="outline" as-child>
          <NuxtLink to="/api">{{ word('API-Dokumentation', 'API documentation') }}</NuxtLink>
        </Button>
      </template>
    </PageHeader>
    <HelpCatalog embedded base-path="/assistance" />
  </section>
</template>
