#!/bin/sh
# Builds the applications that `run.mjs` measures, as each one runs in production.
set -eu

cd "$(dirname "$0")"
mkdir -p build
cargo build --release -p bench
npm install --prefix node

# AdonisJS has no single file: this is its official starter kit for an API. Its sessions,
# CSRF and authentication are taken out, because no other application here has them.
if [ ! -d build/adonis ]; then
  curl -fsSL https://codeload.github.com/adonisjs/starter-kits/tar.gz/refs/heads/main | tar xz -C build
  mv build/starter-kits-main/api build/adonis
  rm -r build/starter-kits-main
fi

cd build/adonis
sed -i.bak -e '/session_middleware/d' -e '/shield_middleware/d' -e '/auth_middleware/d' start/kernel.ts

cat > start/routes.ts <<'ROUTES'
import vine from '@vinejs/vine'
import router from '@adonisjs/core/services/router'
ROUTES
cat ../../node/adonis.ts >> start/routes.ts

npm install
sed -e 's/^NODE_ENV=.*/NODE_ENV=production/' -e 's/^LOG_LEVEL=.*/LOG_LEVEL=silent/' \
  -e 's/^HOST=.*/HOST=127.0.0.1/' .env.example > .env
node ace generate:key
node ace build --ignore-ts-errors
cp .env build/.env
ln -sfn ../node_modules build/node_modules
