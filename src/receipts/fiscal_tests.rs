use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use std::time::Duration;

use super::*;
use crate::{
    HashAlgorithm,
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

fn one_receipt() -> Result<FiscalReceipt, Error> {
    let mut receipt = FiscalReceipt::new(123456789, ReceiptType::Sell);
    receipt.identifier = Some("order-1001".into());
    receipt.idempotency_key = Some("order-1001-sell".parse()?);
    Ok(receipt)
}

fn accepted() -> &'static str {
    r#"{"IsSuccess":true,"Errors":[],"Data":{"ReceiptRegistrationResults":[{"IsSuccess":true,"OpId":123456789,"ReceiptId":9876543,"ReceiptType":"Sell"}]}}"#
}

#[test]
fn correction_date_is_a_date_only_string_and_handles_missing_and_null() -> TestResult {
    use time::{Date, Month};

    let mut correction = CorrectionInfo::new(CorrectionType::Instruction);
    assert!(serde_json::to_value(&correction)?.get("BaseDate").is_none());
    correction.base_date = Some(Date::from_calendar_date(2024, Month::February, 29)?);
    let encoded = serde_json::to_value(&correction)?;
    assert_eq!(encoded["BaseDate"], "2024-02-29");
    assert_eq!(
        serde_json::from_value::<CorrectionInfo>(encoded)?.base_date,
        correction.base_date
    );
    for value in [r#"{}"#, r#"{"BaseDate":null}"#] {
        assert!(
            serde_json::from_str::<CorrectionInfo>(value)?
                .base_date
                .is_none()
        );
    }
    for value in [
        r#"{"BaseDate":"2025-02-29"}"#,
        r#"{"BaseDate":"2024-02-29T00:00:00Z"}"#,
        r#"{"BaseDate":[2024,60]}"#,
    ] {
        assert!(serde_json::from_str::<CorrectionInfo>(value).is_err());
    }
    Ok(())
}

#[test]
fn fiscal_jwt_matches_independent_standard_hmac_vectors() -> TestResult {
    let locators = [ReceiptLocator::by_receipt_id(9876543)];
    let payload = ListPayload {
        shop_locator: ShopLocator { identifier: "demo" },
        receipt_locators: &locators,
    };
    for (algorithm, header, signature) in [
        (
            HashAlgorithm::Sha256,
            "eyJ0eXAiOiJKV1QiLCJhbGciOiJIUzI1NiJ9",
            "1DJqeLKooLaYNA_PYSmMHxbMQqxdmbMdqVj49itktoY",
        ),
        (
            HashAlgorithm::Sha384,
            "eyJ0eXAiOiJKV1QiLCJhbGciOiJIUzM4NCJ9",
            "aCpRNt3dUpUB7zsA3mlWaJSJiWnagtbGTiCaAhT3jVVEdl63_-DTIKom7zFrfOiC",
        ),
        (
            HashAlgorithm::Sha512,
            "eyJ0eXAiOiJKV1QiLCJhbGciOiJIUzUxMiJ9",
            "O16sdUnqzwCcvhX8m1CVZ-Nq-cfnqMcjJMDo5wCt5JNmdnLCZnq8B8qiNDcW1i9n8gL3WlnR-ekgSmWjNyCTiQ",
        ),
    ] {
        let token = client(algorithm, Environment::Production)?.fiscal_jwt(&payload)?;
        assert_eq!(
            token,
            format!(
                "{header}.eyJTaG9wTG9jYXRvciI6eyJJZGVudGlmaWVyIjoiZGVtbyJ9LCJSZWNlaXB0TG9jYXRvcnMiOlt7IlJlY2VpcHRJZCI6OTg3NjU0M31dfQ.{signature}"
            )
        );
    }
    Ok(())
}

#[tokio::test]
async fn registration_preserves_partial_failures_and_reordered_results() -> TestResult {
    let fixture = include_str!("../../tests/fixtures/receipt_registration.json");
    let (url, capture) = mock(
        "/Fiscalization.Api.External/Receipt/Register",
        Some(response(200, "application/json", fixture, "")),
        Duration::ZERO,
    )
    .await?;
    let mut first = one_receipt()?;
    first.items.push(FiscalReceiptItem::new(
        "Товар",
        "1.25".parse()?,
        "123456789012345.123456".parse()?,
    ));
    first.items[0].payment_method = Some(FiscalPaymentMethod::FullPayment);
    let mut second = FiscalReceipt::new(111, ReceiptType::Sell);
    second.identifier = Some("order-1002".into());
    let result = client(HashAlgorithm::Sha256, Environment::Production)?
        .register_receipts_at(&RegisterReceiptsRequest::new(vec![first, second]), &url)
        .await?;
    assert!(!result.all_accepted());
    assert_eq!(result.results.len(), 2);
    assert_eq!(result.results[0].identifier.as_deref(), Some("order-1002"));
    assert_eq!(result.results[0].receipt_type, None);
    assert_eq!(
        result.results[0].errors[0].error_type,
        FiscalErrorType::ValidationError
    );
    assert_eq!(result.results[1].receipt_id, Some(9876543));
    let capture = capture.await??;
    assert_eq!(capture.requests, 1);
    assert!(
        capture
            .headers
            .starts_with("POST /Fiscalization.Api.External/Receipt/Register HTTP/1.1")
    );
    let token: String = serde_json::from_slice(&capture.body)?;
    let segments: Vec<_> = token.split('.').collect();
    let header: serde_json::Value = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(segments[0])?)?;
    assert_eq!(header["alg"], "HS256");
    let payload: serde_json::Value = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(segments[1])?)?;
    assert_eq!(payload["ShopLocator"]["Identifier"], "demo");
    assert_eq!(
        payload["Receipts"][0]["Items"][0]["Sum"].to_string(),
        "123456789012345.123456"
    );
    assert_eq!(
        payload["Receipts"][0]["Items"][0]["PaymentMethod"],
        "FullPayment"
    );
    assert!(payload.get("IsTest").is_none());
    Ok(())
}

#[tokio::test]
async fn accepted_registration_does_not_claim_fiscalization_done() -> TestResult {
    let (url, capture) = mock(
        "/Register",
        Some(response(200, "application/json", accepted(), "")),
        Duration::ZERO,
    )
    .await?;
    let result = client(HashAlgorithm::Sha256, Environment::Production)?
        .register_receipts_at(&RegisterReceiptsRequest::new(vec![one_receipt()?]), &url)
        .await?;
    assert!(result.all_accepted());
    assert_eq!(result.results[0].receipt_type, Some(ReceiptType::Sell));
    assert_eq!(capture.await??.requests, 1);
    Ok(())
}

#[tokio::test]
async fn list_receipts_returns_fiscal_data_without_inventing_timezone() -> TestResult {
    let fixture = include_str!("../../tests/fixtures/receipt_list.json");
    let (url, capture) = mock(
        "/List",
        Some(response(200, "application/json", fixture, "")),
        Duration::ZERO,
    )
    .await?;
    let request = ListReceiptsRequest::new(vec![ReceiptLocator::by_receipt_id(9876543)]);
    let result = client(HashAlgorithm::Sha256, Environment::Production)?
        .list_receipts_at(&request, &url)
        .await?;
    let receipt = &result.receipts[0];
    assert_eq!(receipt.id, Some(9876543));
    assert_eq!(receipt.items[0].cost, Some("1500".parse()?));
    assert_eq!(
        receipt.payments[0].payment_type,
        FiscalPaymentType::Cashless
    );
    let data = &receipt.fiscal_data_list[0];
    assert!(data.status.as_ref().is_some_and(ReceiptStatus::is_done));
    assert_eq!(data.fiscal_number.as_deref(), Some("7380440800123456"));
    assert_eq!(data.fiscal_date.as_deref(), Some("2026-11-30T14:05:00"));
    assert_eq!(capture.await??.requests, 1);
    Ok(())
}

#[tokio::test]
async fn fiscal_errors_survive_http_200_400_and_500() -> TestResult {
    for status in [200, 400, 500] {
        let body =
            r#"{"IsSuccess":false,"Errors":[{"Text":"Incorrect JWT","Type":"ValidationError"}]}"#;
        let (url, capture) = mock(
            "/List",
            Some(response(status, "application/json", body, "")),
            Duration::ZERO,
        )
        .await?;
        let result = client(HashAlgorithm::Sha256, Environment::Production)?
            .list_receipts_at(
                &ListReceiptsRequest::new(vec![ReceiptLocator::by_receipt_id(1)]),
                &url,
            )
            .await;
        assert!(
            matches!(result, Err(ApiError::FiscalRejected { status: actual, errors }) if actual == status && errors.len() == 1 && errors[0].text == "Incorrect JWT")
        );
        assert_eq!(capture.await??.requests, 1);
    }
    Ok(())
}

#[tokio::test]
async fn rejects_incomplete_envelopes_and_preserves_http_error_for_plain_body() -> TestResult {
    for body in [
        "{}",
        r#"{"IsSuccess":"true"}"#,
        r#"{"IsSuccess":true}"#,
        r#"{"IsSuccess":true,"Data":{}}"#,
    ] {
        let (url, capture) = mock(
            "/List",
            Some(response(200, "application/json", body, "")),
            Duration::ZERO,
        )
        .await?;
        assert!(
            client(HashAlgorithm::Sha256, Environment::Production)?
                .list_receipts_at(
                    &ListReceiptsRequest::new(vec![ReceiptLocator::by_receipt_id(1)]),
                    &url
                )
                .await
                .is_err()
        );
        capture.await??;
    }
    let (url, capture) = mock(
        "/List",
        Some(response(400, "text/plain", "Incorrect JWT", "")),
        Duration::ZERO,
    )
    .await?;
    assert!(matches!(
        client(HashAlgorithm::Sha256, Environment::Production)?
            .list_receipts_at(
                &ListReceiptsRequest::new(vec![ReceiptLocator::by_receipt_id(1)]),
                &url
            )
            .await,
        Err(ApiError::HttpStatus(400))
    ));
    capture.await??;
    Ok(())
}

#[test]
fn idempotency_keys_are_validated_and_duplicate_keys_are_rejected() -> TestResult {
    for invalid in ["", "key space", "ключ", "key/one", &"a".repeat(65)] {
        assert!(invalid.parse::<IdempotencyKey>().is_err());
    }
    assert!("aZ09_-:.".parse::<IdempotencyKey>().is_ok());
    let receipt = one_receipt()?;
    assert!(
        RegisterReceiptsRequest::new(vec![receipt.clone(), receipt])
            .validate()
            .is_err()
    );
    assert!(RegisterReceiptsRequest::new(Vec::new()).validate().is_err());
    Ok(())
}

#[test]
fn validates_correction_requirements_and_supported_receipt_types() -> TestResult {
    for receipt_type in [
        ReceiptType::Buy,
        ReceiptType::BuyRefund,
        ReceiptType::BuyCorrection,
        ReceiptType::BuyRefundCorrection,
    ] {
        assert!(FiscalReceipt::new(1, receipt_type).validate().is_err());
    }
    let mut receipt = FiscalReceipt::new(1, ReceiptType::SellCorrection);
    assert!(receipt.validate().is_err());
    receipt.correction_info = Some(CorrectionInfo::new(CorrectionType::Instruction));
    assert!(receipt.validate().is_err());
    receipt
        .correction_info
        .as_mut()
        .ok_or("missing correction")?
        .prescription = Some("№ 12-34/2026".into());
    receipt.validate()?;
    receipt.items.push(FiscalReceiptItem::new(
        "я".repeat(129),
        Decimal::ONE,
        Decimal::ONE,
    ));
    assert!(receipt.validate().is_err());
    Ok(())
}

#[test]
fn locators_require_at_least_one_field_and_keep_documented_key_names() -> TestResult {
    assert!(ListReceiptsRequest::new(Vec::new()).validate().is_err());
    assert!(
        ListReceiptsRequest::new(vec![ReceiptLocator::default()])
            .validate()
            .is_err()
    );
    let locator = ReceiptLocator::by_invoice_id(InvoiceId::new(1001)?);
    assert_eq!(
        serde_json::to_value(locator)?,
        serde_json::json!({"InvoiceId":1001})
    );
    Ok(())
}

#[tokio::test]
async fn undocumented_test_mode_is_blocked_before_http() -> TestResult {
    let result = client(HashAlgorithm::Sha256, Environment::Test)?
        .register_receipts_at(
            &RegisterReceiptsRequest::new(vec![one_receipt()?]),
            "http://127.0.0.1:9/Register",
        )
        .await;
    assert!(matches!(
        result,
        Err(ApiError::Validation(Error::ProductionOnly(_)))
    ));
    Ok(())
}

#[tokio::test]
async fn retries_do_not_happen_after_timeout_with_idempotency_key() -> TestResult {
    let (url, capture) = mock(
        "/Register",
        Some(response(200, "application/json", accepted(), "")),
        Duration::from_millis(200),
    )
    .await?;
    let mut client = client(HashAlgorithm::Sha256, Environment::Production)?;
    client.request_timeout = Duration::from_millis(75);
    let result = client
        .register_receipts_at(&RegisterReceiptsRequest::new(vec![one_receipt()?]), &url)
        .await;
    assert!(matches!(result, Err(ApiError::Transport(error)) if error.is_timeout()));
    assert_eq!(capture.await??.requests, 1);
    Ok(())
}

#[test]
fn unknown_statuses_and_error_categories_are_preserved() -> TestResult {
    let status: ReceiptStatus = serde_json::from_str("\"NewStatus\"")?;
    assert_eq!(status, ReceiptStatus::Unknown("NewStatus".into()));
    assert!(!status.is_done());
    let error: FiscalErrorType = serde_json::from_str("\"NewError\"")?;
    assert_eq!(error, FiscalErrorType::Unknown("NewError".into()));
    let receipt: FiscalReceipt =
        serde_json::from_str(r#"{"OpId":1,"Type":"Sell","CorrectionInfo":{}}"#)?;
    assert!(
        receipt
            .correction_info
            .is_some_and(|info| info.correction_type.is_none())
    );
    Ok(())
}

#[test]
fn missing_results_cannot_report_all_receipts_accepted() -> TestResult {
    let result = ReceiptRegistrationResult {
        is_success: true,
        identifier: None,
        idempotency_key: None,
        op_id: 1,
        receipt_id: Some(1),
        receipt_type: Some(ReceiptType::Sell),
        errors: Vec::new(),
    };
    let batch = ReceiptRegistrationBatch {
        results: vec![result],
        errors: Vec::new(),
        expected_count: 2,
    };
    assert!(!batch.all_accepted());
    Ok(())
}
