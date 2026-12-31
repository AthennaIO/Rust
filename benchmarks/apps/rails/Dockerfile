FROM ruby:4.0-slim AS build
RUN apt-get update && apt-get install -y --no-install-recommends build-essential git libyaml-dev pkg-config
RUN gem install rails --no-document -v '~> 8.1.4' \
  && rails new /app --api --skip-active-record --skip-test --skip-git --skip-docker --skip-kamal --skip-ci --skip-bundle
WORKDIR /app
COPY orders_controller.rb app/controllers/
COPY routes.rb config/
RUN bundle config set --local without 'development test' \
  && bundle config set --local path vendor/bundle \
  && bundle install \
  && bundle exec bootsnap precompile --gemfile app/ lib/ \
  && bundle exec ruby -e 'require "rails"; puts Rails.version' > /version

FROM ruby:4.0-slim
RUN apt-get update && apt-get install -y --no-install-recommends libyaml-0-2 && rm -r /var/lib/apt/lists/*
WORKDIR /app
ENV RAILS_ENV=production RAILS_LOG_LEVEL=fatal SECRET_KEY_BASE=only-for-the-benchmark PORT=8080 \
  BUNDLE_WITHOUT=development:test BUNDLE_PATH=vendor/bundle
COPY --from=build /version /version
COPY --from=build /app /app
CMD ["bin/rails", "server", "-b", "0.0.0.0"]
