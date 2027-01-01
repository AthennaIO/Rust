import { still } from './dom.js'

// The dots behind the home wake up where a signal passes, which goes from dot to dot as a
// request does. `body::before` draws the same dots, asleep.
const GAP = 24,
  TAIL = 15,
  canvas = Object.assign(document.createElement('canvas'), { className: 'dots' }),
  pen = canvas.getContext('2d')

if (!still && pen) {
  canvas.setAttribute('aria-hidden', 'true')
  document.body.prepend(canvas)

  let w = 0,
    h = 0,
    colors = [],
    last = 0,
    next = 0,
    signals = []

  const size = () => {
    const d = Math.min(2, devicePixelRatio)
    w = canvas.clientWidth
    h = canvas.clientHeight
    canvas.width = w * d
    canvas.height = h * d
    pen.setTransform(d, 0, 0, d, 0, 0)
    signals = []
  }
  const paint = () => {
    const css = getComputedStyle(document.documentElement)
    colors = ['--acc', '--spark', '--ember'].map(c => css.getPropertyValue(c).trim())
  }
  const dot = (x, y, r, color, alpha) => {
    pen.globalAlpha = alpha
    pen.fillStyle = color
    pen.beginPath()
    pen.arc(x, y, r, 0, 7)
    pen.fill()
  }
  // It enters by one side, and sometimes it goes up or down one street
  const signal = () => {
    const way = Math.random() < 0.5 ? 1 : -1,
      cols = Math.ceil(w / 2 / GAP)
    return {
      way,
      path: [[-way * cols, Math.floor((Math.random() * h) / GAP)]],
      turn: 0,
      at: 0,
      speed: 20 + Math.random() * 14,
      color: colors[Math.floor(Math.random() * colors.length)]
    }
  }
  const grow = s => {
    const [c, r] = s.path.at(-1)
    if (!s.turn && Math.random() < 0.09)
      s.turn = (Math.random() < 0.5 ? 1 : -1) * (2 + Math.floor(Math.random() * 4))
    if (s.turn) {
      const d = Math.sign(s.turn)
      s.turn -= d
      s.path.push([c, r + d])
    } else s.path.push([c + s.way, r])
  }
  const step = now => {
    requestAnimationFrame(step)
    const dt = Math.min(0.05, (now - last) / 1000)
    last = now
    pen.clearRect(0, 0, w, h)

    if (now > next && signals.length < (w < 760 ? 2 : 5)) {
      signals.push(signal())
      next = now + 500 + Math.random() * 1300
    }
    signals = signals.filter(s => {
      s.at += s.speed * dt
      while (s.path.length <= s.at + 1) grow(s)
      let seen = false
      for (let i = Math.floor(s.at); i >= 0 && s.at - i < TAIL; i--) {
        const x = w / 2 + s.path[i][0] * GAP,
          n = 1 - (s.at - i) / TAIL
        if (x > -GAP && x < w + GAP) seen = true
        dot(x, (s.path[i][1] + 0.5) * GAP, 1 + n * n * 1.1, s.color, n * n * 0.8)
      }
      return seen || s.at < TAIL
    })
  }

  size()
  paint()
  addEventListener('resize', size)
  new MutationObserver(paint).observe(document.documentElement, { attributeFilter: ['data-theme'] })
  requestAnimationFrame(now => {
    last = now
    step(now)
  })
}
