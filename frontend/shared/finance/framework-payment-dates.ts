/** Calculate receipt dates only when the reviewer has confirmed the framework applies. */

function utcCalendarDate(year: number, month: number, day: number) {
  const date = new Date(0)
  date.setUTCFullYear(year, month - 1, day)
  return date
}

function calendarDeadline(base: string, days: number) {
  if (!/^\d{4}-\d{2}-\d{2}$/.test(base) || base.startsWith('0000')) return null
  const [year, month, day] = base.split('-').map(Number) as [number, number, number]
  const due = utcCalendarDate(year, month, day)
  if (due.getUTCFullYear() !== year || due.getUTCMonth() !== month - 1 || due.getUTCDate() !== day)
    return null
  // The inputs are dates in the agreed zone, so the calendar calculation is
  // independent of machine zone, clock changes, weekends and time of receipt.
  due.setUTCDate(due.getUTCDate() + days)
  const dueYear = due.getUTCFullYear()
  if (dueYear < 1 || dueYear > 9999) return null
  return `${String(dueYear).padStart(4, '0')}-${String(due.getUTCMonth() + 1).padStart(2, '0')}-${String(due.getUTCDate()).padStart(2, '0')}`
}

export function frameworkPaymentDates(
  firstDelivered: string,
  lastAgreed: string,
  customerReceipt: string,
  correctInvoice: string,
) {
  const possibleInterim = calendarDeadline(firstDelivered, 30)
  const validOrder = !firstDelivered || !lastAgreed || firstDelivered <= lastAgreed
  const final = validOrder && possibleInterim ? calendarDeadline(lastAgreed, 14) : null
  return {
    validOrder,
    final,
    interim: final && possibleInterim && possibleInterim < final ? possibleInterim : null,
    customer: calendarDeadline(customerReceipt, 14),
    shortNotice: calendarDeadline(correctInvoice, 30),
  }
}
