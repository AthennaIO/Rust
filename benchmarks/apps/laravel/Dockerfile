FROM composer:2 AS app
RUN composer create-project laravel/laravel /app --no-dev --prefer-dist --no-interaction
WORKDIR /app
COPY api.php routes/api.php
RUN sed -i "s#web: __DIR__.'/../routes/web.php',#&\n        api: __DIR__.'/../routes/api.php', apiPrefix: '',#" bootstrap/app.php \
  && sed -i -e 's/^APP_ENV=.*/APP_ENV=production/' -e 's/^APP_DEBUG=.*/APP_DEBUG=false/' -e 's/^LOG_LEVEL=.*/LOG_LEVEL=error/' .env \
  && composer show laravel/framework --format=json | php -r 'echo ltrim(json_decode(stream_get_contents(STDIN))->versions[0], "v");' > /version

FROM php:8.5-fpm
RUN apt-get update && apt-get install -y --no-install-recommends nginx && rm -r /var/lib/apt/lists/*
COPY php.ini $PHP_INI_DIR/conf.d/zz-app.ini
COPY nginx.conf /etc/nginx/nginx.conf
COPY --from=app /version /version
COPY --from=app --chown=www-data /app /app
WORKDIR /app
RUN cp $PHP_INI_DIR/php.ini-production $PHP_INI_DIR/php.ini \
  && sed -i 's#^access.log = .*#access.log = /dev/null#' /usr/local/etc/php-fpm.d/docker.conf \
  && php artisan optimize && chown -R www-data storage bootstrap/cache
CMD ["sh", "-c", "php-fpm -D && exec nginx"]
