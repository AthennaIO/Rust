import './copy.js'
import './header.js'
import './search.js'
import { $, $$, still } from './dom.js'
import { SPRING, move } from './motion.js'
import { makeOwl } from './owl.js'

const themeB = $('.turn-theme'),
  html = document.documentElement,
  name = () => ($('.name', themeB).textContent = html.dataset.theme ? 'Light' : 'Dark')
name()
const turnTheme = () => {
  html.dataset.theme ? delete html.dataset.theme : (html.dataset.theme = 'dark')
  try {
    localStorage.theme = html.dataset.theme ? 'dark' : 'light'
  } catch {}
  name()
}
themeB.onclick = () => {
  if (still || !document.startViewTransition) return turnTheme()
  const r = themeB.getBoundingClientRect(),
    x = r.left + r.width / 2,
    y = r.top + r.height / 2,
    far = Math.hypot(Math.max(x, innerWidth - x), Math.max(y, innerHeight - y))
  document.startViewTransition(turnTheme).ready.then(() =>
    html.animate(
      { clipPath: [`circle(0 at ${x}px ${y}px)`, `circle(${far}px at ${x}px ${y}px)`] },
      {
        duration: 620,
        easing: 'cubic-bezier(.3,0,.1,1)',
        pseudoElement: '::view-transition-new(root)'
      }
    )
  )
}
// The page starts with its own item of the menu in the middle
const cur = $('.page .side [aria-current]'),
  sd = $('.page>.side')
if (cur)
  sd.scrollTop =
    cur.getBoundingClientRect().top - sd.getBoundingClientRect().top - sd.clientHeight / 2
if ($('.toc')) {
  const links = new Map($$('.toc a').map(a => [a.hash.slice(1), a.parentNode])),
    heads = [...links.keys()].map(i => document.getElementById(i)).filter(Boolean)
  const bar = Object.assign(document.createElement('li'), { className: 'bar' })
  bar.setAttribute('aria-hidden', 'true')
  $('.toc ul').append(bar)
  const mark = () => {
    const h = heads.findLast(h => h.getBoundingClientRect().top < innerHeight * 0.3) ?? heads[0]
    links.forEach((l, i) => {
      const on = i === h?.id
      l.classList.toggle('on', on)
      if (on) {
        bar.style.transform = `translateY(${l.offsetTop}px)`
        bar.style.height = l.offsetHeight + 'px'
      }
    })
  }
  const io = new IntersectionObserver(mark, { rootMargin: '0px 0px -70% 0px' })
  heads.forEach(h => io.observe(h))
  mark()
  addEventListener(
    'scroll',
    () => {
      clearTimeout(mark.t)
      mark.t = setTimeout(mark, 60)
    },
    { passive: true }
  )
}
// The menu: one soft shape goes to the page you are on, and follows the pointer
$$('.side ul').forEach(ul => {
  const g = document.createElement('li')
  g.className = 'glide'
  g.setAttribute('aria-hidden', 'true')
  ul.prepend(g)
  const now = $('[aria-current]', ul),
    to = a => {
      g.style.opacity = a ? 1 : 0
      if (!a) return
      const li = a.parentNode
      g.style.transform = `translateY(${li.offsetTop}px)`
      g.style.height = li.offsetHeight + 'px'
    }
  to(now)
  ul.onpointerover = e => {
    const a = e.target.closest('a')
    if (a) to(a)
  }
  ul.onpointerleave = () => to(now)
  ul.closest('details').addEventListener('toggle', () => to(now))
})
// Versions. The page of an address that does not exist has none.
if ($('.ver')) {
  const verB = $('.ver>button'),
    verL = $('.ver ul'),
    ver = on => {
      if (on === !verL.hidden) return
      verB.setAttribute('aria-expanded', on)
      verL.getAnimations().forEach(a => a.cancel())
      if (on) {
        verL.hidden = false
        move(
          verL,
          [
            { opacity: 0, transform: 'translateY(-10px) scale(.92)' },
            { opacity: 1, transform: 'none' }
          ],
          { duration: 460, easing: SPRING }
        )
        $$('li', verL).forEach((l, i) =>
          move(
            l,
            [
              { opacity: 0, transform: 'translateY(8px)' },
              { opacity: 1, transform: 'none' }
            ],
            { duration: 340, delay: 70 + i * 50 }
          )
        )
      } else {
        const a = move(
          verL,
          [
            { opacity: 1, transform: 'none' },
            { opacity: 0, transform: 'translateY(-6px) scale(.96)' }
          ],
          { duration: 140, easing: 'ease-in' }
        )
        a ? (a.onfinish = () => (verL.hidden = true)) : (verL.hidden = true)
      }
    }
  verB.onclick = () => ver(verL.hidden)
  addEventListener('pointerdown', e => {
    if (!e.target.closest('.ver')) ver(false)
  })
  $('.ver').onkeydown = e => {
    if (e.key === 'Escape') {
      ver(false)
      verB.focus()
    }
  }
  $('.ver [aria-current]').onclick = e => {
    e.preventDefault()
    ver(false)
  }
}
// The summary: the owl reads the page for a beat, and then it opens word by word
const tldr = $('.tldr')
if (tldr && !still) {
  const o = makeOwl($('.owl', tldr)),
    top = $('summary', tldr),
    says = $('.lbl', tldr),
    asks = says.textContent
  o.base = 0.3
  const words = []
  const split = node => {
    if (node.nodeType === Node.TEXT_NODE) {
      const parts = node.textContent.split(/(?<=\s)(?=\S)/).map(text => {
        const w = Object.assign(document.createElement('span'), {
          className: 'word',
          textContent: text
        })
        words.push(w)
        return w
      })
      node.replaceWith(...parts)
    } else if (node.matches('code')) {
      node.classList.add('word')
      words.push(node)
    } else [...node.childNodes].forEach(split)
  }
  $$('.short p', tldr).forEach(split)
  words.forEach((w, i) => w.style.setProperty('--i', i))
  const read = async () => {
    tldr.classList.add('reading')
    says.textContent = 'Reading the page…'
    o.base = 0
    const r = $('.owl', tldr).getBoundingClientRect()
    for (let i = 0; i < 6; i++) {
      o.aim = [r.left + (i % 2 ? 360 : -160), r.top + 150 + i * 14]
      await new Promise(go => setTimeout(go, 130))
    }
    o.aim = null
    tldr.classList.remove('reading')
    tldr.open = true
  }
  top.onclick = e => {
    if (tldr.open) return
    e.preventDefault()
    if (!tldr.matches('.reading')) read()
  }
  tldr.addEventListener('toggle', () => {
    says.textContent = tldr.open ? 'The page in a few words' : asks
    o.base = tldr.open ? 0 : 0.3
  })
}
