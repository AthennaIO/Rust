# Work in the background

## When to take it out of the request

- **Do:** when it takes more than about a second, or when the person does not need the result to go on, as an email, a report or a video. Save the work, answer 202, and do it after.
- **Not when:** it is fast, or the person needs the result now. A queue makes errors harder to see.

`tokio::spawn` is not a queue: what it was doing is lost when the program stops.

## Today, before the queue of Athenna is ready

Use a table `jobs` and a command that runs all the time. It takes the next job like this, so two workers never take the same one:

```sql
UPDATE jobs SET status = 'running', locked_until = now() + interval '5 minutes'
WHERE id = (
    SELECT id FROM jobs
    WHERE run_at <= now()
      AND (status = 'pending' OR (status = 'running' AND locked_until < now()))
    ORDER BY run_at
    FOR UPDATE SKIP LOCKED
    LIMIT 1
)
RETURNING id, kind, payload;
```

A job whose worker died runs again when `locked_until` passes. So that time is longer than the limit of the job.

## Every job

- **May run twice.** Write it so the second time changes nothing.
- **Carries ids, and not data.** Read the row again when it runs: it may have changed.
- **Has a time limit,** so one that hangs does not stop the others.
- **Has a maximum of tries,** and waits more each time.
- **Ends somewhere.** After the last try it goes to "failed", somebody is told, and it can run again by hand.
- **A kind that the worker does not know is an error.** Never confirm it: it would be lost.

## When there are many

- **Small ones wait for large ones:** give the large ones their own queue.
- **More arrive than leave:** watch the age of the oldest one. Then add workers, or refuse new work with 429.
- **The order matters:** one line for each customer or order, and not one for everybody.
- **Several steps in several services:** each step has one that undoes it. This is called a saga.

## Read more

- `athenna guide artisan/console#writing-commands`
- `athenna guide database/database#database-transactions`
