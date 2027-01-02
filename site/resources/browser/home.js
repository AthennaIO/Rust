import { $, $$, still } from './dom.js'
import { follow } from './header.js'
import { SPRING, label, move } from './motion.js'
import { makeOwl } from './owl.js'
import './search.js'
import './sky.js'
import './theme.js'

const PROMPT =
  'You are going to work with Athenna, a Rust framework for APIs, sites, command line tools and serverless functions.\nRead https://rust.athenna.io/llms.txt first: it is the index of the guide. Then read the .md pages of the subjects you need before you write code, and follow their conventions.\nCheck your work with `cargo check` and with the tests, and use what the compiler says to fix it.'
// The prompt: the button confirms, and a note shows what is in the clipboard now
let note = null,
  noteT = 0
const hide = () => {
  const n = note
  note = null
  clearTimeout(noteT)
  if (!n) return
  const a = move(
    n,
    [
      { opacity: 1, transform: 'none' },
      { opacity: 0, transform: 'translateY(-8px) scale(.97)' }
    ],
    { duration: 200, easing: 'ease-in', fill: 'both' }
  )
  a ? (a.onfinish = () => n.remove()) : n.remove()
}
$$('[data-prompt]').forEach(b => {
  const was = b.textContent
  b.onclick = async () => {
    let ok = true
    try {
      await navigator.clipboard.writeText(PROMPT)
    } catch {
      ok = false
    }
    label(b, ok ? 'Copied' : 'Your browser blocked the copy', ok)
    clearTimeout(b.t)
    b.t = setTimeout(() => label(b, was), 2600)
    if (!ok) return
    if (!still && !b.closest('.end')) heroOwl.winkAt = performance.now() + 260
    note?.remove()
    const n = (note = document.createElement('div'))
    n.className = 'note'
    n.setAttribute('role', 'status')
    const t = document.createElement('b'),
      p = document.createElement('p'),
      f = document.createElement('small')
    t.textContent = 'In your clipboard'
    f.textContent = 'Paste it in Claude Code, Cursor, Codex or another agent.'
    const words = PROMPT.split('\n')[1]
      .split(' ')
      .map(w => Object.assign(document.createElement('i'), { textContent: w + ' ' }))
    p.append(...words)
    n.append(t, p, f)
    b.parentNode.append(n)
    const box = b.parentNode
    n.style.left = Math.max(0, Math.min(box.clientWidth - n.offsetWidth, b.offsetLeft)) + 'px'
    move(
      n,
      [
        { opacity: 0, transform: 'translateY(-18px) scale(.9)' },
        { opacity: 1, transform: 'none' }
      ],
      { duration: 560, easing: SPRING }
    )
    n.style.transformOrigin = `${b.offsetLeft + b.offsetWidth / 2 - n.offsetLeft}px 0`
    words.forEach((w, i) =>
      move(w, [{ opacity: 0 }, { opacity: 1 }], { duration: 220, delay: 180 + i * 24 })
    )
    clearTimeout(noteT)
    const wait = () => (noteT = setTimeout(hide, 5200))
    n.onpointerenter = () => clearTimeout(noteT)
    n.onpointerleave = wait
    wait()
  }
})
addEventListener('pointerdown', e => {
  if (note && !e.target.closest('.note,[data-prompt]')) hide()
})
const heroOwl = makeOwl($('.big .owl'))
follow.push(heroOwl)
// Examples
const tabs = $$('.tabs button'),
  shows = $$('.shows>div'),
  stage = $('.shows'),
  ind = $('.ind')
let cur = 0
const slide = () => {
  const t = tabs[cur]
  ind.style.width = t.offsetWidth + 'px'
  ind.style.transform = `translateX(${t.offsetLeft}px)`
}
const pick = n => {
  if (n === cur) return
  const way = n > cur ? 1 : -1,
    tall = stage.offsetHeight
  cur = n
  tabs.forEach((t, i) => {
    t.setAttribute('aria-selected', i === n)
    t.tabIndex = i === n ? 0 : -1
  })
  shows.forEach((s, i) => {
    s.classList.toggle('on', i === n)
    i === n ? s.removeAttribute('aria-hidden') : s.setAttribute('aria-hidden', 'true')
  })
  slide()
  const t = tabs[n],
    bar = t.parentNode
  bar.scrollTo({
    left: t.offsetLeft - bar.clientWidth / 2 + t.offsetWidth / 2,
    behavior: still ? 'auto' : 'smooth'
  })
  stage.getAnimations().forEach(a => a.cancel())
  const to = stage.offsetHeight
  if (to !== tall) move(stage, [{ height: tall + 'px' }, { height: to + 'px' }], { duration: 520 })
  $$('.line', shows[n]).forEach((l, i) =>
    move(
      l,
      [
        { opacity: 0, transform: `translateX(${way * 26}px)` },
        { opacity: 1, transform: 'none' }
      ],
      { duration: 480, delay: i * 17 }
    )
  )
  $$('aside>*', shows[n]).forEach((l, i) =>
    move(
      l,
      [
        { opacity: 0, transform: 'translateY(14px)' },
        { opacity: 1, transform: 'none' }
      ],
      { duration: 520, delay: 90 + i * 60 }
    )
  )
}
slide()
document.fonts.ready.then(slide)
addEventListener('resize', slide)
// The logos roll in a loop: the second copy is only for the eyes
if (!still) {
  const ul = $('.roll ul')
  ;[...ul.children].forEach(l => {
    const c = l.cloneNode(true)
    c.setAttribute('aria-hidden', 'true')
    c.removeAttribute('aria-label')
    // Its gradients and clips need their own names, or they would follow the first copy
    c.innerHTML = c.innerHTML.replace(/( id="|url\(#)/g, '$1copy-')
    ul.append(c)
  })
}
// The scenes of the kinds of application move while they are on the screen
if (!still) {
  const io = new IntersectionObserver(es =>
    es.forEach(e => e.target.classList.toggle('live', e.isIntersecting))
  )
  $$('.scene').forEach(s => io.observe(s))
}
// The charts draw once, when they arrive
if (!still) {
  const io = new IntersectionObserver(
    es =>
      es.forEach(e => {
        if (!e.isIntersecting) return
        io.unobserve(e.target)
        e.target.classList.remove('hold')
      }),
    { threshold: 0.5 }
  )
  $$('.stat,.board').forEach(s => {
    s.classList.add('hold')
    io.observe(s)
  })
}
// Each result of the server opens its chart
const picks = $$('.picks button'),
  charts = $$('.charts>div'),
  open = n => {
    picks.forEach((p, i) => {
      p.setAttribute('aria-selected', i === n)
      p.tabIndex = i === n ? 0 : -1
    })
    charts.forEach((c, i) => c.classList.toggle('on', i === n))
  }
picks.forEach((p, i) => {
  p.onclick = () => open(i)
  p.onkeydown = e => {
    const d = { ArrowDown: 1, ArrowRight: 1, ArrowUp: -1, ArrowLeft: -1 }[e.key]
    if (!d) return
    e.preventDefault()
    const n = (i + d + picks.length) % picks.length
    open(n)
    picks[n].focus()
  }
})
// What is below the fold rises when it arrives
if (!still) {
  const all = $$(
      '.sec h2,.team h3,.sec .lead,.back .spon,.kinds li,.kit,.soon,.tabs,.shows,.gives li,.chat,.watch .t,.faq details,.end h2,.end p,.end .acts'
    ).filter(e => e.getBoundingClientRect().top > innerHeight),
    near = new Map()
  all.forEach(e => e.classList.add('wait'))
  const io = new IntersectionObserver(
    es => {
      let n = 0
      es.forEach(({ target: e, isIntersecting, boundingClientRect: r }) => {
        if (!isIntersecting && r.top > 0) return
        io.unobserve(e)
        e.style.setProperty('--d', (r.top > 0 ? n++ * 0.07 : 0) + 's')
        e.classList.add('rise')
        e.offsetWidth
        e.classList.remove('wait')
        setTimeout(() => {
          e.classList.remove('rise')
          e.style.removeProperty('--d')
        }, 1700)
      })
    },
    { rootMargin: '99999px 0px -9% 0px' }
  )
  all.forEach(e => io.observe(e))
}
tabs.forEach((t, i) => {
  t.onclick = () => pick(i)
  t.onkeydown = e => {
    const d = { ArrowRight: 1, ArrowLeft: -1 }[e.key]
    if (d) {
      e.preventDefault()
      pick((cur + d + tabs.length) % tabs.length)
      tabs[cur].focus()
    }
  }
})
// Each session of the agent, one step at a time
$$('.chat').forEach(chat => {
  const steps = [...chat.querySelectorAll('ol > li')]
  if (still) return steps.forEach(s => s.classList.add('on'))
  const io = new IntersectionObserver(
    ([e]) => {
      if (!e.isIntersecting) return
      io.disconnect()
      let t = 200
      steps.forEach((s, i) => {
        setTimeout(() => s.classList.add('on'), t)
        t += [900, 1100, 1200, 1700, 1000, 900, 0][i]
      })
    },
    { threshold: 0.35 }
  )
  io.observe(chat)
})
// The lanes: a wrong piece stops, shows its error, gets fixed and goes on
const OK = [
  'Route::get("/orders", OrderController::index)',
  '#[validate(email)] email: String',
  'Cache::get::<String>("guide:intro")',
  'Config::get::<App>()',
  'Storage::disk("s3")',
  'ctx.request.param::<u64>("id")',
  'Route::get("/health", health)',
  '#[validate(min(18))] age: Option<u8>',
  'ctx.response.send("ok")',
  'Users::mock().name()',
  'Route::redirect("/home", "/dashboard", 302)',
  'TestRequest::new().get("/orders")'
]
const BAD = [
  [
    'Route::get("/orders/:id", OrderController::shwo)',
    'Route::get("/orders/:id", OrderController::show)',
    'E0599',
    'no associated function named `shwo`',
    'there is a method `show` with a similar name'
  ],
  [
    'users: Inject<Users>',
    '#[service] struct Users;',
    'E0277',
    '`Users` is not a service',
    'put `#[service]` on the struct'
  ],
  [
    '#[validate(email)] total: u32',
    '#[validate(min(1))] total: u32',
    'E0277',
    '`u32: Text` is not satisfied',
    'the trait is implemented for `String`'
  ]
]
const watch = $('.watch'),
  strip = $('.lanes'),
  say = $('.say'),
  reader = makeOwl($('.peek .owl')),
  el = (c, t) => {
    const s = document.createElement('span')
    s.className = c
    s.textContent = t
    return s
  }
const lanes = $$('.lane .run').map((run, l) => {
  const own = OK.filter((_, i) => i % 3 === l),
    set = () =>
      own.flatMap((t, i) =>
        i === 1 ? [el('bit', t), Object.assign(el('bit', BAD[l][0]), { bad: l })] : [el('bit', t)]
      )
  run.append(...set(), ...set(), ...set(), ...set())
  return { run, x: 0, dir: l % 2 ? 1 : -1, speed: [34, 26, 30][l], stop: 0 }
})
let seen = false,
  busy = null,
  rest = 0,
  last = 0,
  placed = 0,
  turn = 0
const step = now => {
  if (!seen) return
  const dt = Math.min(0.05, (now - last) / 1000)
  last = now
  const o = reader.svg.getBoundingClientRect(),
    mid = o.left + o.width / 2
  if (!placed) {
    placed = 1
    const L = lanes[0],
      w = L.run.scrollWidth / 4,
      b = [...L.run.children].find(b => b.bad !== undefined)
    let x = mid + L.speed * 2.4 - b.offsetLeft - b.offsetWidth / 2
    while (x > -w * 0.5) x -= w
    L.x = x
  }
  for (const L of lanes) {
    const w = L.run.scrollWidth / 4
    if (!L.stop) {
      L.x += L.dir * L.speed * dt
      if (L.x <= -2.5 * w) L.x += w
      if (L.x >= -w * 0.5) L.x -= w
      L.run.style.transform = `translateX(${L.x}px)`
    }
  }
  if (!busy && now > rest)
    for (const L of lanes) {
      if (!L.run.offsetParent) continue
      const b = [...L.run.children].find(b => {
        if (b.bad === undefined || b.classList.contains('good')) return false
        const r = b.getBoundingClientRect()
        return Math.abs(r.left + r.width / 2 - mid) < 14
      })
      if (b) {
        busy = b
        L.stop = 1
        const lane = L.run.parentNode,
          E = BAD[b.bad]
        lane.classList.add('stop')
        strip.classList.add('busy')
        b.classList.add('bad')
        say.replaceChildren(
          Object.assign(document.createElement('b'), { textContent: `error[${E[2]}]: ` }),
          Object.assign(document.createElement('i'), { textContent: E[3] }),
          document.createElement('br'),
          'help: ' + E[4]
        )
        say.classList.add('on')
        const r = b.getBoundingClientRect(),
          h = watch.getBoundingClientRect(),
          s = say.offsetWidth
        say.style.left =
          Math.max(16, Math.min(innerWidth - s - 16, r.left + r.width / 2 - s / 2)) + 'px'
        say.style.top = r.top - h.top - say.offsetHeight - 12 + 'px'
        setTimeout(() => {
          b.classList.replace('bad', 'good')
          b.textContent = E[1]
          say.classList.remove('on')
        }, 3600)
        setTimeout(() => {
          L.stop = 0
          lane.classList.remove('stop')
          strip.classList.remove('busy')
          busy = null
          rest = performance.now() + 1800
        }, 4700)
        setTimeout(() => {
          b.classList.remove('good')
          b.textContent = E[0]
        }, 26000)
        break
      }
    }
  if (busy) {
    const r = busy.getBoundingClientRect()
    reader.aim = [r.left + r.width / 2, r.top + 60]
  } else {
    if (!turn || now > turn[1]) turn = [Math.random() * 2 - 1, now + 1500 + Math.random() * 1500]
    reader.aim = [mid + turn[0] * o.width * 0.6, strip.getBoundingClientRect().top + 90]
  }
  requestAnimationFrame(step)
}
if (!still)
  new IntersectionObserver(([e]) => {
    const was = seen
    seen = e.isIntersecting
    if (seen && !was) {
      last = performance.now()
      requestAnimationFrame(step)
    }
  }).observe(watch)
// At the end she sleeps, and nothing wakes her
const night = makeOwl($('.nest .owl'))
night.sleep = true
night.drowsy = night.c = 1
night.draw(1)
