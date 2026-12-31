import { $, $$, still } from './dom.js'
import { SPRING, move } from './motion.js'
import { makeOwl, puppet } from './owl.js'

// Search: the field you touched becomes the dialog, and the owl reads what you type.
const find = $('.find'),
  card = $('form', find),
  input = $('input', find),
  box = $('ul', find),
  perch = makeOwl($('.perch .owl')),
  sitter = puppet($('.perch'), perch),
  pen = document.createElement('canvas').getContext('2d')
const pill = document.createElement('li')
pill.className = 'pill'
pill.setAttribute('aria-hidden', 'true')
let on = 0,
  from = null,
  typing = 0,
  shutting = false
const rows = () => $$('li:not(.none):not(.pill)', box)
const look = () => {
  const r = input.getBoundingClientRect()
  pen.font = getComputedStyle(input).font
  perch.aim = [
    r.left + 54 + Math.min(r.width - 90, pen.measureText(input.value).width),
    r.top + r.height / 2
  ]
}
const choose = (n, watch) => {
  const l = rows()
  l[on]?.classList.remove('on')
  on = n
  const li = l[n]
  pill.style.opacity = li ? 1 : 0
  if (!li) return
  li.classList.add('on')
  pill.style.transform = `translateY(${li.offsetTop}px)`
  pill.style.height = li.offsetHeight + 'px'
  if (watch) {
    li.scrollIntoView({ block: 'nearest' })
    const r = li.getBoundingClientRect()
    perch.aim = [r.left + 90, r.top]
  }
}
const marked = (a, text, words) => {
  const low = text.toLowerCase(),
    hit = words
      .map(w => [low.indexOf(w), w.length])
      .filter(h => h[0] >= 0)
      .sort((x, y) => x[0] - y[0])
  let at = 0
  const t = document.createElement('span')
  t.className = 't'
  for (const [i, n] of hit) {
    if (i < at) continue
    const m = document.createElement('mark')
    m.textContent = text.slice(i, i + n)
    t.append(text.slice(at, i), m)
    at = i + n
  }
  t.append(text.slice(at))
  a.append(t)
}
const answers = new Map()
const ask = q => {
  if (!answers.has(q)) {
    const answer = fetch('/search?q=' + encodeURIComponent(q))
      .then(r => {
        if (!r.ok) throw new Error('The search answered ' + r.status)
        return r.json()
      })
      .then(r => r.results)
    answer.catch(() => answers.delete(q))
    answers.set(q, answer)
  }
  return answers.get(q)
}
let turn = 0
// Only the last thing you typed counts, even when an older answer arrives after it.
const search = async q => {
  q = q.trim()
  const mine = ++turn
  let found = null
  try {
    found = await ask(q)
  } catch {}
  if (mine === turn) show(found, q)
}
const show = (found, q) => {
  const w = q
      .toLowerCase()
      .split(/[^\p{L}\p{N}_]+/u)
      .filter(Boolean),
    e = document.createElement.bind(document),
    tall = box.offsetHeight,
    had = new Set($$('a', box).map(a => a.href)),
    hits = found ?? []
  box.getAnimations().forEach(a => a.cancel())
  box.replaceChildren(
    pill,
    ...hits.map((hit, i) => {
      const li = e('li'),
        a = e('a'),
        s = e('span')
      a.href = hit.url
      a.insertAdjacentHTML('beforeend', '<svg class="glyph" aria-hidden="true"><use /></svg>')
      $('use', a).setAttribute('href', '#page-' + a.pathname.split('/').pop())
      marked(a, hit.title, w)
      s.className = 'g'
      s.textContent = hit.page
      a.append(s)
      a.onclick = () => shut(true)
      li.onpointermove = () => {
        if (on !== i) choose(i)
      }
      li.append(a)
      return li
    })
  )
  if (!hits.length) {
    const p = e('li')
    p.className = 'none'
    p.textContent = found
      ? `Nothing about “${q}”. Try the name of a type or of a page.`
      : 'The search did not answer. Try again in a moment.'
    box.append(p)
    perch.blinkAt = performance.now()
  }
  box.scrollTop = 0
  on = 0
  choose(0)
  if (find.open) {
    let n = 0
    $$('li:not(.pill)', box).forEach(li => {
      const a = $('a', li)
      if (a && had.has(a.href)) return
      move(
        li,
        [
          { opacity: 0, transform: 'translateY(10px)' },
          { opacity: 1, transform: 'none' }
        ],
        { duration: 380, delay: n++ * 20 }
      )
    })
    const to = box.offsetHeight
    if (to !== tall && tall)
      move(box, [{ height: tall + 'px' }, { height: to + 'px' }], { duration: 360 })
    look()
  }
}
// The part of the card that is as big as the field it came from
const shape = () => {
  const s = from?.getBoundingClientRect(),
    f = card.getBoundingClientRect()
  if (!s?.width)
    return { transform: 'translateY(-14px)', clipPath: 'inset(0 0 0 0 round 14px)', opacity: 0 }
  const x = Math.max(0, (f.width - s.width) / 2),
    y = Math.max(0, f.height - s.height)
  return {
    transform: `translate(${s.left + s.width / 2 - f.left - f.width / 2}px,${s.top - f.top}px)`,
    clipPath: `inset(0 ${x}px ${y}px ${x}px round 12px)`,
    opacity: 1
  }
}
const FULL = { transform: 'none', clipPath: 'inset(0 0 0 0 round 14px)', opacity: 1 }
const inView = e => {
  const r = e?.getBoundingClientRect()
  return r && r.width && r.top > 60 && r.bottom < innerHeight
}
const write = q => {
  clearTimeout(typing)
  if (still || !q) {
    input.value = q
    search(q)
    return
  }
  let i = 0
  const next = () => {
    input.value = q.slice(0, ++i)
    search(input.value)
    if (i < q.length) typing = setTimeout(next, 48 + Math.random() * 34)
  }
  typing = setTimeout(next, 330)
}
// The first list is there before the dialog opens
let first = null
const warm = () => {
  ask('')
    .then(found => (first = found))
    .catch(() => {})
}
;(window.requestIdleCallback ?? setTimeout)(warm)
const open = (q = '', by) => {
  if (find.open) return write(q)
  const field = $('.seek')
  from = by?.matches('.seek,.nav button') ? by : inView(field) ? field : $('.nav [data-find]')
  input.value = ''
  if (first) show(first, '')
  search('')
  find.showModal()
  choose(0)
  input.focus()
  look()
  if (!still) {
    const a = shape()
    from.style.visibility = 'hidden'
    card.animate([a, FULL], { duration: 560, easing: SPRING })
    const x = parseFloat(a.clipPath.split(' ')[3]) || 0
    $('label', card).animate([{ transform: `translateX(${x}px)` }, { transform: 'none' }], {
      duration: 560,
      easing: SPRING
    })
    move(pill, [{ opacity: 0 }, { opacity: 1 }], { duration: 260, delay: 150 })
    find.animate([{ backgroundColor: 'transparent' }, {}], { duration: 320 })
    setTimeout(() => find.open && !shutting && sitter.enter(), 240)
    $$('li:not(.pill)', box).forEach((li, i) =>
      move(
        li,
        [
          { opacity: 0, transform: 'translateY(16px)' },
          { opacity: 1, transform: 'none' }
        ],
        { duration: 460, delay: 110 + i * 26 }
      )
    )
    move($('.keys', find), [{ opacity: 0 }, { opacity: 1 }], { duration: 300, delay: 330 })
  }
  if (q) write(q)
}
const shut = now => {
  clearTimeout(typing)
  const end = () => {
    shutting = false
    if (from) from.style.visibility = ''
    find.close()
  }
  if (still || now || !find.open) return end()
  if (shutting) return
  shutting = true
  $('.perch', find).classList.add('off')
  setTimeout(() => {
    sitter.leave()
    $('.perch', find).classList.remove('off')
  }, 260)
  const back = find.animate([{}, { backgroundColor: 'transparent' }], {
    duration: 270,
    fill: 'forwards'
  })
  const goal = shape(),
    gx = parseFloat(goal.clipPath.split(' ')[3]) || 0,
    lb = $('label', card).animate([{ transform: 'none' }, { transform: `translateX(${gx}px)` }], {
      duration: 270,
      easing: 'cubic-bezier(.4,0,.1,1)',
      fill: 'forwards'
    })
  const a = card.animate([FULL, goal], {
    duration: 270,
    easing: 'cubic-bezier(.4,0,.1,1)',
    fill: 'forwards'
  })
  a.onfinish = () => {
    end()
    a.cancel()
    lb.cancel()
    back.cancel()
  }
}
input.oninput = () => {
  clearTimeout(typing)
  search(input.value)
}
$$('[data-find]').forEach(b => {
  b.onclick = () => open(b.dataset.find, b)
  b.addEventListener('pointerenter', warm)
  b.addEventListener('focus', warm)
})
input.onkeydown = e => {
  const n = rows().length
  if (n && (e.key === 'ArrowDown' || e.key === 'ArrowUp')) {
    e.preventDefault()
    choose((on + (e.key === 'ArrowDown' ? 1 : -1) + n) % n, true)
  }
}
card.onsubmit = e => {
  e.preventDefault()
  $('li.on a', box)?.click()
}
find.onclick = e => {
  if (!e.target.closest('form')) shut()
}
find.oncancel = e => {
  e.preventDefault()
  shut()
}
find.onclose = () => {
  if (from) from.style.visibility = ''
}
const press = d => $$('kbd.k').forEach(k => k.classList.toggle('down', d))
addEventListener('keydown', e => {
  if (e.key === 'Meta' || e.key === 'Control') press(true)
  if (
    ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') ||
    (e.key === '/' && !/INPUT|TEXTAREA/.test(document.activeElement.tagName))
  ) {
    e.preventDefault()
    press(true)
    setTimeout(press, 160, false)
    find.open ? shut() : open()
  }
})
addEventListener('keyup', e => {
  if (e.key === 'Meta' || e.key === 'Control') press(false)
})
addEventListener('blur', () => press(false))
