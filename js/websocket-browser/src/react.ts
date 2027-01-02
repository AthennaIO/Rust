import { createContext, useContext, useEffect, useRef, useState, useSyncExternalStore } from 'react'

import type { Channel, ChannelError, ConnectionStatus, Member } from './index.ts'
import { WebSocketClient } from './index.ts'

const Context = createContext<WebSocketClient | null>(null)

let shared: WebSocketClient | undefined

/** Gives a client of your own to the hooks, as one with a token: `<WebSocketProvider value={client}>`. */
export const WebSocketProvider = Context.Provider

/** The client of the provider, or the one of the page. It only connects in the browser. */
export function useWebSocket(): WebSocketClient {
  return useContext(Context) ?? (shared ??= new WebSocketClient())
}

/** What the hooks of a channel tell about it. */
export interface ChannelState {
  /** If the person is in the channel. */
  isJoined: boolean
  /** Why the server refused the person. */
  error: ChannelError | null
}

/** Receive an event of a private channel while the component is on the page. */
export function useChannel<T = unknown>(
  name: string | null,
  event: string,
  listener: (data: T) => void
): ChannelState {
  const client = useWebSocket()

  return useEvent(name, event, listener, name => client.channel(name))
}

/** Receive an event of a public channel while the component is on the page. */
export function usePublicChannel<T = unknown>(
  name: string | null,
  event: string,
  listener: (data: T) => void
): ChannelState {
  const client = useWebSocket()

  return useEvent(name, event, listener, name => client.public(name))
}

/** Who is in a presence channel, while the component is on the page. */
export function usePresence<T = unknown>(
  name: string | null
): ChannelState & { members: readonly Member<T>[] } {
  const client = useWebSocket()
  const [members, setMembers] = useState<readonly Member<T>[]>([])
  const state = useOpen(
    name,
    name => client.presence<T>(name),
    channel => {
      // The list of another channel does not stay while this one opens.
      setMembers(channel.members)

      return channel.onHere(setMembers)
    }
  )

  return { ...state, members: name === null ? [] : members }
}

/** The status of the connection, as to show that the page is offline. */
export function useConnectionStatus(): ConnectionStatus {
  const client = useWebSocket()

  return useSyncExternalStore(
    change => client.onStatus(change),
    () => client.status,
    () => 'closed'
  )
}

/** Run a function when the connection comes back, as to read the data of the page again. */
export function useReconnect(listener: () => void): void {
  const client = useWebSocket()
  const latest = useLatest(listener)

  useEffect(() => client.onReconnect(() => latest.current()), [client, latest])
}

function useEvent<T>(
  name: string | null,
  event: string,
  listener: (data: T) => void,
  open: (name: string) => Channel
): ChannelState {
  const latest = useLatest(listener)

  return useOpen(name, open, channel => channel.on<T>(event, data => latest.current(data)), event)
}

/** Keep a channel open, and leave it when no other component waits for it. */
function useOpen<C extends Channel>(
  name: string | null,
  open: (name: string) => C,
  listen: (channel: C) => () => void,
  event = ''
): ChannelState {
  const client = useWebSocket()
  const [state, setState] = useState<ChannelState>({ isJoined: false, error: null })

  useEffect(() => {
    if (name === null) {
      return
    }

    const channel = open(name)
    const stops = [
      listen(channel),
      channel.onStatus(status => {
        setState(state => ({
          isJoined: status === 'joined',
          error: status === 'refused' ? state.error : null
        }))
      }),
      channel.onError(error => setState(state => ({ ...state, error })))
    ]

    setState(state => ({ ...state, isJoined: channel.status === 'joined' }))

    return () => {
      stops.forEach(stop => stop())
      // React takes a component out and puts it back, so wait before leaving the channel.
      setTimeout(() => channel.isIdle && channel.leave())
    }
    // `open` and `listen` are new in each render, and only these change what they do.
  }, [client, name, event])

  return state
}

function useLatest<T>(value: T) {
  const latest = useRef(value)

  useEffect(() => {
    latest.current = value
  })

  return latest
}
