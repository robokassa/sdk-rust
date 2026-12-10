use std::time::Duration;
use tokio::task::JoinHandle;

use super::*;
use crate::{
    Environment,
    invoices::{CreateInvoiceRequest, CreatedInvoice},
    test_http::{Captured, TestError},
};

type TestResult = Result<(), TestError>;

fn client(algorithm: HashAlgorithm) -> Result<Client, Error> {
    Client::builder()
        .merchant_login("demo")
        .password1("password_1")
        .password2("password_2")
        .environment(Environment::Test)
        .hash_algorithm(algorithm)
        .sdk_marker(false)
        .build()
}

async fn mock(
    response: Option<String>,
    delay: Duration,
) -> Result<(String, JoinHandle<Result<Captured, TestError>>), TestError> {
    crate::test_http::mock("/InvoiceServiceWebApi/api/CreateInvoice", response, delay).await
}

fn response(status: u16, body: &str, extra_headers: &str) -> String {
    crate::test_http::response(status, "application/json", body, extra_headers)
}

#[test]
fn jwt_matches_independent_hmac_vectors_for_all_algorithms() -> TestResult {
    #[derive(Serialize)]
    struct Payload {
        #[serde(rename = "MerchantLogin")]
        login: &'static str,
        #[serde(rename = "InvId")]
        invoice_id: u64,
    }
    let payload = Payload {
        login: "demo",
        invoice_id: 1001,
    };
    let vectors = [
        (
            HashAlgorithm::Md5,
            "eyJ0eXAiOiJKV1QiLCJhbGciOiJNRDUifQ",
            "9ixGp1QYYOOl48HxD2JW5w",
        ),
        (
            HashAlgorithm::Ripemd160,
            "eyJ0eXAiOiJKV1QiLCJhbGciOiJSSVBFTUQxNjAifQ",
            "Hz9awLd_zo9DirVcY3h-fZCVsmc",
        ),
        (
            HashAlgorithm::Sha1,
            "eyJ0eXAiOiJKV1QiLCJhbGciOiJTSEExIn0",
            "Ym5qo2QVdAyp0Im6Y2jb9Hh6Quo",
        ),
        (
            HashAlgorithm::Sha256,
            "eyJ0eXAiOiJKV1QiLCJhbGciOiJTSEEyNTYifQ",
            "SM6Iup9sgJYkGe5P-N1YxGFy-pVkske8X2TtLOLUtRE",
        ),
        (
            HashAlgorithm::Sha384,
            "eyJ0eXAiOiJKV1QiLCJhbGciOiJTSEEzODQifQ",
            "vgvCqUDb2iZ4BNB_EXFBrLcrIkBhG71V8GzhwTWCxg5kINw7RZ2rN1nsAT1s2kuV",
        ),
        (
            HashAlgorithm::Sha512,
            "eyJ0eXAiOiJKV1QiLCJhbGciOiJTSEE1MTIifQ",
            "HP1cloj2SQtfeTo75Ak8yU5BlGbhl5l53LDNQ3T8aI5x71ZqneYx3tZ6i5jLw4ay2AfpTCLRMafLihtQBkcH6Q",
        ),
    ];
    for (algorithm, header, signature) in vectors {
        let expected =
            format!("{header}.eyJNZXJjaGFudExvZ2luIjoiZGVtbyIsIkludklkIjoxMDAxfQ.{signature}");
        assert_eq!(client(algorithm)?.invoice_jwt(&payload)?, expected);
    }
    Ok(())
}

#[tokio::test]
async fn sends_json_string_jwt_with_correct_headers_and_exact_payload() -> TestResult {
    let body = r#"{"id":"01234567-89ab-4cde-8f01-23456789abcd","invId":1001,"url":"https://auth.robokassa.ru/merchant/Invoice/abc","isSuccess":true}"#;
    let (url, capture) = mock(Some(response(200, body, "")), Duration::ZERO).await?;
    let client = client(HashAlgorithm::Sha256)?;
    let request = CreateInvoiceRequest::new("123456789012345.123456".parse()?);
    let payload = request.payload(&client)?;
    let result: CreatedInvoice = client.post_invoice(&url, &payload).await?;
    assert_eq!(result.invoice_id.get(), 1001);
    let capture = capture.await??;
    assert_eq!(capture.requests, 1);
    assert!(
        capture
            .headers
            .starts_with("POST /InvoiceServiceWebApi/api/CreateInvoice HTTP/1.1")
    );
    assert!(
        capture
            .headers
            .to_ascii_lowercase()
            .contains("content-type: application/json")
    );
    let token: String = serde_json::from_slice(&capture.body)?;
    assert!(capture.body.starts_with(b"\""));
    assert!(!token.contains('='));
    let segments: Vec<_> = token.split('.').collect();
    assert_eq!(segments.len(), 3);
    let decoded = URL_SAFE_NO_PAD.decode(segments[1])?;
    let decoded: serde_json::Value = serde_json::from_slice(&decoded)?;
    assert_eq!(decoded["OutSum"].to_string(), "123456789012345.123456");
    assert_eq!(decoded["AdditionalParameters"]["IsTest"], "1");
    assert!(!token.contains("password_1"));
    Ok(())
}

#[tokio::test]
async fn handles_business_rejection_with_http_200() -> TestResult {
    let (url, capture) = mock(
        Some(response(
            200,
            r#"{"isSuccess":false,"message":"Некорректно составлен запрос"}"#,
            "",
        )),
        Duration::ZERO,
    )
    .await?;
    let result: Result<serde_json::Value, _> = client(HashAlgorithm::Sha256)?
        .post_invoice(&url, &serde_json::json!({}))
        .await;
    assert!(
        matches!(result, Err(ApiError::Rejected { message }) if message == "Некорректно составлен запрос")
    );
    assert_eq!(capture.await??.requests, 1);
    Ok(())
}

#[tokio::test]
async fn rejects_http_failures_without_retrying() -> TestResult {
    for status in [400, 429, 500, 503] {
        let (url, capture) = mock(
            Some(response(status, "not JSON", "Retry-After: 1\r\n")),
            Duration::ZERO,
        )
        .await?;
        let result: Result<serde_json::Value, _> = client(HashAlgorithm::Sha256)?
            .post_invoice(&url, &serde_json::json!({}))
            .await;
        assert!(matches!(result, Err(ApiError::HttpStatus(code)) if code == status));
        assert_eq!(capture.await??.requests, 1);
    }
    Ok(())
}

#[tokio::test]
async fn does_not_follow_redirects_with_signed_jwt() -> TestResult {
    let (url, capture) = mock(
        Some(response(307, "", "Location: /another-endpoint\r\n")),
        Duration::ZERO,
    )
    .await?;
    let result: Result<serde_json::Value, _> = client(HashAlgorithm::Sha256)?
        .post_invoice(&url, &serde_json::json!({}))
        .await;
    assert!(matches!(result, Err(ApiError::HttpStatus(307))));
    assert_eq!(capture.await??.requests, 1);
    Ok(())
}

#[tokio::test]
async fn timeout_preserves_transport_cause_and_does_not_repeat_request() -> TestResult {
    let (url, capture) = mock(
        Some(response(200, r#"{"isSuccess":true}"#, "")),
        Duration::from_millis(200),
    )
    .await?;
    let mut client = client(HashAlgorithm::Sha256)?;
    client.request_timeout = Duration::from_millis(75);
    let result: Result<serde_json::Value, _> =
        client.post_invoice(&url, &serde_json::json!({})).await;
    assert!(
        matches!(result, Err(ApiError::Transport(error)) if error.is_timeout() && error.url().is_none())
    );
    assert_eq!(capture.await??.requests, 1);
    Ok(())
}

#[tokio::test]
async fn dropped_connection_does_not_repeat_request() -> TestResult {
    let (url, capture) = mock(None, Duration::ZERO).await?;
    let result: Result<serde_json::Value, _> = client(HashAlgorithm::Sha256)?
        .post_invoice(&url, &serde_json::json!({}))
        .await;
    assert!(matches!(result, Err(ApiError::Transport(_))));
    assert_eq!(capture.await??.requests, 1);
    Ok(())
}

#[test]
fn requires_boolean_success_and_complete_response_data() {
    for body in [
        "{}",
        r#"{"isSuccess":null}"#,
        r#"{"isSuccess":"true"}"#,
        r#"{"isSuccess":false}"#,
    ] {
        assert!(matches!(
            decode_response::<serde_json::Value>(body.as_bytes()),
            Err(ApiError::InvalidResponse(_))
        ));
    }
    assert!(matches!(
        decode_response::<CreatedInvoice>(br#"{"isSuccess":true}"#),
        Err(ApiError::Json(_))
    ));
    assert!(matches!(
        decode_response::<CreatedInvoice>(b"<html>Error</html>"),
        Err(ApiError::Json(_))
    ));
    assert!(matches!(
        decode_response::<CreatedInvoice>(
            br#"{"isSuccess":true,"id":"invalid","invId":1,"url":"https://example.com"}"#
        ),
        Err(ApiError::Json(_))
    ));
}
