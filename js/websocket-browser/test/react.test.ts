import assert from 'node:assert/strict'
import { after, before, test } from 'node:test'

import { Window } from 'happy-dom'
import { act, createElement, StrictMode, useState } from 'react'
import { renderToString } from 'react-dom/server'

import { WebSocketClient } from '../src/index.ts'
import {
  useChannel,
  useConnectionStatus,
  usePresence,
  useReconnect,
  WebSocketProvider
} from '../src/react.ts'
import { Server, until } from './server.ts'

const server = new Server(39_105)

before(() => server.start())
const client = new WebSocketClient({
  url: server.url,
  headers: () => ({ Authorization: 'Bearer ana' })
})

after(() => {
  client.close()

  return server.stop()
})

interface Order {
  total: number
}

test('the hooks follow the component', async () => {
  const window = new Window()

  Object.assign(globalThis, { document: window.document, IS_REACT_ACT_ENVIRONMENT: true })
  Object.defineProperty(globalThis, 'window', { value: window, configurable: true })

  const { createRoot } = await import('react-dom/client')
  let show: (order: string | null) => void = () => {}

  function Page() {
    const [id, setId] = useState<string | null>('7')
    const [total, setTotal] = useState(0)
    const order = useChannel<Order>(id && `orders.${id}`, 'paid', data =>
      setTotal(total + data.total)
    )
    const room = usePresence('rooms.3')
    const status = useConnectionStatus()

    useReconnect(() => {})
    show = setId

    const { isJoined, error } = order

    return JSON.stringify({ isJoined, error: error?.status, total, status, here: room.members })
  }

  const page = createElement(
    StrictMode,
    null,
    createElement(WebSocketProvider, { value: client }, createElement(Page))
  )
  const shown = () => JSON.parse(root.textContent!)
  // React draws when each `act` ends, so the wait has many short ones.
  const settle = async (check: () => boolean, what: string) => {
    for (let tries = 0; !check(); tries++) {
      assert.ok(tries < 500, `waited too long for ${what}`)
      await act(() => new Promise<void>(resolve => setTimeout(resolve, 10)))
    }
  }

  // The server of the page renders it without a connection.
  assert.match(renderToString(page), /closed/)
  assert.equal(client.status, 'closed')

  const root = window.document.createElement('div') as unknown as HTMLElement
  const app = createRoot(root)

  await act(async () => app.render(page))
  await settle(() => client.channel('orders.7').status === 'joined', 'the order')
  await settle(() => shown().here.length === 1, 'the room')
  assert.equal(shown().isJoined, true)
  assert.equal(shown().status, 'connected')

  // The function of the last render receives it, so the sum is right.
  await act(async () => {
    await server.send('orders.7', 'paid', { total: 40 })
  })
  await settle(() => shown().total === 40, 'the first event')
  await act(async () => {
    await server.send('orders.7', 'paid', { total: 2 })
  })
  await settle(() => shown().total === 42, 'the second event')

  const first = client.channel('orders.7')

  await act(async () => show('100'))
  await settle(() => shown().error === 403, 'the refusal')
  assert.equal(first.status, 'left')
  assert.equal(shown().isJoined, false)

  await act(async () => app.unmount())
  await until(() => client.status === 'closed', 'the connection to close')
})
