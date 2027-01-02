import assert from 'node:assert/strict'
import { after, afterEach, before, test } from 'node:test'

import { ChannelError, WebSocketClient, type Member } from '../src/index.ts'
import { Server, until } from './server.ts'

const server = new Server(39_101)
const clients: WebSocketClient[] = []

before(() => server.start())
after(() => server.stop())
afterEach(() => clients.splice(0).forEach(client => client.close()))

function connect(user?: string) {
  const headers = () =>
    user ? { Authorization: `Bearer ${user}` } : ({} as Record<string, string>)
  const client = new WebSocketClient({ url: server.url, headers })

  clients.push(client)

  return client
}

test('receives the events of its channels, and not the ones it caused', async () => {
  const ana = connect('ana')
  const order = ana.channel('orders.7')
  const news = ana.public('news')
  const received: unknown[] = []

  order.on('paid', data => received.push(data))
  news.on('rain', data => received.push(data))
  assert.equal(ana.channel('orders.7'), order)
  assert.throws(() => ana.public('orders.7'), /already open as private/)
  await until(() => order.status === 'joined' && news.status === 'joined')

  await server.send('orders.7', 'paid', { total: 42 })
  await server.send('orders.7', 'paid', { total: 1 }, ana.id)
  await server.send('orders.8', 'paid', { total: 2 })
  await server.send('news', 'rain', { city: 'Lima' })
  await until(() => received.length === 2)
  assert.deepEqual(received, [{ total: 42 }, { city: 'Lima' }])
})

test('knows that the server refused the person', async () => {
  const errors: ChannelError[] = []
  const guest = connect().channel('orders.7')
  const ana = connect('ana').channel('orders.100')
  const unknown = connect('ana').channel('nothing.1')

  for (const channel of [guest, ana, unknown]) {
    channel.onError(error => errors.push(error))
  }

  await until(() => errors.length === 3)
  assert.deepEqual(errors.map(error => error.status).sort(), [401, 403, 404])
  assert.equal(ana.status, 'refused')
  await assert.rejects(ana.request('move', { x: 1 }), { code: 'E_CHANNEL_FORBIDDEN' })

  // Who comes late knows it too.
  let late: ChannelError | undefined

  ana.onError(error => (late = error))
  assert.equal(late?.status, 403)
})

test('sends a message to the server and waits for the answer', async () => {
  const ana = connect('ana').channel('orders.7')
  const lima = connect('lima').channel('orders.7')
  const moves: unknown[] = []
  const errors: ChannelError[] = []

  lima.on('moved', data => moves.push(data))
  ana.onError(error => errors.push(error))
  assert.equal(ana.send('move', { x: 1 }), false, 'nobody is in the channel yet')
  await until(() => lima.status === 'joined')

  assert.deepEqual(await ana.request('move', { x: 10 }), { order: 7, x: 10 })
  await assert.rejects(ana.request('move', { x: 101 }), (error: ChannelError) => {
    assert.equal(error.status, 422)
    assert.equal((error.details as { field: string }[])[0]?.field, 'x')
    return true
  })
  assert.equal(ana.send('move', { x: 20 }), true)
  assert.equal(ana.send('move', { x: 102 }), true)
  await until(() => moves.length === 2 && errors.length === 1)
  assert.deepEqual(moves, [{ x: 10 }, { x: 20 }])
  assert.equal(errors[0]?.status, 422)
})

test('whispers to the other browsers', async () => {
  const ana = connect('ana').channel('orders.7')
  const lima = connect('lima').channel('orders.7')
  const heard: unknown[] = []

  lima.onWhisper('typing', data => heard.push(data))
  ana.onWhisper('typing', () => assert.fail('it came back'))
  await until(() => ana.status === 'joined' && lima.status === 'joined')
  ana.whisper('typing', 'yes')
  await until(() => heard.length === 1)
  assert.deepEqual(heard, ['yes'])
})

test('shows who is in a presence channel', async () => {
  const room = connect('ana').presence<{ name: string }>('rooms.3')
  const joined: string[] = []
  const left: string[] = []
  let here: readonly Member<{ name: string }>[] = []

  room.onHere(members => (here = members))
  room.onJoin(member => joined.push(member.info.name))
  room.onLeave(member => left.push(member.id))
  await until(() => here.length === 1)

  const lima = connect('lima')
  const other = lima.presence('rooms.3')

  await until(() => here.length === 2)
  assert.deepEqual(other.members.map(each => each.id).sort(), ['ana', 'lima'])
  other.leave()
  assert.equal(lima.status, 'closed', 'the last channel closes the connection')
  await until(() => left.length === 1)
  assert.deepEqual([joined, left, here.map(each => each.id)], [['lima'], ['lima'], ['ana']])
})

for (const signal of ['SIGINT', 'SIGKILL'] as const) {
  test(`comes back to its channels after the server stops with ${signal}`, async () => {
    const other = new Server(signal === 'SIGINT' ? 39_102 : 39_103)

    await other.start()

    try {
      const client = new WebSocketClient({
        url: other.url,
        headers: async () => ({ Authorization: 'Bearer ana' })
      })

      clients.push(client)

      const order = client.channel('orders.7')
      const room = client.presence('rooms.3')
      const received: unknown[] = []
      let reconnects = 0

      order.on('paid', data => received.push(data))
      client.onReconnect(() => reconnects++)
      await until(() => order.status === 'joined' && room.members.length === 1)

      const first = client.id

      await other.stop(signal)
      await until(() => client.status === 'reconnecting')
      assert.equal(order.status, 'joining')
      await other.start()
      await until(() => order.status === 'joined' && room.status === 'joined', 'the channels')
      assert.notEqual(client.id, first)
      assert.equal(reconnects, 1)
      await other.send('orders.7', 'paid', { total: 42 })
      await until(() => received.length === 1)
    } finally {
      clients.forEach(client => client.close())
      await other.stop()
    }
  })
}

test('comes back after a disconnect, unless the person lost the access', async () => {
  const ana = connect('ana')
  const blocked = connect('blocked')
  const errors: ChannelError[] = []
  const order = ana.channel('orders.7')
  const other = blocked.channel('orders.7')
  let times = 0

  ana.onReconnect(() => times++)
  other.onError(error => errors.push(error))
  await until(() => order.status === 'joined' && other.status === 'joined')

  const before = ana.id

  await server.disconnect('ana')
  await server.disconnect('blocked')
  await until(() => times === 1 && order.status === 'joined')
  assert.notEqual(ana.id, before)
  await until(() => other.status === 'refused')
  assert.equal(errors[0]?.status, 401)
})
