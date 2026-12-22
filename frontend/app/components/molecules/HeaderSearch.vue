<script setup lang="ts">
import { Search } from 'lucide-vue-next'
import { ref, type HTMLAttributes } from 'vue'
import Button from '~/components/ui/Button.vue'
import Input from '~/components/ui/Input.vue'
import { cn } from '~/lib/utils'

const props = withDefaults(
  defineProps<{ placeholder?: string; label?: string; class?: HTMLAttributes['class'] }>(),
  { placeholder: 'Im Portal suchen', label: 'Im Portal suchen' },
)
const emit = defineEmits<{ submit: [term: string] }>()
const term = ref('')

function submit() {
  const value = term.value.trim()
  emit('submit', value)
}
</script>

<template>
  <form
    role="search"
    :aria-label="props.label"
    :class="
      cn(
        'flex min-w-0 items-center gap-2 rounded-full border border-hairline bg-surface-muted/70 ps-4 shadow-2xs transition-colors duration-150 focus-within:border-primary/60 focus-within:ring-3 focus-within:ring-primary/20 hover:border-input',
        props.class,
      )
    "
    @submit.prevent="submit"
  >
    <Input
      v-model="term"
      type="search"
      name="q"
      autocomplete="off"
      maxlength="100"
      enterkeyhint="search"
      :placeholder="props.placeholder"
      :aria-label="props.label"
      class="min-h-11 flex-1 rounded-none border-0 bg-transparent px-0 shadow-none hover:border-0 focus-visible:ring-0 md:text-sm"
    />
    <Button
      type="submit"
      variant="tinted"
      size="icon"
      shape="pill"
      class="shrink-0 [&_svg]:size-5"
      aria-label="Suchen"
      title="Suchen"
    >
      <Search aria-hidden="true" />
    </Button>
  </form>
</template>
