export function parseInvoiceLabels(value: string) {
  const labels = [
    ...new Set(
      value
        .split(',')
        .map((label) => label.trim())
        .filter(Boolean),
    ),
  ]
  if (
    labels.length > 10 ||
    labels.some(
      (label) =>
        label.length > 50 ||
        Array.from(label).some((char) => char.charCodeAt(0) < 32 || char.charCodeAt(0) === 127),
    )
  )
    throw new Error('labels_invalid')
  return labels
}

export function parseInvoiceAmountCents(input: string): number | null {
  const amount = input.trim().replace(',', '.')
  return /^\d{1,10}(?:\.\d{1,2})?$/.test(amount) ? Math.round(Number(amount) * 100) : null
}
