# @athenna/websocket-browser

> Receive and send messages in the channels of an Athenna server, in the browser.

It has no dependencies and about 3 KB. The server is the feature `channels` of
[Athenna for Rust](https://athenna.io).

```shell
npm install @athenna/websocket-browser
```

```js
import { WebSocketClient } from '@athenna/websocket-browser'

const socket = new WebSocketClient()
const order = socket.channel('orders.7')

order.on('paid', data => console.log(data.total))
order.onError(error => console.log(error.status))

await order.request('move', { x: 10 }) // what the method of the server returned

socket.presence('rooms.3').onHere(members => console.log(members))
socket.onReconnect(() => reload()) // what was sent meanwhile is lost
```

With React:

```jsx
import { useChannel } from '@athenna/websocket-browser/react'

useChannel('orders.7', 'paid', data => setTotal(data.total))
```

The guide of the channels is in `crates/websocket/guide/channels.md`.

## Development

The tests talk to the example `channels` of the crate, so build it first:

```shell
cargo build -p athenna-websocket --example channels --features channels,validator
npm install
npm run check && npm test
```
