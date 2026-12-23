<script setup lang="ts">
import { Search } from 'lucide-vue-next'
import { computed, ref, type HTMLAttributes } from 'vue'
import { RouterLink } from 'vue-router'
import Button from '~/components/ui/Button.vue'
import Input from '~/components/ui/Input.vue'
import { cn } from '~/lib/utils'

const props = withDefaults(
  defineProps<{ placeholder?: string; label?: string; class?: HTMLAttributes['class'] }>(),
  { placeholder: 'Im Portal suchen', label: 'Im Portal suchen' },
)
const emit = defineEmits<{ submit: [term: string] }>()
const term = ref('')
const hasTerm = computed(() => term.value.trim().length > 0)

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
        'flex min-w-0 items-center gap-1 rounded-full border border-hairline bg-surface-muted/50 ps-1.5 pe-4 transition-colors duration-150 focus-within:border-primary/50 focus-within:bg-surface focus-within:ring-2 focus-within:ring-ring/30 hover:border-input',
        props.class,
      )
    "
    @submit.prevent="submit"
  >
    <Button
      v-if="hasTerm"
      type="submit"
      variant="ghost"
      size="icon"
      shape="pill"
      class="shrink-0 text-muted-foreground hover:text-foreground [&_svg]:size-4.5"
      :aria-label="props.label"
      :title="props.label"
    >
      <Search aria-hidden="true" />
    </Button>
    <Button
      v-else
      as-child
      variant="ghost"
      size="icon"
      shape="pill"
      class="shrink-0 text-muted-foreground hover:text-foreground [&_svg]:size-4.5"
    >
      <RouterLink to="/search" aria-label="Portal durchsuchen" title="Portal durchsuchen">
        <Search aria-hidden="true" />
      </RouterLink>
    </Button>
    <Input
      v-model="term"
      type="text"
      name="q"
      autocomplete="off"
      maxlength="100"
      enterkeyhint="search"
      :placeholder="props.placeholder"
      :aria-label="props.label"
      class="min-h-10 flex-1 rounded-none border-0 bg-transparent px-1 shadow-none placeholder:text-muted-foreground/80 hover:border-0 focus-visible:ring-0 md:text-sm"
    />
  </form>
</template>
