// These two import each other.
import { later } from './counter.js'
export const by = 3
export const soon = () => later(by)
