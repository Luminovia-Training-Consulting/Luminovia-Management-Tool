<script setup lang="ts">
import { computed, ref, type HTMLAttributes } from 'vue'
import { cn } from '~/lib/utils'

const props = withDefaults(
  defineProps<{
    placeholder?: string
    label?: string
    linkLabel?: string
    clearLabel?: string
    showPalette?: boolean
    paletteLabel?: string
    paletteTitle?: string
    compactMobile?: boolean
    class?: HTMLAttributes['class']
  }>(),
  {
    placeholder: 'Im Portal suchen',
    label: 'Im Portal suchen',
    linkLabel: 'Portal durchsuchen',
    clearLabel: 'Suche leeren',
    showPalette: false,
    paletteLabel: 'Schnellsuche öffnen',
    paletteTitle: 'Schnellsuche (Strg+K / ⌘K)',
    compactMobile: false,
  },
)
const emit = defineEmits<{ submit: [term: string]; openPalette: [] }>()
const term = ref('')
const fieldHost = ref<HTMLElement>()
const hasTerm = computed(() => term.value.trim().length > 0)

function clearTerm() {
  term.value = ''
  fieldHost.value?.querySelector('input')?.focus({ preventScroll: true })
}

function submit() {
  const value = term.value.trim()
  term.value = ''
  emit('submit', value)
}
</script>

<template>
  <form
    role="search"
    :aria-label="props.label"
    :class="
      cn(
        'flex h-10 min-w-0 items-center rounded-full border border-hairline bg-surface-muted/55 transition-colors duration-150 focus-within:border-primary/50 focus-within:bg-surface focus-within:ring-2 focus-within:ring-ring/30 hover:border-input',
        props.compactMobile
          ? 'w-10 justify-center p-0 sm:w-auto sm:justify-start sm:gap-1 sm:ps-1 sm:pe-1.5'
          : 'gap-1 ps-1 pe-1.5',
        props.class,
      )
    "
    @submit.prevent="submit"
  >
    <UButton
      v-if="hasTerm"
      type="submit"
      color="neutral"
      variant="ghost"
      size="sm"
      square
      class="size-8 min-h-0 shrink-0 rounded-full p-0 text-muted-foreground hover:text-foreground"
      :aria-label="props.label"
      :title="props.label"
    >
      <UIcon name="i-lucide-search" class="size-4" aria-hidden="true" />
    </UButton>
    <UButton
      v-else
      to="/search"
      color="neutral"
      variant="ghost"
      size="sm"
      square
      class="size-8 min-h-0 shrink-0 rounded-full p-0 text-muted-foreground hover:text-foreground"
      :aria-label="props.linkLabel"
      :title="props.linkLabel"
    >
      <UIcon name="i-lucide-search" class="size-4" aria-hidden="true" />
    </UButton>
    <div
      ref="fieldHost"
      :class="cn('min-w-0 flex-1 items-center', props.compactMobile ? 'hidden sm:flex' : 'flex')"
    >
      <UInput
        v-model="term"
        type="text"
        name="q"
        autocomplete="off"
        maxlength="100"
        enterkeyhint="search"
        variant="none"
        :placeholder="props.placeholder"
        :aria-label="props.label"
        class="min-w-0 flex-1"
        :ui="{
          base: 'h-8 min-h-0 rounded-none border-0 bg-transparent px-1 shadow-none ring-0 placeholder:text-muted-foreground/80 hover:border-0 focus-visible:ring-0 md:text-sm',
        }"
      />
    </div>
    <UButton
      v-if="hasTerm"
      type="button"
      color="neutral"
      variant="ghost"
      size="sm"
      square
      :class="
        cn(
          'size-7 min-h-0 shrink-0 rounded-full p-0 text-muted-foreground hover:text-foreground',
          props.compactMobile && 'hidden sm:inline-flex',
        )
      "
      :aria-label="props.clearLabel"
      :title="props.clearLabel"
      @click="clearTerm"
    >
      <UIcon name="i-lucide-x" class="size-3.5" aria-hidden="true" />
    </UButton>
    <UButton
      v-if="props.showPalette"
      type="button"
      color="neutral"
      variant="ghost"
      size="sm"
      :class="
        cn(
          'h-7 min-h-0 shrink-0 rounded-full border border-hairline/80 bg-surface px-2 font-sans text-[0.6875rem] font-medium text-muted-foreground shadow-2xs hover:border-input hover:bg-surface-muted hover:text-foreground',
          props.compactMobile ? 'hidden sm:inline-flex' : 'inline-flex',
        )
      "
      :aria-label="props.paletteLabel"
      aria-keyshortcuts="Control+K Meta+K"
      :title="props.paletteTitle"
      @click="emit('openPalette')"
    >
      <kbd class="font-sans">⌘K</kbd>
    </UButton>
  </form>
</template>
