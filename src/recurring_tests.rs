use std::{collections::BTreeMap, time::Duration};

use super::*;
use crate::{
    HashAlgorithm,
    receipts::{PaymentReceiptItem, ReceiptTax},
    test_http::{TestError, mock, response},
};

type TestResult = Result<(), TestError>;
const PROBLEM: &str = include_str!("../tests/fixtures/recurring_problem.json");

fn client(algorithm: HashAlgorithm, environment: Environment) -> Result<Client, Error> {
    Client::builder()
        .merchant_login("Test1999")
        .password1("password_1")
        .password2("not-for-recurring")
        .environment(environment)
        .hash_algorithm(algorithm)
        .sdk_marker(false)
        .build()
}

fn request() -> Result<RecurringPaymentRequest, Error> {
    Ok(RecurringPaymentRequest::new(
        InvoiceId::new(678678)?,
        InvoiceId::new(154)?,
        "100".parse()?,
    ))
}

fn receipt() -> PaymentReceipt {
    PaymentReceipt::new(vec![PaymentReceiptItem::new(
        "Товар",
        1.into(),
        100.into(),
        ReceiptTax::None,
    )])
}

fn custom() -> Result<CustomParameters, Error> {
    let mut custom = CustomParameters::new();
    custom.insert("Shp_z", "42")?;
    custom.insert("Shp_a", "а+&")?;
    Ok(custom)
}

fn fields(form: &str) -> BTreeMap<String, String> {
    form_urlencoded::parse(form.as_bytes())
        .into_owned()
        .collect()
}

#[test]
fn all_algorithms_match_independent_signatures_with_receipt_and_sorted_custom_values() -> TestResult
{
    for (algorithm, plain, custom_digest, receipt_digest) in [
        (
            HashAlgorithm::Md5,
            "c5adfa46ee893917da42e108b26bed8b",
            "bccf0da890adeac774774498a7d7de9a",
            "12af50cdc401184dc281d6b657df0369",
        ),
        (
            HashAlgorithm::Ripemd160,
            "bf049218b50ad4b21ba64d3522e761eaf665ced5",
            "34a885f8a515d87ffcbafcca853e3f944d15e123",
            "d82fa0967b0f7f57c901d4ce48e20d2f47f742b6",
        ),
        (
            HashAlgorithm::Sha1,
            "d0e6537349337df0431b67d7a3ce1761d4378884",
            "8a7f0322d1802c84b319a88038e7b884a8e1688c",
            "2824b85f7070378710b59c33395b7f64e4366bd0",
        ),
        (
            HashAlgorithm::Sha256,
            "95c16991737afe1aad800f10dd3873ab4c31af37ecc3b10a08e91268a6a517f6",
            "2ac00f161db3a4d5a5209354d092c0a3344d697bb2b14cab2da397ca71d836fb",
            "2c16fb426385426d58494d75f48882bd4b4a1cc489c488ce5e54a56d01bf8b9f",
        ),
        (
            HashAlgorithm::Sha384,
            "1651c70acc48598509ede822d2e3fdf363334f693885292cffd821ba8779149a06ec58b34ec6558172dc20292093b466",
            "e05741abcf7ad997e82715c442e65b62bf62d85c6ad776dd0c7f9179c89b4ce81a245ab888981eafd4066f356c6eece8",
            "f8f0d6ddeef9d72f1df32a0530df9a1c5cd0d1580c907858efde9bd26563f52bc973a680e762c60eefdef67370333b18",
        ),
        (
            HashAlgorithm::Sha512,
            "746b67bee45942859649e80453a99d3ff6a297e2aca105d94b1651ed2f7fa285c15ec9c70f6ec4d374e0e2b2bbee0f6de37f857dbf9cac0eac5a3f6c1d87bdc4",
            "aa993eba30f612ec2b60c04754c2b2fdb3aeb2b8418298027268adf63fdba4ffe06049082d50c2a5d248e83a96d8907f5fb04b009758af3fe7c2fb690de29a4d",
            "933da13701e5a8f6a2e53dabae657bfbb99b951833898455cbe4d0ae6fd58232863f933cccac994bd5d325eed5218ef3d10127fc9e8a3c53003f088c77172c6a",
        ),
    ] {
        let client = client(algorithm, Environment::Production)?;
        for (request, expected) in [
            (request()?, plain),
            (request()?.custom_parameters(custom()?), custom_digest),
            (
                request()?.custom_parameters(custom()?).receipt(receipt()),
                receipt_digest,
            ),
        ] {
            let form = fields(&client.recurring_form(&request)?);
            assert_eq!(
                form.get("SignatureValue").map(String::as_str),
                Some(expected)
            );
        }
    }
    Ok(())
}

#[test]
fn sdk_marker_matches_manual_signing_and_request_data_is_not_changed() -> TestResult {
    let plain = client(HashAlgorithm::Sha256, Environment::Production)?;
    let marked = Client::builder()
        .merchant_login("Test1999")
        .password1("password_1")
        .password2("not-for-recurring")
        .environment(Environment::Production)
        .hash_algorithm(HashAlgorithm::Sha256)
        .build()?;
    let request = request()?.custom_parameters(custom()?);
    let auto_form = marked.recurring_form(&request)?;
    assert_eq!(
        fields(&auto_form).get("Shp_sdk").map(String::as_str),
        Some("sdk_rust")
    );
    let mut manual = custom()?;
    manual.insert("Shp_sdk", "sdk_rust")?;
    let manual = request.clone().custom_parameters(manual);
    assert_eq!(plain.recurring_form(&manual)?, auto_form);
    assert_eq!(marked.recurring_form(&manual)?, auto_form);
    assert!(!fields(&plain.recurring_form(&request)?).contains_key("Shp_sdk"));
    let mut conflict = custom()?;
    conflict.insert("Shp_sdk", "another-sdk")?;
    assert!(matches!(
        marked.recurring_form(&request.custom_parameters(conflict)),
        Err(ApiError::Validation(Error::InvalidParameter(_)))
    ));
    Ok(())
}

#[test]
fn parent_id_and_description_are_not_signed_but_child_id_is() -> TestResult {
    let client = client(HashAlgorithm::Sha256, Environment::Production)?;
    let first = fields(&client.recurring_form(&request()?)?);
    let changed = RecurringPaymentRequest::new(
        InvoiceId::new(678678)?,
        InvoiceId::new(999)?,
        "100".parse()?,
    )
    .description("Другое описание");
    let changed = fields(&client.recurring_form(&changed)?);
    assert_ne!(
        first.get("PreviousInvoiceID"),
        changed.get("PreviousInvoiceID")
    );
    assert_eq!(first.get("SignatureValue"), changed.get("SignatureValue"));
    let next = RecurringPaymentRequest::new(
        InvoiceId::new(678679)?,
        InvoiceId::new(154)?,
        "100".parse()?,
    );
    assert_ne!(
        first.get("SignatureValue"),
        fields(&client.recurring_form(&next)?).get("SignatureValue")
    );
    Ok(())
}

#[tokio::test]
async fn child_posts_only_documented_fields_with_encoded_receipt_and_exact_ids() -> TestResult {
    let client = client(HashAlgorithm::Sha256, Environment::Production)?;
    let request = request()?
        .receipt(receipt())
        .custom_parameters(custom()?)
        .description("Подписка + &");
    let (endpoint, spy) = mock(
        "/Merchant/Recurring",
        Some(response(200, "text/plain", "OK678678", "")),
        Duration::ZERO,
    )
    .await?;
    let created = client.recurring_payment_at(&request, &endpoint).await?;
    assert_eq!(created.invoice_id, InvoiceId::new(678678)?);
    let captured = spy.await??;
    assert_eq!(captured.requests, 1);
    assert!(
        captured
            .headers
            .starts_with("POST /Merchant/Recurring HTTP/1.1")
    );
    assert!(
        captured
            .headers
            .to_lowercase()
            .contains("content-type: application/x-www-form-urlencoded")
    );
    assert!(!captured.headers.to_lowercase().contains("authorization:"));
    let body = String::from_utf8(captured.body)?;
    assert!(body.contains("Receipt=%257B%2522items%2522"));
    assert!(!body.contains("password_1"));
    let form = fields(&body);
    assert_eq!(form.len(), 9);
    for (key, value) in [
        ("MerchantLogin", "Test1999"),
        ("InvoiceID", "678678"),
        ("PreviousInvoiceID", "154"),
        ("OutSum", "100.00"),
        ("Description", "Подписка + &"),
        ("Shp_a", "а+&"),
    ] {
        assert_eq!(form.get(key).map(String::as_str), Some(value));
    }
    assert_eq!(
        form.get("SignatureValue").map(String::as_str),
        Some("2c16fb426385426d58494d75f48882bd4b4a1cc489c488ce5e54a56d01bf8b9f")
    );
    for forbidden in [
        "IsTest",
        "Recurring",
        "IncCurrLabel",
        "ExpirationDate",
        "StepByStep",
        "InvId",
    ] {
        assert!(!form.contains_key(forbidden));
    }
    Ok(())
}

#[test]
fn exact_money_and_unicode_description_are_preserved_without_rounding() -> TestResult {
    let client = client(HashAlgorithm::Sha256, Environment::Production)?;
    let request = RecurringPaymentRequest::new(
        InvoiceId::new(i64::MAX as u64)?,
        InvoiceId::new(1)?,
        "123456789012345.67".parse()?,
    )
    .description("я".repeat(100));
    let form = fields(&client.recurring_form(&request)?);
    assert_eq!(
        form.get("OutSum").map(String::as_str),
        Some("123456789012345.67")
    );
    assert_eq!(
        form.get("InvoiceID").map(String::as_str),
        Some("9223372036854775807")
    );
    assert_eq!(
        form.get("Description").map(|value| value.chars().count()),
        Some(100)
    );
    Ok(())
}

#[tokio::test]
async fn production_only_and_invalid_requests_fail_before_network() -> TestResult {
    let test_client = client(HashAlgorithm::Sha256, Environment::Test)?;
    assert!(matches!(
        test_client.create_recurring_payment(&request()?).await,
        Err(ApiError::Validation(Error::ProductionOnly("Recurring")))
    ));
    let client = client(HashAlgorithm::Sha256, Environment::Production)?;
    let same_id =
        RecurringPaymentRequest::new(InvoiceId::new(154)?, InvoiceId::new(154)?, "100".parse()?);
    let fractional = RecurringPaymentRequest::new(
        InvoiceId::new(155)?,
        InvoiceId::new(154)?,
        "100.001".parse()?,
    );
    for request in [
        same_id,
        fractional,
        request()?.description("я".repeat(101)),
        request()?.receipt(PaymentReceipt::new(Vec::new())),
        RecurringPaymentRequest::new(InvoiceId::new(155)?, InvoiceId::new(154)?, "99".parse()?)
            .receipt(receipt()),
    ] {
        assert!(matches!(
            client
                .recurring_payment_at(&request, "http://127.0.0.1:9")
                .await,
            Err(ApiError::Validation(_))
        ));
    }
    Ok(())
}

#[tokio::test]
async fn http_200_requires_exact_acknowledgement_of_this_child_invoice() -> TestResult {
    let client = client(HashAlgorithm::Sha256, Environment::Production)?;
    for body in [
        "OK154",
        "OK",
        "OK0",
        "OK000678678",
        "OK678678\n",
        " OK678678",
        "OK678678extra",
        "OK678679",
        "ok678678",
        r#""OK678678""#,
        r#"{"success":true}"#,
        "<html>OK678678</html>",
        "",
    ] {
        let (endpoint, spy) = mock(
            "/Recurring",
            Some(response(200, "text/plain", body, "")),
            Duration::ZERO,
        )
        .await?;
        assert!(
            matches!(
                client.recurring_payment_at(&request()?, &endpoint).await,
                Err(ApiError::InvalidResponse(_))
            ),
            "{body}"
        );
        assert_eq!(spy.await??.requests, 1);
    }
    Ok(())
}

#[tokio::test]
async fn problem_details_preserve_http_status_declared_status_and_trace_id() -> TestResult {
    let client = client(HashAlgorithm::Sha256, Environment::Production)?;
    for status in [200, 400, 500, 503] {
        let (endpoint, spy) = mock(
            "/Recurring",
            Some(response(status, "application/problem+json", PROBLEM, "")),
            Duration::ZERO,
        )
        .await?;
        match client.recurring_payment_at(&request()?, &endpoint).await {
            Err(ApiError::RecurringRejected {
                status: actual,
                problem,
            }) => {
                assert_eq!(actual, status);
                assert_eq!(problem.status, 500);
                assert_eq!(
                    problem.type_uri,
                    "https://tools.ietf.org/html/rfc9110#section-15.6.1"
                );
                assert_eq!(problem.title, "Internal error");
                assert_eq!(problem.detail, "Recurring: Internal ERROR occurred");
                assert_eq!(problem.instance, "Recurring");
                assert_eq!(
                    problem.trace_id.as_deref(),
                    Some("00-c2f78a888cbc57012f0fd49540ae996b-05591a05035c0377-00")
                );
            }
            other => return Err(format!("expected recurring problem, got {other:?}").into()),
        }
        assert_eq!(spy.await??.requests, 1);
    }
    Ok(())
}

#[test]
fn problem_fields_are_required_and_trace_id_is_optional() -> TestResult {
    let value: serde_json::Value = serde_json::from_str(PROBLEM)?;
    for key in ["type", "title", "status", "detail", "instance"] {
        let mut incomplete = value.clone();
        incomplete
            .as_object_mut()
            .ok_or("expected object")?
            .remove(key);
        assert!(matches!(
            decode_response(500, &serde_json::to_vec(&incomplete)?, InvoiceId::new(1)?),
            Err(ApiError::HttpStatus(500))
        ));
    }
    let mut no_trace = value;
    no_trace
        .as_object_mut()
        .ok_or("expected object")?
        .remove("traceId");
    assert!(
        matches!(decode_response(500, &serde_json::to_vec(&no_trace)?, InvoiceId::new(1)?), Err(ApiError::RecurringRejected { problem, .. }) if problem.trace_id.is_none())
    );
    assert!(matches!(
        decode_response(500, b"OK1", InvoiceId::new(1)?),
        Err(ApiError::HttpStatus(500))
    ));
    Ok(())
}

#[tokio::test]
async fn redirects_rate_limits_and_server_errors_never_replay_the_charge() -> TestResult {
    let client = client(HashAlgorithm::Sha256, Environment::Production)?;
    for status in [302, 307, 400, 401, 429, 500, 503] {
        let (endpoint, spy) = mock(
            "/Recurring",
            Some(response(
                status,
                "text/plain",
                "OK678678",
                "Location: /Recurring\r\nRetry-After: 0\r\n",
            )),
            Duration::ZERO,
        )
        .await?;
        assert!(
            matches!(client.recurring_payment_at(&request()?, &endpoint).await, Err(ApiError::HttpStatus(actual)) if actual == status)
        );
        assert_eq!(spy.await??.requests, 1);
    }
    Ok(())
}

#[tokio::test]
async fn timeout_preserves_uncertain_result_and_never_resubmits_charge() -> TestResult {
    let client = Client::builder()
        .merchant_login("Test1999")
        .password1("password_1")
        .password2("password_2")
        .environment(Environment::Production)
        .hash_algorithm(HashAlgorithm::Sha256)
        .request_timeout(Duration::from_millis(75))
        .build()?;
    let (endpoint, spy) = mock(
        "/Recurring",
        Some(response(200, "text/plain", "OK678678", "")),
        Duration::from_millis(200),
    )
    .await?;
    let error = client
        .recurring_payment_at(&request()?, &endpoint)
        .await
        .err()
        .ok_or("expected timeout")?;
    assert!(!format!("{error:?}").contains(&endpoint));
    assert!(
        matches!(error, ApiError::Transport(error) if error.is_timeout() && error.url().is_none())
    );
    assert_eq!(spy.await??.requests, 1);
    Ok(())
}

#[tokio::test]
async fn dropped_connection_does_not_resubmit_charge() -> TestResult {
    let client = client(HashAlgorithm::Sha256, Environment::Production)?;
    let (endpoint, spy) = mock("/Recurring", None, Duration::ZERO).await?;
    assert!(matches!(
        client.recurring_payment_at(&request()?, &endpoint).await,
        Err(ApiError::Transport(_))
    ));
    assert_eq!(spy.await??.requests, 1);
    Ok(())
}
