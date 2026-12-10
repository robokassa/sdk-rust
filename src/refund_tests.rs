use std::time::Duration;

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};

use super::*;
use crate::test_http::{TestError, mock, response};

type TestResult = Result<(), TestError>;
const OP_KEY: &str = "0005F891-8CCD-434B-8455-816AFFFDBF37-0VOisWikFF";
const STATE_ID: &str = "cf15fd52-d2d1-4fc4-b9c0-25310e3bdded";
const CREATED: &str = include_str!("../tests/fixtures/refund_created.json");
const STATE: &str = include_str!("../tests/fixtures/refund_state.json");

fn builder(environment: Environment) -> crate::ClientBuilder {
    Client::builder()
        .merchant_login("demo")
        .password1("password_1")
        .password2("password_2")
        .environment(environment)
        .hash_algorithm(HashAlgorithm::Md5)
}

fn client() -> Result<Client, Error> {
    builder(Environment::Production)
        .password3("password_3")
        .build()
}

#[test]
fn full_and_partial_refunds_have_explicit_distinct_payloads() -> TestResult {
    let full = serde_json::to_value(CreateRefundRequest::full(OP_KEY))?;
    assert_eq!(full, serde_json::json!({"OpKey":OP_KEY}));
    let partial = serde_json::to_value(CreateRefundRequest::partial(OP_KEY, "1.25".parse()?))?;
    assert_eq!(partial["RefundSum"].to_string(), "1.25");
    assert!(!partial["RefundSum"].is_string());
    assert!(partial.get("InvoiceItems").is_none());
    Ok(())
}

#[test]
fn jwt_uses_password3_without_merchant_prefix_and_all_supported_algorithms() -> TestResult {
    let request = CreateRefundRequest::partial(OP_KEY, "1.25".parse()?);
    for (algorithm, header, signature) in [
        (
            RefundAlgorithm::Hs256,
            "eyJ0eXAiOiJKV1QiLCJhbGciOiJIUzI1NiJ9",
            "WStPOs4pEHuNA1NTC4SunpMYgNbwK6uqLA4VGMZWiTA",
        ),
        (
            RefundAlgorithm::Hs384,
            "eyJ0eXAiOiJKV1QiLCJhbGciOiJIUzM4NCJ9",
            "621wafkJVg7v_sURQ1VfZvm909jonejXeD4h5M4M9L_sCDpYFAqXTPcUevKl6sDV",
        ),
        (
            RefundAlgorithm::Hs512,
            "eyJ0eXAiOiJKV1QiLCJhbGciOiJIUzUxMiJ9",
            "ULOMRRVCnZgTJbmJ0u7yUvKfR46TIbiYAGKswr_ndsDbPv6JazzoVohl_bLXBACa7WAvCe0yn8jTpweVweXQGw",
        ),
    ] {
        let client = builder(Environment::Production)
            .password3("password_3")
            .refund_algorithm(algorithm)
            .build()?;
        let token = client.refund_jwt(&request)?;
        assert_eq!(
            token,
            format!(
                "{header}.eyJPcEtleSI6IjAwMDVGODkxLThDQ0QtNDM0Qi04NDU1LTgxNkFGRkZEQkYzNy0wVk9pc1dpa0ZGIiwiUmVmdW5kU3VtIjoxLjI1fQ.{signature}"
            )
        );
        assert!(!token.contains('='));
    }
    Ok(())
}

#[test]
fn refund_algorithm_is_independent_of_payment_hash_settings() -> TestResult {
    let first = client()?;
    assert_eq!(first.hash_algorithm, HashAlgorithm::Md5);
    assert_eq!(first.refund_algorithm, RefundAlgorithm::Hs256);
    let other = builder(Environment::Production)
        .merchant_login("another-shop")
        .password1("other-first")
        .password2("other-second")
        .password3("password_3")
        .hash_algorithm(HashAlgorithm::Sha512)
        .build()?;
    let request = CreateRefundRequest::full(OP_KEY);
    assert_eq!(first.refund_jwt(&request)?, other.refund_jwt(&request)?);
    let changed = builder(Environment::Production)
        .password3("another-third")
        .build()?;
    assert_ne!(first.refund_jwt(&request)?, changed.refund_jwt(&request)?);
    Ok(())
}

#[test]
fn password3_is_optional_redacted_and_validated_when_provided() -> TestResult {
    builder(Environment::Production).build()?;
    assert!(matches!(
        builder(Environment::Production).password3("").build(),
        Err(Error::MissingField("Password3"))
    ));
    let builder = builder(Environment::Production).password3("secret-third");
    assert!(!format!("{builder:?}").contains("secret-third"));
    let client = builder.build()?.clone();
    assert!(!format!("{client:?}").contains("secret-third"));
    Ok(())
}

#[tokio::test]
async fn creation_requires_password3_but_other_client_operations_do_not() -> TestResult {
    let client = builder(Environment::Production).build()?;
    let request = CreateRefundRequest::full(OP_KEY);
    assert!(matches!(
        client
            .create_refund_at(&request, "http://127.0.0.1:9/Create")
            .await,
        Err(ApiError::Validation(Error::MissingField("Password3")))
    ));
    let request = crate::PaymentRequest::new("1".parse()?);
    assert!(client.build_payment_url(&request).is_ok());
    Ok(())
}

#[tokio::test]
async fn invalid_input_fails_before_network() -> TestResult {
    let client = client()?;
    for op_key in ["", "   "] {
        assert!(matches!(
            client
                .create_refund_at(
                    &CreateRefundRequest::full(op_key),
                    "http://127.0.0.1:9/Create"
                )
                .await,
            Err(ApiError::Validation(Error::MissingField("OpKey")))
        ));
    }
    for (quantity, cost) in [("0", "1"), ("-1", "1"), ("1", "-1")] {
        let mut request = CreateRefundRequest::full(OP_KEY);
        request.invoice_items.push(InvoiceItem::new(
            "Товар",
            quantity.parse()?,
            cost.parse()?,
            "none",
        ));
        assert!(matches!(
            client
                .create_refund_at(&request, "http://127.0.0.1:9/Create")
                .await,
            Err(ApiError::Validation(Error::InvalidParameter(_)))
        ));
    }
    Ok(())
}

#[tokio::test]
async fn create_posts_json_string_with_compact_exact_payload_and_invoice_items_array() -> TestResult
{
    let (url, capture) = mock(
        "/RefundService/Refund/Create",
        Some(response(200, "application/json", CREATED, "")),
        Duration::ZERO,
    )
    .await?;
    let mut request = CreateRefundRequest::partial(OP_KEY, "123456789012345.123456".parse()?);
    request.invoice_items.push(InvoiceItem::new(
        "Возврат товара + &",
        "1.25".parse()?,
        "2.50".parse()?,
        "none",
    ));
    let result = client()?.create_refund_at(&request, &url).await?;
    assert_eq!(
        result.request_id.to_string(),
        "68cd7fa6-1338-4745-ba5c-28d16cbcdb3d"
    );
    let capture = capture.await??;
    assert!(
        capture
            .headers
            .starts_with("POST /RefundService/Refund/Create HTTP/1.1")
    );
    assert!(
        capture
            .headers
            .to_ascii_lowercase()
            .contains("content-type: application/json")
    );
    assert!(
        !capture
            .headers
            .to_ascii_lowercase()
            .contains("authorization:")
    );
    let token: String = serde_json::from_slice(&capture.body)?;
    assert!(capture.body.starts_with(b"\""));
    let parts: Vec<_> = token.split('.').collect();
    assert_eq!(parts.len(), 3);
    let json = URL_SAFE_NO_PAD.decode(parts[1])?;
    let value: serde_json::Value = serde_json::from_slice(&json)?;
    assert_eq!(serde_json::to_vec(&value)?.len(), json.len());
    assert_eq!(value["OpKey"], OP_KEY);
    assert_eq!(value["RefundSum"].to_string(), "123456789012345.123456");
    assert!(value["InvoiceItems"].is_array());
    assert_eq!(value["InvoiceItems"][0]["Name"], "Возврат товара + &");
    assert_eq!(value["InvoiceItems"][0]["Quantity"].to_string(), "1.25");
    assert_eq!(value["InvoiceItems"][0]["Cost"].to_string(), "2.50");
    assert!(value.get("MerchantLogin").is_none());
    assert!(value.get("IsTest").is_none());
    assert!(value.get("Password3").is_none());
    assert_eq!(capture.requests, 1);
    Ok(())
}

#[tokio::test]
async fn get_state_uses_uuid_query_without_password3_or_signature() -> TestResult {
    let (url, capture) = mock(
        "/RefundService/Refund/GetState",
        Some(response(200, "application/json", STATE, "")),
        Duration::ZERO,
    )
    .await?;
    let client = builder(Environment::Production).build()?;
    let result = client.refund_state_at(STATE_ID.parse()?, &url).await?;
    assert!(result.status.is_finished());
    assert_eq!(result.amount.to_string(), "1.000000");
    let capture = capture.await??;
    assert!(capture.headers.starts_with(&format!(
        "GET /RefundService/Refund/GetState?id={STATE_ID} HTTP/1.1"
    )));
    assert!(capture.body.is_empty());
    let headers = capture.headers.to_ascii_lowercase();
    for absent in [
        "authorization:",
        "signature",
        "password",
        "merchantlogin",
        "istest",
    ] {
        assert!(!headers.contains(absent));
    }
    assert_eq!(capture.requests, 1);
    Ok(())
}

#[tokio::test]
async fn mismatched_request_id_is_not_used_for_another_refund() -> TestResult {
    let (url, capture) = mock(
        "/GetState",
        Some(response(200, "application/json", STATE, "")),
        Duration::ZERO,
    )
    .await?;
    let wrong = "68cd7fa6-1338-4745-ba5c-28d16cbcdb3d".parse()?;
    assert!(matches!(
        client()?.refund_state_at(wrong, &url).await,
        Err(ApiError::InvalidResponse(_))
    ));
    capture.await??;
    Ok(())
}

#[test]
fn create_rejection_survives_http_200_400_and_401() -> TestResult {
    for (status, message) in [
        (200, "NotEnoughOperationFunds"),
        (400, "BadRequest"),
        (400, "signature verification has been failed"),
        (
            401,
            "Signature key is not exists or partner have not access to API",
        ),
    ] {
        let body = serde_json::to_vec(
            &serde_json::json!({"success":false,"message":message,"requestId":null}),
        )?;
        assert!(
            matches!(decode_create(status, &body), Err(ApiError::RefundRejected { operation:"Create", status: actual_status, message:Some(actual) }) if actual_status == status && actual == message)
        );
    }
    Ok(())
}

#[test]
fn create_success_requires_a_valid_uuid_and_boolean_flag() {
    for body in [
        "{}",
        r#"{"success":"true"}"#,
        r#"{"success":true}"#,
        r#"{"success":true,"requestId":null}"#,
        r#"{"success":true,"requestId":"invalid"}"#,
        "<html>error</html>",
    ] {
        assert!(decode_create(200, body.as_bytes()).is_err());
    }
    assert!(matches!(
        decode_create(200, br#"{"success":false}"#),
        Err(ApiError::RefundRejected { message: None, .. })
    ));
    assert!(matches!(
        decode_create(500, CREATED.as_bytes()),
        Err(ApiError::HttpStatus(500))
    ));
    assert!(matches!(
        decode_create(503, b"unavailable"),
        Err(ApiError::HttpStatus(503))
    ));
}

#[test]
fn all_documented_and_unknown_states_are_preserved() -> TestResult {
    for (label, expected) in [
        ("finished", RefundStatus::Finished),
        ("processing", RefundStatus::Processing),
        ("canceled", RefundStatus::Canceled),
        ("new-state", RefundStatus::Unknown("new-state".into())),
    ] {
        let body = serde_json::to_vec(
            &serde_json::json!({"requestId":STATE_ID,"amount":1,"label":label,"future":true}),
        )?;
        let result = decode_state(200, &body)?;
        assert_eq!(result.status, expected);
        assert_eq!(result.status.is_finished(), label == "finished");
    }
    let body = serde_json::to_vec(
        &serde_json::json!({"requestId":STATE_ID,"amount":1,"label":"finished","message":"informational"}),
    )?;
    assert!(decode_state(200, &body)?.status.is_finished());
    Ok(())
}

#[test]
fn state_errors_do_not_become_success_or_pending() {
    for status in [200, 400, 500] {
        assert!(
            matches!(decode_state(status, br#"{"message":"Id is invalid or request id does not exist"}"#), Err(ApiError::RefundRejected { operation:"GetState", status: actual, message:Some(_) }) if actual == status)
        );
    }
    for body in [
        "{}",
        r#"{"requestId":"invalid","amount":1,"label":"finished"}"#,
        r#"{"amount":1,"label":"finished"}"#,
        r#"{"requestId":"cf15fd52-d2d1-4fc4-b9c0-25310e3bdded","label":"finished"}"#,
        r#"{"requestId":"cf15fd52-d2d1-4fc4-b9c0-25310e3bdded","amount":1}"#,
    ] {
        assert!(decode_state(200, body.as_bytes()).is_err());
    }
    assert!(matches!(
        decode_state(400, b"invalid request"),
        Err(ApiError::HttpStatus(400))
    ));
    assert!(matches!(
        decode_state(500, STATE.as_bytes()),
        Err(ApiError::HttpStatus(500))
    ));
}

#[test]
fn state_amount_never_uses_float_or_silent_rounding() -> TestResult {
    let body = STATE.replace("1.000000", "123456789012345.1234567");
    assert_eq!(
        decode_state(200, body.as_bytes())?.amount.to_string(),
        "123456789012345.1234567"
    );
    let zero = STATE.replace("1.000000", "0");
    assert_eq!(decode_state(200, zero.as_bytes())?.amount, Decimal::ZERO);
    let exponent = STATE.replace("1.000000", "1.25e2");
    assert_eq!(
        decode_state(200, exponent.as_bytes())?.amount,
        "125".parse()?
    );
    let overflow = STATE.replace("1.000000", "79228162514264337593543950335.1");
    assert!(decode_state(200, overflow.as_bytes()).is_err());
    let quoted = STATE.replace("1.000000", "\"1.000000\"");
    assert!(decode_state(200, quoted.as_bytes()).is_err());
    Ok(())
}

#[tokio::test]
async fn test_mode_is_rejected_before_both_http_calls() -> TestResult {
    let client = builder(Environment::Test).password3("password_3").build()?;
    assert!(matches!(
        client
            .create_refund_at(
                &CreateRefundRequest::full(OP_KEY),
                "http://127.0.0.1:9/Create"
            )
            .await,
        Err(ApiError::Validation(Error::ProductionOnly("Refund API")))
    ));
    assert!(matches!(
        client
            .refund_state_at(STATE_ID.parse()?, "http://127.0.0.1:9/GetState")
            .await,
        Err(ApiError::Validation(Error::ProductionOnly("Refund API")))
    ));
    Ok(())
}

#[tokio::test]
async fn create_timeout_never_resubmits_money_operation() -> TestResult {
    let (url, capture) = mock(
        "/Create",
        Some(response(200, "application/json", CREATED, "")),
        Duration::from_millis(200),
    )
    .await?;
    let mut client = client()?;
    client.request_timeout = Duration::from_millis(75);
    assert!(
        matches!(client.create_refund_at(&CreateRefundRequest::partial(OP_KEY, "1.25".parse()?), &url).await, Err(ApiError::Transport(error)) if error.is_timeout() && error.url().is_none())
    );
    assert_eq!(capture.await??.requests, 1);
    Ok(())
}

#[tokio::test]
async fn redirect_and_http_failure_never_replay_signed_refund() -> TestResult {
    for status in [307, 429, 500, 503] {
        let (url, capture) = mock(
            "/Create",
            Some(response(
                status,
                "text/plain",
                "failure",
                "Location: /another\r\nRetry-After: 1\r\n",
            )),
            Duration::ZERO,
        )
        .await?;
        assert!(
            matches!(client()?.create_refund_at(&CreateRefundRequest::full(OP_KEY), &url).await, Err(ApiError::HttpStatus(actual)) if actual == status)
        );
        assert_eq!(capture.await??.requests, 1);
    }
    Ok(())
}

#[tokio::test]
async fn dropped_connection_does_not_repeat_a_refund() -> TestResult {
    let (url, capture) = mock("/Create", None, Duration::ZERO).await?;
    assert!(matches!(
        client()?
            .create_refund_at(&CreateRefundRequest::full(OP_KEY), &url)
            .await,
        Err(ApiError::Transport(_))
    ));
    assert_eq!(capture.await??.requests, 1);
    Ok(())
}
