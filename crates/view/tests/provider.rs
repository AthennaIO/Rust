//! The provider of the views: it reads the configuration `view` when the application starts.

use athenna_config::Config;
use athenna_ioc::prelude::*;
use athenna_view::ViewProvider;
use athenna_view::prelude::*;
use serde_json::json;

#[allow(clippy::unwrap_used)]
fn config() {
    Config::set("view.disk", "tests/views").unwrap();
    Config::set("view.named_disks.admin", "tests/views/admin").unwrap();
    Config::set("view.properties.app_name", "Athenna").unwrap();
    Config::set(
        "view.components.copyright",
        "tests/views/components/copyright.edge",
    )
    .unwrap();
}

#[tokio::test]
async fn mounts_the_default_disk_of_the_config() {
    config();
    ViewProvider.register().await.unwrap();

    assert!(View::has_view_disk("default"));
    assert!(View::has_view_disk("admin/list_users"));
}

#[tokio::test]
async fn mounts_the_named_disks_of_the_config() {
    config();
    ViewProvider.register().await.unwrap();

    assert!(View::has_view_disk("admin"));
    assert!(View::has_view_disk("admin::list_users"));
}

#[tokio::test]
async fn gives_the_properties_of_the_config_to_every_template() {
    config();
    ViewProvider.register().await.unwrap();

    assert_eq!(
        View::render_raw("{{ app_name }}", ()).sync().unwrap(),
        "Athenna"
    );
    assert_eq!(
        View::render_raw("{{ missing }}", ()).sync().unwrap(),
        "undefined"
    );
}

#[tokio::test]
async fn reads_the_components_of_the_config() {
    config();
    ViewProvider.register().await.unwrap();

    assert!(View::has_component("copyright"));
}

#[tokio::test]
async fn a_component_whose_file_is_missing_stops_the_boot() {
    config();
    Config::set(
        "view.components.button",
        "tests/views/components/button.edge",
    )
    .unwrap();

    let error = ViewProvider.register().await.unwrap_err();

    assert_eq!(error.code, "E_VIEW_READ");
    // The other components are read anyway.
    assert!(View::has_component("copyright"));
}

#[test]
fn works_without_the_provider() {
    config();

    assert_eq!(
        View::render_raw("{{ app_name }}", ()).sync().unwrap(),
        "Athenna"
    );
    assert!(View::has_component("copyright"));
}

#[tokio::test]
async fn keeps_what_the_application_created_before() {
    View::add_function("asset", |path: String| format!("/assets/{path}"));
    View::create_template("greeting", "Hello, {{ name }}");
    config();
    ViewProvider.register().await.unwrap();

    let html = View::render_raw("{{ asset('app.css') }} {{ app_name }}", ())
        .sync()
        .unwrap();

    assert_eq!(html, "/assets/app.css Athenna");
    assert!(View::has_template("greeting"));
}

#[tokio::test]
async fn refuses_properties_nested_too_deep() {
    let mut deep = json!("leaf");

    for _ in 0..129 {
        deep = json!([deep]);
    }

    config();
    Config::set("view.properties.deep", deep).unwrap();
    Config::set("view.properties.year", 2026).unwrap();

    let error = ViewProvider.register().await.unwrap_err();

    assert_eq!(
        error.to_string(),
        "the data of a view has the property `deep` nested more than 128 levels deep"
    );
    assert_eq!(
        View::render_raw("{{ year }} {{ deep }}", ())
            .sync()
            .unwrap(),
        "2026 undefined"
    );
}
