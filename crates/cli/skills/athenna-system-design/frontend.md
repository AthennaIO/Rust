# The screen is slow

Measure on a cheap phone with a slow network. Your computer hides the problem.

## It takes long to show something

- **Too much JavaScript:** load only the code of the page that is open.
- **Large images:** use the size of the screen, in WebP or AVIF, with width and height written. Load the ones below only when the person gets there.
- **Fonts:** serve them from your own domain, and show the text before they arrive.
- **Scripts of others,** as chats and analytics: load them last.
- **Far from the server:** use a CDN for files with a hash in the name, kept for a year.
- **Large texts:** turn on compression in the proxy or in the CDN.

## It seems slow

- **Show the shape of the page** while the data comes, and not an empty screen.
- **Answer a click at once.** For what rarely fails, show the result and undo it if it fails. Not for a payment.
- **Show a long answer as it arrives,** as the text of an AI.

## It is slow while in use

- **A search:** wait until the person stops typing, and cancel the old request.
- **A long list:** draw only what is on the screen.
- **Many requests for one page:** make one route that gives all of it.

## Read more

- `athenna guide vite/vite#browser-cache`
- `athenna guide vite/vite#using-a-cdn`
- `athenna guide vite/vite#server-side-rendering`
- `athenna guide http/responses#cache-headers`
- `athenna guide http/responses#event-streams`
