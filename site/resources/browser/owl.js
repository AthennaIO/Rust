import { $, $$, still } from './dom.js'

// An owl: the pupils follow a point with a small delay, and the lids close over the eye.
const mix = (a, b, t) => a + (b - a) * t,
  CY = 258,
  R = 84,
  H = 46.4
const lids = (x, c) => {
  const up = mix(CY - R, CY + 36, c),
    lo = mix(CY + R, CY + 36, c),
    hu = mix(CY - H, CY + 22, c),
    hl = mix(CY + H, CY + 22, c),
    hx = mix(x - R, x - R + 10, c),
    hy = 2 * x - hx
  return {
    top: `M${x - R} ${CY}C${hx} ${hu} ${x - H} ${up} ${x} ${up}S${hy} ${hu} ${x + R} ${CY}`,
    low: `C${hy} ${hl} ${x + H} ${lo} ${x} ${lo}S${hx} ${hl} ${x - R} ${CY}Z`,
    crease: `M${x - R + 2} ${CY + 1}C${x - R + 12} ${CY + 22} ${x - H} ${CY + 33} ${x} ${CY + 33}S${x + R - 12} ${CY + 22} ${x + R - 2} ${CY + 1}C${x + R - 12} ${CY + 27} ${x + H} ${CY + 41} ${x} ${CY + 41}S${x - R + 12} ${CY + 27} ${x - R + 2} ${CY + 1}Z`
  }
}
export const makeOwl = svg => {
  const q = s => $$(s, svg),
    holes = q('.hole'),
    shadow = q('.shadow'),
    crease = q('.crease'),
    lidded = q('.lidded'),
    pupil = q('.pupil'),
    shine = q('.shine')
  const far = Math.max(...holes.map(h => +h.dataset.x)),
    o = {
      svg,
      wink: 0,
      winkAt: -1e9,
      aim: null,
      sleep: false,
      x: 0,
      y: 0,
      drowsy: 0,
      blinkAt: performance.now() + 1500 + Math.random() * 2500,
      idle: [0, 0],
      idleAt: 0,
      seen: false,
      last: 0
    }
  crease.forEach(p => p.setAttribute('d', lids(+p.dataset.x, 1).crease))
  o.draw = all => {
    holes.forEach((h, i) => {
      const c = +h.dataset.x === far ? Math.max(all, o.wink) : all,
        l = lids(+h.dataset.x, c)
      h.setAttribute('d', l.top + l.low)
      shadow[i].setAttribute('d', l.top)
      const s = Math.max(0, (c - 0.94) / 0.06)
      crease[i].setAttribute('opacity', s.toFixed(2))
      lidded[i].setAttribute('opacity', Math.min(1, c * 1.1).toFixed(2))
    })
    pupil.forEach(p =>
      p.setAttribute('transform', `translate(${o.x.toFixed(2)} ${o.y.toFixed(2)})`)
    )
    shine.forEach(p =>
      p.setAttribute(
        'transform',
        `translate(${(o.x * 0.78).toFixed(2)} ${(o.y * 0.78).toFixed(2)})`
      )
    )
  }
  o.step = now => {
    if (!o.seen) return
    const dt = Math.min(0.05, (now - o.last) / 1000)
    o.last = now
    let tx, ty
    if (o.aim) {
      const r = svg.getBoundingClientRect(),
        dx = o.aim[0] - r.left - r.width * 0.5,
        dy = o.aim[1] - r.top - r.height * 0.366,
        d = Math.hypot(dx, dy) || 1,
        m = 22 * Math.min(1, d / (r.width * 0.5))
      tx = (dx / d) * m
      ty = (dy / d) * m
    } else {
      if (now > o.idleAt) {
        o.idle =
          Math.random() < 0.35
            ? [0, 0]
            : [(Math.random() * 2 - 1) * 15, (Math.random() * 2 - 1) * 8]
        o.idleAt = now + 1400 + Math.random() * 2600
      }
      ;[tx, ty] = o.idle
    }
    if (o.sleep) {
      tx = 0
      ty = 16
    }
    const k = 1 - Math.exp(-dt * (o.aim ? 9 : 13))
    o.x += (tx - o.x) * k
    o.y += (ty - o.y) * k
    let c = 0
    const t = now - o.blinkAt
    if (t > 0) {
      c =
        t < 130
          ? (t / 130) ** 2 * (3 - (2 * t) / 130)
          : t < 175
            ? 1
            : t < 455
              ? 1 - (1 - (1 - (t - 175) / 280) ** 3)
              : 0
      if (t >= 455) o.blinkAt = now + (Math.random() < 0.16 ? 120 : 2600 + Math.random() * 3800)
    }
    o.drowsy += ((o.sleep ? 1 : 0) - o.drowsy) * (1 - Math.exp(-dt * (o.sleep ? 1.9 : 6)))
    const z = o.drowsy > 0.985 ? 1 : o.drowsy
    c = Math.max(z, c, o.base ?? 0)
    const w = now - o.winkAt,
      wink = w < 0 || w > 620 ? 0 : w < 120 ? w / 120 : w < 360 ? 1 : 1 - (w - 360) / 260,
      winks = wink !== o.wink
    o.wink = wink
    if (
      winks ||
      Math.abs(c - (o.c ?? -1)) > 0.002 ||
      Math.abs(tx - o.x) + Math.abs(ty - o.y) > 0.02
    )
      o.draw((o.c = c))
    svg.classList.toggle('asleep', z === 1)
    requestAnimationFrame(o.step)
  }
  o.draw(0)
  if (!still)
    new IntersectionObserver(([e]) => {
      const was = o.seen
      o.seen = e.isIntersecting
      if (o.seen && !was) {
        o.last = performance.now()
        requestAnimationFrame(o.step)
      }
    }).observe(svg)
  return o
}
// An owl behind an edge: the frame never moves, the body does, with springs.
// The clicks count for the whole page: the second one, on any of them, sends all of them away.
let clicks = 0
const sitters = []
export const puppet = (up, o) => {
  const svg = o.svg
  const P = { o, up, on: false, gone: true, acts: [], busy: 0, next: 0 },
    S = { y: { x: 1, v: 0 }, x: { x: 0, v: 0 }, r: { x: 0, v: 0 } },
    T = { y: 1, r: 0, x: 0 }
  svg.onpointerdown = e => e.preventDefault()
  const again = () => {
    clicks = 2
    sitters.forEach(s => s.bye())
  }
  svg.onclick = e => {
    e.stopPropagation()
    if (++clicks > 1) return again()
    P.act('poke', true)
    // a fast double click: she is already going down, so the second one falls on the place where she was
    const r = svg.getBoundingClientRect(),
      quick = e => {
        if (
          e.clientX > r.left &&
          e.clientX < r.right &&
          e.clientY > r.top &&
          e.clientY < r.bottom
        ) {
          e.stopPropagation()
          e.preventDefault()
          again()
        }
      }
    setTimeout(() => {
      addEventListener('click', quick, true)
      setTimeout(() => removeEventListener('click', quick, true), 500)
    })
  }
  sitters.push(P)
  if (still) {
    svg.style.transform = 'none'
    P.bye = () => {
      svg.style.visibility = 'hidden'
    }
    P.enter = P.act = P.leave = () => {}
    return P
  }
  let w = up.offsetWidth || 100,
    last = 0,
    run = false,
    ats = []
  const HID = 0.72,
    PEEK = 0.235,
    after = (t, f) => ats.push([performance.now() + t, f]),
    clear = () => {
      ats = []
      T.r = T.x = 0
      P.gaze = null
    }
  const spring = (s, to, k, c, dt) => {
    s.v += ((to - s.x) * k - s.v * c) * dt
    s.x += s.v * dt
  }
  const turn = (x, y = 0.1) => {
    const r = up.getBoundingClientRect()
    P.gaze = [r.left + r.width / 2 + x * 300, r.bottom + y * 200]
  }
  const ACTS = {
    // comes up in two times: eyes that look around, then the rest
    enter() {
      after(120, () => {
        T.y = PEEK
        turn(-1)
      })
      after(650, () => turn(1))
      after(1170, () => {
        P.gaze = null
        o.blinkAt = performance.now()
      })
      after(1350, () => {
        T.y = 0
        S.y.v -= 1.1
      })
      return 2100
    },
    // the head goes to one side, as owls do
    curious() {
      const d = Math.random() < 0.5 ? -1 : 1
      T.r = d * 15
      T.x = d * 0.05
      T.y = -0.03
      after(620, () => (o.blinkAt = performance.now()))
      after(1500, () => {
        T.r = -d * 9
        T.x = -d * 0.03
      })
      after(2500, () => {
        T.r = T.x = T.y = 0
      })
      return 3000
    },
    duck() {
      T.y = PEEK
      after(280, () => turn(-1.1, -0.1))
      after(760, () => turn(1.1, -0.1))
      after(1240, () => {
        P.gaze = null
        T.y = 0
        S.y.v -= 0.9
      })
      return 1900
    },
    stretch() {
      T.y = -0.085
      turn(0.2, -1.6)
      after(900, () => {
        P.gaze = null
        T.y = 0
      })
      return 1500
    },
    // no, no, no: the eyes go first and the head follows
    no() {
      ;[-1, 1, -1, 1].forEach((d, i) =>
        after(i * 210, () => {
          turn(d * 1.2, 0.3)
          T.r = d * (9 - i * 1.5)
          T.x = d * (0.06 - i * 0.01)
        })
      )
      after(840, () => {
        T.r = T.x = 0
        P.gaze = null
      })
      return 1500
    },
    joy() {
      T.y = 0.12
      after(130, () => {
        T.y = 0
        S.y.v -= 3.9
        S.r.v += 130
        o.winkAt = performance.now() + 120
      })
      after(620, () => {
        S.y.v -= 2.2
        S.r.v -= 110
      })
      return 1700
    },
    poke() {
      T.y = HID
      S.y.v += 2
      after(520, () => {
        T.y = PEEK
        turn(-1)
      })
      after(1050, () => turn(1))
      after(1500, () => {
        P.gaze = null
        T.y = 0
        S.y.v -= 1
        o.winkAt = performance.now() + 250
      })
      return 2300
    }
  }
  // the second click sends her away until the page loads again
  P.bye = () => {
    if (P.out) return
    P.out = true
    clear()
    if (!P.on) {
      P.gone = true
      svg.style.visibility = 'hidden'
      return
    }
    T.y = PEEK
    turn(0, 0.6)
    after(260, () => {
      T.y = 1
      S.y.v += 1.5
    })
    after(1100, () => {
      P.leave()
      svg.style.visibility = 'hidden'
    })
  }
  P.act = (n, first) => {
    const now = performance.now()
    if (P.out || (P.gone && n !== 'enter')) return
    if (now < P.busy && !first) return
    clear()
    T.y = 0
    P.busy = now + ACTS[n]()
    P.next = P.busy + 3600 + Math.random() * 4200
  }
  P.enter = () => {
    if (P.out) return
    P.gone = false
    S.y.x = T.y = HID
    S.y.v = 0
    P.act('enter', true)
    T.y = HID
    P.on = true
    if (!run) {
      run = true
      last = performance.now()
      requestAnimationFrame(step)
    }
  }
  P.leave = () => {
    P.on = false
    P.gone = true
    clear()
    T.y = HID
  }
  const step = now => {
    if ((!P.on && P.gone) || !P.on) {
      run = false
      return
    }
    const dt = Math.min(0.032, (now - last) / 1000)
    last = now
    w = up.offsetWidth || w
    for (let i = 0; i < ats.length;)
      if (now >= ats[i][0]) ats.splice(i, 1)[0][1]()
      else i++
    if (!P.out && now > P.next && now > P.busy)
      P.act(
        (P.mood ?? ['curious', 'duck', 'curious', 'stretch'])[
          Math.floor(Math.random() * (P.mood?.length ?? 4))
        ]
      )
    if (P.gaze) o.aim = P.gaze
    let gx = 0,
      gy = 0
    if (o.aim) {
      const r = up.getBoundingClientRect()
      gx = Math.max(-1, Math.min(1, (o.aim[0] - r.left - r.width / 2) / 340))
      gy = Math.max(-1, Math.min(1, (o.aim[1] - r.bottom) / 260))
    }
    const n = (dt / 0.008) | 0 || 1,
      h = dt / n
    for (let i = 0; i < n; i++) {
      spring(S.y, T.y + gy * 0.022, 150, 15, h)
      spring(S.r, T.r + gx * 6.5, 105, 12.5, h)
      spring(S.x, T.x + gx * 0.045, 95, 13, h)
    }
    const sy = 1 + Math.max(-0.1, Math.min(0.12, -S.y.v * 0.055)) + Math.sin(now / 760) * 0.009
    svg.style.transform = `translate(${(S.x.x * w).toFixed(2)}px,${(S.y.x * w).toFixed(2)}px) rotate(${S.r.x.toFixed(2)}deg) scale(${(1 / sy).toFixed(4)},${sy.toFixed(4)})`
    requestAnimationFrame(step)
  }
  P.wake = on => {
    if (P.gone) return
    P.on = on
    if (on && !run) {
      run = true
      last = performance.now()
      requestAnimationFrame(step)
    }
  }
  return P
}
