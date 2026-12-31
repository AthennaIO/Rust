// What every script uses.
export const $ = (s, e = document) => e.querySelector(s)
export const $$ = (s, e = document) => [...e.querySelectorAll(s)]
export const still = matchMedia('(prefers-reduced-motion: reduce)').matches
