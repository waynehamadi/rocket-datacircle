//! The client's calls, answers and errors on the stand-in API.

mod common;

use std::time::{Duration, Instant};

use common::{APIS, BEST, NOPE, StandIn};
use rocket_datacircle::{Datacircle, ProviderPlans, Search, Sort, StatusCode};
use serde_json::Value;

#[tokio::test]
async fn calls_and_typed_answers() {
    let stand_in = StandIn::start().await;
    let datacircle = stand_in.client();

    let apis = datacircle.list_apis().await.unwrap();
    assert_eq!(stand_in.last(), "/v1/apis");
    assert_eq!(
        (apis.len(), apis[0].slug.as_str(), apis[0].plans, apis[0].providers),
        (2, "email-finder", 5483, 120)
    );
    let best = apis[0].best.as_ref().unwrap();
    assert_eq!(
        (best.provider.as_str(), best.score, best.per_thousand),
        ("GetProspect", Some(84.1), Some(0.98))
    );
    assert_eq!((apis[1].best_page.as_deref(), apis[1].best.is_none()), (None, true));

    let best = datacircle.best_plans("email-finder", Some(3)).await.unwrap();
    assert_eq!(stand_in.last(), "/v1/apis/email-finder/best?limit=3");
    assert_eq!((best.total, best.plans.len()), (5483, 2));
    let top = &best.plans[0];
    assert_eq!(
        (top.rank, top.score, top.per_thousand, top.pay),
        (Some(1), Some(84.1), Some(0.98), Some(49.0))
    );
    assert_eq!(
        (top.billing.as_str(), top.raw["limits"].as_str()),
        ("monthly", Some("10 calls a second"))
    );
    // A score given as a whole number, and the keys the API left null.
    let second = &best.plans[1];
    assert_eq!(
        (second.score, second.per_thousand, second.pay, second.raw.len()),
        (Some(80.0), None, None, 13)
    );
    // A plan serializes as the API gave it.
    let again: Value = serde_json::to_value(&best).unwrap();
    assert_eq!(again["plans"], serde_json::from_str::<Value>(BEST).unwrap()["plans"]);

    datacircle.best_plans("email-finder", None).await.unwrap();
    assert_eq!(stand_in.last(), "/v1/apis/email-finder/best");

    let search = Search::new()
        .api("Employee email")
        .query("bright data")
        .sort(Sort::Price)
        .limit(5)
        .offset(2);
    let found = datacircle.search_plans(&search).await.unwrap();
    assert_eq!(
        stand_in.last(),
        "/v1/plans?api=Employee+email&query=bright+data&sort=price&limit=5&offset=2"
    );
    assert_eq!(
        (found.total, found.offset, found.sheet_page.as_deref()),
        (159522, 2, None)
    );
    assert_eq!((found.plans[0].rank, found.plans[0].pay), (None, Some(0.0)));
    datacircle
        .search_plans(&Search {
            query: Some(String::new()),
            ..Search::new()
        })
        .await
        .unwrap();
    assert_eq!(stand_in.last(), "/v1/plans");

    let provider = datacircle.provider("bright-data", ProviderPlans::All).await.unwrap();
    assert_eq!(stand_in.last(), "/v1/providers/bright-data");
    assert_eq!(
        (provider.apis.len(), provider.apis[0].rank, provider.apis[1].rank),
        (2, Some(88), None)
    );
    assert_eq!((provider.apis[0].plan_count, provider.apis[0].plans.len()), (4, 0));
    datacircle.provider("bright-data", ProviderPlans::None).await.unwrap();
    assert_eq!(stand_in.last(), "/v1/providers/bright-data?plans=none");
    datacircle.provider("bright-data", ProviderPlans::Best).await.unwrap();
    assert_eq!(stand_in.last(), "/v1/providers/bright-data?plans=best");

    let raw = datacircle.raw("/apis", &[]).await.unwrap();
    assert_eq!(raw, APIS.as_bytes());
    let raw = datacircle
        .raw("apis/email-finder/best", &[("limit", "3")])
        .await
        .unwrap();
    assert_eq!(
        (raw.as_ref(), stand_in.last()),
        (BEST.as_bytes(), "/v1/apis/email-finder/best?limit=3".to_owned())
    );

    // A slug is one segment of the API's path, whatever it holds.
    let _ = datacircle.best_plans("a/b c?d", None).await;
    assert_eq!(stand_in.last(), "/v1/apis/a%2Fb%20c%3Fd/best");

    // Every call asked for gzip and was answered packed, and named the crate.
    for seen in stand_in.seen() {
        assert!(
            seen.accept_encoding
                .as_deref()
                .is_some_and(|accepted| accepted.contains("gzip")),
            "{seen:?}"
        );
        assert!(seen.gzipped);
        assert_eq!(
            seen.user_agent.as_deref(),
            Some(concat!("rocket-datacircle/", env!("CARGO_PKG_VERSION")))
        );
    }
}

#[tokio::test]
async fn a_base_with_a_trailing_slash() {
    let stand_in = StandIn::start().await;
    let base = format!("{}/", stand_in.base).parse().unwrap();
    let datacircle = Datacircle::builder().base_url(base).build();
    datacircle.best_plans("email-finder", Some(1)).await.unwrap();
    datacircle.raw("/apis", &[]).await.unwrap();
    assert_eq!(
        stand_in
            .seen()
            .iter()
            .map(|seen| seen.target.as_str())
            .collect::<Vec<_>>(),
        ["/v1/apis/email-finder/best?limit=1", "/v1/apis"]
    );
}

#[tokio::test]
async fn errors() {
    let stand_in = StandIn::start().await;
    let datacircle = stand_in.client();

    let error = datacircle.best_plans("nope", None).await.unwrap_err();
    assert_eq!(
        (error.status(), error.api_status()),
        (StatusCode::NOT_FOUND, Some(StatusCode::NOT_FOUND))
    );
    assert_eq!(
        (error.message(), error.body()),
        ("no API has the slug nope", Some(NOPE.as_bytes()))
    );
    assert_eq!(
        (error.to_string(), error.to_json()),
        ("no API has the slug nope".to_owned(), NOPE.into())
    );

    let error = datacircle.search_plans(&Search::new().limit(99)).await.unwrap_err();
    assert_eq!(
        (error.status().as_u16(), error.message()),
        (400, "limit must be 1 or more and 50 or less")
    );

    // A 429 is waited for once, as its Retry-After says.
    let started = Instant::now();
    datacircle.provider("busy", ProviderPlans::All).await.unwrap();
    assert!(started.elapsed() >= Duration::from_secs(1));
    assert_eq!(stand_in.count("/v1/providers/busy"), 2);
    let error = datacircle.provider("full", ProviderPlans::All).await.unwrap_err();
    assert_eq!((error.status().as_u16(), error.retry_after()), (429, Some("1")));
    assert_eq!(stand_in.count("/v1/providers/full"), 2);

    let error = datacircle.provider("broken", ProviderPlans::All).await.unwrap_err();
    assert_eq!(
        (
            error.status().as_u16(),
            error.api_status().map(|status| status.as_u16())
        ),
        (502, Some(500))
    );
    assert_eq!(
        error.to_json(),
        r#"{"error":"datacircle: the API answered 500 Internal Server Error"}"#
    );
    let error = datacircle.provider("garbage", ProviderPlans::All).await.unwrap_err();
    assert_eq!(
        (
            error.status().as_u16(),
            error.api_status().map(|status| status.as_u16())
        ),
        (502, Some(200))
    );

    let slow = Datacircle::builder()
        .base_url(stand_in.base.clone())
        .timeout(Duration::from_millis(500))
        .build();
    let error = slow.provider("slow", ProviderPlans::All).await.unwrap_err();
    assert!(error.is_timeout());
    assert_eq!((error.status().as_u16(), error.api_status()), (504, None));

    // reqwest's own timeout is a 504 too.
    let http = reqwest::Client::builder()
        .timeout(Duration::from_millis(500))
        .build()
        .unwrap();
    let slow = Datacircle::builder()
        .base_url(stand_in.base.clone())
        .http_client(http)
        .build();
    let error = slow.provider("slow", ProviderPlans::All).await.unwrap_err();
    assert_eq!(error.status().as_u16(), 504);

    // Nothing listening.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    drop(listener);
    let gone = Datacircle::builder()
        .base_url(format!("http://{address}/v1").parse().unwrap())
        .build();
    let error = gone.list_apis().await.unwrap_err();
    assert_eq!((error.status().as_u16(), error.api_status()), (502, None));
    assert!(
        error.message().starts_with("datacircle: error sending request"),
        "{}",
        error.message()
    );
    assert!(std::error::Error::source(&error).is_some());
}
