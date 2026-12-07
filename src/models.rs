use serde::{Deserialize, Deserializer, Serialize};

/// Sort order of the snippet list.
#[derive(clap::ValueEnum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortOrder {
    Newest,
    Oldest,
    AlphaAsc,
    AlphaDesc,
}

impl SortOrder {
    /// Value of the `sort` query parameter.
    pub fn as_param(self) -> &'static str {
        match self {
            SortOrder::Newest => "newest",
            SortOrder::Oldest => "oldest",
            SortOrder::AlphaAsc => "alpha-asc",
            SortOrder::AlphaDesc => "alpha-desc",
        }
    }
}

/// Boolean that the server may send as `true`/`false` or as `0`/`1`.
#[derive(Deserialize)]
#[serde(untagged)]
enum FlexBool {
    Bool(bool),
    Int(i64),
}

fn flex_bool<'de, D: Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    Ok(match Option::<FlexBool>::deserialize(d)? {
        Some(FlexBool::Bool(b)) => b,
        Some(FlexBool::Int(i)) => i != 0,
        None => false,
    })
}

/// Treat JSON `null` like a missing value.
fn null_default<'de, D, T>(d: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    Ok(Option::<T>::deserialize(d)?.unwrap_or_default())
}

/// A code fragment (one file) of a snippet.
#[derive(Deserialize, Serialize, Debug, Clone, PartialEq, Default)]
pub struct Fragment {
    #[serde(default)]
    pub id: u64,
    #[serde(default, deserialize_with = "null_default")]
    pub file_name: String,
    #[serde(default, deserialize_with = "null_default")]
    pub code: String,
    #[serde(default, deserialize_with = "null_default")]
    pub language: String,
    #[serde(default, deserialize_with = "null_default")]
    pub position: i64,
}

/// A snippet as returned by the server.
#[derive(Deserialize, Serialize, Debug, Clone, PartialEq, Default)]
pub struct Snippet {
    pub id: u64,
    #[serde(default, deserialize_with = "null_default")]
    pub title: String,
    #[serde(default, deserialize_with = "null_default")]
    pub description: String,
    #[serde(default, deserialize_with = "null_default")]
    pub updated_at: String,
    #[serde(default, deserialize_with = "flex_bool")]
    pub is_public: bool,
    #[serde(default, deserialize_with = "flex_bool")]
    pub is_pinned: bool,
    #[serde(default, deserialize_with = "flex_bool")]
    pub is_favorite: bool,
    #[serde(default)]
    pub username: Option<String>,
    #[serde(default, deserialize_with = "null_default")]
    pub categories: Vec<String>,
    #[serde(default, deserialize_with = "null_default")]
    pub fragments: Vec<Fragment>,
    #[serde(default, deserialize_with = "null_default")]
    pub share_count: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expiry_date: Option<String>,
}

#[derive(Deserialize, Serialize, Debug, Clone, PartialEq, Default)]
pub struct Pagination {
    #[serde(default)]
    pub total: u64,
    #[serde(default)]
    pub offset: u64,
    #[serde(default)]
    pub limit: u64,
    #[serde(default, rename = "hasMore", deserialize_with = "flex_bool")]
    pub has_more: bool,
}

/// One page of the snippet list.
#[derive(Deserialize, Serialize, Debug, Clone, PartialEq, Default)]
pub struct Page {
    #[serde(default, deserialize_with = "null_default")]
    pub data: Vec<Snippet>,
    #[serde(default)]
    pub pagination: Pagination,
}

/// Fragment as sent to the server.
#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct FragmentInput {
    pub file_name: String,
    pub code: String,
    pub language: String,
    pub position: usize,
}

/// Request body for creating or replacing a snippet.
#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct SnippetInput {
    pub title: String,
    pub description: String,
    pub is_public: bool,
    pub categories: Vec<String>,
    pub fragments: Vec<FragmentInput>,
}

impl Fragment {
    /// Convert a fetched fragment into request form (drops the server id).
    pub fn to_input(&self, position: usize) -> FragmentInput {
        FragmentInput {
            file_name: self.file_name.clone(),
            code: self.code.clone(),
            language: self.language.clone(),
            position,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bools_as_bool_or_int() {
        let s: Snippet = serde_json::from_str(
            r#"{"id":1,"title":"t","is_public":1,"is_pinned":0,"is_favorite":true}"#,
        )
        .unwrap();
        assert!(s.is_public && s.is_favorite && !s.is_pinned);
        let s: Snippet =
            serde_json::from_str(r#"{"id":1,"is_public":false,"is_pinned":true,"is_favorite":0}"#)
                .unwrap();
        assert!(!s.is_public && s.is_pinned && !s.is_favorite);
    }

    #[test]
    fn missing_and_null_fields_and_unknown_fields() {
        let s: Snippet = serde_json::from_str(
            r#"{"id":7,"description":null,"categories":null,"user_id":3,"whatever":{"a":1}}"#,
        )
        .unwrap();
        assert_eq!(s.id, 7);
        assert_eq!(s.description, "");
        assert!(s.categories.is_empty() && s.fragments.is_empty());
        assert_eq!(s.share_count, 0);
        assert!(s.username.is_none() && s.expiry_date.is_none());
    }

    #[test]
    fn full_snippet_and_page() {
        let json = r#"{"data":[{"id":42,"title":"T","description":"D","updated_at":"2023-01-01T00:00:00Z",
            "is_public":0,"is_pinned":1,"is_favorite":0,"username":"bob","categories":["a","b"],
            "fragments":[{"id":1,"file_name":"main.rs","code":"fn main(){}","language":"rust","position":0}],
            "share_count":5,"expiry_date":null}],
            "pagination":{"total":1,"offset":0,"limit":50,"hasMore":false}}"#;
        let page: Page = serde_json::from_str(json).unwrap();
        assert_eq!(page.pagination.total, 1);
        assert!(!page.pagination.has_more);
        let s = &page.data[0];
        assert_eq!(s.categories, ["a", "b"]);
        assert_eq!(s.fragments[0].file_name, "main.rs");
        assert!(s.is_pinned);
        assert_eq!(s.username.as_deref(), Some("bob"));
    }

    #[test]
    fn input_serialization_has_no_ids() {
        let input = SnippetInput {
            title: "t".into(),
            description: "".into(),
            is_public: false,
            categories: vec![],
            fragments: vec![Fragment::default().to_input(0)],
        };
        let v = serde_json::to_value(&input).unwrap();
        assert!(v["fragments"][0].get("id").is_none());
        assert_eq!(v["is_public"], false);
    }
}
