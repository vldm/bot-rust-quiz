use leptos::*;
use leptos_meta::*;
use serde::{Deserialize, Serialize};


use crate::quiz::types::{Question, QuestionType};

#[server(GetQuiz, "/api/quiz")]
pub async fn get_random_question(session_hash: String) -> Result<Question, ServerFnError> {
    #[cfg(feature = "ssr")]
    {
        get_random_question_ssr(session_hash).await
    }
}

#[cfg(feature = "ssr")]
async fn get_random_question_ssr(session_hash: String) -> Result<Question, ServerFnError> {
    use crate::quiz::store::SessionStore;
    use leptos_axum::extract;
    use axum::Extension;
    use std::sync::Arc;
    use rand::seq::SliceRandom;

    let store = extract::<Extension<SessionStore>>().await?.0;
    let questions = extract::<Extension<Arc<Vec<Question>>>>().await?.0;
    let session_key = if session_hash == "debug" {
        store.ensure_debug_session()
    } else {
        session_hash
    };

    let Some(mut session) = store.get_session(&session_key) else {
        return Err(ServerFnError::new("Invalid session"));
    };
    
    // Pick a random question from the loaded list
    // Fallback to error question if empty
    let question: Question = {
        let mut rng = rand::thread_rng();
        match questions.choose(&mut rng) {
            Some(q) => q.clone(),
            None => {
                log::warn!("Question pool is empty, using fallback error question");
                Question {
                    id: "error".to_string(),
                    text: "Error: No questions loaded.".to_string(),
                    code: String::new(),
                    question_type: crate::quiz::types::QuestionType::MultipleChoice {
                        options: vec![],
                        correct_indices: vec![],
                    }
                }
            }
        }
    };

    session.question = Some(question.clone());
    store.update_session(&session_key, session);

    Ok(sanitize_question(&question))
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct VerificationResult {
    pub success: bool,
    pub message: String,
    pub next_question: Option<Question>,
    pub progress: Option<(usize, usize)>,
}

fn sanitize_question(question: &Question) -> Question {
    match &question.question_type {
        QuestionType::LineSelection { .. } => Question {
            question_type: QuestionType::LineSelection {
                correct_lines: vec![],
            },
            ..question.clone()
        },
        QuestionType::MultipleChoice { options, .. } => Question {
            question_type: QuestionType::MultipleChoice {
                options: options.clone(),
                correct_indices: vec![],
            },
            ..question.clone()
        },
    }
}

#[server]
pub async fn verify_answer(session_hash: String, answers: Vec<usize>) -> Result<VerificationResult, ServerFnError> {
    #[cfg(feature = "ssr")]
    {
        verify_answer_ssr(session_hash, answers).await
    }
}

#[cfg(feature = "ssr")]
async fn verify_answer_ssr(session_hash: String, answers: Vec<usize>) -> Result<VerificationResult, ServerFnError> {
    use crate::quiz::types::QuestionType;
    use crate::quiz::store::SessionStore;
    use leptos_axum::extract;
    use axum::Extension;
    use teloxide::prelude::*;
    use teloxide::types::{ChatId, ChatPermissions, UserId};
    use std::sync::Arc;
    use rand::seq::SliceRandom;
    
    let store = extract::<Extension<SessionStore>>().await?.0;
    // We also need the BOT. It should be in the layer.
    let bot = extract::<Extension<Bot>>().await?.0;
    let questions_pool = extract::<Extension<Arc<Vec<Question>>>>().await?.0;

    // Use a block to Scope the session read/write to avoid deadlocks or holding refs too long
    // But dashmap handles concurrency well. 
    // We need to update the session if correct.
    
    if let Some(mut session) = store.get_session(&session_hash) {
        let question = match session.question.clone() {
            Some(q) => q,
            None => {
                log::warn!("Session {} is missing a question", session_hash);
                return Ok(VerificationResult {
                    success: false,
                    message: "Session has no active question.".to_string(),
                    next_question: None,
                    progress: None,
                });
            }
        };

        let is_correct = match &question.question_type {
            QuestionType::LineSelection { correct_lines } => {
                let mut user_ans = answers.clone();
                let mut correct = correct_lines.clone();
                user_ans.sort_unstable();
                correct.sort_unstable();
                let res = user_ans == correct;
                log::info!("Verification [LineSelection]: user={:?}, correct={:?}, match={}", user_ans, correct, res);
                res
            }
            QuestionType::MultipleChoice { correct_indices, .. } => {
                let mut user_ans = answers.clone();
                let mut correct = correct_indices.clone();
                user_ans.sort_unstable();
                correct.sort_unstable();
                let res = user_ans == correct;
                log::info!("Verification [MultipleChoice]: user={:?}, correct={:?}, match={}", user_ans, correct, res);
                res
            }
        };

        if is_correct {
            session.correct_count += 1;
            log::info!("Correct answer! Progress: {}/{}", session.correct_count, session.target_count);
            
            // Check if target reached
            if session.correct_count >= session.target_count {
                log::info!("User {} fully verified!", session.user_id);
                // Verified!
                // Debug mode check
                if session.chat_id == 0 {
                    store.remove_session(&session_hash);
                    return Ok(VerificationResult { 
                        success: true, 
                        message: "Verified (Debug Mode)!".to_string(), 
                        next_question: None,
                        progress: Some((session.correct_count, session.target_count))
                    });
                }

                 let user_id_tel = UserId(session.user_id);
                 let chat_id_tel = ChatId(session.chat_id);
                 let permissions = ChatPermissions::all();
                
                    match bot.restrict_chat_member(chat_id_tel, user_id_tel, permissions).await {
                        Ok(_) => {
                            // Fix: Send success message and delete it after 5 seconds to reduce spam
                            let msg_result = bot.send_message(chat_id_tel, format!("User <a href=\"tg://user?id={}\">{}</a> verified!", session.user_id, session.user_id))
                                .parse_mode(teloxide::types::ParseMode::Html)
                                .await;
                            
                            if let Ok(msg) = msg_result {
                                let bot_clone = bot.clone();
                                let chat_id_clone = chat_id_tel;
                                let msg_id = msg.id;
                                tokio::spawn(async move {
                                    tokio::time::sleep(tokio::time::Duration::from_secs(5)).await;
                                    let _ = bot_clone.delete_message(chat_id_clone, msg_id).await;
                                });
                            }

                            store.remove_session(&session_hash);
                            return Ok(VerificationResult { 
                                success: true, 
                                message: "Verified!".to_string(),
                                next_question: None,
                                progress: None
                            });
                        }
                            Err(e) => {
                                log::error!("Failed to unmute user {}: {:?}", session.user_id, e);
                                store.remove_session(&session_hash); // Remove anyway so they aren't stuck? Or maybe keep?
                             return Ok(VerificationResult { 
                                 success: true, 
                                 message: "Verified but failed to unmute.".to_string(),
                                 next_question: None,
                                 progress: None
                             });
                        }
                }
            } else {
                // Not yet reached, send next question
                // Pick new random question
                let question: Question = {
                    let mut rng = rand::thread_rng();
                    match questions_pool.choose(&mut rng) {
                        Some(q) => q.clone(),
                        None => {
                            log::warn!("Question pool empty when requesting next question");
                            session.question.clone().unwrap_or_else(|| Question {
                                id: "error".to_string(),
                                text: "Error: No questions loaded.".to_string(),
                                code: String::new(),
                                question_type: QuestionType::MultipleChoice {
                                    options: vec![],
                                    correct_indices: vec![],
                                },
                            })
                        }
                    }
                };
                
                // Update session
                let mut new_session = session.clone();
                new_session.question = Some(question.clone());
                store.update_session(&session_hash, new_session);
                
                return Ok(VerificationResult {
                    success: true,
                    message: "Correct! Next question...".to_string(),
                    next_question: Some(sanitize_question(&question)),
                    progress: Some((session.correct_count, session.target_count))
                });
            }
        } else {
             log::warn!("Incorrect answer from user {}. Verification failed.", session.user_id);
             store.remove_session(&session_hash); // STOP validation on first fail
             return Ok(VerificationResult { 
                 success: false,
                 message: "Incorrect answer. Verification failed.".to_string(),
                 next_question: None,
                 progress: Some((session.correct_count, session.target_count))
             });
        }
    }
    
    Ok(VerificationResult { 
        success: false, 
        message: "Session expired.".to_string(),
        next_question: None,
        progress: None
    })
}


#[component]
pub fn App() -> impl IntoView {
    provide_meta_context();

    view! {
        <Stylesheet id="leptos" href="/pkg/bot-rust-quiz.css"/>
        <Link rel="stylesheet" href="https://cdnjs.cloudflare.com/ajax/libs/prism/1.29.0/themes/prism-tomorrow.min.css"/>
        <Script src="https://telegram.org/js/telegram-web-app.js"/>
        <Script src="https://cdnjs.cloudflare.com/ajax/libs/prism/1.29.0/prism.min.js"/>
        <Script src="https://cdnjs.cloudflare.com/ajax/libs/prism/1.29.0/components/prism-rust.min.js"/>
        
        <Router>
            <Routes>
                <Route path="/" view=HomePage/>
                <Route path="/debug" view=DebugPage/>
            </Routes>
        </Router>
    }
}

#[component]
fn HomePage() -> impl IntoView {
    view! { <QuizPage/> }
}

#[component]
fn DebugPage() -> impl IntoView {
    view! {
        <QuizPage debug=true/>
    }
}

#[component]
fn QuizPage(#[prop(optional)] debug: bool) -> impl IntoView {
    let query = use_query_map();
    
    // Derived memo for session token - stable on server and client
    let session_token = create_memo(move |_| {
        if debug {
            Some("debug".to_string())
        } else {
            query.get().get("session").map(|s| s.to_string())
        }
    });

    let (current_question, set_current_question) = create_signal(None::<Question>);
    let (progress, set_progress) = create_signal(None::<(usize, usize)>);
    let (is_transitioning, set_is_transitioning) = create_signal(false);
    
    let quiz_resource = create_resource(
        move || session_token.get(),
        move |token| async move {
            match token {
                Some(session) => {
                    leptos::logging::log!("Fetching question for session={}", session);
                    get_random_question(session).await
                },
                None => {
                    leptos::logging::log!("No session token, cannot fetch question");
                    Err(ServerFnError::new("Missing session token"))
                },
            }
        }
    );
    
    // Synchronize current_question with resource on initial load
    create_effect(move |_| {
        if let Some(Ok(q)) = quiz_resource.get() {
            if current_question.get_untracked().is_none() {
                set_current_question.set(Some(q));
                if progress.get_untracked().is_none() {
                    set_progress.set(Some((0, if debug { 1000 } else { 2 })));
                }
            }
        }
    });
    
    let (selected, set_selected) = create_signal(std::collections::HashSet::new());

    let toggle_selection = move |idx: usize| {
        set_selected.update(|set| {
            if set.contains(&idx) {
                set.remove(&idx);
            } else {
                set.insert(idx);
            }
        });
    };
    
    let verify_action = create_action(move |input: &(String, Vec<usize>)| {
        let (session, ans) = input.clone();
        async move { verify_answer(session, ans).await }
    });

    // Handle verification result
    create_effect(move |_| {
        if let Some(result) = verify_action.value().get() {
            if let Ok(r) = result {
                if let Some(prog) = r.progress {
                    set_progress.set(Some(prog));
                }
                
                if let Some(next_q) = r.next_question {
                    set_selected.set(std::collections::HashSet::new());
                    set_is_transitioning.set(true);
                    
                    set_timeout(move || {
                        set_current_question.set(Some(next_q));
                        set_is_transitioning.set(false);
                        
                        request_animation_frame(move || {
                            let _ = js_sys::eval("Prism.highlightAll()");
                        });
                    }, std::time::Duration::from_millis(500));
                }
            }
        }
    });

    view! {
        <div class="container">
            <Transition fallback=move || view! { <p>"Loading Quiz..."</p> }>
                <div class=move || if is_transitioning.get() { "quiz-view transitioning" } else { "quiz-view" }>
                    {move || {
                        let question_opt = current_question.get();
                        let prog = progress.get();
                        let session_param = session_token.get();
                        
                        match question_opt {
                            Some(q) => {
                                request_animation_frame(move || {
                                    let _ = js_sys::eval("Prism.highlightAll()");
                                });

                                view! {
                                    <div>
                                        {move || prog.map(|(current, target)| {
                                            if target < 100 {
                                                view! {
                                                    <div style="text-align: center; margin-bottom: 20px; font-size: 18px; font-weight: 700; color: #40a7e3;">
                                                        {format!("{}/{}", current, target)}
                                                    </div>
                                                }.into_view()
                                            } else {
                                                view! { <div></div> }.into_view()
                                            }
                                        })}
                                        
                                        <h2>{q.text.clone()}</h2>
                                        <div class="code-block" style="background: #2d2d2d; border-radius: 12px; padding: 15px; box-shadow: inset 0 2px 4px rgba(0,0,0,0.3);">
                                            {render_code_view(q.clone(), selected, toggle_selection)}
                                        </div>
                                        <button 
                                            class="verify-btn"
                                            on:click=move |_| {
                                                if let Some(token) = session_param.clone() {
                                                    let ans: Vec<usize> = selected.get().into_iter().collect();
                                                    verify_action.dispatch((token, ans));
                                                }
                                            }
                                        >
                                            "Verify Answer"
                                        </button>
                                        {move || verify_action.value().get().map(|res| match res {
                                            Ok(r) => {
                                                if r.next_question.is_some() {
                                                    view! { <p class="message-info">{r.message.clone()}</p> }.into_view()
                                                } else if r.success {
                                                    view! { <p class="message-success">{r.message.clone()}</p> }.into_view()
                                                } else {
                                                    view! { <p class="message-incorrect">{r.message.clone()}</p> }.into_view()
                                                }
                                            },
                                            Err(e) => view! { <p class="message-incorrect">{format!("An error occurred: {}", e)}</p> }.into_view(),
                                        })}
                                    </div>
                                }.into_view()
                            },
                            None => {
                                if session_param.is_none() {
                                    view! {
                                        <div style="text-align: center; margin-top: 50px; opacity: 0.7;">
                                            <p>"No session found. Please start verification from the Telegram bot."</p>
                                        </div>
                                    }.into_view()
                                } else if let Some(Err(e)) = quiz_resource.get() {
                                    view! { 
                                        <div class="message-incorrect">
                                            <p>"Error loading quiz: " {e.to_string()}</p>
                                        </div> 
                                    }.into_view()
                                } else {
                                    view! { <p>"Preparing your security quiz..."</p> }.into_view()
                                }
                            }
                        }
                    }}
                </div>
            </Transition>
        </div>
    }
}

fn render_code_view(
    q: Question, 
    selected: ReadSignal<std::collections::HashSet<usize>>, 
    toggle: impl Fn(usize) + Copy + 'static
) -> impl IntoView {
    match q.question_type {
        QuestionType::LineSelection { .. } => {
            let lines: Vec<_> = q.code.lines().enumerate().map(|(i, line)| {
                view! {
                    <div 
                        class="line"
                        style=move || if selected.get().contains(&i) {
                            "display: flex; align-items: flex-start; padding: 0; cursor: pointer; background: rgba(64, 167, 227, 0.3); border-left: 3px solid #40a7e3;"
                        } else {
                            "display: flex; align-items: flex-start; padding: 0; cursor: pointer; border-left: 3px solid transparent;"
                        }
                        on:click=move |_| toggle(i)
                    >
                        <span style="display: block; width: 40px; text-align: right; padding-right: 10px; color: #666; user-select: none; font-family: monospace; line-height: 1.5;">
                            {(i + 1).to_string()}
                        </span>
                        // Dangerous inner HTML for Prism
                        // Ensure pre has no margin and consistent line-height
                        <pre style="margin: 0; padding: 0; flex: 1; overflow-x: auto; line-height: 1.5;">
                            <code class="language-rust" style="white-space: pre;">{line.to_string()}</code>
                        </pre>
                    </div>
                }
            }).collect();
            view! { <div class="code-container" style="display: flex; flex-direction: column;">{lines}</div> }
        },
        QuestionType::MultipleChoice { options, .. } => {
            let opts: Vec<_> = options.into_iter().enumerate().map(|(i, opt)| {
                 view! {
                    <div 
                        style=move || if selected.get().contains(&i) {
                            "padding: 10px; margin: 5px 0; background: #40a7e3; cursor: pointer; border-radius: 4px;"
                        } else {
                            "padding: 10px; margin: 5px 0; background: #2b5278; cursor: pointer; border-radius: 4px;"
                        }
                        on:click=move |_| toggle(i)
                    >
                        {opt}
                    </div>
                 }
            }).collect();
            
            view! {
                <div>
                    <pre><code class="language-rust">{q.code}</code></pre>
                    <div class="options">{opts}</div>
                </div>
            }
        }
    }
}

use leptos_router::*;
