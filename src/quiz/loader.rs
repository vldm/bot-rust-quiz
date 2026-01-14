use crate::quiz::types::{Question, QuestionType};
use anyhow::Result;
use std::path::Path;

#[derive(Debug, knuffel::Decode)]
struct KdlFile {
    #[knuffel(children(name = "question"))]
    questions: Vec<KdlQuestion>,
}

#[derive(Debug, knuffel::Decode)]
struct KdlQuestion {
    #[knuffel(argument)]
    id: String,
    #[knuffel(child, unwrap(argument))]
    text: String,
    #[knuffel(child, unwrap(argument))]
    r#type: String,
    #[knuffel(child, unwrap(argument))]
    code: String,
    #[knuffel(child, unwrap(arguments))]
    correct_lines: Option<Vec<usize>>,
    #[knuffel(child, unwrap(arguments))]
    correct_indices: Option<Vec<usize>>,
    #[knuffel(children(name = "option"))]
    options: Vec<KdlOption>,
}

#[derive(Debug, knuffel::Decode)]
struct KdlOption {
    #[knuffel(argument)]
    text: String,
}

pub fn load_questions(path: impl AsRef<Path>) -> Result<Vec<Question>> {
    let text = std::fs::read_to_string(path)?;
    let file: KdlFile = knuffel::parse("questions.kdl", &text)?;

    let mut questions = Vec::new();

    for q in file.questions {
        let question_type = match q.r#type.as_str() {
            "line_selection" => {
                if let Some(lines) = q.correct_lines {
                    QuestionType::LineSelection {
                        correct_lines: lines,
                    }
                } else {
                    continue; // Skip invalid
                }
            }
            "multiple_choice" => {
                let indices = if let Some(indices) = q.correct_indices {
                    indices
                } else {
                    continue;
                };

                let options = q.options.into_iter().map(|o| o.text).collect();
                QuestionType::MultipleChoice {
                    options,
                    correct_indices: indices,
                }
            }
            _ => continue,
        };

        questions.push(Question {
            id: q.id,
            text: q.text,
            code: q.code,
            question_type,
        });
    }

    Ok(questions)
}
