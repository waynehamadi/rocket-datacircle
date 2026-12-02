//! The API's four calls as routes of the app.

use std::io::Cursor;

use bytes::Bytes;
use rocket::{
    Request, Route,
    http::ContentType,
    request::{self, FromRequest, Outcome},
    response::{self, Responder, Response},
};

use crate::{Datacircle, Error};

/// Four routes, each answering one call of the API from the app's own address with its JSON as it came: `GET` (and
/// `HEAD`) `/apis`, `/apis/<slug>/best`, `/plans` and `/providers/<slug>`. Only the call's own query parameters are
/// passed on. A call that fails answers in the API's status and words, an API down 502, past the client's timeout
/// 504. They take the client Rocket manages: attach [`Datacircle::fairing()`]. Mount them where you like:
///
/// ```
/// use rocket_datacircle::Datacircle;
///
/// let rocket = rocket::build()
///     .attach(Datacircle::fairing())
///     .mount("/datacircle", rocket_datacircle::routes());
/// ```
pub fn routes() -> Vec<Route> {
    rocket::routes![list_apis, best_plans, search_plans, provider]
}

#[rocket::get("/apis")]
async fn list_apis(client: Datacircle) -> Result<Json, Error> {
    client.call(&["apis"], &query(&[], None)).await.map(Json)
}

#[rocket::get("/apis/<slug>/best")]
async fn best_plans(client: Datacircle, slug: &str, raw: RawQuery<'_>) -> Result<Json, Error> {
    client
        .call(&["apis", slug, "best"], &query(&["limit"], raw.0))
        .await
        .map(Json)
}

#[rocket::get("/plans")]
async fn search_plans(client: Datacircle, raw: RawQuery<'_>) -> Result<Json, Error> {
    let keys = ["api", "query", "sort", "limit", "offset"];
    client.call(&["plans"], &query(&keys, raw.0)).await.map(Json)
}

#[rocket::get("/providers/<slug>")]
async fn provider(client: Datacircle, slug: &str, raw: RawQuery<'_>) -> Result<Json, Error> {
    client
        .call(&["providers", slug], &query(&["plans"], raw.0))
        .await
        .map(Json)
}

/// The call's own parameters from the visitor's query: the first value of each, the empty ones dropped.
fn query(keys: &[&'static str], raw: Option<&str>) -> Vec<(&'static str, String)> {
    let pairs: Vec<_> = form_urlencoded::parse(raw.unwrap_or_default().as_bytes()).collect();
    keys.iter()
        .filter_map(|key| {
            let (_, value) = pairs.iter().find(|(name, _)| name == key)?;
            (!value.is_empty()).then(|| (*key, value.to_string()))
        })
        .collect()
}

/// The request's query as it came.
struct RawQuery<'r>(Option<&'r str>);

#[rocket::async_trait]
impl<'r> FromRequest<'r> for RawQuery<'r> {
    type Error = std::convert::Infallible;

    async fn from_request(request: &'r Request<'_>) -> request::Outcome<Self, Self::Error> {
        Outcome::Success(RawQuery(request.uri().query().map(|query| query.as_str())))
    }
}

/// The API's JSON as it came.
struct Json(Bytes);

impl<'r> Responder<'r, 'static> for Json {
    fn respond_to(self, _: &'r Request<'_>) -> response::Result<'static> {
        Response::build()
            .header(ContentType::JSON)
            .sized_body(self.0.len(), Cursor::new(self.0))
            .ok()
    }
}
