use serde::{Deserialize, Serialize};

/// Cookies de sesión para `ev.us.es`.
///
/// No se guardan credenciales: solo el valor de las cookies que el usuario ya
/// obtuvo al completar el SSO en un navegador real.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionCookies {
    /// Pares `nombre=valor` que se envían en la cabecera `Cookie`.
    #[serde(default)]
    pub pairs: Vec<(String, String)>,
    #[serde(default)]
    pub obtained_at: String,
}
impl SessionCookies {
    pub fn new(pairs: impl IntoIterator<Item = (String, String)>) -> Self {
        Self {
            pairs: pairs
                .into_iter()
                .filter(|(name, _)| !name.trim().is_empty())
                .collect(),
            obtained_at: chrono::Utc::now().to_rfc3339(),
        }
    }

    pub fn from_header(header: &str) -> Self {
        let pairs: Vec<(String, String)> = header
            .split(';')
            .filter_map(|part| {
                let (name, value) = part.split_once('=')?;
                let name = name.trim();
                if name.is_empty() {
                    None
                } else {
                    Some((name.to_string(), value.trim().to_string()))
                }
            })
            .collect();
        Self::new(pairs)
    }

    pub fn is_empty(&self) -> bool {
        self.pairs.is_empty()
    }

    /// Cabecera `Cookie` lista para enviar a `ev.us.es`.
    pub fn header(&self) -> String {
        self.pairs
            .iter()
            .filter(|(_, value)| !value.is_empty())
            .map(|(name, value)| format!("{name}={value}"))
            .collect::<Vec<_>>()
            .join("; ")
    }

    pub fn get(&self, name: &str) -> Option<&str> {
        self.pairs
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }

    pub fn set(&mut self, name: impl Into<String>, value: impl Into<String>) {
        let name = name.into();
        let value = value.into();
        if let Some(existing) = self
            .pairs
            .iter_mut()
            .find(|(key, _)| *key == name)
        {
            existing.1 = value;
        } else {
            self.pairs.push((name, value));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_header_roundtrip() {
        let cookies = SessionCookies::from_header("a=1; b=2; vacio=");
        assert_eq!(cookies.get("a"), Some("1"));
        assert_eq!(cookies.header(), "a=1; b=2");
        assert!(!cookies.is_empty());
    }

    #[test]
    fn set_replaces_existing() {
        let mut cookies = SessionCookies::new([("a".to_string(), "1".to_string())]);
        cookies.set("a", "2");
        cookies.set("b", "3");
        assert_eq!(cookies.header(), "a=2; b=3");
    }
}
