const endings = { one: 'st', two: 'nd', few: 'rd', other: 'th' }

/** 1st, 2nd, 3rd, 4th. */
export function ordinal(n) {
  const [ones, tens] = [n % 10, Math.floor(n / 10) % 10]
  return `${n}${endings[tens === 1 ? 'other' : ['other', 'one', 'two', 'few'][ones]] ?? 'th'}`
}
