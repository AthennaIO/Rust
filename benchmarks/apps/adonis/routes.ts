// The two routes in AdonisJS, with VineJS. The `Dockerfile` adds them to its API starter kit.
import vine from '@vinejs/vine'
import router from '@adonisjs/core/services/router'

const item = vine.create({
  name: vine.string().minLength(2),
  email: vine.string().email(),
  quantity: vine.number().withoutDecimals().min(1)
})

router
  .get('/orders/:id', ({ params }) => ({ id: params.id, status: 'paid', total: 4990 }))
  .where('id', router.matchers.number())

router
  .post('/orders/:id/items', async ({ params, request, response }) => {
    const { name, email, quantity } = await request.validateUsing(item)

    return response.status(201).send({ order: params.id, name, email, quantity })
  })
  .where('id', router.matchers.number())
