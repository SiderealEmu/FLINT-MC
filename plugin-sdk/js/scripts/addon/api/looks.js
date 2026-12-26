// Small things that both screens and particles need.
/** `{ red: 1, green: 0.5, blue: 0 }` as one number. */
export const colourOf = colour => colour && [colour.red, colour.green, colour.blue].reduce((all, part) => all * 256 + Math.round(Math.min(1, Math.max(0, part ?? 0)) * 255), 0)
