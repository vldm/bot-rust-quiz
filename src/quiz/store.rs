use super::types::Question;
use dashmap::DashMap;
use std::sync::Arc;

#[derive(Clone)]
pub struct QuizSession {
    pub question: Question,
    pub chat_id: i64,
}

#[derive(Clone)]
pub struct SessionStore {
    // Map (user_id) -> Session
    sessions: Arc<DashMap<u64, QuizSession>>,
}

impl SessionStore {
    pub fn new() -> Self {
        Self {
            sessions: Arc::new(DashMap::new()),
        }
    }

    pub fn start_session(&self, user_id: u64, chat_id: i64, question: Question) {
        self.sessions
            .insert(user_id, QuizSession { question, chat_id });
    }

    pub fn get_session(&self, user_id: u64) -> Option<QuizSession> {
        self.sessions.get(&user_id).map(|val| val.value().clone())
    }

    pub fn remove_session(&self, user_id: u64) {
        self.sessions.remove(&user_id);
    }
}
