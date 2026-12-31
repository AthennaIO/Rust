// A small scene for each kind of application. They are only SVG and CSS: `home.js` says when
// one is on the screen, and without motion each one is a still drawing that makes sense.
import type { CSSProperties, ReactNode } from 'react'

const nth = (i: number) => ({ '--i': i }) as CSSProperties

function Scene({ children }: { children: ReactNode }) {
  return (
    <svg className="scene" viewBox="0 0 240 124" aria-hidden="true">
      {children}
    </svg>
  )
}

export const Api = () => (
  <Scene>
    <path className="wire" d="M92 62h64" />
    <circle className="fill go" style={{ '--to': '56px' } as CSSProperties} cx="97" cy="62" r="5" />
    <rect className="box" x="16" y="44" width="76" height="36" rx="10" />
    <text x="54" y="66" textAnchor="middle">
      GET /me
    </text>
    <rect className="box" x="156" y="44" width="68" height="36" rx="10" />
    <g className="answer">
      <rect className="good" x="156" y="44" width="68" height="36" rx="10" />
      <text x="190" y="66" textAnchor="middle" style={{ fill: 'var(--bg)' }}>
        200 OK
      </text>
    </g>
  </Scene>
)

export const Terminal = () => (
  <Scene>
    <rect className="box" x="30" y="20" width="180" height="84" rx="12" />
    <path className="wire" d="M30 42h180" strokeWidth="1" />
    {[44, 56, 68].map(x => (
      <circle key={x} className="soft" cx={x} cy="31" r="3.5" />
    ))}
    <text x="44" y="64">
      $
    </text>
    <text className="typed" x="56" y="64">
      app greet Ana
    </text>
    <text className="printed" x="44" y="86" style={{ fill: 'var(--ok)' }}>
      Hello, Ana!
    </text>
  </Scene>
)

export const Serverless = () => (
  <Scene>
    {[...Array(15)].map((_, i) => (
      <g key={i}>
        <rect
          className="soft"
          x={42 + (i % 5) * 33}
          y={18 + Math.floor(i / 5) * 31}
          width="24"
          height="24"
          rx="7"
        />
        <rect
          className={i === 7 ? 'fill' : 'fill grow'}
          style={nth(Math.abs((i % 5) - 2) + Math.abs(Math.floor(i / 5) - 1))}
          x={42 + (i % 5) * 33}
          y={18 + Math.floor(i / 5) * 31}
          width="24"
          height="24"
          rx="7"
        />
      </g>
    ))}
  </Scene>
)

export const Library = () => (
  <Scene>
    <rect className="soft" x="46" y="78" width="78" height="24" rx="7" />
    <g className="take">
      <rect className="fill" x="46" y="50" width="78" height="24" rx="7" />
      <text className="on-fill" x="85" y="66" textAnchor="middle">
        client
      </text>
    </g>
    <rect className="soft" x="46" y="22" width="78" height="24" rx="7" />
    <text x="85" y="94" textAnchor="middle">
      cache
    </text>
    <text x="85" y="38" textAnchor="middle">
      storage
    </text>
  </Scene>
)

export const Worker = () => (
  <Scene>
    <path className="wire" d="M16 80h208" />
    {[0, 1, 2, 3].map(i => (
      <rect
        key={i}
        className="fill job"
        style={nth(i)}
        x={24 + i * 4}
        y="56"
        width="18"
        height="18"
        rx="5"
      />
    ))}
    <rect className="box" x="98" y="30" width="44" height="66" rx="12" />
    <g className="turn">
      <circle className="wire" cx="120" cy="62" r="11" strokeDasharray="7 4.5" />
    </g>
  </Scene>
)

export const Clock = () => (
  <Scene>
    <circle className="box" cx="120" cy="62" r="42" strokeWidth="2" />
    {[...Array(12)].map((_, i) => (
      <path
        key={i}
        className="wire"
        d="M120 26v6"
        transform={`rotate(${i * 30} 120 62)`}
        style={{ transformBox: 'view-box', transformOrigin: '0 0' }}
      />
    ))}
    <path className="hand turn slow" d="M120 62v-18" />
    <path className="hand turn" d="M120 62v-28" style={{ stroke: 'var(--acc)' }} />
    <circle className="fill" cx="120" cy="62" r="4.5" />
    <circle className="warm beat" cx="120" cy="14" r="5" />
  </Scene>
)

export const Tools = () => (
  <Scene>
    {[28, 62, 96].map((y, i) => (
      <path key={y} className="wire flow" style={nth(i)} d={`M82 62C112 62 112 ${y} 146 ${y}`} />
    ))}
    <circle className="fill" cx="60" cy="62" r="23" />
    <text className="on-fill" x="60" y="66" textAnchor="middle">
      agent
    </text>
    {['orders', 'users', 'refund'].map((name, i) => (
      <g key={name}>
        <rect className="box" x="146" y={16 + i * 34} width="66" height="24" rx="8" />
        <text x="179" y={32 + i * 34} textAnchor="middle">
          {name}
        </text>
      </g>
    ))}
  </Scene>
)

const NODES = [
  [120, 24],
  [66, 58],
  [174, 58],
  [40, 100],
  [94, 100],
  [174, 100]
]

export const Graph = () => (
  <Scene>
    <path className="wire" d="M120 24 66 58M120 24l54 34M66 58l-26 42M66 58l28 42M174 58v42" />
    {NODES.map(([x, y], i) => (
      <circle
        key={i}
        className={`node ${i % 3 === 2 ? 'warm' : 'fill'}`}
        style={nth(i)}
        cx={x}
        cy={y}
        r={i ? 9 : 12}
      />
    ))}
  </Scene>
)
