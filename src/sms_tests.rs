use std::{collections::BTreeMap, time::Duration};

use super::*;
use crate::{
    HashAlgorithm,
    test_http::{TestError, mock, response},
};

type TestResult = Result<(), TestError>;
const MESSAGE: &str = "Заказ №42 +&= готов";

fn client(algorithm: HashAlgorithm, environment: Environment) -> Result<Client, Error> {
    Client::builder()
        .merchant_login("demo")
        .password1("password_1")
        .password2("password_2")
        .environment(environment)
        .hash_algorithm(algorithm)
        .sdk_marker(true)
        .build()
}

#[test]
fn all_algorithms_sign_raw_utf8_with_password1_without_marker() -> TestResult {
    for (algorithm, expected) in [
        (HashAlgorithm::Md5, "1b64a687f7f8abb905e8d95e4e23bd8d"),
        (
            HashAlgorithm::Ripemd160,
            "da7bb957f6203f1df1b3984917c628e5945e78a1",
        ),
        (
            HashAlgorithm::Sha1,
            "8da05ff9ab4900ce78e76ee9e90fefe9d1f2b334",
        ),
        (
            HashAlgorithm::Sha256,
            "f516848293757193cc387647fd42eae3d5b283cb72e54b18d928a70a1deb95f8",
        ),
        (
            HashAlgorithm::Sha384,
            "7af7c0bfc1dbd966be13fb92aa019da2025f9da00f29e4f9ffbe183239d0fdb32e8c1f9920fffc8a57c1909f0dbb5dc0",
        ),
        (
            HashAlgorithm::Sha512,
            "a5bf8fad45aa3fcb7c9e6cbd4cfd9619fd0dc732e8a3383d0486406d8202eaf4d29f99e4b5ae168be2eb5e662debe54f4ca5b509ea179352757e2cbdf57c1c95",
        ),
    ] {
        let fields: BTreeMap<_, _> = client(algorithm, Environment::Production)?
            .sms_fields(&SmsRequest::new("79999999999", MESSAGE))?
            .into_iter()
            .collect();
        assert_eq!(fields.len(), 4);
        assert_eq!(fields["signature"], expected, "{algorithm:?}");
        assert_eq!(fields["message"], MESSAGE);
    }
    Ok(())
}

#[test]
fn validation_counts_unicode_characters_and_requires_unformatted_ascii_phone() -> TestResult {
    let client = client(HashAlgorithm::Sha256, Environment::Production)?;
    for phone in [
        "",
        "+79999999999",
        "7 9999999999",
        "7-9999999999",
        "７９９９９９９９９９９",
        "79999999999\n",
    ] {
        assert_eq!(
            client
                .sms_fields(&SmsRequest::new(phone, MESSAGE))
                .err()
                .ok_or("expected failure")?,
            Error::InvalidParameter("phone")
        );
    }
    for character in ["я", "🦀"] {
        assert!(
            client
                .sms_fields(&SmsRequest::new("79999999999", character.repeat(128)))
                .is_ok()
        );
        assert_eq!(
            client
                .sms_fields(&SmsRequest::new("79999999999", character.repeat(129)))
                .err()
                .ok_or("expected failure")?,
            Error::InvalidParameter("message")
        );
    }
    Ok(())
}

#[test]
fn accepts_only_boolean_or_zero_one_result_and_preserves_optional_balance() -> TestResult {
    for result in ["true", "1"] {
        let body = format!(r#"{{"result":{result},"count":0,"errorCode":0,"errorMessage":null}}"#);
        assert_eq!(decode_response(body.as_bytes())?.count, Some(0));
        assert_eq!(
            decode_response(format!(r#"{{"result":{result}}}"#).as_bytes())?.count,
            None
        );
    }
    for body in [
        "{}",
        r#"{"result":null}"#,
        r#"{"result":"true"}"#,
        r#"{"result":1.0}"#,
        r#"{"result":2}"#,
        r#"{"result":-1}"#,
        r#"{"result":[]}"#,
        r#"{"result":true,"count":-1}"#,
        r#"{"result":true,"errorCode":"0"}"#,
    ] {
        assert!(decode_response(body.as_bytes()).is_err(), "{body}");
    }
    Ok(())
}

#[test]
fn rejected_responses_preserve_known_unknown_and_missing_codes() -> TestResult {
    for result in ["false", "0", "true", "1"] {
        for code in [1, 2, 3, 4, 5, 6, 1000, 9999, 12345] {
            let body =
                format!(r#"{{"result":{result},"errorCode":{code},"errorMessage":"Нет доступа"}}"#);
            assert!(
                matches!(decode_response(body.as_bytes()), Err(ApiError::SmsRejected {code: Some(actual), message: Some(message)}) if actual == code && message == "Нет доступа")
            );
        }
    }
    assert!(matches!(
        decode_response(br#"{"result":false}"#),
        Err(ApiError::SmsRejected {
            code: None,
            message: None
        })
    ));
    assert!(matches!(
        decode_response(br#"{"result":0,"errorCode":0}"#),
        Err(ApiError::SmsRejected { code: Some(0), .. })
    ));
    Ok(())
}

#[tokio::test]
async fn post_encodes_fields_once_and_does_not_expose_them_in_the_url() -> TestResult {
    let client = client(HashAlgorithm::Sha256, Environment::Production)?;
    let (endpoint, spy) = mock(
        "/SMS/",
        Some(response(
            200,
            "application/json",
            r#"{"result":1,"count":42}"#,
            "",
        )),
        Duration::ZERO,
    )
    .await?;
    assert_eq!(
        client
            .send_sms_at(&SmsRequest::new("79999999999", MESSAGE), &endpoint)
            .await?
            .count,
        Some(42)
    );
    let captured = spy.await??;
    assert_eq!(captured.requests, 1);
    assert!(captured.headers.starts_with("POST /SMS/ HTTP/1.1\r\n"));
    let headers = captured.headers.to_lowercase();
    assert!(headers.contains("content-type: application/x-www-form-urlencoded"));
    assert!(headers.contains(concat!(
        "user-agent: robokassa-rust/",
        env!("CARGO_PKG_VERSION")
    )));
    let fields: BTreeMap<_, _> = form_urlencoded::parse(&captured.body)
        .into_owned()
        .collect();
    assert_eq!(fields.len(), 4);
    assert_eq!(fields["login"], "demo");
    assert_eq!(fields["phone"], "79999999999");
    assert_eq!(fields["message"], MESSAGE);
    assert_eq!(
        fields["signature"],
        "f516848293757193cc387647fd42eae3d5b283cb72e54b18d928a70a1deb95f8"
    );
    Ok(())
}

#[tokio::test]
async fn test_mode_fails_before_network() -> TestResult {
    assert!(matches!(
        client(HashAlgorithm::Sha256, Environment::Test)?
            .send_sms_at(
                &SmsRequest::new("79999999999", MESSAGE),
                "http://127.0.0.1:1/SMS/"
            )
            .await,
        Err(ApiError::Validation(Error::ProductionOnly("SMS")))
    ));
    Ok(())
}

#[tokio::test]
async fn non_success_statuses_and_redirects_do_not_submit_again() -> TestResult {
    let client = client(HashAlgorithm::Sha256, Environment::Production)?;
    for status in [302, 307, 400, 500] {
        let (endpoint, spy) = mock(
            "/SMS/",
            Some(response(
                status,
                "application/json",
                r#"{"result":true}"#,
                "Location: /SMS/\r\n",
            )),
            Duration::ZERO,
        )
        .await?;
        assert!(
            matches!(client.send_sms_at(&SmsRequest::new("79999999999", MESSAGE), &endpoint).await, Err(ApiError::HttpStatus(actual)) if actual == status)
        );
        assert_eq!(spy.await??.requests, 1);
    }
    Ok(())
}

#[tokio::test]
async fn timeout_and_dropped_connection_never_retry_and_strip_error_url() -> TestResult {
    for delay in [Duration::ZERO, Duration::from_millis(200)] {
        let client = Client::builder()
            .merchant_login("demo")
            .password1("password_1")
            .password2("password_2")
            .environment(Environment::Production)
            .hash_algorithm(HashAlgorithm::Sha256)
            .request_timeout(Duration::from_millis(75))
            .build()?;
        let (endpoint, spy) = mock("/SMS/", None, delay).await?;
        let error = client
            .send_sms_at(&SmsRequest::new("79999999999", MESSAGE), &endpoint)
            .await
            .err()
            .ok_or("expected failure")?;
        assert!(
            matches!(error, ApiError::Transport(error) if error.url().is_none() && (delay.is_zero() || error.is_timeout()))
        );
        assert_eq!(spy.await??.requests, 1);
    }
    Ok(())
}
