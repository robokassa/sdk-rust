/// ошибки конфигурации, параметров и проверки уведомлений
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// не удалось разобрать явно переданный сертификат проверки ResultURL2
    #[error("invalid ResultURL2 certificate")]
    InvalidResultUrl2Certificate,
    /// уведомление ResultURL2 не соответствует поддерживаемому формату
    #[error("invalid ResultURL2 notification: {0}")]
    InvalidResultUrl2(&'static str),
    /// подписанное уведомление предназначено для другого магазина
    #[error("ResultURL2 shop does not match the client merchant login")]
    ResultUrl2MerchantMismatch,
    /// метод не поддерживает тестовый режим
    #[error("{0} is only available in production mode")]
    ProductionOnly(&'static str),
    /// не удалось инициализировать HTTP-клиент
    #[cfg(feature = "http")]
    #[error("could not initialize HTTP client: {0}")]
    HttpClientInitialization(String),
    /// значение параметра не соответствует контракту
    #[error("invalid parameter: {0}")]
    InvalidParameter(&'static str),
    /// обязательное значение не передано
    #[error("missing required field: {0}")]
    MissingField(&'static str),
    /// сумма имеет неверный формат или не представима без потери точности
    #[error("invalid amount: expected a positive decimal with at most six fractional digits")]
    InvalidAmount,
    /// платёжный интерфейс принимает сумму с точностью до копеек
    #[error("payment amount must have at most two fractional digits")]
    InvalidPaymentPrecision,
    /// номер счёта магазина выходит за допустимые границы
    #[error("invoice ID must be between 1 and 9223372036854775807")]
    InvalidInvoiceId,
    /// описание превышает ограничение платёжного интерфейса
    #[error("description must contain at most 100 characters")]
    DescriptionTooLong,
    /// имя пользовательского параметра не соответствует документации
    #[error(
        "custom parameter must start with Shp_ followed by ASCII letters, digits or underscores"
    )]
    InvalidCustomParameter,
    /// один параметр передан несколько раз
    #[error("duplicate parameter")]
    DuplicateParameter,
    /// данные не являются корректным UTF-8 form-urlencoded
    #[error("invalid form encoding")]
    InvalidFormEncoding,
    /// подпись отсутствует в нужном формате или не совпадает с рассчитанной
    #[error("invalid notification signature")]
    InvalidSignature,
}
