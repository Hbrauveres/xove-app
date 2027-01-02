//! What's written on someone's profile, and the answers to it.
use crate::{
    api::{Api, PATIENCE, Problem, answered, read},
    room::{Code, known},
};
use jiff::Timestamp;
use reqwest::Method;
use serde::Deserialize;
use serde_json::json;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Comment {
    pub code: Code,
    /// Who wrote it.
    pub author: Code,
    pub name: String,
    pub picture: Option<String>,
    pub text: String,
    pub at: Timestamp,
    /// It's mine, or it's on my profile, or I'm an admin: the API knows.
    #[serde(default)]
    pub can_delete: bool,
    /// The oldest first. An answer has none.
    #[serde(default, deserialize_with = "known")]
    pub replies: Vec<Comment>,
}

/// All of a profile's comments, the oldest first. `on`: whether their owner takes them. While they don't, there are none.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Comments {
    pub on: bool,
    /// With the answers.
    #[serde(default)]
    pub count: u32,
    #[serde(default, rename = "comments", deserialize_with = "known")]
    pub all: Vec<Comment>,
}

impl Api {
    pub async fn comments(&self, of: &str) -> Result<Comments, Problem> {
        let call = self.request(Method::GET, &format!("/api/people/{of}/comments"))?;
        read(answered(call.timeout(PATIENCE).send().await).await?).await
    }

    /// Writes one, or an answer to one. Gives all of them as they are now.
    pub async fn comment(&self, of: &str, text: &str, answers: Option<&str>) -> Result<Comments, Problem> {
        let body = json!({ "text": text, "replyTo": answers });
        let path = format!("/api/people/{of}/comments");
        read(self.change(Method::POST, &path, |call| call.json(&body)).await?).await
    }

    /// Its answers go with it.
    pub async fn delete_comment(&self, comment: &str) -> Result<(), Problem> {
        let path = format!("/api/comments/{comment}");
        self.change(Method::DELETE, &path, |call| call).await.map(drop)
    }

    /// Whether my own profile takes them. The ones there were are kept, and come back with it.
    pub async fn take_comments(&self, on: bool) -> Result<Comments, Problem> {
        let body = json!({ "on": on });
        let call = self.change(Method::PUT, "/api/me/comments", |call| call.json(&body));
        read(call.await?).await
    }
}

#[cfg(test)]
mod tests {
    use crate::api::tests::api;

    const TWO: &str = r#"{"on":true,"count":2,"comments":[{"code":"C1","author":"NINA","name":"Nina","picture":null,
        "text":"Nice banner.","at":"2027-01-01T10:00:00Z","canDelete":true,"replies":[{"code":"C2","author":"LEO",
        "name":"Leo","picture":"/api/people/LEO/picture?v=1","text":"Thanks","at":"2027-01-01T11:00:00Z",
        "canDelete":false,"replies":[]}]}]}"#;

    #[tokio::test]
    async fn they_are_read_with_their_answers_and_each_call_says_what_the_api_expects() {
        let (api, asked) = api(vec![
            ("200 OK", TWO),
            ("200 OK", TWO),
            ("200 OK", TWO),
            ("204 No Content", ""),
            ("200 OK", r#"{"on":false,"count":0,"comments":[]}"#),
        ])
        .await;
        let all = api.comments("LEO").await.unwrap();
        assert!(all.on && all.count == 2 && all.all[0].can_delete);
        assert_eq!(all.all[0].replies[0].author, "LEO");
        api.comment("LEO", "Hello", None).await.unwrap();
        api.comment("LEO", "Hello", Some("C1")).await.unwrap();
        api.delete_comment("C1").await.unwrap();
        assert!(!api.take_comments(false).await.unwrap().on);
        for (asked, parts) in asked.await.unwrap().iter().zip([
            ["get /api/people/leo/comments ", ""],
            [
                "post /api/people/leo/comments ",
                r#"{"replyto":null,"text":"hello"}"#,
            ],
            [
                "post /api/people/leo/comments ",
                r#"{"replyto":"c1","text":"hello"}"#,
            ],
            ["delete /api/comments/c1 ", ""],
            ["put /api/me/comments ", r#"{"on":false}"#],
        ]) {
            for part in parts {
                assert!(asked.contains(part), "{part} in {asked}");
            }
        }
    }
}
