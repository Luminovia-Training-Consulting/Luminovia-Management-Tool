<script setup lang="ts">
import { Search } from 'lucide-vue-next'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import Button from '~/components/ui/Button.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import Select from '~/components/ui/Select.vue'
const keyword = defineModel<string>('keyword', { required: true })
const selected = defineModel<string>({ required: true })
defineProps<{
  label: string
  items: readonly { id: string; label: string }[]
  more?: boolean
  disabled?: boolean
  searched?: boolean
  busy?: boolean
}>()
defineEmits<{ search: []; next: [] }>()
</script>
<template>
  <div class="grid min-w-0 gap-2">
    <form class="flex min-w-0 gap-2" @submit.prevent="$emit('search')">
      <SearchField
        v-model="keyword"
        :disabled="disabled"
        :label="label + ' suchen'"
        :placeholder="label + ' suchen'"
        class="flex-1"
        maxlength="160"
      />
      <Button
        size="icon"
        type="submit"
        variant="outline"
        aria-label="Suche starten"
        :disabled="disabled || busy"
        ><Search aria-hidden="true"
      /></Button>
    </form>
    <p v-if="busy" role="status" class="text-sm text-muted-foreground">Suche läuft …</p>
    <p v-else-if="searched && !items.length" role="status" class="text-sm text-muted-foreground">
      Keine Treffer für diese Suche.
    </p>
    <label v-if="items.length" class="grid min-w-0 gap-1 text-sm"
      >{{ label }}
      <Select v-model="selected" class="min-w-0 truncate" :disabled="disabled"
        ><option value="">Bitte auswählen</option>
        <option v-for="item in items" :key="item.id" :value="item.id">
          {{ item.label }} · {{ item.id.slice(0, 8) }}
        </option></Select
      >
    </label>
    <InfiniteSentinel v-if="more" @visible="!disabled && !busy && $emit('next')" />
  </div>
</template>
