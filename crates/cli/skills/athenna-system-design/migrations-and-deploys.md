# Migrations and deploys

During a deploy, the old and the new version run at the same time, with the same database.

## Change a table without stopping

Never rename or remove in one step. Do it in three deploys:

1. **Add** the new column, which may be empty. Write in both.
2. **Copy** the old rows, in small groups, and read from the new one.
3. **Remove** the old column, when no version uses it.

- **An index on a large table:** `CREATE INDEX CONCURRENTLY`, outside of a transaction. The normal one stops the writes.
- **A unique index:** first look for the repeated rows, and decide what to do with them.
- **A new default:** it does not change the rows that exist.
- **A lock that waits:** set a `lock_timeout`, so the migration gives up and the application goes on.
- **Deleting data is a rule of the business:** use the skill `athenna-human-in-the-loop`.

## The deploy stops work in the middle

- **Do:** let the program finish on its own. Its time to stop is shorter than the one that the platform waits before it kills it.
- **Do:** write long work so it can go on from where it stopped.

## The new version does not start

- **Do:** check the configuration when the program starts, and fail with the name of what is missing.
- **Do:** have a route that says if it is ready, and give it more time than the program takes to start.

## A screen stays open from before

- **Do:** keep the old files of the front end for some days, and the old route for the clients that still call it.

## Go back

- **Do:** before the deploy, know how to go back. The code goes back in a minute. A removed column does not.

## Read more

- `athenna guide core/deployment#stopping-gracefully`
- `athenna guide config/configuration#checking-the-configuration`
- `athenna guide core/lifecycle`
