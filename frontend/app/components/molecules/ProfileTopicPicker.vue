<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import SearchField from '~/components/atoms/SearchField.vue'
const props = defineProps<{
  topics: readonly { id: string; title: string }[]
  busy: boolean
  label?: string
  placeholder?: string
}>()
defineEmits<{ select: [id: string] }>()
const query = ref('')
const limit = ref(20)
watch(query, () => {
  limit.value = 20
})
const matches = computed(() => {
  const term = query.value.trim().toLocaleLowerCase('de')
  return term ? props.topics.filter((row) => row.title.toLocaleLowerCase('de').includes(term)) : []
})
</script>
<template>
  <div class="grid gap-2 text-sm">
    <SearchField
      v-model="query"
      :label="label ?? 'Expertise hinzufügen'"
      :placeholder="placeholder ?? 'Expertise suchen und hinzufügen'"
      :disabled="busy"
    />
    <p v-if="query.trim() && !matches.length" class="text-muted-foreground">Kein passendes Thema gefunden.</p>
    <div v-else-if="matches.length" class="max-h-60 overflow-auto">
      <ul class="divide-y">
        <li
          v-for="row in matches.slice(0, limit)"
          :key="row.id"
          class="flex items-center justify-between gap-2 py-2"
        >
          <span class="wrap-anywhere">{{ row.title }}</span>
          <UButton
            size="sm"
            color="neutral"
            variant="outline"
            :disabled="busy"
            @click="$emit('select', row.id)"
            >Hinzufügen</UButton
          >
        </li>
      </ul>
      <InfiniteSentinel v-if="matches.length > limit" :key="limit" margin="120px" @visible="limit += 20" />
    </div>
  </div>
</template>
