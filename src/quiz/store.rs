use super::types::Question;
use dashmap::{mapref::entry::Entry, DashMap};
use rand::{distributions::Alphanumeric, Rng};
use std::{sync::Arc, time::SystemTime};

#[derive(Clone)]
pub struct QuizSession {
    pub user_id: u64,
    pub chat_id: i64,
    pub question: Option<Question>,
    pub correct_count: usize,
    pub target_count: usize,
    pub created_at: SystemTime,
}

#[derive(Clone)]
pub struct SessionStore {
    // Map (session_hash) -> Session
    sessions: Arc<DashMap<String, QuizSession>>,
}

impl SessionStore {
    pub fn new() -> Self {
        Self {
            sessions: Arc::new(DashMap::new()),
        }
    }

    pub fn create_session(&self, chat_id: i64, user_id: u64) -> String {
        let key = loop {
            let candidate: String = rand::thread_rng()
                .sample_iter(&Alphanumeric)
                .take(32)
                .map(char::from)
                .collect();
            if !self.sessions.contains_key(&candidate) {
                break candidate;
            }
        };

        let target_count = if chat_id == 0 { 1000 } else { 2 };
        self.sessions.insert(
            key.clone(),
            QuizSession {
                user_id,
                chat_id,
                question: None,
                correct_count: 0,
                target_count,
                created_at: SystemTime::now(),
            },
        );
        key
    }

    pub fn ensure_debug_session(&self) -> String {
        let key = "debug".to_string();
        match self.sessions.entry(key.clone()) {
            Entry::Occupied(mut occupied) => {
                occupied.get_mut().created_at = SystemTime::now();
            }
            Entry::Vacant(vacant) => {
                vacant.insert(QuizSession {
                    user_id: 0,
                    chat_id: 0,
                    question: None,
                    correct_count: 0,
                    target_count: 1000,
                    created_at: SystemTime::now(),
                });
            }
        }
        key
    }

    pub fn get_session(&self, session_hash: &str) -> Option<QuizSession> {
        self.sessions
            .get(session_hash)
            .map(|val| val.value().clone())
    }

    pub fn update_session(&self, session_hash: &str, session: QuizSession) {
        self.sessions.insert(session_hash.to_string(), session);
    }

    pub fn remove_session(&self, session_hash: &str) {
        self.sessions.remove(session_hash);
    }

    pub fn contains(&self, session_hash: &str) -> bool {
        self.sessions.contains_key(session_hash)
    }
}
