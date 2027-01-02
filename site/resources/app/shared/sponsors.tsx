import { SPONSOR } from './links'

type Sponsor = { name: string; url: string; image: string; font?: string }

const DIAMOND: Sponsor[] = [
  { name: 'OneTik', url: 'https://onetik.io', image: 'onetik.webp' },
  { name: 'Zap API', url: 'https://zapapi.io', image: 'zapapi.webp', font: 'inter' }
]

const COMPANY: Sponsor[] = []

function Logos({ of }: { of: Sponsor[] }) {
  return of.map(({ name, url, image, font }) => (
    <a key={name} href={url} rel="sponsored">
      <img src={`/public/images/${image}`} alt="" width="38" height="38" />
      <span className={font}>{name}</span>
    </a>
  ))
}

export function Sponsors({ company = false }: { company?: boolean }) {
  return (
    <div className="spon">
      <p className="tier">Diamond</p>
      <div>
        <Logos of={DIAMOND} />
      </div>
      {company && COMPANY.length > 0 && (
        <>
          <p className="tier">Company</p>
          <div className="company">
            <Logos of={COMPANY} />
          </div>
        </>
      )}
      <a className="join" href={SPONSOR}>
        Become a sponsor
      </a>
    </div>
  )
}
