# Dates and monitoring

## A day is wrong

- **A moment is not a day.** When it happened is a moment, in UTC: `timestamptz`. A birthday or a due date is a day, without a time: `date`.
- **"Today" depends on where.** Use the time zone of the customer or of the company, kept with its data. Never the one of the server or of the browser by accident.
- **Turn the day into two moments** to filter: from the start of the day, and before the start of the next.
- **A day is not 24 hours,** where the clock changes.

## It failed, and nobody knew

- **Do:** never ignore an error without writing why.
- **Do:** count what worked and what failed. "Done" with zero items is a failure.
- **Do:** log it once, where it is handled, with the ids that find it. Not in each layer.
- **Never log** passwords, tokens, cards or the data of a person.

## Know that it is slow before the customer

- **Measure** the slow ones, as the 95th of 100, and not the average.
- **Warn** about what the customer feels: errors, time, age of the oldest job. Not the processor.
- **Give each request an id,** and send it in the calls that it makes.

## Development talks to a real customer

- **Do:** outside of production, send emails and messages only to a list of addresses of the team. Check it where the message leaves, so no code goes around it.

## Read more

- `athenna guide logger/logging#contextual-information`
- `athenna guide logger/logging#hiding-values`
- `athenna guide http/server#the-request-id`
- `athenna guide http/server#the-request-log`
- `athenna guide common/secrets`
