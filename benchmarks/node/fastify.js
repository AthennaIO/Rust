// The two routes in Fastify, with its own validation and its fast writer of JSON.
import fastify from "fastify";

const app = fastify();
const params = {
  type: "object",
  properties: { id: { type: "integer" } },
  required: ["id"],
};
const number = { type: "integer" };
const text = { type: "string" };

app.get(
  "/orders/:id",
  {
    schema: {
      params,
      response: {
        200: {
          type: "object",
          properties: { id: number, status: text, total: number },
        },
      },
    },
  },
  async (req) => ({ id: req.params.id, status: "paid", total: 4990 }),
);

app.post(
  "/orders/:id/items",
  {
    schema: {
      params,
      body: {
        type: "object",
        required: ["name", "email", "quantity"],
        properties: {
          name: { type: "string", minLength: 2 },
          email: { type: "string", format: "email" },
          quantity: { type: "integer", minimum: 1 },
        },
      },
      response: {
        201: {
          type: "object",
          properties: {
            order: number,
            name: text,
            email: text,
            quantity: number,
          },
        },
      },
    },
  },
  async (req, reply) =>
    reply.status(201).send({ order: req.params.id, ...req.body }),
);

await app.listen({ port: Number(process.env.PORT), host: "127.0.0.1" });
