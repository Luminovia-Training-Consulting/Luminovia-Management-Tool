export function applyInitialTheme() {
  let mode
  try {
    mode = localStorage.getItem('luminovia.theme')
  } catch {
    /* Storage can be disabled. */
  }
  const dark = mode === 'dark' || (mode !== 'light' && matchMedia('(prefers-color-scheme: dark)').matches)
  document.documentElement.classList.toggle('dark', dark)
}
