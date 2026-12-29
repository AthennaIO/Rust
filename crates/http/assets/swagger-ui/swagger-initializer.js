// Starts Swagger UI with the document of the routes. Written for Athenna: the page says
// where the document is, so no script is written inside the page.
window.addEventListener('load', function () {
  var root = document.getElementById('swagger-ui')

  window.ui = SwaggerUIBundle({
    url: root.dataset.url,
    oauth2RedirectUrl: new URL(root.dataset.redirect, window.location.href).href,
    dom_id: '#swagger-ui',
    deepLinking: true,
    presets: [SwaggerUIBundle.presets.apis, SwaggerUIStandalonePreset],
    plugins: [SwaggerUIBundle.plugins.DownloadUrl],
    layout: 'StandaloneLayout',
    validatorUrl: null
  })
})
