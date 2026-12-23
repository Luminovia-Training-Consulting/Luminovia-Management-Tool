<script setup lang="ts">
import { onBeforeUnmount, onMounted, useTemplateRef } from 'vue'

/** Emits `visible` whenever this marker scrolls near the viewport, e.g. to load the next page. */
const props = withDefaults(defineProps<{ margin?: string }>(), { margin: '480px' })
const emit = defineEmits<{ visible: [] }>()
const target = useTemplateRef<HTMLElement>('target')
let observer: IntersectionObserver | undefined

onMounted(() => {
  if (!target.value || typeof IntersectionObserver === 'undefined') return
  observer = new IntersectionObserver(
    (entries) => {
      if (entries.some((entry) => entry.isIntersecting)) emit('visible')
    },
    { rootMargin: props.margin },
  )
  observer.observe(target.value)
})
onBeforeUnmount(() => observer?.disconnect())
</script>

<template>
  <div ref="target" class="h-px w-full" aria-hidden="true" />
</template>
