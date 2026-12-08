//! The 7.2 client's direct-pay chain: `createOrder`, then the payment page it opens.

use axum::Json;
use axum::body::Bytes;
use axum::http::{Method, Uri, header};
use axum::response::{IntoResponse, Response};
use open_shen_types::UnixMillis;
use serde_json::{Value, json};

use crate::http::unknown;

/// Starts every order number we issue, so the payment page is known by its url alone.
const FREE_ORDER: &str = "freetopup";

/// Tells the client's pay window it is ready, then that the payment went through.
const PAY_PAGE: &str = include_str!("../../static/pages/free_pay.html");

/// Where the 7.2 client opens its payment page for cluster `default`.
pub(crate) const CHECKOUT_PATH: &str = "/default/payment/global-platform/checkout/index.html";

/// `freetopup<unix ms>`.
fn order_no(now: UnixMillis) -> String {
    format!("{FREE_ORDER}{}", now.0)
}

/// The client refuses an empty `session_token` and passes `cluster` on to the payment page.
fn create_order_body(order_no: &str) -> Value {
    json!({
        "retcode": 0,
        "message": "OK",
        "data": {
            "order_no": order_no,
            "session_token": order_no,
            "cluster": "default",
        },
    })
}

/// The client builds the page url from its own config, carrying our order number.
fn is_pay_page(method: &Method, uri: &Uri) -> bool {
    let carries_order = uri
        .path_and_query()
        .is_some_and(|url| url.as_str().contains(FREE_ORDER));
    method == Method::GET && carries_order
}

/// `POST {P}/mdk/luckycat/luckycat/createOrder`.
///
/// Only reached after the game granted the order.
pub(crate) async fn create_order(_order: Bytes) -> Json<Value> {
    Json(create_order_body(&order_no(UnixMillis::now())))
}

/// `GET CHECKOUT_PATH`.
pub(crate) async fn pay_page() -> Response {
    (
        [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
        PAY_PAGE,
    )
        .into_response()
}

/// The router's fallback: the payment page under any other path, or `unknown`'s 404.
pub(crate) async fn pay_page_or_unknown(method: Method, uri: Uri, body: Bytes) -> Response {
    if !is_pay_page(&method, &uri) {
        return unknown(method, uri, body).await.into_response();
    }

    pay_page().await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_order_number_is_the_marker_then_the_clock() {
        assert_eq!(
            order_no(UnixMillis(1_700_000_000_123)),
            "freetopup1700000000123"
        );
    }

    #[test]
    fn create_order_answers_the_fields_the_client_reads() {
        let expected = json!({
            "retcode": 0,
            "message": "OK",
            "data": {
                "order_no": "freetopup1",
                "session_token": "freetopup1",
                "cluster": "default",
            },
        });
        assert_eq!(create_order_body("freetopup1"), expected);
    }

    #[test]
    fn a_get_carrying_our_order_number_is_the_pay_page() {
        let in_query: Uri = "/payment/index.html?order_no=freetopup17&lang=en"
            .parse()
            .unwrap();
        let in_path: Uri = "/pay/freetopup17/index.html".parse().unwrap();
        assert!(is_pay_page(&Method::GET, &in_query));
        assert!(is_pay_page(&Method::GET, &in_path));
    }

    #[test]
    fn anything_else_is_not_the_pay_page() {
        let other: Uri = "/payment/index.html?order_no=123".parse().unwrap();
        let ours: Uri = "/payment/index.html?order_no=freetopup17".parse().unwrap();
        assert!(!is_pay_page(&Method::GET, &other));
        assert!(!is_pay_page(&Method::POST, &ours));
    }

    #[test]
    fn the_page_sends_ready_then_success() {
        let ready = PAY_PAGE.find("uniwebview://pay_ready").unwrap();
        let success = PAY_PAGE.find("uniwebview://pay_success").unwrap();
        assert!(ready < success);
    }
}
