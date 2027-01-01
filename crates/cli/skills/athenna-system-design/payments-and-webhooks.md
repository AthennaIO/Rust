# Payments and webhooks

## Receive a webhook

1. Check the signature on the raw body, before you read it.
2. Save the event, with its id as a unique index.
3. Answer 200 at once.
4. Do the work after, in the background.

A webhook may arrive twice, late, out of order, or never. So:

- **Twice:** the unique index ignores it.
- **Out of order:** do not trust the status inside it. Ask the provider for the status now.
- **Never:** each hour, ask the provider about what is still pending. A webhook is a hint, and not the truth.
- **Very old:** refuse one older than a few days, so a replay does not send messages again.
- **With many items inside:** handle all of them, each one with its own error.

## Charge somebody

- **Save the order first, as pending.** Then call the provider with your id of the order. If the program stops in the middle, your id finds the charge.
- **Send the same key of idempotency when you try again.** A new key is a new charge.
- **A time limit is not a refusal.** You do not know if it charged. Ask the provider before you try again.
- **A status that you do not know is pending.** Never read it as paid, and never as cancelled.
- **Cancel in the provider first,** then here. The opposite charges somebody who is already cancelled.
- **Keep money in whole cents,** in an integer. Never in a `f64`.

## Tell the customer

- **Do:** send it after the commit, with `Database::after_commit()`. Before it, a failure leaves a message about an order that does not exist.
- **When it must never be lost:** save the message in a table, in the same transaction, and have a task that sends what is there. This is called an outbox.

What to charge, when to return the money and what to say are rules of the business: use the skill `athenna-human-in-the-loop`.

## Read more

- `athenna guide http/requests#the-raw-body`
- `athenna guide crypt/encryption#signatures-of-other-services`
- `athenna guide database/database#after-the-commit`
- `athenna guide common/http-client#retries`
