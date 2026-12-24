<script setup lang="ts">
import { ref } from 'vue'
import { portalCardClass } from '~/lib/tones'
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
  <UCard
    :class="[portalCardClass({ accent: 'peach' }), 'min-w-0 rounded-2xl wrap-anywhere']"
    :ui="{ body: 'grid min-w-0 gap-5 p-5 sm:p-6' }"
  >
    <p
      v-if="unknownTopic"
      role="status"
      class="rounded-xl border border-warning/30 bg-warning/10 p-3 text-sm text-foreground"
    >
      {{
        word(
          'Diese Anleitung gibt es nicht oder sie ist für dein Konto nicht verfügbar. Wähle unten einen Bereich oder die Problemlösung.',
          'This guide does not exist or is not available for your account. Choose a section below or open troubleshooting.',
        )
      }}
    </p>
    <h2
      ref="heading"
      tabindex="-1"
      class="font-display text-2xl font-semibold tracking-tight focus:outline-none"
    >
      {{ selected?.title[lang] ?? word('Probleme lösen', 'Troubleshooting') }}
    </h2>
    <template v-if="selected">
      <p class="leading-relaxed text-muted-foreground">{{ selected.summary[lang] }}</p>
      <div class="grid gap-2">
        <h3 class="font-display text-base font-semibold tracking-tight">
          {{ word('So gehst du vor', 'How to proceed') }}
        </h3>
        <ol class="list-decimal space-y-2 ps-5 leading-relaxed">
          <li v-for="step in selected.steps[lang]" :key="step">{{ step }}</li>
        </ol>
      </div>
      <section class="space-y-2 rounded-r-xl border-l-4 border-l-calendar-peach bg-surface-muted/60 p-4">
        <p class="text-xs font-semibold tracking-[0.12em] text-calendar-peach uppercase">
          {{ word('Wenn etwas nicht funktioniert', 'If something does not work') }}
        </p>
        <h3 class="font-display text-base font-semibold">{{ selected.problem[lang] }}</h3>
        <ul class="list-disc space-y-1.5 ps-5 text-sm leading-relaxed">
          <li v-for="step in selected.resolution[lang]" :key="step">{{ step }}</li>
        </ul>
      </section>
      <template v-if="authenticated && target">
        <div
          v-if="$slots['open-target']"
          class="justify-self-start [&>a]:inline-flex [&>a]:min-h-11 [&>a]:items-center [&>a]:justify-center [&>a]:gap-2 [&>a]:rounded-full [&>a]:border [&>a]:border-calendar-peach/55 [&>a]:bg-calendar-peach/10 [&>a]:px-4 [&>a]:py-2 [&>a]:text-sm [&>a]:font-semibold [&>a]:text-calendar-peach [&>a]:transition-all [&>a]:duration-150 hover:[&>a]:border-calendar-peach hover:[&>a]:bg-calendar-peach/20 focus-visible:[&>a]:outline-2 focus-visible:[&>a]:outline-offset-2 focus-visible:[&>a]:outline-ring"
        >
          <slot name="open-target" :target="target" />
        </div>
        <UButton
          v-else
          :to="target"
          color="warning"
          variant="soft"
          class="justify-self-start rounded-full border border-calendar-peach/55 bg-calendar-peach/10 text-calendar-peach hover:border-calendar-peach hover:bg-calendar-peach/20"
        >
          {{ word('Bereich öffnen', 'Open section') }}
        </UButton>
      </template>
    </template>
    <template v-else>
      <article
        v-for="item in visibleRecovery"
        :key="item.topic"
        class="grid gap-1.5 rounded-r-xl border-l-4 border-l-calendar-mint bg-surface-muted/40 p-4"
      >
        <h3 class="font-display font-semibold">{{ item.title[lang] }}</h3>
        <p class="text-sm leading-relaxed text-muted-foreground">{{ item.body[lang] }}</p>
        <a
          v-if="visibleModules.some((row) => row.id === item.topic)"
          class="w-fit text-sm font-semibold text-calendar-peach underline underline-offset-4 hover:opacity-80"
          :href="linkHref({ topic: item.topic })"
          @click.prevent="emit('navigate', { topic: item.topic })"
          >{{ word('Anleitung öffnen', 'View instructions') }}</a
        >
      </article>
      <section class="grid gap-3 border-t border-hairline pt-4">
        <h3 class="font-display text-base font-semibold">
          {{ word('Häufige Fehlercodes & Lösungen', 'Common error codes & troubleshooting') }}
        </h3>
        <article
          v-for="entry in errorCodeGuides"
          :key="entry.code"
          class="grid gap-1 rounded-xl border border-hairline/80 bg-surface-muted/30 p-3.5"
        >
          <h4 class="font-display text-sm font-semibold">
            <span class="font-mono text-calendar-peach">{{ entry.code }}</span> ·
            {{ word(entry.title[0], entry.title[1]) }}
          </h4>
          <p class="text-sm text-muted-foreground">{{ word(entry.body[0], entry.body[1]) }}</p>
        </article>
      </section>
    </template>
  </UCard>
</template>
