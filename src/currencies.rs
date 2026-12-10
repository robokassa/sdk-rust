use rust_decimal::Decimal;
use serde::Deserialize;

use crate::operations::{OperationResult, optional_decimal, validate_xml};
use crate::{Amount, ApiError, Client, Culture, Environment, Error};

const ENDPOINT: &str = "https://auth.robokassa.ru/Merchant/WebService/Service.asmx/GetCurrencies";

/// способ оплаты из справочника магазина, неизвестные коды сохраняются строками
#[derive(Clone, Debug, Deserialize)]
#[non_exhaustive]
pub struct Currency {
    /// внутренний код валюты провайдера
    #[serde(rename = "@Label")]
    pub label: Option<String>,
    /// значение для IncCurrLabel, отличается от Label
    #[serde(rename = "@Alias")]
    pub alias: Option<String>,
    /// локализованное название
    #[serde(rename = "@Name")]
    pub name: Option<String>,
    /// точная нижняя граница, отсутствие не заменяется нулём
    #[serde(rename = "@MinValue", default, deserialize_with = "optional_decimal")]
    pub min_value: Option<Decimal>,
    /// точная верхняя граница, отсутствие не заменяется произвольным лимитом
    #[serde(rename = "@MaxValue", default, deserialize_with = "optional_decimal")]
    pub max_value: Option<Decimal>,
}

impl Currency {
    /// проверяет сумму по включительным границам этого ответа, доступность может измениться
    pub fn allows_amount(&self, amount: Amount) -> bool {
        let amount = amount.decimal();
        self.min_value.is_none_or(|min| amount >= min)
            && self.max_value.is_none_or(|max| amount <= max)
    }
}

/// группа способов оплаты, исходные порядок и состав сохраняются
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct CurrencyGroup {
    /// код группы
    pub code: Option<String>,
    /// локализованное описание
    pub description: Option<String>,
    /// способы внутри группы
    pub currencies: Vec<Currency>,
}

/// успешный ответ GetCurrencies, ненулевой Result.Code уже обработан как ошибка
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct CurrenciesList {
    /// группы, включая явный пустой список
    pub groups: Vec<CurrencyGroup>,
    /// описание успешного результата, если оно передано
    pub result_description: Option<String>,
}

impl CurrenciesList {
    /// перебирает способы всех групп без потери повторяющихся Alias
    pub fn currencies(&self) -> impl Iterator<Item = &Currency> {
        self.groups.iter().flat_map(|group| &group.currencies)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct WireResponse {
    result: OperationResult,
    groups: Option<Groups>,
}

#[derive(Deserialize)]
struct Groups {
    #[serde(rename = "Group", default)]
    groups: Vec<WireGroup>,
}

#[derive(Deserialize)]
struct WireGroup {
    #[serde(rename = "@Code")]
    code: Option<String>,
    #[serde(rename = "@Description")]
    description: Option<String>,
    #[serde(rename = "Items")]
    items: Option<Items>,
}

#[derive(Deserialize)]
struct Items {
    #[serde(rename = "Currency", default)]
    currencies: Vec<Currency>,
}

impl Client {
    /// получает справочник магазина без подписи, SDK-метки и тестового режима
    pub async fn get_currencies(
        &self,
        language: Option<Culture>,
    ) -> Result<CurrenciesList, ApiError> {
        self.currencies_at(language, ENDPOINT).await
    }

    async fn currencies_at(
        &self,
        language: Option<Culture>,
        endpoint: &str,
    ) -> Result<CurrenciesList, ApiError> {
        if self.environment != Environment::Production {
            return Err(Error::ProductionOnly("GetCurrencies").into());
        }
        let mut url = url::Url::parse(endpoint)
            .map_err(|_| Error::InvalidParameter("GetCurrencies endpoint"))?;
        url.query_pairs_mut()
            .append_pair("MerchantLogin", &self.merchant_login);
        if let Some(language) = language {
            url.query_pairs_mut()
                .append_pair("Language", language.as_str());
        }
        let request = self
            .http_client
            .get(url)
            .header(reqwest::header::ACCEPT, "text/xml, application/xml");
        let body = self.execute_api_request(request).await?;
        decode_response(&body)
    }
}

fn decode_response(body: &[u8]) -> Result<CurrenciesList, ApiError> {
    validate_xml(body, b"CurrenciesList")?;
    let response: WireResponse = quick_xml::de::from_reader(body)?;
    if response.result.code != 0 {
        return Err(ApiError::XmlRejected {
            code: response.result.code,
            description: response.result.description,
        });
    }
    let groups = response
        .groups
        .map(|groups| groups.groups)
        .unwrap_or_default()
        .into_iter()
        .map(|group| CurrencyGroup {
            code: group.code,
            description: group.description,
            currencies: group
                .items
                .map(|items| items.currencies)
                .unwrap_or_default(),
        })
        .collect();
    Ok(CurrenciesList {
        groups,
        result_description: response.result.description,
    })
}

#[cfg(test)]
#[path = "currency_tests.rs"]
mod tests;
