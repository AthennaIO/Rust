FROM node:24-slim
WORKDIR /app
ENV NODE_ENV=production PORT=8080
COPY package.json app.js ./
RUN npm install --omit=dev \
  && node -p "require('./node_modules/fastify/package.json').version" > /version
CMD ["node", "app.js"]
