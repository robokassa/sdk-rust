use std::{collections::BTreeMap, time::Duration};

use super::*;
use crate::{
    HashAlgorithm,
    receipts::{PaymentReceiptItem, ReceiptTax},
    test_http::{TestError, mock, response},
};

type TestResult = Result<(), TestError>;

fn client(algorithm: HashAlgorithm, environment: Environment) -> Result<Client, Error> {
    Client::builder()
        .merchant_login("Test1999")
        .password1("password_1")
        .password2("not-for-holding")
        .environment(environment)
        .hash_algorithm(algorithm)
        .build()
}

fn receipt() -> PaymentReceipt {
    PaymentReceipt::new(vec![PaymentReceiptItem::new(
        "Товар",
        1.into(),
        100.into(),
        ReceiptTax::None,
    )])
}

fn fields(form: &str) -> BTreeMap<String, String> {
    form_urlencoded::parse(form.as_bytes())
        .into_owned()
        .collect()
}

async fn send(client: &Client, action: Action, endpoint: &str) -> Result<(), ApiError> {
    let id = InvoiceId::new(678678)?;
    let amount = "100".parse()?;
    match action {
        Action::Confirm => {
            client
                .confirm_hold_at(&HoldConfirmRequest::new(id, amount), endpoint)
                .await
        }
        Action::Cancel => {
            client
                .cancel_hold_at(&HoldCancelRequest::new(id, amount), endpoint)
                .await
        }
    }
}

#[test]
fn signatures_match_independent_vectors_for_confirm_cancel_and_receipt() -> TestResult {
    for (algorithm, confirm, cancel, with_receipt) in [
        (
            HashAlgorithm::Md5,
            "c5adfa46ee893917da42e108b26bed8b",
            "ac1301a09c5e33703b672ff520e39628",
            "0d3f04b405e6d65ee8695c6fdf1bb88e",
        ),
        (
            HashAlgorithm::Ripemd160,
            "bf049218b50ad4b21ba64d3522e761eaf665ced5",
            "4bd08b770e61e65bb5aad8a717efc7afbb3d6666",
            "f7729fe85eef055bb3e1d58f995c9d5be7b5bdfd",
        ),
        (
            HashAlgorithm::Sha1,
            "d0e6537349337df0431b67d7a3ce1761d4378884",
            "9f9345e027dc7fa3a64fb109468a0ff90c7d108b",
            "38d1e323da1ed7ff20804732c4e4c6499f1f7469",
        ),
        (
            HashAlgorithm::Sha256,
            "95c16991737afe1aad800f10dd3873ab4c31af37ecc3b10a08e91268a6a517f6",
            "9e5c48c4c52a5d662ef257b7abcd1782dbd41b662a380761841a88b1a97ed119",
            "34ef8633fc47c577b13119a5a91702c1df789e479793d82d584170921d957608",
        ),
        (
            HashAlgorithm::Sha384,
            "1651c70acc48598509ede822d2e3fdf363334f693885292cffd821ba8779149a06ec58b34ec6558172dc20292093b466",
            "cc81cc8abded2d3ecd204c1bac743127a4178fde42cedef3717d096f95942504a5ebb5b07d42d784eb2b3a0abb98867e",
            "82688d130f2cd2f2365a19c64adf19280ef205739acb69e9215b4dc9d14a25012247e0b614ad2663d7e2032850bb215d",
        ),
        (
            HashAlgorithm::Sha512,
            "746b67bee45942859649e80453a99d3ff6a297e2aca105d94b1651ed2f7fa285c15ec9c70f6ec4d374e0e2b2bbee0f6de37f857dbf9cac0eac5a3f6c1d87bdc4",
            "dab5d5071b8d00232b9427698a52a11077c460aebdd55e6e42a99e725cdd036e4d9243f333583804c4d5ca4a21253c2d6936a7d6bf85c3effad7e8f1493b8515",
            "4bd6c2fd063f4cb30ab58d667dadf08719b24ea1558263b1657f72e8778a05619ea19309ecb07c9f48e8472749454283e7f8a9e98329857b8df7354b094c7a5a",
        ),
    ] {
        let client = client(algorithm, Environment::Production)?;
        for (action, receipt, expected) in [
            (Action::Confirm, None, confirm),
            (Action::Cancel, None, cancel),
            (Action::Confirm, Some(receipt()), with_receipt),
        ] {
            let form = fields(&client.hold_form(
                action,
                InvoiceId::new(678678)?,
                "100".parse()?,
                receipt.as_ref(),
            )?);
            assert_eq!(
                form.get("SignatureValue").map(String::as_str),
                Some(expected)
            );
            assert_eq!(form.get("InvoiceID").map(String::as_str), Some("678678"));
            assert_eq!(form.get("OutSum").map(String::as_str), Some("100.00"));
            assert!(!form.contains_key("StepByStep"));
            assert!(!form.contains_key("IsTest"));
        }
    }
    Ok(())
}

#[test]
fn cancel_transmits_amount_but_never_signs_it() -> TestResult {
    let client = client(HashAlgorithm::Sha256, Environment::Production)?;
    let first =
        fields(&client.hold_form(Action::Cancel, InvoiceId::new(1)?, "1".parse()?, None)?);
    let other =
        fields(&client.hold_form(Action::Cancel, InvoiceId::new(1)?, "9999.99".parse()?, None)?);
    assert_eq!(first.get("SignatureValue"), other.get("SignatureValue"));
    assert_ne!(first.get("OutSum"), other.get("OutSum"));
    Ok(())
}

#[tokio::test]
async fn both_methods_post_form_and_accept_only_documented_json_string() -> TestResult {
    let client = client(HashAlgorithm::Md5, Environment::Production)?;
    for action in [Action::Confirm, Action::Cancel] {
        let path = format!("/Merchant/Payment/{}", action.name());
        let (endpoint, spy) = mock(
            &path,
            Some(response(200, "application/json", r#""success: true""#, "")),
            Duration::ZERO,
        )
        .await?;
        send(&client, action, &endpoint).await?;
        let captured = spy.await??;
        assert_eq!(captured.requests, 1);
        assert!(
            captured
                .headers
                .starts_with(&format!("POST {path} HTTP/1.1"))
        );
        let headers = captured.headers.to_lowercase();
        assert!(headers.contains("content-type: application/x-www-form-urlencoded"));
        assert!(!headers.contains("authorization:"));
        let body = String::from_utf8(captured.body)?;
        assert!(!body.contains("password_1"));
        assert_eq!(fields(&body).len(), 4);
        assert_eq!(
            fields(&body),
            fields(&client.hold_form(action, InvoiceId::new(678678)?, "100".parse()?, None)?)
        );
    }
    Ok(())
}

#[tokio::test]
async fn confirm_signs_url_encoded_receipt_and_form_encodes_it_again() -> TestResult {
    let client = client(HashAlgorithm::Sha256, Environment::Production)?;
    let request =
        HoldConfirmRequest::new(InvoiceId::new(678678)?, "100".parse()?).receipt(receipt());
    let (endpoint, spy) = mock(
        "/Confirm",
        Some(response(200, "application/json", r#""success: true""#, "")),
        Duration::ZERO,
    )
    .await?;
    client.confirm_hold_at(&request, &endpoint).await?;
    let body = String::from_utf8(spy.await??.body)?;
    assert!(body.contains("Receipt=%257B%2522items%2522"));
    let form = fields(&body);
    let encoded = form.get("Receipt").ok_or("missing receipt")?;
    let decoded = percent_encoding::percent_decode_str(encoded).decode_utf8()?;
    let value: serde_json::Value = serde_json::from_str(&decoded)?;
    assert_eq!(value["items"][0]["name"], "Товар");
    assert_eq!(
        form.get("SignatureValue").map(String::as_str),
        Some("34ef8633fc47c577b13119a5a91702c1df789e479793d82d584170921d957608")
    );
    Ok(())
}

#[tokio::test]
async fn false_is_a_rejection_and_is_never_retried() -> TestResult {
    let client = client(HashAlgorithm::Sha256, Environment::Production)?;
    for action in [Action::Confirm, Action::Cancel] {
        let (endpoint, spy) = mock(
            "/action",
            Some(response(200, "application/json", r#""success: false""#, "")),
            Duration::ZERO,
        )
        .await?;
        assert!(
            matches!(send(&client, action, &endpoint).await, Err(ApiError::HoldRejected { operation, status: 200 }) if operation == action.name())
        );
        assert_eq!(spy.await??.requests, 1);
    }
    Ok(())
}

#[tokio::test]
async fn malformed_and_undocumented_response_shapes_are_not_successful() -> TestResult {
    let client = client(HashAlgorithm::Sha256, Environment::Production)?;
    for action in [Action::Confirm, Action::Cancel] {
        for body in [
            r#"{"success":true}"#,
            "true",
            "null",
            r#""success: TRUE""#,
            r#""success: true extra""#,
            "success: true",
            r#""success: true" {}"#,
            "",
        ] {
            let (endpoint, spy) = mock(
                "/action",
                Some(response(200, "application/json", body, "")),
                Duration::ZERO,
            )
            .await?;
            assert!(send(&client, action, &endpoint).await.is_err(), "{body}");
            assert_eq!(spy.await??.requests, 1);
        }
    }
    Ok(())
}

#[tokio::test]
async fn production_only_and_invalid_money_or_receipt_fail_before_network() -> TestResult {
    let id = InvoiceId::new(1)?;
    let test_client = client(HashAlgorithm::Sha256, Environment::Test)?;
    let confirm = HoldConfirmRequest::new(id, "100".parse()?);
    let cancel = HoldCancelRequest::new(id, "100".parse()?);
    assert!(matches!(
        test_client.confirm_hold(&confirm).await,
        Err(ApiError::Validation(Error::ProductionOnly(_)))
    ));
    assert!(matches!(
        test_client.cancel_hold(&cancel).await,
        Err(ApiError::Validation(Error::ProductionOnly(_)))
    ));
    let client = client(HashAlgorithm::Sha256, Environment::Production)?;
    for action in [Action::Confirm, Action::Cancel] {
        assert!(matches!(
            client
                .hold_action_at(action, id, "1.001".parse()?, None, "http://127.0.0.1:9")
                .await,
            Err(ApiError::Validation(Error::InvalidPaymentPrecision))
        ));
    }
    let request = HoldConfirmRequest::new(id, "99".parse()?).receipt(receipt());
    assert!(matches!(
        client.confirm_hold_at(&request, "http://127.0.0.1:9").await,
        Err(ApiError::Validation(_))
    ));
    Ok(())
}

#[tokio::test]
async fn redirects_and_http_failures_never_replay_signed_forms() -> TestResult {
    let client = client(HashAlgorithm::Sha256, Environment::Production)?;
    for action in [Action::Confirm, Action::Cancel] {
        for status in [302, 307, 400, 429, 500, 503] {
            let (endpoint, spy) = mock(
                "/action",
                Some(response(
                    status,
                    "application/json",
                    r#""success: true""#,
                    "Location: /action\r\nRetry-After: 0\r\n",
                )),
                Duration::ZERO,
            )
            .await?;
            assert!(
                matches!(send(&client, action, &endpoint).await, Err(ApiError::HttpStatus(code)) if code == status)
            );
            assert_eq!(spy.await??.requests, 1);
        }
    }
    Ok(())
}

#[tokio::test]
async fn timeout_never_resubmits_either_action_and_sanitizes_error_url() -> TestResult {
    let client = Client::builder()
        .merchant_login("Test1999")
        .password1("password_1")
        .password2("password_2")
        .environment(Environment::Production)
        .hash_algorithm(HashAlgorithm::Sha256)
        .request_timeout(Duration::from_millis(75))
        .build()?;
    for action in [Action::Confirm, Action::Cancel] {
        let (endpoint, spy) = mock(
            "/action",
            Some(response(200, "application/json", r#""success: true""#, "")),
            Duration::from_millis(200),
        )
        .await?;
        let error = send(&client, action, &endpoint)
            .await
            .err()
            .ok_or("expected timeout")?;
        assert!(!format!("{error:?}").contains(&endpoint));
        assert!(
            matches!(error, ApiError::Transport(error) if error.is_timeout() && error.url().is_none())
        );
        assert_eq!(spy.await??.requests, 1);
    }
    Ok(())
}

#[tokio::test]
async fn dropped_connection_does_not_repeat_either_action() -> TestResult {
    let client = client(HashAlgorithm::Sha256, Environment::Production)?;
    for action in [Action::Confirm, Action::Cancel] {
        let (endpoint, spy) = mock("/action", None, Duration::ZERO).await?;
        assert!(matches!(
            send(&client, action, &endpoint).await,
            Err(ApiError::Transport(_))
        ));
        assert_eq!(spy.await??.requests, 1);
    }
    Ok(())
}
