/** Reject ASCII C0 control characters (0x00-0x1f) and DEL (0x7f) without control-char regexes. */
export function hasControlChars(value: string): boolean {
  for (let i = 0; i < value.length; i += 1) {
    const code = value.charCodeAt(i)
    if (code <= 0x1f || code === 0x7f) return true
  }
  return false
}
