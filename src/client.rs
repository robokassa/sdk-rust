#[cfg(feature = "http")]
use std::time::Duration;
use std::{borrow::Cow, fmt};

use zeroize::Zeroizing;

#[cfg(feature = "http")]
use crate::refunds::RefundAlgorithm;
use crate::{CustomParameters, Error, HashAlgorithm};

pub(crate) const SDK_MARKER_NAME: &str = "Shp_sdk";
pub(crate) const SDK_MARKER_VALUE: &str = "sdk_rust";

/// режим работы с активной парой технических паролей
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Environment {
    /// тестовый режим с тестовыми паролями магазина
    Test,
    /// рабочий режим с основными паролями магазина
    Production,
}

/// клиент Robokassa с явным режимом и алгоритмом подписи
///
/// передавайте только пару паролей выбранного режима, клиент не читает окружение
/// и не переключается между тестовыми и основными паролями автоматически
#[derive(Clone)]
pub struct Client {
    pub(crate) sdk_marker: bool,
    #[cfg(feature = "http")]
    pub(crate) password3: Option<Zeroizing<String>>,
    #[cfg(feature = "http")]
    pub(crate) refund_algorithm: RefundAlgorithm,
    #[cfg(feature = "http")]
    pub(crate) http_client: reqwest::Client,
    #[cfg(feature = "http")]
    pub(crate) request_timeout: Duration,
    pub(crate) merchant_login: String,
    pub(crate) password1: Zeroizing<String>,
    pub(crate) password2: Zeroizing<String>,
    pub(crate) environment: Environment,
    pub(crate) hash_algorithm: HashAlgorithm,
}

impl Client {
    /// создаёт builder настроек клиента
    pub fn builder() -> ClientBuilder {
        ClientBuilder::default()
    }

    pub(crate) fn sdk_marker_missing(&self, value: Option<&str>) -> Result<bool, Error> {
        if !self.sdk_marker {
            return Ok(false);
        }
        match value {
            None => Ok(true),
            Some(SDK_MARKER_VALUE) => Ok(false),
            Some(_) => Err(Error::InvalidParameter(
                "Shp_sdk conflicts with sdk_marker(true)",
            )),
        }
    }

    pub(crate) fn payment_custom_parameters<'a>(
        &self,
        values: &'a CustomParameters,
    ) -> Result<Cow<'a, CustomParameters>, Error> {
        if self.sdk_marker_missing(values.get(SDK_MARKER_NAME))? {
            let mut values = values.clone();
            values.insert(SDK_MARKER_NAME, SDK_MARKER_VALUE)?;
            Ok(Cow::Owned(values))
        } else {
            Ok(Cow::Borrowed(values))
        }
    }
}

impl fmt::Debug for Client {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Client")
            .field("merchant_login", &self.merchant_login)
            .field("environment", &self.environment)
            .field("hash_algorithm", &self.hash_algorithm)
            .field("sdk_marker", &self.sdk_marker)
            .finish_non_exhaustive()
    }
}

/// настройки клиента с явным режимом и алгоритмом платёжной подписи
#[derive(Default)]
#[must_use]
pub struct ClientBuilder {
    sdk_marker: Option<bool>,
    #[cfg(feature = "http")]
    password3: Option<Zeroizing<String>>,
    #[cfg(feature = "http")]
    refund_algorithm: RefundAlgorithm,
    #[cfg(feature = "http")]
    http_client: Option<reqwest::Client>,
    #[cfg(feature = "http")]
    request_timeout: Option<Duration>,
    merchant_login: Option<String>,
    password1: Option<Zeroizing<String>>,
    password2: Option<Zeroizing<String>>,
    environment: Option<Environment>,
    hash_algorithm: Option<HashAlgorithm>,
}

impl ClientBuilder {
    /// управляет меткой Shp_sdk=sdk_rust при создании платежей, по умолчанию включено
    pub fn sdk_marker(mut self, enabled: bool) -> Self {
        self.sdk_marker = Some(enabled);
        self
    }

    /// задаёт отдельный ключ API возвратов, для остальных методов он не требуется
    #[cfg(feature = "http")]
    pub fn password3(mut self, value: impl Into<String>) -> Self {
        self.password3 = Some(Zeroizing::new(value.into()));
        self
    }

    /// задаёт алгоритм API возвратов независимо от платёжной подписи, по умолчанию HS256
    #[cfg(feature = "http")]
    pub fn refund_algorithm(mut self, value: RefundAlgorithm) -> Self {
        self.refund_algorithm = value;
        self
    }

    /// задаёт собственный HTTP-клиент с политиками TLS, прокси, редиректов и повторов
    ///
    /// отключите автоматические повторы и редиректы в передаваемом клиенте
    #[cfg(feature = "http")]
    pub fn http_client(mut self, value: reqwest::Client) -> Self {
        self.http_client = Some(value);
        self
    }

    /// задаёт общий таймаут сетевого запроса, по умолчанию 30 секунд
    #[cfg(feature = "http")]
    pub fn request_timeout(mut self, value: Duration) -> Self {
        self.request_timeout = Some(value);
        self
    }

    /// задаёт логин магазина
    pub fn merchant_login(mut self, value: impl Into<String>) -> Self {
        self.merchant_login = Some(value.into());
        self
    }

    /// задаёт пароль №1 выбранного режима
    pub fn password1(mut self, value: impl Into<String>) -> Self {
        self.password1 = Some(Zeroizing::new(value.into()));
        self
    }

    /// задаёт пароль №2 выбранного режима
    pub fn password2(mut self, value: impl Into<String>) -> Self {
        self.password2 = Some(Zeroizing::new(value.into()));
        self
    }

    /// явно выбирает тестовый или рабочий режим
    pub fn environment(mut self, value: Environment) -> Self {
        self.environment = Some(value);
        self
    }

    /// задаёт алгоритм из технических настроек магазина
    pub fn hash_algorithm(mut self, value: HashAlgorithm) -> Self {
        self.hash_algorithm = Some(value);
        self
    }

    /// проверяет обязательные поля и создаёт клиент
    ///
    /// возвращает ошибку, если логин, пароли, режим или алгоритм не заданы
    pub fn build(self) -> Result<Client, Error> {
        let merchant_login = self
            .merchant_login
            .filter(|v| !v.trim().is_empty())
            .ok_or(Error::MissingField("MerchantLogin"))?;
        let password1 = self
            .password1
            .filter(|v| !v.is_empty())
            .ok_or(Error::MissingField("Password1"))?;
        let password2 = self
            .password2
            .filter(|v| !v.is_empty())
            .ok_or(Error::MissingField("Password2"))?;
        let environment = self.environment.ok_or(Error::MissingField("environment"))?;
        let hash_algorithm = self
            .hash_algorithm
            .ok_or(Error::MissingField("hash_algorithm"))?;
        #[cfg(feature = "http")]
        if self
            .password3
            .as_ref()
            .is_some_and(|value| value.is_empty())
        {
            return Err(Error::MissingField("Password3"));
        }
        #[cfg(feature = "http")]
        let request_timeout = self.request_timeout.unwrap_or(Duration::from_secs(30));
        #[cfg(feature = "http")]
        if request_timeout.is_zero() {
            return Err(Error::InvalidParameter("request_timeout"));
        }
        #[cfg(feature = "http")]
        let http_client = match self.http_client {
            Some(client) => client,
            None => reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .retry(reqwest::retry::never())
                .connect_timeout(Duration::from_secs(10))
                .build()
                .map_err(|error| Error::HttpClientInitialization(error.to_string()))?,
        };
        Ok(Client {
            sdk_marker: self.sdk_marker.unwrap_or(true),
            #[cfg(feature = "http")]
            password3: self.password3,
            #[cfg(feature = "http")]
            refund_algorithm: self.refund_algorithm,
            #[cfg(feature = "http")]
            http_client,
            #[cfg(feature = "http")]
            request_timeout,
            merchant_login,
            password1,
            password2,
            environment,
            hash_algorithm,
        })
    }
}

impl fmt::Debug for ClientBuilder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ClientBuilder")
            .field("merchant_login", &self.merchant_login)
            .field("environment", &self.environment)
            .field("hash_algorithm", &self.hash_algorithm)
            .field("sdk_marker", &self.sdk_marker.unwrap_or(true))
            .finish_non_exhaustive()
    }
}
