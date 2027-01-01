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

const SAID = [
  ['fill', 46, 34, 38],
  ['soft', 156, 34, 38],
  ['good', 172, 56, 30],
  ['soft', 30, 56, 30]
] as const

export const Realtime = () => (
  <Scene>
    <path className="wire" d="M92 42h56M92 64h56" />
    <circle
      className="fill send"
      style={{ '--to': '46px' } as CSSProperties}
      cx="97"
      cy="42"
      r="4"
    />
    <circle
      className="good send back"
      style={{ '--to': '-46px' } as CSSProperties}
      cx="143"
      cy="64"
      r="4"
    />
    {[22, 148].map(x => (
      <g key={x}>
        <rect className="box" x={x} y="16" width="70" height="92" rx="12" />
        <rect className="soft" x={x + 8} y="90" width="54" height="10" rx="5" />
      </g>
    ))}
    {SAID.map(([color, x, y, width], i) => (
      <rect
        key={i}
        className={`${color} said`}
        style={nth(i)}
        x={x}
        y={y}
        width={width}
        height="15"
        rx="6"
      />
    ))}
  </Scene>
)

const TRACK = 'M120 28h46a34 34 0 0 1 0 68h-92a34 34 0 0 1 0-68z'

export const Loop = () => (
  <Scene>
    <path className="wire" d={TRACK} />
    <path className="comet" d={TRACK} pathLength="100" />
    <circle className="fill think" cx="120" cy="62" r="11" />
    {[
      ['plan', 120, 28],
      ['act', 200, 62],
      ['check', 120, 96],
      ['learn', 40, 62]
    ].map(([name, x, y]) => (
      <g key={name}>
        <rect className="box" x={+x - 25} y={+y - 12} width="50" height="24" rx="8" />
        <text x={x} y={+y + 4} textAnchor="middle">
          {name}
        </text>
      </g>
    ))}
  </Scene>
)

export const Consumer = () => (
  <Scene>
    <clipPath id="log">
      <rect x="21" y="14" width="198" height="28" rx="9" />
    </clipPath>
    <rect className="box" x="20" y="14" width="200" height="28" rx="9" />
    <g clipPath="url(#log)">
      <g className="belt">
        {[...Array(10)].map((_, i) => (
          <rect key={i} className="fill" x={23 + i * 22} y="19" width="18" height="18" rx="5" />
        ))}
      </g>
    </g>
    {['email', 'stock', 'audit'].map((name, i) => (
      <g key={name}>
        <path className="wire" d={`M${52 + i * 68} 42v38`} />
        <circle className="good drop" cx={52 + i * 68} cy="61" r="5" />
        <rect className="box" x={24 + i * 68} y="80" width="56" height="26" rx="8" />
        <text x={52 + i * 68} y="97" textAnchor="middle">
          {name}
        </text>
      </g>
    ))}
  </Scene>
)

export const Rpc = () => (
  <Scene>
    <path className="wire" d="M48 46V26h36M192 46V26h-36" strokeDasharray="3 5" />
    <rect className="soft" x="82" y="14" width="76" height="24" rx="8" />
    <text x="120" y="30" textAnchor="middle">
      pay.proto
    </text>
    <path className="wire flow" d="M84 68h72" />
    <path className="wire flow reply" d="M156 84h-72" />
    {['orders', 'billing'].map((name, i) => (
      <g key={name}>
        <rect className="box" x={14 + i * 142} y="46" width="70" height="60" rx="12" />
        <text x={49 + i * 142} y="80" textAnchor="middle">
          {name}
        </text>
      </g>
    ))}
  </Scene>
)

export const Desktop = () => (
  <Scene>
    <rect className="box" x="70" y="96" width="100" height="20" rx="8" />
    {[0, 1, 2, 3].map(i => (
      <rect
        key={i}
        className={i === 1 ? 'fill dock' : 'soft'}
        x={78 + i * 23}
        y="100"
        width="12"
        height="12"
        rx="4"
      />
    ))}
    <g className="open">
      <rect className="box" x="42" y="10" width="156" height="78" rx="10" />
      <path className="wire" d="M88 10v78" strokeWidth="1" />
      {[52, 61, 70].map(x => (
        <circle key={x} className="soft" cx={x} cy="20" r="3" />
      ))}
      <rect className="fill" x="50" y="32" width="30" height="8" rx="4" />
      <rect className="soft" x="50" y="46" width="30" height="8" rx="4" />
      <rect className="soft" x="50" y="60" width="30" height="8" rx="4" />
      <rect className="soft" x="98" y="20" width="90" height="26" rx="6" />
      {[26, 44, 34, 56, 48].map((_, i, all) => (
        <rect
          key={i}
          className="fill"
          x={100 + i * 18}
          y={80 - all[i] / 2}
          width="11"
          height={all[i] / 2}
          rx="3"
        />
      ))}
    </g>
  </Scene>
)

const PLACES = [
  [92, 44],
  [134, 34],
  [150, 66],
  [108, 76],
  [126, 96]
]

export const Globe = () => (
  <Scene>
    <circle className="box" cx="120" cy="62" r="48" strokeWidth="2" />
    <ellipse className="wire" cx="120" cy="62" rx="22" ry="48" />
    <path className="wire" d="M72 62h96M79 38h82M79 86h82" />
    {PLACES.map(([x, y], i) => (
      <g key={i} style={nth(i)}>
        <circle className="fill ping" cx={x} cy={y} r="5" />
        <circle className="fill" cx={x} cy={y} r="5" />
      </g>
    ))}
  </Scene>
)

export const Bot = () => (
  <Scene>
    <path className="wire" d="M58 42V28" />
    <circle className="warm beat" cx="58" cy="25" r="5" />
    <rect className="fill" x="26" y="42" width="64" height="50" rx="16" />
    {[46, 70].map(x => (
      <circle key={x} className="eye" cx={x} cy="63" r="5" />
    ))}
    <path className="smile" d="M50 77q8 6 16 0" />
    <g className="said" style={nth(0)}>
      <rect className="box" x="132" y="26" width="82" height="28" rx="10" />
      <text x="173" y="44" textAnchor="middle">
        /deploy
      </text>
    </g>
    <g className="said" style={nth(1)}>
      <rect className="good" x="106" y="68" width="82" height="28" rx="10" />
      <text x="147" y="86" textAnchor="middle" style={{ fill: 'var(--bg)' }}>
        It is live
      </text>
    </g>
  </Scene>
)
