//! The fairing, the routes and the request guard in Rocket apps, dispatched by Rocket's local client and served on
//! 127.0.0.1, on the stand-in API.

mod common;

use std::time::Duration;

use common::{App, StandIn, check_app, mine, visit};
use rocket::{Build, Rocket, State, error::ErrorKind, figment::Figment};
use rocket_datacircle::{Config, Datacircle};

/// An app whose fairing reads the stand-in's address and a 2 s timeout from Rocket's configuration: the stand-in's
/// slow answer takes 5.
fn app(stand_in: &StandIn) -> Rocket<Build> {
    let figment = rocket::Config::figment()
        .merge(("log_level", "off"))
        .merge(("datacircle.base_url", stand_in.base.as_str()))
        .merge(("datacircle.timeout", 2));
    rocket::custom(figment)
        .attach(Datacircle::fairing())
        .mount("/", rocket::routes![mine])
        .mount("/datacircle", rocket_datacircle::routes())
}

fn quiet() -> Figment {
    rocket::Config::figment().merge(("log_level", "off"))
}

#[tokio::test]
async fn local_client() {
    let stand_in = StandIn::start().await;
    check_app(&App::local(app(&stand_in)).await, &stand_in).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn served() {
    let stand_in = StandIn::start().await;
    check_app(&App::served(app(&stand_in)).await, &stand_in).await;
}

/// A handler of the app's own that takes the client as `&State<Datacircle>`.
#[rocket::get("/state")]
async fn state(datacircle: &State<Datacircle>) -> Result<String, rocket_datacircle::Error> {
    Ok(datacircle.list_apis().await?.len().to_string())
}

/// A client the app manages itself is the one the fairing keeps and the guard takes, as `&State<Datacircle>` too.
#[tokio::test]
async fn a_client_of_the_app() {
    for fairing in [true, false] {
        let stand_in = StandIn::start().await;
        let mut rocket = rocket::custom(quiet())
            .manage(
                Datacircle::builder()
                    .base_url(stand_in.base.clone())
                    .timeout(Duration::from_secs(2))
                    .build(),
            )
            .mount("/", rocket::routes![mine, state])
            .mount("/datacircle", rocket_datacircle::routes());
        if fairing {
            rocket = rocket.attach(Datacircle::fairing());
        }
        let app = App::local(rocket).await;
        check_app(&app, &stand_in).await;
        assert_eq!(visit(&app, "GET", "/state").await.body, "2");
    }
}

/// With no `datacircle` table, the fairing's client calls the API's own address, with no timeout.
#[tokio::test]
async fn no_settings() {
    let rocket = rocket::custom(quiet()).attach(Datacircle::fairing());
    let rocket = rocket.ignite().await.unwrap();
    let client = format!("{:?}", rocket.state::<Datacircle>().unwrap());
    for part in [r#"Domain("api.datacircle.dev")"#, r#"path: "/v1""#, "timeout: None"] {
        assert!(client.contains(part), "{client}");
    }
}

/// Settings the fairing can't read stop the launch.
#[tokio::test]
async fn bad_settings() {
    for (key, value) in [
        ("datacircle.base_url", rocket::figment::value::Value::from("not a url")),
        ("datacircle.timeout", (-1).into()),
        ("datacircle.timeout", 0.into()),
        ("datacircle.timeout", "soon".into()),
        ("datacircle.time_out", 20.into()),
    ] {
        let rocket = rocket::custom(quiet().merge((key, value.clone())))
            .attach(Datacircle::fairing())
            .mount("/datacircle", rocket_datacircle::routes());
        let error = rocket.ignite().await.unwrap_err();
        assert!(
            matches!(error.kind(), ErrorKind::FailedFairings(_)),
            "{key} = {value:?}: {error}"
        );
    }
    let config: Config = quiet()
        .merge(("datacircle.timeout", 1.5))
        .extract_inner("datacircle")
        .unwrap();
    assert_eq!(config.timeout, Some(1.5));
}

/// Routes or a handler taking the client with no client managed stop the launch.
#[tokio::test]
async fn no_client() {
    for rocket in [
        rocket::custom(quiet()).mount("/datacircle", rocket_datacircle::routes()),
        rocket::custom(quiet()).mount("/", rocket::routes![mine]),
    ] {
        let error = rocket.launch().await.unwrap_err();
        assert!(matches!(error.kind(), ErrorKind::SentinelAborts(_)), "{error}");
    }
}
