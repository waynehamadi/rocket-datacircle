//! Each call on the live API, through the client and through the routes of a Rocket app, dispatched by Rocket's local
//! client and served on 127.0.0.1. Runs with DATACIRCLE_LIVE=1 only.

mod common;

use common::{App, visit};
use rocket_datacircle::{BASE_URL, Datacircle, ProviderPlans, Search, Sort};
use serde_json::Value;

fn live() -> bool {
    let on = std::env::var("DATACIRCLE_LIVE").is_ok_and(|value| value == "1");
    if !on {
        eprintln!("DATACIRCLE_LIVE=1 runs the live calls");
    }
    on
}

#[tokio::test]
async fn client() {
    if !live() {
        return;
    }
    let datacircle = Datacircle::new();

    let apis = datacircle.list_apis().await.unwrap();
    let finder = apis
        .iter()
        .find(|api| api.slug == "email-finder")
        .expect("email-finder");
    println!(
        "{} APIs; email-finder: {} plans, best {:?}",
        apis.len(),
        finder.plans,
        finder.best
    );
    assert!(apis.len() > 100 && finder.plans > 100 && finder.best.is_some());

    let best = datacircle.best_plans("email-finder", Some(3)).await.unwrap();
    for plan in &best.plans {
        println!(
            "{:?}. {} {}: {:?}/100, ${:?} per 1,000 {}",
            plan.rank, plan.provider, plan.plan, plan.score, plan.per_thousand, plan.page
        );
    }
    assert_eq!(best.plans.len(), 3);
    assert_eq!(best.plans[0].rank, Some(1));
    assert!(best.plans[0].score.is_some() && best.plans[0].raw.len() > 50);
    assert!(best.plans[0].page.starts_with("https://datacircle.dev/"));

    let search = Search::new().api("email-finder").sort(Sort::Price).limit(5);
    let cheapest = datacircle.search_plans(&search).await.unwrap();
    println!(
        "{} email-finder plans; cheapest {:?}",
        cheapest.total, cheapest.plans[0].per_thousand
    );
    assert_eq!(cheapest.plans.len(), 5);
    assert!(cheapest.sheet_page.is_some());
    let prices: Vec<f64> = cheapest.plans.iter().filter_map(|plan| plan.per_thousand).collect();
    assert!(prices.windows(2).all(|pair| pair[0] <= pair[1]), "{prices:?}");
    let found = datacircle
        .search_plans(&Search::new().query("bright data").limit(2).offset(1))
        .await
        .unwrap();
    assert_eq!((found.offset, found.plans.len()), (1, 2));
    assert!(
        found.plans.iter().all(|plan| plan.provider == "Bright Data"),
        "{:?}",
        found.plans
    );

    let provider = datacircle.provider("bright-data", ProviderPlans::Best).await.unwrap();
    println!("{} on {} APIs", provider.provider, provider.apis.len());
    assert!(provider.apis.len() > 10);
    assert!(
        provider
            .apis
            .iter()
            .all(|api| api.plans.len() == 1 && api.plan_count >= 1)
    );
    let whole = datacircle.provider("bright-data", ProviderPlans::All).await.unwrap();
    assert!(whole.apis.iter().map(|api| api.plans.len()).sum::<usize>() > provider.apis.len());
    let counts = datacircle.provider("bright-data", ProviderPlans::None).await.unwrap();
    assert!(counts.apis.iter().all(|api| api.plans.is_empty()));

    let raw = datacircle
        .raw("/apis/email-finder/best", &[("limit", "1")])
        .await
        .unwrap();
    let raw: Value = serde_json::from_slice(&raw).unwrap();
    assert_eq!(raw["plans"].as_array().unwrap().len(), 1);

    let error = datacircle.best_plans("nope", None).await.unwrap_err();
    assert_eq!(
        (error.status().as_u16(), error.message()),
        (404, "no API has the slug nope")
    );
    let body: Value = serde_json::from_slice(error.body().unwrap()).unwrap();
    assert!(body["slugs"].as_array().unwrap().len() > 100);
    let error = datacircle.search_plans(&Search::new().limit(99)).await.unwrap_err();
    assert_eq!(
        (error.status().as_u16(), error.message()),
        (400, "limit must be 1 or more and 50 or less")
    );
    let error = datacircle.provider("nope", ProviderPlans::All).await.unwrap_err();
    assert_eq!(error.status().as_u16(), 404);
    println!("{}", error.message());
}

/// Each route of an app mounted at `/datacircle`, on the live API.
async fn check_routes(app: &App) {
    for (path, key) in [
        ("apis", None),
        ("apis/email-finder/best?limit=3", Some("plans")),
        ("plans?api=email-finder&sort=price&limit=5", Some("plans")),
        ("plans?query=bright%20data&limit=2", Some("plans")),
        ("providers/bright-data?plans=best", Some("apis")),
    ] {
        let answer = visit(app, "GET", &format!("/datacircle/{path}")).await;
        assert_eq!(
            (answer.status, answer.content_type.as_deref()),
            (200, Some("application/json")),
            "{path}"
        );
        let json: Value = serde_json::from_str(&answer.body).unwrap();
        let list = key.map_or(&json, |key| &json[key]);
        println!(
            "{path}: {} bytes, {} items",
            answer.body.len(),
            list.as_array().unwrap().len()
        );
        assert!(!list.as_array().unwrap().is_empty());
        // The same answer as the API's own.
        let direct = reqwest::get(format!("{BASE_URL}/{path}"))
            .await
            .unwrap()
            .text()
            .await
            .unwrap();
        assert_eq!(serde_json::from_str::<Value>(&direct).unwrap(), json, "{path}");
    }
    let answer = visit(app, "GET", "/datacircle/apis/email-finder/best?limit=3").await;
    assert_eq!(
        serde_json::from_str::<Value>(&answer.body).unwrap()["plans"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    let answer = visit(app, "GET", "/datacircle/apis/nope/best").await;
    assert_eq!(answer.status, 404);
    assert_eq!(
        serde_json::from_str::<Value>(&answer.body).unwrap()["error"],
        "no API has the slug nope"
    );
    let answer = visit(app, "GET", "/datacircle/plans?limit=99").await;
    assert_eq!(
        (answer.status, answer.body.as_str()),
        (400, r#"{"error": "limit must be 1 or more and 50 or less"}"#)
    );
    let answer = visit(app, "HEAD", "/datacircle/providers/bright-data?plans=none").await;
    assert_eq!((answer.status, answer.body.as_str()), (200, ""));
    let answer = visit(app, "GET", "/mine/email-finder").await;
    println!("/mine/email-finder:\n{}", answer.body);
    assert_eq!(answer.status, 200);
    assert!(answer.body.starts_with("1. "));
}

fn app() -> rocket::Rocket<rocket::Build> {
    rocket::custom(rocket::Config::figment().merge(("log_level", "off")))
        .attach(Datacircle::fairing())
        .mount("/", rocket::routes![common::mine])
        .mount("/datacircle", rocket_datacircle::routes())
}

#[tokio::test]
async fn local_client() {
    if !live() {
        return;
    }
    check_routes(&App::local(app()).await).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn served() {
    if !live() {
        return;
    }
    check_routes(&App::served(app()).await).await;
}
