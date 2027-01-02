/** What the server says of an error, as the body of a route that failed. */
export interface ErrorBody {
  status?: number
  code?: string
  message?: string
  details?: unknown
}

/** A channel that refused the person, or a message that failed. */
export class ChannelError extends Error {
  /** The status of HTTP, or 0 when the server did not answer. */
  readonly status: number
  /** The code of the error, as `E_CHANNEL_FORBIDDEN`. */
  readonly code: string
  /** More about the error, as each field that is not valid. */
  readonly details: unknown

  constructor(body: ErrorBody) {
    super(body.message ?? 'The channel failed.')
    this.name = 'ChannelError'
    this.status = body.status ?? 0
    this.code = body.code ?? 'E_CHANNEL'
    this.details = body.details
  }
}

/** The error of a message that left without an answer, so nobody knows if it arrived. */
export function lost(message: string): ChannelError {
  return new ChannelError({ code: 'E_CHANNEL_NO_ANSWER', message })
}
