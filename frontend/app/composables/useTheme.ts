import { onMounted, onUnmounted, watch } from 'vue'
import { useState } from '#imports'
type Choice = 'light' | 'dark' | 'system'
export function useThemePreference() {
  return useState<Choice>('theme', () => 'system')
}
export function useTheme() {
  const key = 'luminovia.theme'
  const preference = useThemePreference()
  let media: MediaQueryList | undefined
  function apply() {
    document.documentElement.classList.toggle(
      'dark',
      preference.value === 'dark' || (preference.value === 'system' && !!media?.matches),
    )
  }
  onMounted(() => {
    media = matchMedia('(prefers-color-scheme: dark)')
    try {
      const saved = localStorage.getItem(key)
      if (saved === 'light' || saved === 'dark') preference.value = saved
    } catch {
      /* Storage can be disabled. Keep in-memory preference. */
    }
    apply()
    media.addEventListener('change', apply)
  })
  watch(preference, (value) => {
    apply()
    try {
      localStorage.setItem(key, value)
    } catch {
      /* Storage can be disabled. Keep in-memory preference. */
    }
  })
  onUnmounted(() => media?.removeEventListener('change', apply))
  return preference
}
