---
name: athenna-human-in-the-loop
description: Use before you choose for the business or do something hard to undo, such as a price, a fee, a limit, who may do something, deleting data, charging or sending a message to a customer. Says when to go on alone, when to stop and ask, and how to ask.
---

# When to stop and ask a person

Code can be right and still do what the business does not want.

## 1. Look for the answer first

Search `docs/business/`, then the tests, then the code.

- **Found:** follow it, and do not ask again.
- **Two answers that disagree:** show both, with their files, and ask which one is right.

## 2. How much does a mistake cost?

| The choice | What to do |
| --- | --- |
| Is small and easy to undo, as the order of a list | Choose the simplest, and say it at the end |
| Is technical, and the project already has a way | Follow the project |
| Is about money, data, permission, deleting or a message to a customer | Stop and ask |
| Acts on something real now: runs a migration, deletes, charges, sends, deploys | Stop and ask, even when the code is right |

When you are not sure which row it is, stop and ask. A yes to one action is not a yes to the next one.

## 3. Ask one thing at a time

Write for somebody who does not read code. Give 2 or 3 options, what each one does in a real case, and the one you recommend.

> A customer cancels one hour before. What do we charge?
>
> 1. **Nothing.** Simple, but the time stays empty and nobody pays.
> 2. **Half of the price (recommended).** An order of $ 100 costs $ 50.
> 3. **Everything.** An order of $ 100 costs $ 100.

Use the tool for questions, when you have one. Before something that cannot be undone, say exactly what will happen and to how many: "This deletes 1,240 orders of 2024".

## 4. After the answer

Write the code and its test, and update the docs yourself, in the same change. Do not ask the person to write anything. See the skill `athenna-project-docs`.

## When nobody can answer now

Do the rest of the task. In the part that is missing, keep what does not charge, delete, send or show anything. List it at the end as an open question, and do not say that the task is complete.
