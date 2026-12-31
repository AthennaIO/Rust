# The official starter kit for an API, without its sessions, CSRF and authentication, which no
# other application here has. The scripts of the packages only compile the driver of SQLite, not used.
FROM node:24-slim AS build
WORKDIR /src
ADD https://codeload.github.com/adonisjs/starter-kits/tar.gz/refs/heads/main /tmp/kits.tgz
RUN tar xzf /tmp/kits.tgz -C /src --strip-components=2 starter-kits-main/api \
  && sed -i -e '/session_middleware/d' -e '/shield_middleware/d' -e '/auth_middleware/d' start/kernel.ts
COPY routes.ts start/routes.ts
RUN npm install --ignore-scripts \
  && sed -e 's/^NODE_ENV=.*/NODE_ENV=production/' -e 's/^LOG_LEVEL=.*/LOG_LEVEL=silent/' \
    -e 's/^HOST=.*/HOST=0.0.0.0/' -e 's/^PORT=.*/PORT=8080/' .env.example > .env \
  && node ace generate:key \
  && node ace build --ignore-ts-errors \
  && cp .env build/.env \
  && cp package-lock.json build/ \
  && cd build && npm ci --omit=dev --ignore-scripts \
  && node -p "JSON.parse(fs.readFileSync('node_modules/@adonisjs/core/package.json')).version" > /version

FROM node:24-slim
WORKDIR /app
ENV NODE_ENV=production
COPY --from=build /version /version
COPY --from=build /src/build ./
CMD ["node", "bin/server.js"]
