//! A stand-in for Datacircle's API on 127.0.0.1: its answers, packed when gzip is asked, and each call it got.

#![allow(dead_code)]

use std::{
    io::Write,
    sync::{Arc, Mutex},
    time::Duration,
};

use axum::{
    Router,
    body::Body,
    extract::{Request, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use flate2::{Compression, write::GzEncoder};
use rocket_datacircle::{Datacircle, Url};

pub const APIS: &str = r#"[{"api": "Employee email", "slug": "email-finder", "plans": 5483, "providers": 120, "sheetPage": "https://datacircle.dev/email-finder-api-pricing", "bestPage": "https://datacircle.dev/best-email-finder-api", "best": {"provider": "GetProspect", "plan": "Growth 50k", "score": 84.1, "perThousand": 0.98}}, {"api": "Kick clip", "slug": "kick-clip", "plans": 3, "providers": 2, "sheetPage": "https://datacircle.dev/kick-clip-api-pricing", "bestPage": null, "best": null}]"#;

pub const BEST: &str = r#"{"api": "Employee email", "slug": "email-finder", "sheetPage": "https://datacircle.dev/email-finder-api-pricing", "bestPage": "https://datacircle.dev/best-email-finder-api", "total": 5483, "plans": [{"provider": "GetProspect", "api": "Employee email", "plan": "Growth 50k", "rank": 1, "score": 84.1, "perThousand": 0.98, "notFoundPerThousand": 0, "billing": "monthly", "pay": 49, "currency": "USD", "website": "https://getprospect.com", "pricingPage": "https://getprospect.com/pricing", "page": "https://datacircle.dev/getprospect-growth-50k-email-finder-api", "limits": "10 calls a second", "aggregators": []}, {"provider": "WizLeads", "api": "Employee email", "plan": "Pro", "rank": 2, "score": 80, "perThousand": null, "notFoundPerThousand": null, "billing": "contact", "pay": null, "currency": "USD", "website": "https://wizleads.io", "pricingPage": "https://wizleads.io/pricing", "page": "https://datacircle.dev/wizleads-pro-email-finder-api"}]}"#;

pub const PLANS: &str = r#"{"total": 159522, "offset": 2, "plans": [{"provider": "Bright Data", "api": "Employee profile", "plan": "Pay as you go", "rank": null, "score": null, "perThousand": 1.5, "notFoundPerThousand": 0, "billing": "free", "pay": 0, "currency": "USD", "website": "https://brightdata.com", "pricingPage": "https://brightdata.com/pricing", "page": "https://datacircle.dev/bright-data-pay-as-you-go-linkedin-profile-api"}]}"#;

pub const PROVIDER: &str = r#"{"provider": "Bright Data", "slug": "bright-data", "website": "https://brightdata.com", "apis": [{"api": "Employee profile", "slug": "linkedin-profile", "rank": 88, "sheetPage": "https://datacircle.dev/linkedin-profile-api-pricing", "bestPage": "https://datacircle.dev/best-linkedin-profile-api", "planCount": 4}, {"api": "Kick clip", "slug": "kick-clip", "rank": null, "sheetPage": "https://datacircle.dev/kick-clip-api-pricing", "bestPage": null, "planCount": 1}]}"#;

pub const NOPE: &str = r#"{"error": "no API has the slug nope", "slugs": ["email-finder", "kick-clip"]}"#;

pub const LIMIT: &str = r#"{"error": "limit must be 1 or more and 50 or less"}"#;

/// A call the stand-in got.
#[derive(Clone, Debug)]
pub struct Seen {
    /// Its path and query, as sent.
    pub target: String,
    pub accept_encoding: Option<String>,
    pub user_agent: Option<String>,
    /// Whether its answer went packed.
    pub gzipped: bool,
}

#[derive(Clone)]
pub struct StandIn {
    /// Its address, as `http://127.0.0.1:<port>/v1`.
    pub base: Url,
    seen: Arc<Mutex<Vec<Seen>>>,
}

impl StandIn {
    pub async fn start() -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let stand_in = Self {
            base: format!("http://{address}/v1").parse().unwrap(),
            seen: Arc::default(),
        };
        let app = Router::new().fallback(answer).with_state(stand_in.clone());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        stand_in
    }

    /// A client of the stand-in.
    pub fn client(&self) -> Datacircle {
        Datacircle::builder().base_url(self.base.clone()).build()
    }

    /// The calls it got.
    pub fn seen(&self) -> Vec<Seen> {
        self.seen.lock().unwrap().clone()
    }

    /// The path and query of the last call it got.
    pub fn last(&self) -> String {
        self.seen().last().map(|seen| seen.target.clone()).unwrap_or_default()
    }

    /// How many calls it got for this path.
    pub fn count(&self, path: &str) -> usize {
        self.seen()
            .iter()
            .filter(|seen| seen.target.split('?').next() == Some(path))
            .count()
    }
}

async fn answer(State(stand_in): State<StandIn>, request: Request) -> Response {
    let target = request
        .uri()
        .path_and_query()
        .map(|target| target.to_string())
        .unwrap_or_default();
    let headers = request.headers().clone();
    let path = request.uri().path().to_owned();
    let query = request.uri().query().unwrap_or_default().to_owned();
    let earlier = stand_in.count(&path);
    let gzip = header_of(&headers, header::ACCEPT_ENCODING).is_some_and(|accepted| accepted.contains("gzip"));
    let (status, body, retry_after): (StatusCode, &str, Option<&str>) = match path.as_str() {
        "/v1/apis" => (StatusCode::OK, APIS, None),
        "/v1/apis/email-finder/best" => (StatusCode::OK, BEST, None),
        "/v1/apis/nope/best" => (StatusCode::NOT_FOUND, NOPE, None),
        "/v1/plans" if query.contains("limit=99") => (StatusCode::BAD_REQUEST, LIMIT, None),
        "/v1/plans" => (StatusCode::OK, PLANS, None),
        "/v1/providers/bright-data" => (StatusCode::OK, PROVIDER, None),
        "/v1/providers/busy" if earlier == 0 => (StatusCode::TOO_MANY_REQUESTS, r#"{"error": "slow down"}"#, Some("1")),
        "/v1/providers/busy" => (StatusCode::OK, PROVIDER, None),
        "/v1/providers/full" => (StatusCode::TOO_MANY_REQUESTS, r#"{"error": "slow down"}"#, Some("1")),
        "/v1/providers/broken" => (StatusCode::INTERNAL_SERVER_ERROR, "Internal Server Error", None),
        "/v1/providers/garbage" => (StatusCode::OK, "<html>a proxy's page</html>", None),
        "/v1/providers/slow" => {
            tokio::time::sleep(Duration::from_secs(5)).await;
            (StatusCode::OK, PROVIDER, None)
        }
        _ => (StatusCode::NOT_FOUND, r#"{"error": "no such endpoint"}"#, None),
    };
    stand_in.seen.lock().unwrap().push(Seen {
        target,
        accept_encoding: header_of(&headers, header::ACCEPT_ENCODING),
        user_agent: header_of(&headers, header::USER_AGENT),
        gzipped: gzip,
    });
    let mut response = if gzip {
        let mut packer = GzEncoder::new(Vec::new(), Compression::default());
        packer.write_all(body.as_bytes()).unwrap();
        (
            status,
            [(header::CONTENT_ENCODING, "gzip")],
            Body::from(packer.finish().unwrap()),
        )
            .into_response()
    } else {
        (status, Body::from(body)).into_response()
    };
    response
        .headers_mut()
        .insert(header::CONTENT_TYPE, "application/json".parse().unwrap());
    if let Some(wait) = retry_after {
        response
            .headers_mut()
            .insert(header::RETRY_AFTER, wait.parse().unwrap());
    }
    response
}

fn header_of(headers: &HeaderMap, name: header::HeaderName) -> Option<String> {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned)
}

/// An app to visit: one dispatched by Rocket's local client, or one served on 127.0.0.1.
pub enum App {
    Local(Box<rocket::local::asynchronous::Client>),
    Served(String),
}

impl App {
    /// The app as Rocket's local client dispatches it.
    pub async fn local(rocket: rocket::Rocket<rocket::Build>) -> Self {
        Self::Local(Box::new(
            rocket::local::asynchronous::Client::untracked(rocket).await.unwrap(),
        ))
    }

    /// The app served on a free port of 127.0.0.1, once it answers.
    pub async fn served(rocket: rocket::Rocket<rocket::Build>) -> Self {
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let figment = rocket
            .figment()
            .clone()
            .merge(("address", "127.0.0.1"))
            .merge(("port", port))
            .merge(("log_level", "off"));
        let rocket = rocket.configure(figment);
        tokio::spawn(async move { rocket.launch().await.unwrap() });
        let address = format!("http://127.0.0.1:{port}");
        for _ in 0..100 {
            if tokio::net::TcpStream::connect(("127.0.0.1", port)).await.is_ok() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        Self::Served(address)
    }
}

/// What an app answered.
pub struct Answer {
    pub status: u16,
    pub content_type: Option<String>,
    pub retry_after: Option<String>,
    pub body: String,
}

/// A GET or HEAD of an app's path, as a visitor's.
pub async fn visit(app: &App, method: &str, path: &str) -> Answer {
    match app {
        App::Local(client) => {
            let request = match method {
                "HEAD" => client.head(path.to_owned()),
                _ => client.get(path.to_owned()),
            };
            let response = request.dispatch().await;
            let header = |name: &str| response.headers().get_one(name).map(str::to_owned);
            let (status, content_type, retry_after) =
                (response.status().code, header("Content-Type"), header("Retry-After"));
            let body = response.into_string().await.unwrap_or_default();
            Answer {
                status,
                content_type,
                retry_after,
                body,
            }
        }
        App::Served(address) => {
            let url = format!("{address}{path}");
            let response = reqwest::Client::new()
                .request(method.parse().unwrap(), &url)
                .send()
                .await
                .unwrap_or_else(|error| panic!("{url}: {error}"));
            let status = response.status().as_u16();
            let get = |name: header::HeaderName| response.headers().get(name).map(|v| v.to_str().unwrap().to_owned());
            let content_type = get(header::CONTENT_TYPE);
            let retry_after = get(header::RETRY_AFTER);
            let body = response.text().await.unwrap();
            Answer {
                status,
                content_type,
                retry_after,
                body,
            }
        }
    }
}

/// A handler of the app's own that takes the client as a request guard: the two best plans of the API, one a line.
#[rocket::get("/mine/<slug>")]
pub async fn mine(datacircle: rocket_datacircle::Datacircle, slug: &str) -> Result<String, rocket_datacircle::Error> {
    let best = datacircle.best_plans(slug, Some(2)).await?;
    Ok(best
        .plans
        .iter()
        .map(|plan| format!("{}. {} {}", plan.rank.unwrap_or_default(), plan.provider, plan.plan))
        .collect::<Vec<_>>()
        .join("\n"))
}

/// The app's answers for each route, mounted at `/datacircle`, and of [`mine`] mounted at `/`.
pub async fn check_app(app: &App, stand_in: &StandIn) {
    let json = Some("application/json".to_owned());

    let answer = visit(app, "GET", "/datacircle/apis").await;
    assert_eq!(
        (answer.status, answer.content_type.clone(), answer.body.as_str()),
        (200, json.clone(), APIS)
    );
    assert_eq!(stand_in.last(), "/v1/apis");

    let answer = visit(app, "GET", "/datacircle/apis/email-finder/best?limit=3&limit=7&key=x").await;
    assert_eq!((answer.status, answer.body.as_str()), (200, BEST));
    assert_eq!(stand_in.last(), "/v1/apis/email-finder/best?limit=3");

    let answer = visit(
        app,
        "GET",
        "/datacircle/plans?api=email-finder&query=&sort=price&limit=5&offset=2&x=1",
    )
    .await;
    assert_eq!((answer.status, answer.body.as_str()), (200, PLANS));
    assert_eq!(
        stand_in.last(),
        "/v1/plans?api=email-finder&sort=price&limit=5&offset=2"
    );

    let answer = visit(app, "GET", "/datacircle/plans?query=bright%20data&api=Employee+profile").await;
    assert_eq!(answer.status, 200);
    assert_eq!(stand_in.last(), "/v1/plans?api=Employee+profile&query=bright+data");

    let answer = visit(app, "GET", "/datacircle/providers/bright-data?plans=best").await;
    assert_eq!((answer.status, answer.body.as_str()), (200, PROVIDER));
    assert_eq!(stand_in.last(), "/v1/providers/bright-data?plans=best");

    let answer = visit(app, "HEAD", "/datacircle/apis").await;
    assert_eq!(
        (answer.status, answer.content_type.clone(), answer.body.as_str()),
        (200, json.clone(), "")
    );

    // The API's refusals, in its status and words.
    let answer = visit(app, "GET", "/datacircle/apis/nope/best").await;
    assert_eq!(
        (answer.status, answer.content_type.clone(), answer.body.as_str()),
        (404, json.clone(), NOPE)
    );
    let answer = visit(app, "GET", "/datacircle/plans?limit=99").await;
    assert_eq!((answer.status, answer.body.as_str()), (400, LIMIT));
    let answer = visit(app, "GET", "/datacircle/providers/full").await;
    assert_eq!((answer.status, answer.retry_after.as_deref()), (429, Some("1")));
    assert_eq!(stand_in.count("/v1/providers/full"), 2, "a 429 is waited for once");

    // A slug is one segment of the API's path, whatever it holds.
    visit(app, "GET", "/datacircle/apis/a%2Fb%20c/best").await;
    assert_eq!(stand_in.last(), "/v1/apis/a%2Fb%20c/best");

    // The API down, or past the client's timeout.
    let answer = visit(app, "GET", "/datacircle/providers/broken").await;
    assert_eq!(answer.status, 502);
    assert_eq!(
        answer.body,
        r#"{"error":"datacircle: the API answered 500 Internal Server Error"}"#
    );
    let answer = visit(app, "GET", "/datacircle/providers/garbage").await;
    assert_eq!(answer.status, 502);
    let answer = visit(app, "GET", "/datacircle/providers/slow").await;
    assert_eq!((answer.status, answer.content_type), (504, json));

    // The client taken as a request guard, its typed answers, its errors as responders.
    let answer = visit(app, "GET", "/mine/email-finder").await;
    assert_eq!(
        (answer.status, answer.body.as_str()),
        (200, "1. GetProspect Growth 50k\n2. WizLeads Pro")
    );
    assert_eq!(stand_in.last(), "/v1/apis/email-finder/best?limit=2");
    let answer = visit(app, "GET", "/mine/nope").await;
    assert_eq!((answer.status, answer.body.as_str()), (404, NOPE));

    for seen in stand_in.seen() {
        assert!(seen.gzipped, "{seen:?} asked no gzip");
        assert_eq!(
            seen.user_agent.as_deref(),
            Some(concat!("rocket-datacircle/", env!("CARGO_PKG_VERSION")))
        );
    }
}
