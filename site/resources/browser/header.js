import { $, still } from './dom.js'
import { makeOwl } from './owl.js'

// The owls that look at the pointer.
const brand = makeOwl($('.brand .owl'))
let away = 0
export const follow = [brand]
if (!still)
  addEventListener(
    'pointermove',
    e => {
      follow.forEach(o => (o.aim = [e.clientX, e.clientY]))
      clearTimeout(away)
      away = setTimeout(() => follow.forEach(o => (o.aim = null)), 2200)
    },
    { passive: true }
  )
