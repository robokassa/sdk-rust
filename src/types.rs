use std::{collections::BTreeMap, fmt};

use crate::Error;

/// положительный номер счёта в системе магазина, параметр InvId
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct InvoiceId(u64);

#[cfg(feature = "http")]
impl serde::Serialize for InvoiceId {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u64(self.0)
    }
}

#[cfg(feature = "http")]
impl<'de> serde::Deserialize<'de> for InvoiceId {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = <u64 as serde::Deserialize>::deserialize(deserializer)?;
        Self::new(value).map_err(serde::de::Error::custom)
    }
}

impl InvoiceId {
    /// проверяет диапазон от 1 до максимального положительного int64
    pub fn new(value: u64) -> Result<Self, Error> {
        if value == 0 || value > i64::MAX as u64 {
            return Err(Error::InvalidInvoiceId);
        }
        Ok(Self(value))
    }

    /// возвращает числовое значение
    pub fn get(self) -> u64 {
        self.0
    }
}

impl fmt::Display for InvoiceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// пользовательские параметры Shp_ в порядке расчёта подписи
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CustomParameters(BTreeMap<String, String>);

impl CustomParameters {
    /// создаёт пустой набор параметров
    pub fn new() -> Self {
        Self::default()
    }

    /// добавляет параметр с полным именем, например Shp_order
    ///
    /// повторяющееся имя возвращает ошибку, существующее значение сохраняется
    pub fn insert(
        &mut self,
        name: impl Into<String>,
        value: impl Into<String>,
    ) -> Result<(), Error> {
        let name = name.into();
        let suffix = name
            .strip_prefix("Shp_")
            .ok_or(Error::InvalidCustomParameter)?;
        if suffix.is_empty()
            || !suffix
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'_')
        {
            return Err(Error::InvalidCustomParameter);
        }
        match self.0.entry(name) {
            std::collections::btree_map::Entry::Vacant(entry) => {
                entry.insert(value.into());
                Ok(())
            }
            std::collections::btree_map::Entry::Occupied(_) => Err(Error::DuplicateParameter),
        }
    }

    /// возвращает значение по полному имени
    pub fn get(&self, name: &str) -> Option<&str> {
        self.0.get(name).map(String::as_str)
    }

    /// возвращает пары в алфавитном порядке имён
    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.0
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
    }
}
