<script setup lang="ts">
import { computed, ref, watch, nextTick } from 'vue'
import { useHead, useRoute, useRouter, useRuntimeConfig } from '#imports'
import { usePortalBrand } from '~/composables/usePortalBrand'
import { usePortalAuth } from '~/composables/usePortalAuth'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Select from '~/components/ui/Select.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AcademyPublicLinks from '~/components/templates/AcademyPublicLinks.vue'
import type { GuideArea, HelpCatalogue } from '../../shared/help/guide'
const areas: Record<GuideArea, [string, string]> = {
  access: ['Zugang', 'Access'],
  courses: ['Kurse', 'Courses'],
  communication: ['Kommunikation', 'Communication'],
  finance: ['Finanzen', 'Finance'],
  administration: ['Verwaltung', 'Administration'],
  integrations: ['Schnittstellen', 'Integrations'],
  portal: ['Portal', 'Portal'],
}
const { name, logo } = usePortalBrand()
const { authenticated } = usePortalAuth()
const route = useRoute()
const router = useRouter()
const catalog: HelpCatalogue =
  useRuntimeConfig().public.installationEdition === 'internal'
    ? (await import('../../shared/help/catalog')).default
    : (await import('../../shared/help/academy-catalog')).default
const available = [...new Set(catalog.modules.map((item) => item.area ?? 'portal'))]
const lang = ref<'de' | 'en'>('de')
const word = (de: string, en: string) => (lang.value === 'de' ? de : en)
const query = ref('')
const heading = ref<HTMLElement>()
const topic = computed(() => (route.query.topic === 'wiki' ? 'forum' : route.query.topic))
const selected = computed(() => catalog.modules.find((item) => item.id === topic.value))
const area = computed({
  get: () => available.find((id) => id === route.query.area) ?? '',
  set: (value: string) => {
    void router.replace({ path: '/help', query: { area: value || undefined } })
  },
})
const fold = (value: string) =>
  value.toLowerCase().normalize('NFD').replace(/\p{M}/gu, '').replaceAll('ß', 'ss')
const index = catalog.modules.map((item) => ({
  item,
  content: fold(
    JSON.stringify([item.keywords, item.title, item.summary, item.steps, item.problem, item.resolution]),
  ),
}))
const results = computed(() => {
  const words = fold(query.value).match(/[\p{L}\p{N}]+/gu) ?? []
  return index.filter(
    ({ item, content }) =>
      (!area.value || area.value === (item.area ?? 'portal')) &&
      words.every((word) => content.includes(word)),
  )
})
const target = computed(() => {
  const path = selected.value?.path
  return path &&
    path.startsWith('/') &&
    !path.startsWith('//') &&
    router.getRoutes().some((row) => row.path === path.split(/[?#]/)[0])
    ? path
    : undefined
})
useHead(() => ({ title: (selected.value?.title[lang.value] ?? word('Hilfe', 'Help')) + ' · ' + name.value }))
watch(topic, async () => {
  await nextTick()
  heading.value?.focus()
})
</script>
<template>
  <main class="min-h-dvh bg-background p-4 text-foreground sm:p-8">
    <div class="mx-auto grid max-w-6xl gap-5">
      <header class="flex flex-wrap items-center justify-between gap-3">
        <h1 class="flex min-w-0 items-center gap-2 text-xl font-semibold wrap-anywhere">
          <img v-if="logo" :src="logo" class="size-10 object-contain" alt="" />{{ name }} ·
          {{ word('Hilfe', 'Help') }}
        </h1>
        <div class="flex flex-wrap gap-2">
          <Button variant="outline" @click="lang = lang === 'de' ? 'en' : 'de'">{{
            word('English', 'Deutsch')
          }}</Button>
          <Button v-if="authenticated" variant="outline" as-child
            ><NuxtLink to="/support?new=1">{{
              word('Support kontaktieren', 'Contact support')
            }}</NuxtLink></Button
          >
          <Button as-child
            ><NuxtLink :to="authenticated ? '/' : '/login'">{{
              authenticated ? word('Zum Portal', 'Open portal') : word('Anmelden', 'Sign in')
            }}</NuxtLink></Button
          >
        </div>
      </header>
      <div class="grid min-w-0 items-start gap-5 lg:grid-cols-[20rem_1fr]">
        <nav class="grid min-w-0 gap-2" :aria-label="word('Hilfethemen', 'Help topics')">
          <SearchField
            v-model="query"
            :label="word('Hilfe durchsuchen', 'Search help')"
            :placeholder="word('Hilfe durchsuchen', 'Search help')"
            maxlength="160"
          />
          <Select v-model="area" :aria-label="word('Bereich', 'Area')"
            ><option value="">{{ word('Alle Bereiche', 'All areas') }}</option>
            <option v-for="id in available" :key="id" :value="id">
              {{ word(...areas[id]) }}
            </option></Select
          >
          <Button variant="secondary" as-child
            ><NuxtLink to="/help?topic=troubleshooting">{{
              word('Probleme lösen', 'Troubleshooting')
            }}</NuxtLink></Button
          >
          <ul class="max-h-56 divide-y overflow-y-auto lg:max-h-[65dvh]">
            <li v-for="{ item } in results" :key="item.id">
              <Button
                :variant="topic === item.id ? 'secondary' : 'ghost'"
                class="h-auto w-full justify-start py-3 text-left whitespace-normal"
                as-child
                ><NuxtLink :to="{ path: '/help', query: { area: area || undefined, topic: item.id } }">{{
                  item.title[lang]
                }}</NuxtLink></Button
              >
            </li>
          </ul>
          <p v-if="!results.length">{{ word('Keine passenden Themen.', 'No matching topics.') }}</p>
        </nav>
        <Card class="grid min-w-0 gap-4 p-5 wrap-anywhere">
          <h2 ref="heading" tabindex="-1" class="text-xl font-semibold">
            {{ selected?.title[lang] ?? word('Probleme lösen', 'Troubleshooting') }}
          </h2>
          <template v-if="selected">
            <p>{{ selected.summary[lang] }}</p>
            <ol class="list-decimal space-y-2 ps-5">
              <li v-for="step in selected.steps[lang]" :key="step">{{ step }}</li>
            </ol>
            <h3 class="font-semibold">{{ selected.problem[lang] }}</h3>
            <ul class="list-disc space-y-2 ps-5">
              <li v-for="step in selected.resolution[lang]" :key="step">{{ step }}</li>
            </ul>
            <Button v-if="authenticated && target" as-child class="justify-self-start"
              ><NuxtLink :to="target">{{ word('Bereich öffnen', 'Open section') }}</NuxtLink></Button
            >
          </template>
          <template v-else>
            <article v-for="item in catalog.recovery" :key="item.topic" class="grid gap-1">
              <h3 class="font-semibold">{{ item.title[lang] }}</h3>
              <p>{{ item.body[lang] }}</p>
              <NuxtLink
                v-if="catalog.modules.some((row) => row.id === item.topic)"
                class="underline underline-offset-4"
                :to="{ path: '/help', query: { topic: item.topic } }"
                >{{ word('Anleitung öffnen', 'View instructions') }}</NuxtLink
              >
            </article>
          </template>
        </Card>
      </div>
      <AcademyPublicLinks />
    </div>
  </main>
</template>
