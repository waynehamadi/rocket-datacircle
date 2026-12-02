//! Rocket's side: the fairing that manages the client, the request guard that takes it and the error's responder.

use std::{io::Cursor, time::Duration};

use rocket::{
    Build, Ignite, Request, Rocket, Sentinel,
    fairing::{AdHoc, Fairing},
    http::{ContentType, Status},
    request::{self, FromRequest, Outcome},
    response::{self, Responder, Response},
};
use serde::Deserialize;

use crate::{Datacircle, Error, Url};

/// The client's settings, read by [`Datacircle::fairing()`] from the `datacircle` table of Rocket's configuration, as
/// `Rocket.toml`'s:
///
/// ```toml
/// [default.datacircle]
/// timeout = 20
/// ```
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
#[non_exhaustive]
pub struct Config {
    /// The API's address, [`BASE_URL`](crate::BASE_URL) when not set.
    pub base_url: Option<String>,
    /// Bounds each call, a 429's wait included, in seconds: past it the call fails with a 504. None when not set.
    pub timeout: Option<f64>,
}

impl Config {
    /// The client these settings make.
    pub fn client(&self) -> Result<Datacircle, String> {
        let mut builder = Datacircle::builder();
        if let Some(base) = &self.base_url {
            let base = Url::parse(base).map_err(|error| format!("datacircle.base_url {base:?}: {error}"))?;
            builder = builder.base_url(base);
        }
        if let Some(timeout) = self.timeout {
            let timeout = Duration::try_from_secs_f64(timeout)
                .ok()
                .filter(|timeout| !timeout.is_zero())
                .ok_or_else(|| format!("datacircle.timeout {timeout}: a number of seconds above 0"))?;
            builder = builder.timeout(timeout);
        }
        Ok(builder.build())
    }
}

impl Datacircle {
    /// A fairing that manages a client on ignite, set by the `datacircle` table of Rocket's configuration
    /// ([`Config`]). A client the app manages itself, `.manage(Datacircle::builder()...build())`, is kept as it is.
    /// Settings it can't read stop the launch, with their error in Rocket's log.
    pub fn fairing() -> impl Fairing {
        AdHoc::try_on_ignite("Datacircle", |rocket: Rocket<Build>| async move {
            if rocket.state::<Datacircle>().is_some() {
                return Ok(rocket);
            }
            let client = rocket
                .figment()
                .extract_inner::<Option<Config>>("datacircle")
                .or_else(|error| match error.missing() {
                    true => Ok(None),
                    false => Err(error.to_string()),
                })
                .and_then(|config| config.unwrap_or_default().client());
            match client {
                Ok(client) => Ok(rocket.manage(client)),
                Err(error) => {
                    rocket::error!("datacircle: {error}");
                    Err(rocket)
                }
            }
        })
    }
}

const NOT_MANAGED: &str = "datacircle: no client is managed: attach Datacircle::fairing() or manage a Datacircle";

/// Takes the client Rocket manages, as [`Datacircle::fairing()`] puts it there.
#[rocket::async_trait]
impl<'r> FromRequest<'r> for Datacircle {
    type Error = &'static str;

    async fn from_request(request: &'r Request<'_>) -> request::Outcome<Self, Self::Error> {
        match request.rocket().state::<Datacircle>() {
            Some(client) => Outcome::Success(client.clone()),
            None => Outcome::Error((Status::InternalServerError, NOT_MANAGED)),
        }
    }
}

/// Stops the launch of an app whose handlers take a `Datacircle` while no client is managed.
impl Sentinel for Datacircle {
    fn abort(rocket: &Rocket<Ignite>) -> bool {
        let none = rocket.state::<Datacircle>().is_none();
        if none {
            rocket::error!("{NOT_MANAGED}");
        }
        none
    }
}

/// Answers in the error's status and the API's words, as 404 `{"error": "no API has the slug nope", "slugs": [...]}`,
/// a 429 with its `Retry-After`.
impl<'r> Responder<'r, 'static> for Error {
    fn respond_to(self, _: &'r Request<'_>) -> response::Result<'static> {
        let body = self.to_json();
        let mut response = Response::build();
        response
            .status(Status::new(self.status().as_u16()))
            .header(ContentType::JSON)
            .sized_body(body.len(), Cursor::new(body));
        if let Some(wait) = self.retry_after() {
            response.raw_header("Retry-After", wait.to_owned());
        }
        response.ok()
    }
}
