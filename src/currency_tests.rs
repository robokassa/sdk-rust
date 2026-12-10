use std::{collections::BTreeMap, time::Duration};

use super::*;
use crate::{
    HashAlgorithm,
    test_http::{TestError, mock, response},
};

type TestResult = Result<(), TestError>;
const FIXTURE: &[u8] = include_bytes!("../tests/fixtures/currencies.xml");
const PATH: &str = "/Merchant/WebService/Service.asmx/GetCurrencies";

fn client(environment: Environment) -> Result<Client, Error> {
    Client::builder()
        .merchant_login("shop+&тест")
        .password1("password_1")
        .password2("password_2")
        .environment(environment)
        .hash_algorithm(HashAlgorithm::Sha256)
        .sdk_marker(true)
        .build()
}

#[test]
fn reads_groups_attributes_unknown_aliases_exact_bounds_and_missing_values() -> TestResult {
    let response = decode_response(FIXTURE)?;
    assert_eq!(response.result_description.as_deref(), Some("Успешно"));
    assert_eq!(response.groups.len(), 3);
    assert_eq!(response.groups[0].code.as_deref(), Some("BankCard"));
    assert_eq!(
        response.groups[0].description.as_deref(),
        Some("Банковской картой")
    );
    assert!(response.groups[2].currencies.is_empty());
    let currencies: Vec<_> = response.currencies().collect();
    assert_eq!(currencies.len(), 5);
    assert_eq!(currencies[0].label.as_deref(), Some("BankCardPSR"));
    assert_eq!(currencies[0].alias.as_deref(), Some("BankCard"));
    assert!(currencies[0].min_value.is_none());
    assert!(currencies[0].max_value.is_none());
    assert_eq!(currencies[2].name.as_deref(), Some("СБП & банк"));
    assert_eq!(currencies[3].alias.as_deref(), Some("NewProvider"));
    assert_eq!(
        currencies[3].min_value.ok_or("missing min")?.to_string(),
        "0.0000001"
    );
    assert_eq!(
        currencies[3].max_value.ok_or("missing max")?.to_string(),
        "123456789012345.1234567"
    );
    assert_eq!(
        currencies
            .iter()
            .filter(|currency| currency.alias.as_deref() == Some("SBP"))
            .count(),
        2
    );
    Ok(())
}

#[test]
fn amount_limits_are_inclusive_and_unbounded_values_are_not_replaced() -> TestResult {
    let response = decode_response(FIXTURE)?;
    let currency = &response.groups[0].currencies[1];
    assert!(!currency.allows_amount("0.99".parse()?));
    assert!(currency.allows_amount("1.00".parse()?));
    assert!(currency.allows_amount("20000000".parse()?));
    assert!(!currency.allows_amount("20000000.01".parse()?));
    assert!(response.groups[0].currencies[0].allows_amount("123456789012345.67".parse()?));
    Ok(())
}

#[test]
fn missing_groups_empty_collections_and_optional_attributes_follow_the_schema() -> TestResult {
    for extra in ["", "<Groups/>", "<Groups></Groups>"] {
        let body =
            format!("<CurrenciesList><Result><Code>0</Code></Result>{extra}</CurrenciesList>");
        assert!(decode_response(body.as_bytes())?.groups.is_empty());
    }
    let result = decode_response(b"<x:CurrenciesList xmlns:x='urn:test'><x:Result><x:Code>0</x:Code></x:Result><x:Groups><x:Group><x:Items><x:Currency MinValue='' MaxValue='0'/></x:Items></x:Group></x:Groups></x:CurrenciesList>")?;
    assert!(result.groups[0].code.is_none());
    let currency = &result.groups[0].currencies[0];
    assert!(currency.alias.is_none());
    assert!(currency.min_value.is_none());
    assert_eq!(currency.max_value, Some(Decimal::ZERO));
    Ok(())
}

#[test]
fn result_codes_are_errors_even_with_http_success_and_available_groups() -> TestResult {
    for code in [2, 1000, 12345] {
        let body = format!(
            "<CurrenciesList><Result><Code>{code}</Code><Description>Нет доступа</Description></Result><Groups/></CurrenciesList>"
        );
        assert!(
            matches!(decode_response(body.as_bytes()), Err(ApiError::XmlRejected { code: actual, description }) if actual == code && description.as_deref() == Some("Нет доступа"))
        );
    }
    Ok(())
}

#[test]
fn malformed_xml_dtd_wrong_roots_and_unrepresentable_amounts_are_not_accepted() -> TestResult {
    for body in [
        "",
        "<html>error</html>",
        "<CurrenciesList/>",
        "<CurrenciesList><Result/></CurrenciesList>",
        "<CurrenciesList><Result><Code>0</Code></Result>",
        "<CurrenciesList><Result><Code>0</Code></Result></CurrenciesList><CurrenciesList/>",
        "<!DOCTYPE CurrenciesList [<!ENTITY x 'test'>]><CurrenciesList><Result><Code>0</Code></Result></CurrenciesList>",
    ] {
        assert!(decode_response(body.as_bytes()).is_err(), "{body}");
    }
    for value in [
        "NaN",
        "0.00000000000000000000000000001",
        "79228162514264337593543950336",
    ] {
        let body = format!(
            "<CurrenciesList><Result><Code>0</Code></Result><Groups><Group><Items><Currency MinValue='{value}'/></Items></Group></Groups></CurrenciesList>"
        );
        assert!(decode_response(body.as_bytes()).is_err(), "{value}");
    }
    Ok(())
}

#[tokio::test]
async fn get_uses_only_login_and_optional_language_without_authentication_or_sdk_marker()
-> TestResult {
    let client = client(Environment::Production)?;
    for language in [None, Some(Culture::Ru), Some(Culture::En)] {
        let (endpoint, spy) = mock(
            PATH,
            Some(response(200, "text/xml", std::str::from_utf8(FIXTURE)?, "")),
            Duration::ZERO,
        )
        .await?;
        assert_eq!(
            client
                .currencies_at(language, &endpoint)
                .await?
                .groups
                .len(),
            3
        );
        let captured = spy.await??;
        assert_eq!(captured.requests, 1);
        assert!(captured.body.is_empty());
        let target = captured
            .headers
            .lines()
            .next()
            .ok_or("missing request line")?
            .split_whitespace()
            .nth(1)
            .ok_or("missing target")?;
        let url = url::Url::parse(&format!("http://local{target}"))?;
        assert_eq!(url.path(), PATH);
        let fields: BTreeMap<_, _> = url.query_pairs().into_owned().collect();
        assert_eq!(
            fields.get("MerchantLogin").map(String::as_str),
            Some("shop+&тест")
        );
        assert_eq!(fields.len(), if language.is_some() { 2 } else { 1 });
        assert_eq!(
            fields.get("Language").map(String::as_str),
            language.map(Culture::as_str)
        );
        assert!(!captured.headers.to_lowercase().contains("authorization:"));
        assert!(!captured.headers.contains("password_"));
    }
    Ok(())
}

#[tokio::test]
async fn reference_method_is_production_only_and_business_errors_survive_http_200() -> TestResult {
    assert!(matches!(
        client(Environment::Test)?.get_currencies(None).await,
        Err(ApiError::Validation(Error::ProductionOnly("GetCurrencies")))
    ));
    let (endpoint, spy) = mock(
        PATH,
        Some(response(
            200,
            "text/xml",
            "<CurrenciesList><Result><Code>2</Code></Result></CurrenciesList>",
            "",
        )),
        Duration::ZERO,
    )
    .await?;
    assert!(matches!(
        client(Environment::Production)?
            .currencies_at(None, &endpoint)
            .await,
        Err(ApiError::XmlRejected { code: 2, .. })
    ));
    assert_eq!(spy.await??.requests, 1);
    Ok(())
}

#[tokio::test]
async fn redirects_http_errors_timeouts_and_dropped_connections_are_not_retried() -> TestResult {
    let client = client(Environment::Production)?;
    for status in [302, 307, 400, 429, 500] {
        let (endpoint, spy) = mock(
            PATH,
            Some(response(
                status,
                "text/xml",
                "",
                "Location: /other\r\nRetry-After: 0\r\n",
            )),
            Duration::ZERO,
        )
        .await?;
        assert!(
            matches!(client.currencies_at(None, &endpoint).await, Err(ApiError::HttpStatus(actual)) if actual == status)
        );
        assert_eq!(spy.await??.requests, 1);
    }
    let (endpoint, spy) = mock(PATH, None, Duration::ZERO).await?;
    assert!(matches!(
        client.currencies_at(None, &endpoint).await,
        Err(ApiError::Transport(_))
    ));
    assert_eq!(spy.await??.requests, 1);
    let mut timed = client;
    timed.request_timeout = Duration::from_millis(75);
    let (endpoint, spy) = mock(
        PATH,
        Some(response(200, "text/xml", "", "")),
        Duration::from_millis(200),
    )
    .await?;
    assert!(
        matches!(timed.currencies_at(None, &endpoint).await, Err(ApiError::Transport(error)) if error.is_timeout() && error.url().is_none())
    );
    assert_eq!(spy.await??.requests, 1);
    Ok(())
}
