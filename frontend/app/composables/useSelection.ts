import { computed, shallowRef } from 'vue'

/** Track an immutable set of selected string IDs with minimal Vue reactivity overhead. */
export function useSelection(initial: readonly string[] = []) {
  const selected = shallowRef<readonly string[]>([...new Set(initial)])
  const count = computed(() => selected.value.length)
  const selectedSet = computed(() => new Set(selected.value))

  function has(id: string): boolean {
    return selectedSet.value.has(id)
  }

  function toggle(id: string, checked?: boolean) {
    const present = selectedSet.value.has(id)
    const nextChecked = checked ?? !present
    if (nextChecked === present) return
    selected.value = nextChecked ? [...selected.value, id] : selected.value.filter((item) => item !== id)
  }

  function setAll(ids: readonly string[]) {
    selected.value = [...new Set(ids)]
  }

  function toggleAll(ids: readonly string[], checked?: boolean) {
    const allSelected = ids.length > 0 && ids.every((id) => selectedSet.value.has(id))
    const nextChecked = checked ?? !allSelected
    if (!nextChecked) {
      const remove = new Set(ids)
      selected.value = selected.value.filter((id) => !remove.has(id))
      return
    }
    const merged = new Set(selected.value)
    for (const id of ids) merged.add(id)
    selected.value = [...merged]
  }

  function clear() {
    if (selected.value.length) selected.value = []
  }

  return { selected, selectedSet, count, has, toggle, setAll, toggleAll, clear }
}
