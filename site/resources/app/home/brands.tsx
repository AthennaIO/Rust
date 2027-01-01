// The companies where Athenna has been used, in the order of the page. Each one allowed its
// name here: ask before adding another one.
const LOGOS = import.meta.glob<string>('../brands/*.svg', {
  eager: true,
  import: 'default',
  query: '?raw'
})

type Brand = {
  name: string
  logo?: string
  image?: string
  text?: string
  font?: string
}

// In `brands/`, the class `tint` is on what has color in the official logo: it shows under the
// pointer. The others are of one color, or wait for their official one.
const BRANDS: Brand[] = [
  { name: 'OneTik', image: 'onetik.webp', text: 'OneTik' },
  { name: 'Cloudflare', logo: 'cloudflare' },
  { name: 'Wedofi', logo: 'wedofi' },
  { name: 'Zap API', image: 'zapapi.webp', text: 'Zap API', font: 'inter' },
  { name: 'Zenvia', logo: 'zenvia' },
  { name: 'Arena', logo: 'arena' },
  { name: 'myAvatar', logo: 'myavatar' },
  { name: 'Agrovence', logo: 'agrovence' },
  { name: 'Semantix', logo: 'semantix' },
  { name: 'Reflaunt', logo: 'reflaunt' },
  { name: 'Wedopay', logo: 'wedopay' },
  { name: 'LinkApi', logo: 'linkapi' },
  { name: 'dente.ai', text: 'dente.ai', font: 'inter' },
  { name: 'Blocksands', logo: 'blocksands', text: 'BlockSands' },
  { name: 'Boi Ouro', logo: 'boi-ouro', text: 'Boi Ouro', font: 'fred' },
  { name: 'Smart Consulting', logo: 'smart-consulting' },
  { name: 'Wedonews', logo: 'wedonews' },
  { name: 'BraPay', logo: 'brapay' },
  { name: '¿Sí o No?', text: '¿Sí o No?', font: 'outf' },
  { name: 'Arena Rank', logo: 'arena-rank' },
  { name: 'Make.pro', logo: 'make-pro' }
]

export function Brands() {
  return (
    <section className="used" aria-label="Companies where Athenna has been used">
      <div className="belt">
        <p>
          Companies where <br />
          Athenna has been used
        </p>
        <div className="roll">
          <ul>
            {BRANDS.map(({ name, logo, image, text, font }) => (
              <li key={name} aria-label={name}>
                {image && <img src={`/public/images/${image}`} alt="" width="34" height="34" />}
                {logo && (
                  <span
                    className="logo"
                    dangerouslySetInnerHTML={{ __html: LOGOS[`../brands/${logo}.svg`] }}
                  />
                )}
                {text && <b className={font}>{text}</b>}
              </li>
            ))}
          </ul>
        </div>
      </div>
    </section>
  )
}
