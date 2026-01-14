use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum QuestionType {
    /// User must click the lines with the error (can be multiple)
    LineSelection { correct_lines: Vec<usize> },
    /// User must choose the correct options (can be multiple)
    MultipleChoice {
        options: Vec<String>,
        correct_indices: Vec<usize>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Question {
    pub id: String,
    pub text: String,
    pub code: String,
    pub question_type: QuestionType,
}

#[derive(Debug, Deserialize)]
pub struct VerifyRequest {
    pub user_id: u64,
    pub chat_id: i64,
    pub answers: Vec<usize>,
}

#[derive(Debug, Serialize)]
pub struct VerifyResponse {
    pub success: bool,
    pub message: String,
}
