use std::time::Duration;

use super::*;
use crate::{
    HashAlgorithm,
    receipts::{FiscalPaymentType, PaymentReceiptItem, ReceiptPayment},
    test_http::{TestError, mock, response},
};

type TestResult = Result<(), TestError>;

fn client(algorithm: HashAlgorithm, environment: Environment) -> Result<Client, Error> {
    Client::builder()
        .merchant_login("demo")
        .password1("password_1")
        .password2("password_2")
        .environment(environment)
        .hash_algorithm(algorithm)
        .build()
}

fn receipt_request() -> Result<SecondReceiptRequest, TestError> {
    let mut receipt = PaymentReceipt::new(vec![PaymentReceiptItem::new(
        "Товар",
        Decimal::ONE,
        "100.00".parse()?,
        ReceiptTax::None,
    )]);
    receipt.sno = Some("osn".into());
    receipt.payments.push(ReceiptPayment {
        payment_type: FiscalPaymentType::Advance,
        sum: "100.00".parse()?,
    });
    let buyer = ReceiptClient {
        email: Some("buyer@example.com".into()),
        phone: None,
    };
    let mut request = SecondReceiptRequest::new(
        InvoiceId::new(14)?,
        InvoiceId::new(13)?,
        "100.00".parse()?,
        "https://shop.example/".parse()?,
        receipt,
        buyer,
    );
    request.vats.push(SecondReceiptVat {
        tax: ReceiptTax::None,
        sum: Some(Decimal::ZERO),
    });
    Ok(request)
}

#[test]
fn signatures_match_independent_vectors_for_all_six_algorithms() -> TestResult {
    let payload = StatusPayload {
        merchant_id: "demo",
        invoice_id: InvoiceId::new(34)?,
    };
    for (algorithm, expected) in [
        (
            HashAlgorithm::Md5,
            "MjdhMjA0MDQ2NDFmMjIxN2Q4NGQ2MWM5MjI0Y2YyYWE",
        ),
        (
            HashAlgorithm::Ripemd160,
            "ZGM4OTllYTEwN2U3NThjMDhmMTc0OTFlZjdiNTU5ZjhmYmExMWMwNA",
        ),
        (
            HashAlgorithm::Sha1,
            "NmY2NWQxZTc5YzM5YjhkODRiYTUxMjgzNWJmOTA3YjBmOTEwNjg5MQ",
        ),
        (
            HashAlgorithm::Sha256,
            "ZTRhYWUyNDM2OTdhMGUxMDc2Njc5MGFhM2ExMWU4MjVjODNhMDQxNmY2ODkzOWMyMTZiY2I3N2Y2NjJlNjQ2Ng",
        ),
        (
            HashAlgorithm::Sha384,
            "NmEzNjg1ZTg5MGFmZWJjYmJmZTI5Zjg5NjM0ZjgwN2RmOTJkM2NkZTM0YTE0ZDk4NzhhNWUxZjhmYzAzNDViM2QwMGQ4M2FiNjFiZDRkZmQ2YTRjNGVmODNlYmFlN2Zm",
        ),
        (
            HashAlgorithm::Sha512,
            "Y2MyMTJjODBhMGUxOWQ1MThkZTYwNzVkZWFiOGM5N2VlZTQzYzNkNTY3ZGNlNDUxMWE5ZWUwYjIzYzE0Mjg0NDY2NWQ2MGRkZTU3ZjUwYjJiYjQ0Nzc2MjZhOTEyYTRmYzAyNTA3YzdmZjlkOWZiMGIxNzQxM2Y2M2VjNTU3NTc",
        ),
    ] {
        let token = client(algorithm, Environment::Production)?.robofiscal_token(&payload)?;
        assert_eq!(
            token,
            format!("eyJtZXJjaGFudElkIjoiZGVtbyIsImlkIjoiMzQifQ.{expected}")
        );
        assert!(!token.contains('='));
        assert_eq!(token.split('.').count(), 2);
        assert!(!token.contains("password_1"));
    }
    Ok(())
}

#[test]
fn payload_uses_standard_base64_alphabet_and_preserves_utf8() -> TestResult {
    let payload = StatusPayload {
        merchant_id: "demo??😀",
        invoice_id: InvoiceId::new(34)?,
    };
    let token =
        client(HashAlgorithm::Sha256, Environment::Production)?.robofiscal_token(&payload)?;
    let (encoded, _) = token.split_once('.').ok_or("missing signature")?;
    assert_eq!(
        encoded,
        "eyJtZXJjaGFudElkIjoiZGVtbz8/8J+YgCIsImlkIjoiMzQifQ"
    );
    let decoded: serde_json::Value = serde_json::from_slice(&STANDARD_NO_PAD.decode(encoded)?)?;
    assert_eq!(decoded["merchantId"], "demo??😀");
    Ok(())
}

#[test]
fn constructor_sets_full_payment_without_overwriting_conflicting_values() -> TestResult {
    let mut request = receipt_request()?;
    assert_eq!(
        request.receipt.items[0].payment_method,
        Some(FiscalPaymentMethod::FullPayment)
    );
    request.validate()?;
    request.receipt.items[0].payment_method = Some(FiscalPaymentMethod::FullPrepayment);
    assert!(matches!(
        request.validate(),
        Err(Error::InvalidParameter(_))
    ));
    request.receipt.items[0].payment_method = None;
    assert!(request.validate().is_err());
    Ok(())
}

#[test]
fn requires_distinct_invoice_ids_and_a_contact() -> TestResult {
    let mut request = receipt_request()?;
    request.invoice_id = request.origin_invoice_id;
    assert!(request.validate().is_err());
    request.invoice_id = InvoiceId::new(i64::MAX as u64)?;
    request.client = ReceiptClient::default();
    assert!(matches!(request.validate(), Err(Error::MissingField(_))));
    request.client.email = Some("   ".into());
    request.client.phone = Some("".into());
    assert!(request.validate().is_err());
    request.client = ReceiptClient {
        email: None,
        phone: Some("71234567890".into()),
    };
    request.validate()?;
    let value = serde_json::to_value(AttachPayload::new(
        &client(HashAlgorithm::Md5, Environment::Production)?,
        &request,
    ))?;
    assert_eq!(value["id"], "9223372036854775807");
    assert!(value["client"].get("email").is_none());
    Ok(())
}

#[test]
fn validates_documented_amount_limits_without_rounding() -> TestResult {
    let mut request = receipt_request()?;
    request.total = "99999999.99".parse()?;
    request.receipt.items[0].sum = Some("99999999.99".parse()?);
    request.receipt.payments[0].sum = "99999999.99".parse()?;
    request.validate()?;
    request.total = "100000000".parse()?;
    assert!(request.validate().is_err());
    request.total = "100.001".parse()?;
    assert!(request.validate().is_err());
    for payment in ["0", "-1", "100.001", "100000000"] {
        let mut request = receipt_request()?;
        request.receipt.payments[0].sum = payment.parse()?;
        assert!(request.validate().is_err(), "{payment}");
    }
    Ok(())
}

#[test]
fn requires_items_payments_and_matching_final_total() -> TestResult {
    let mut request = receipt_request()?;
    request.receipt.items.clear();
    assert!(request.validate().is_err());
    let mut request = receipt_request()?;
    request.receipt.payments.clear();
    assert!(request.validate().is_err());
    let mut request = receipt_request()?;
    request.total = "500".parse()?;
    request.receipt.items[0].sum = Some("550".parse()?);
    request.receipt.payments = vec![
        ReceiptPayment {
            payment_type: FiscalPaymentType::Cashless,
            sum: "500".parse()?,
        },
        ReceiptPayment {
            payment_type: FiscalPaymentType::Advance,
            sum: "50".parse()?,
        },
    ];
    assert!(request.validate().is_err());
    Ok(())
}

#[tokio::test]
async fn attach_posts_raw_two_part_token_and_documented_payload() -> TestResult {
    let (url, capture) = mock(
        "/RoboFiscal/Receipt/Attach",
        Some(response(
            200,
            "application/json",
            r#"{"ResultCode":"0","ResultDescription":"ok"}"#,
            "",
        )),
        Duration::ZERO,
    )
    .await?;
    let result = client(HashAlgorithm::Md5, Environment::Production)?
        .attach_second_receipt_at(&receipt_request()?, &url)
        .await?;
    assert_eq!(result.state, SecondReceiptAttachState::Accepted);
    let capture = capture.await??;
    assert_eq!(capture.requests, 1);
    assert!(
        capture
            .headers
            .starts_with("POST /RoboFiscal/Receipt/Attach HTTP/1.1")
    );
    assert!(
        capture
            .headers
            .to_ascii_lowercase()
            .contains("content-type: application/json; charset=utf-8")
    );
    let body = std::str::from_utf8(&capture.body)?;
    assert!(!body.starts_with('"'));
    let parts: Vec<_> = body.split('.').collect();
    assert_eq!(parts.len(), 2);
    let value: serde_json::Value = serde_json::from_slice(&STANDARD_NO_PAD.decode(parts[0])?)?;
    assert_eq!(value["merchantId"], "demo");
    assert_eq!(value["id"], "14");
    assert_eq!(value["originId"], "13");
    assert_eq!(value["operation"], "sell");
    assert_eq!(value["sno"], "osn");
    assert_eq!(value["total"].to_string(), "100.00");
    assert_eq!(value["items"][0]["payment_method"], "full_payment");
    assert_eq!(value["payments"][0]["type"], 2);
    assert!(value["payments"][0]["type"].is_number());
    assert_eq!(value["client"]["email"], "buyer@example.com");
    assert_eq!(value["vats"][0]["type"], "none");
    assert_eq!(value["vats"][0]["sum"], 0);
    assert!(value.get("IsTest").is_none());
    let hex = STANDARD_NO_PAD.decode(parts[1])?;
    assert_eq!(hex.len(), 32);
    assert!(hex.iter().all(u8::is_ascii_hexdigit));
    Ok(())
}

#[tokio::test]
async fn status_uses_new_invoice_id_and_reads_fiscal_details() -> TestResult {
    let fixture = include_str!("../../tests/fixtures/second_receipt_status.json");
    let (url, capture) = mock(
        "/RoboFiscal/Receipt/Status",
        Some(response(200, "application/json", fixture, "")),
        Duration::ZERO,
    )
    .await?;
    let result = client(HashAlgorithm::Sha256, Environment::Production)?
        .second_receipt_status_at(InvoiceId::new(14)?, &url)
        .await?;
    assert_eq!(result.statuses.len(), 1);
    let entry = &result.statuses[0];
    assert!(entry.code.is_done());
    assert_eq!(entry.id.as_deref(), Some("245932797"));
    assert_eq!(entry.fn_number.as_deref(), Some("7381440800567076"));
    assert_eq!(entry.fiscal_document_number.as_deref(), Some("3054"));
    assert_eq!(entry.fiscal_date.as_deref(), Some("21.11.2025 15:51:00"));
    let capture = capture.await??;
    let body = std::str::from_utf8(&capture.body)?;
    let (payload, _) = body.split_once('.').ok_or("missing signature")?;
    let value: serde_json::Value = serde_json::from_slice(&STANDARD_NO_PAD.decode(payload)?)?;
    assert_eq!(value, serde_json::json!({"merchantId":"demo","id":"14"}));
    assert_eq!(capture.requests, 1);
    Ok(())
}

#[test]
fn attach_handles_all_documented_result_codes_and_integer_encoding() -> TestResult {
    for (code, expected) in [
        (0, SecondReceiptAttachState::Accepted),
        (1, SecondReceiptAttachState::Waiting),
        (2, SecondReceiptAttachState::Registered),
    ] {
        for value in [serde_json::json!(code), serde_json::json!(code.to_string())] {
            let body = serde_json::to_vec(
                &serde_json::json!({"ResultCode":value,"ResultDescription":"ok"}),
            )?;
            let result = decode_attach(200, &body)?;
            assert_eq!(result.state, expected);
            assert_eq!(result.state.code(), code);
        }
    }
    for code in [3, 1000, 77] {
        for status in [200, 400, 500] {
            let body = serde_json::to_vec(
                &serde_json::json!({"ResultCode":code.to_string(),"ResultDescription":"failure"}),
            )?;
            assert!(
                matches!(decode_attach(status, &body), Err(ApiError::RoboFiscalRejected { operation:"Attach", code:actual, status:actual_status, description:Some(description) }) if actual == code && actual_status == status && description == "failure")
            );
        }
    }
    Ok(())
}

#[test]
fn status_processing_errors_override_status_entries() -> TestResult {
    for code in [1000, 1001, 77] {
        for status in [200, 400, 500] {
            let body = serde_json::to_vec(
                &serde_json::json!({"Code":code.to_string(),"Description":"failure","Statuses":[{"Code":"Done"}]}),
            )?;
            assert!(
                matches!(decode_status(status, &body), Err(ApiError::RoboFiscalRejected { operation:"Status", code:actual, status:actual_status, .. }) if actual == code && actual_status == status)
            );
        }
    }
    assert!(matches!(
        decode_status(
            200,
            br#"{"Code":"1001","Description":"invalid signature","Statuses":null}"#
        ),
        Err(ApiError::RoboFiscalRejected { code: 1001, .. })
    ));
    Ok(())
}

#[test]
fn status_entries_preserve_all_documented_and_unknown_states() -> TestResult {
    for (code, done) in [
        ("None", false),
        ("Wait", false),
        ("Done", true),
        ("Fail", false),
        ("NotProvided", false),
        ("NewStatus", false),
    ] {
        let body = serde_json::to_vec(&serde_json::json!({"Code":0,"Statuses":[{"Code":code}]}))?;
        let result = decode_status(200, &body)?;
        assert_eq!(result.statuses[0].code.is_done(), done);
        if code == "NewStatus" {
            assert_eq!(result.statuses[0].code, ReceiptStatus::Unknown(code.into()));
        }
    }
    assert!(
        decode_status(200, br#"{"Code":"0","Statuses":[]}"#)?
            .statuses
            .is_empty()
    );
    Ok(())
}

#[test]
fn malformed_responses_are_not_reported_as_success() {
    for body in [
        "{}",
        r#"{"ResultCode":"oops"}"#,
        r#"{"ResultCode":true}"#,
        r#"{"ResultCode":0.0}"#,
        "<html>error</html>",
    ] {
        assert!(decode_attach(200, body.as_bytes()).is_err());
    }
    for body in [
        "{}",
        r#"{"Code":"0"}"#,
        r#"{"Code":"0","Statuses":null}"#,
        r#"{"Code":"0","Statuses":{}}"#,
        r#"{"Code":"0","Statuses":[{}]}"#,
    ] {
        assert!(decode_status(200, body.as_bytes()).is_err());
    }
    assert!(matches!(
        decode_attach(500, br#"{"ResultCode":"0"}"#),
        Err(ApiError::HttpStatus(500))
    ));
    assert!(matches!(
        decode_status(500, br#"{"Code":"0","Statuses":[]}"#),
        Err(ApiError::HttpStatus(500))
    ));
    assert!(matches!(
        decode_status(400, b"invalid request"),
        Err(ApiError::HttpStatus(400))
    ));
}

#[tokio::test]
async fn test_mode_is_blocked_for_both_methods_before_http() -> TestResult {
    let client = client(HashAlgorithm::Md5, Environment::Test)?;
    assert!(matches!(
        client
            .attach_second_receipt_at(&receipt_request()?, "http://127.0.0.1:9/Attach")
            .await,
        Err(ApiError::Validation(Error::ProductionOnly(_)))
    ));
    assert!(matches!(
        client
            .second_receipt_status_at(InvoiceId::new(14)?, "http://127.0.0.1:9/Status")
            .await,
        Err(ApiError::Validation(Error::ProductionOnly(_)))
    ));
    Ok(())
}

#[tokio::test]
async fn timeout_never_resubmits_second_receipt() -> TestResult {
    let (url, capture) = mock(
        "/Attach",
        Some(response(
            200,
            "application/json",
            r#"{"ResultCode":"0"}"#,
            "",
        )),
        Duration::from_millis(200),
    )
    .await?;
    let mut client = client(HashAlgorithm::Sha256, Environment::Production)?;
    client.request_timeout = Duration::from_millis(75);
    assert!(
        matches!(client.attach_second_receipt_at(&receipt_request()?, &url).await, Err(ApiError::Transport(error)) if error.is_timeout() && error.url().is_none())
    );
    assert_eq!(capture.await??.requests, 1);
    Ok(())
}

#[tokio::test]
async fn redirects_never_forward_the_signed_body() -> TestResult {
    let (url, capture) = mock(
        "/Attach",
        Some(response(307, "text/plain", "", "Location: /another\r\n")),
        Duration::ZERO,
    )
    .await?;
    assert!(matches!(
        client(HashAlgorithm::Md5, Environment::Production)?
            .attach_second_receipt_at(&receipt_request()?, &url)
            .await,
        Err(ApiError::HttpStatus(307))
    ));
    assert_eq!(capture.await??.requests, 1);
    Ok(())
}
