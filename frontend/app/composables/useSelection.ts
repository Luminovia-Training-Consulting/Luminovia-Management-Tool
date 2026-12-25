import { computed, shallowRef } from 'vue'

export type SelectionToggleOptions = {
  checked?: boolean
  shiftKey?: boolean
  orderedIds?: readonly string[]
}

/** Track an immutable set of selected string IDs with minimal Vue reactivity overhead. */
export function useSelection(initial: readonly string[] = []) {
  const selected = shallowRef<readonly string[]>([...new Set(initial)])
  const lastSelectedId = shallowRef('')
  const count = computed(() => selected.value.length)
  const selectedSet = computed(() => new Set(selected.value))

  function has(id: string): boolean {
    return selectedSet.value.has(id)
  }

  function toggle(id: string, checkedOrOptions?: boolean | SelectionToggleOptions) {
    const options: SelectionToggleOptions =
      typeof checkedOrOptions === 'boolean' ? { checked: checkedOrOptions } : (checkedOrOptions ?? {})
    const present = selectedSet.value.has(id)
    const nextChecked = options.checked ?? !present
    const ordered = options.orderedIds
    const anchor = lastSelectedId.value
    if (options.shiftKey && anchor && anchor !== id && ordered?.length) {
      const startIdx = ordered.indexOf(anchor)
      const endIdx = ordered.indexOf(id)
      if (startIdx >= 0 && endIdx >= 0) {
        const [from, to] = startIdx < endIdx ? [startIdx, endIdx] : [endIdx, startIdx]
        const rangeIds = ordered.slice(from, to + 1)
        if (nextChecked) {
          const merged = new Set(selected.value)
          for (const rangeId of rangeIds) merged.add(rangeId)
          selected.value = [...merged]
        } else {
          const remove = new Set(rangeIds)
          selected.value = selected.value.filter((item) => !remove.has(item))
        }
        lastSelectedId.value = id
        return
      }
    }
    lastSelectedId.value = id
    if (nextChecked === present) return
    selected.value = nextChecked ? [...selected.value, id] : selected.value.filter((item) => item !== id)
  }

  function setAll(ids: readonly string[]) {
    selected.value = [...new Set(ids)]
    if (lastSelectedId.value && !selectedSet.value.has(lastSelectedId.value)) {
      lastSelectedId.value = ''
    }
  }

  function toggleAll(ids: readonly string[], checked?: boolean) {
    const allSelected = ids.length > 0 && ids.every((id) => selectedSet.value.has(id))
    const nextChecked = checked ?? !allSelected
    if (!nextChecked) {
      const remove = new Set(ids)
      selected.value = selected.value.filter((id) => !remove.has(id))
      if (lastSelectedId.value && remove.has(lastSelectedId.value)) {
        lastSelectedId.value = ''
      }
      return
    }
    const merged = new Set(selected.value)
    for (const id of ids) merged.add(id)
    selected.value = [...merged]
  }

  function clear() {
    lastSelectedId.value = ''
    if (selected.value.length) selected.value = []
  }

  return { selected, selectedSet, lastSelectedId, count, has, toggle, setAll, toggleAll, clear }
}
