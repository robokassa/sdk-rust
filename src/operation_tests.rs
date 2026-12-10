use std::{collections::BTreeMap, time::Duration};

use super::*;
use crate::{
    HashAlgorithm,
    test_http::{TestError, mock, response},
};

type TestResult = Result<(), TestError>;
const FIXTURE: &[u8] = include_bytes!("../tests/fixtures/operation_state.xml");
const PATH: &str = "/Merchant/WebService/Service.asmx/OpStateExt";

fn client(algorithm: HashAlgorithm, environment: Environment) -> Result<Client, Error> {
    Client::builder()
        .merchant_login("demo")
        .password1("password_1")
        .password2("password_2")
        .environment(environment)
        .hash_algorithm(algorithm)
        .build()
}

fn minimal(code: i32) -> String {
    format!(
        "<OperationStateResponse><Result><Code>0</Code></Result><State><Code>{code}</Code></State></OperationStateResponse>"
    )
}

#[test]
fn opstate_signature_matches_independent_vectors_for_all_algorithms() -> TestResult {
    for (algorithm, expected) in [
        (HashAlgorithm::Md5, "04aa70acede81f9fd19a41cc4f05277f"),
        (
            HashAlgorithm::Ripemd160,
            "bdf42c57e1b934c690cb22ae5c0d6d45d067cedb",
        ),
        (
            HashAlgorithm::Sha1,
            "d3722b78bdc95a777ca2ecd3df51fc7ddd05a0ae",
        ),
        (
            HashAlgorithm::Sha256,
            "ab2b962fb3af4e09e60575b5795fe36db9a6c57562117e4db0d2007ef03bf3fb",
        ),
        (
            HashAlgorithm::Sha384,
            "1d5a18e24fb2d2038fa98f61baf1092995755c1c1cd798438b22a5091e96495b4f2a3246487a3bcd90181829d4734efa",
        ),
        (
            HashAlgorithm::Sha512,
            "24093b537cd7d100cc89dbc474fd04b7fbe3d3fa5184de542ca69b8e9c78ed51ae49f5e578859a733d9fc9b32bd548f41a35fb12e99d6ea7777092dd5ce26c94",
        ),
    ] {
        let url = client(algorithm, Environment::Production)?
            .operation_state_url(InvoiceId::new(1932809606)?, OP_STATE_ENDPOINT)?;
        let url = url::Url::parse(&url)?;
        let fields: BTreeMap<_, _> = url.query_pairs().into_owned().collect();
        assert_eq!(fields.len(), 3);
        assert_eq!(
            fields.get("MerchantLogin").map(String::as_str),
            Some("demo")
        );
        assert_eq!(
            fields.get("InvoiceID").map(String::as_str),
            Some("1932809606")
        );
        assert_eq!(fields.get("Signature").map(String::as_str), Some(expected));
        assert!(!url.as_str().contains("password_"));
    }
    Ok(())
}

#[tokio::test]
async fn test_mode_fails_before_network() -> TestResult {
    let result = client(HashAlgorithm::Sha256, Environment::Test)?
        .get_operation_state(InvoiceId::new(1)?)
        .await;
    assert!(matches!(
        result,
        Err(ApiError::Validation(Error::ProductionOnly("OpStateExt")))
    ));
    Ok(())
}

#[test]
fn reads_namespaced_xml_with_exact_amounts_and_dates() -> TestResult {
    let result = decode_operation_state(FIXTURE)?;
    assert!(result.state.code.is_succeeded());
    assert_eq!(result.state.code.code(), 100);
    let requested = result.state.request_date.ok_or("missing RequestDate")?;
    assert_eq!(requested.nanosecond(), 123456700);
    assert_eq!(requested.offset().whole_seconds(), 10800);
    let info = result.info.ok_or("missing Info")?;
    assert_eq!(
        info.inc_sum.ok_or("missing IncSum")?.to_string(),
        "123456789012345.1234567"
    );
    assert_eq!(
        info.out_sum.ok_or("missing OutSum")?.to_string(),
        "245.500000"
    );
    assert_eq!(info.bank_card_rrn.as_deref(), Some("001234567890"));
    assert_eq!(
        info.payment_method
            .ok_or("missing PaymentMethod")?
            .code
            .as_deref(),
        Some("BankCard")
    );
    assert_eq!(result.user_fields[0].value, "заказ & доставка");
    assert_eq!(result.user_fields[1].value, "");
    assert_eq!(result.result_description.as_deref(), Some("Успешно"));
    Ok(())
}

#[test]
fn handles_every_documented_state_and_preserves_unknown_codes() -> TestResult {
    for (code, expected) in [
        (5, OperationStatus::Initialized),
        (10, OperationStatus::Cancelled),
        (20, OperationStatus::Held),
        (50, OperationStatus::Processing),
        (60, OperationStatus::CreditRejected),
        (80, OperationStatus::Suspended),
        (100, OperationStatus::Succeeded),
        (777, OperationStatus::Unknown(777)),
    ] {
        let result = decode_operation_state(minimal(code).as_bytes())?;
        assert_eq!(result.state.code, expected);
        assert_eq!(result.state.code.code(), code);
        assert_eq!(result.state.code.is_succeeded(), code == 100);
        assert!(result.info.is_none());
        assert!(result.state.request_date.is_none());
        assert!(result.user_fields.is_empty());
    }
    Ok(())
}

#[test]
fn xml_result_codes_are_errors_independent_of_http_or_state() {
    for code in [1, 2, 3, 4, 1000, 9999] {
        let xml = format!(
            "<OperationStateResponse><Result><Code>{code}</Code><Description>Ошибка &amp; описание</Description></Result></OperationStateResponse>"
        );
        assert!(
            matches!(decode_operation_state(xml.as_bytes()), Err(ApiError::XmlRejected { code: actual, description: Some(description) }) if actual == code && description == "Ошибка & описание")
        );
    }
    let xml = b"<OperationStateResponse><Result><Code>3</Code></Result><State><Code>100</Code></State></OperationStateResponse>";
    assert!(matches!(
        decode_operation_state(xml),
        Err(ApiError::XmlRejected {
            code: 3,
            description: None
        })
    ));
}

#[test]
fn optional_data_can_be_empty_zero_and_contain_duplicate_user_fields() -> TestResult {
    let xml = minimal(5).replace("</OperationStateResponse>", "<Info><IncSum>0</IncSum><OutSum/><PaymentMethod/></Info><UserFields><Field><Name>Shp_a</Name><Value>1</Value></Field><Field><Name>Shp_a</Name><Value>2</Value></Field></UserFields></OperationStateResponse>");
    let result = decode_operation_state(xml.as_bytes())?;
    let info = result.info.ok_or("missing Info")?;
    assert_eq!(info.inc_sum, Some(Decimal::ZERO));
    assert!(info.out_sum.is_none());
    assert_eq!(result.user_fields.len(), 2);
    Ok(())
}

#[test]
fn malformed_or_incomplete_xml_is_never_successful() {
    for xml in [
        "",
        "<html>error</html>",
        "<OperationStateResponse/>",
        "<OperationStateResponse><Result/></OperationStateResponse>",
        "<OperationStateResponse><Result><Code>0</Code></Result></OperationStateResponse>",
        "<OperationStateResponse><Result><Code>0</Code></Result><State/></OperationStateResponse>",
        "<OperationStateResponse><Result><Code>0</Code></Result><State><Code>100</Code></State>",
        "<OperationStateResponse><Result><Code>0</Result></Code></OperationStateResponse>",
    ] {
        assert!(decode_operation_state(xml.as_bytes()).is_err(), "{xml}");
    }
    let extra = format!("{}<another/>", minimal(100));
    assert!(decode_operation_state(extra.as_bytes()).is_err());
    let trailing = format!("{}garbage", minimal(100));
    assert!(decode_operation_state(trailing.as_bytes()).is_err());
    let wrong_root = minimal(100).replace("OperationStateResponse", "Unexpected");
    assert!(decode_operation_state(wrong_root.as_bytes()).is_err());
    let dtd = format!(
        "<!DOCTYPE OperationStateResponse [<!ENTITY x 'test'>]>{}",
        minimal(100)
    );
    assert!(decode_operation_state(dtd.as_bytes()).is_err());
    assert!(decode_operation_state(b"\xff").is_err());
}

#[test]
fn rejects_invalid_dates_and_unrepresentable_amounts_without_rounding() {
    for extra in [
        "<Info><OutSum>79228162514264337593543950335.1</OutSum></Info>",
        "<Info><OutSum>not-a-number</OutSum></Info>",
    ] {
        let xml = minimal(100).replace(
            "</OperationStateResponse>",
            &format!("{extra}</OperationStateResponse>"),
        );
        assert!(decode_operation_state(xml.as_bytes()).is_err());
    }
    let xml = minimal(100).replace("</State>", "<StateDate>invalid</StateDate></State>");
    assert!(decode_operation_state(xml.as_bytes()).is_err());
}

#[tokio::test]
async fn get_request_uses_exact_query_keys_and_shared_transport() -> TestResult {
    let xml = std::str::from_utf8(FIXTURE)?;
    let (url, capture) = mock(
        PATH,
        Some(response(200, "text/xml; charset=utf-8", xml, "")),
        Duration::ZERO,
    )
    .await?;
    let client = client(HashAlgorithm::Md5, Environment::Production)?;
    let result = client
        .operation_state_at(InvoiceId::new(1932809606)?, &url)
        .await?;
    assert!(result.state.code.is_succeeded());
    let capture = capture.await??;
    assert!(capture.headers.starts_with(&format!("GET {PATH}?MerchantLogin=demo&InvoiceID=1932809606&Signature=04aa70acede81f9fd19a41cc4f05277f HTTP/1.1")));
    assert!(
        capture
            .headers
            .to_ascii_lowercase()
            .contains("accept: text/xml, application/xml")
    );
    assert!(!capture.headers.contains("SignatureValue"));
    assert!(capture.body.is_empty());
    assert_eq!(capture.requests, 1);
    Ok(())
}

#[tokio::test]
async fn http_200_not_found_remains_api_error() -> TestResult {
    let xml = "<OperationStateResponse xmlns=\"http://merchant.roboxchange.com/WebService/\"><Result><Code>3</Code><Description>Не удалось найти операцию</Description></Result></OperationStateResponse>";
    let (url, capture) = mock(
        PATH,
        Some(response(200, "text/xml", xml, "")),
        Duration::ZERO,
    )
    .await?;
    let result = client(HashAlgorithm::Sha256, Environment::Production)?
        .operation_state_at(InvoiceId::new(123)?, &url)
        .await;
    assert!(matches!(result, Err(ApiError::XmlRejected { code: 3, .. })));
    assert_eq!(capture.await??.requests, 1);
    Ok(())
}
