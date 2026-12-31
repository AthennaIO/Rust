// The two routes in Express, with Zod.
import express from "express";
import { z } from "zod";

const app = express();
const Item = z.object({
  name: z.string().min(2),
  email: z.email(),
  quantity: z.int().min(1),
});

app.use(express.json());

app.get("/orders/:id", (req, res) => {
  const id = Number(req.params.id);

  if (!Number.isInteger(id))
    return res.status(404).json({ message: "Not found" });

  res.json({ id, status: "paid", total: 4990 });
});

app.post("/orders/:id/items", (req, res) => {
  const id = Number(req.params.id);
  const item = Item.safeParse(req.body);

  if (!Number.isInteger(id))
    return res.status(404).json({ message: "Not found" });
  if (!item.success)
    return res.status(422).json({ details: item.error.issues });

  res.status(201).json({ order: id, ...item.data });
});

app.listen(process.env.PORT, "127.0.0.1");
