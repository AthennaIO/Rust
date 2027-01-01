#!/bin/sh
# Builds the image of each framework, as it runs in production. `DOCKER` is the command of Docker.
set -eu

cd "$(dirname "$0")"
docker=${DOCKER:-docker}

build() {
  name=$1
  shift
  echo "$name"
  $docker build -q -t "athenna-bench/$name" "$@"
}

build tools "$PWD/tools"
build athenna -f "$PWD/athenna/Dockerfile" "$PWD/.."

for app in gin aspnet spring fastify adonis django rails axum laravel laravel-rust; do
  build "$app" "$PWD/apps/$app"
done
