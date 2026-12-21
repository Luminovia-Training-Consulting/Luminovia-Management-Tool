<script setup lang="ts">
import { ref } from 'vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import type { GuideModule, HelpCatalogue } from '../../../shared/help/guide'

type ErrorCodeGuide = {
  readonly code: string
  readonly title: readonly [string, string]
  readonly body: readonly [string, string]
}

const props = defineProps<{
  lang: 'de' | 'en'
  unknownTopic: boolean
  selected?: GuideModule
  authenticated: boolean
  target?: string
  visibleModules: GuideModule[]
  visibleRecovery: HelpCatalogue['recovery']
  errorCodeGuides: readonly ErrorCodeGuide[]
  linkHref: (query: { area?: string; topic?: string }) => string
}>()

const emit = defineEmits<{
  navigate: [query: { area?: string; topic?: string }]
}>()

const heading = ref<HTMLElement>()
const word = (de: string, en: string) => (props.lang === 'de' ? de : en)

defineExpose({
  focusHeading: () => heading.value?.focus(),
})
</script>

<template>
  <Card class="grid min-w-0 gap-4 p-5 wrap-anywhere">
    <p v-if="unknownTopic" role="status" class="rounded-md border bg-muted p-3 text-sm">
      {{
        word(
          'Diese Anleitung gibt es nicht oder sie ist für dein Konto nicht verfügbar. Wähle unten einen Bereich oder die Problemlösung.',
          'This guide does not exist or is not available for your account. Choose a section below or open troubleshooting.',
        )
      }}
    </p>
    <h2 ref="heading" tabindex="-1" class="text-xl font-semibold focus:outline-none">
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
      <Button v-if="authenticated && target" as-child class="justify-self-start">
        <slot name="open-target" :target="target">
          <a :href="target">{{ word('Bereich öffnen', 'Open section') }}</a>
        </slot>
      </Button>
    </template>
    <template v-else>
      <article v-for="item in visibleRecovery" :key="item.topic" class="grid gap-1">
        <h3 class="font-semibold">{{ item.title[lang] }}</h3>
        <p>{{ item.body[lang] }}</p>
        <a
          v-if="visibleModules.some((row) => row.id === item.topic)"
          class="underline underline-offset-4"
          :href="linkHref({ topic: item.topic })"
          @click.prevent="emit('navigate', { topic: item.topic })"
          >{{ word('Anleitung öffnen', 'View instructions') }}</a
        >
      </article>
      <section class="grid gap-3 border-t pt-4">
        <h3 class="text-base font-semibold">
          {{ word('Häufige Fehlercodes & Lösungen', 'Common error codes & troubleshooting') }}
        </h3>
        <article v-for="entry in errorCodeGuides" :key="entry.code" class="grid gap-1">
          <h4 class="font-medium">{{ entry.code }} · {{ word(entry.title[0], entry.title[1]) }}</h4>
          <p class="text-sm text-muted-foreground">{{ word(entry.body[0], entry.body[1]) }}</p>
        </article>
      </section>
    </template>
  </Card>
</template>
